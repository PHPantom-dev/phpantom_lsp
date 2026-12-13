//! The web API code actions for Magento: "Add web API route" on a method
//! of a service interface, "Create service interface" on a class, and
//! "Make public" on a method an XML file names that Magento cannot call.

use crate::common::{find_actions, get_code_actions_at, open_document};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Sales\\": "vendor/magento/module-sales/"
    } }
}"#;

const INTERFACE_PATH: &str = "app/code/Acme/Shop/Api/CartRepositoryInterface.php";

const INTERFACE: &str = r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Api;

use Acme\Shop\Api\Data\CartInterface;

interface CartRepositoryInterface
{
    public function get(int $cartId): CartInterface;

    /**
     * @param \Acme\Shop\Api\Data\CartInterface $cart
     * @return int
     */
    public function save(CartInterface $cart): int;
}
"#;

const ACL_PATH: &str = "app/code/Acme/Shop/etc/acl.xml";

const ACL: &str = r#"<?xml version="1.0"?>
<config>
    <acl>
        <resources>
            <resource id="Magento_Backend::admin">
                <resource id="Acme_Shop::carts" title="Carts"/>
            </resource>
        </resources>
    </acl>
</config>
"#;

const WEBAPI_PATH: &str = "app/code/Acme/Shop/etc/webapi.xml";

const REPOSITORY_PATH: &str = "app/code/Acme/Shop/Model/CartRepository.php";

const REPOSITORY: &str = r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Acme\Shop\Api\Data\CartInterface;

class CartRepository
{
    public function __construct(private Loader $loader) {}

    /**
     * Load a cart.
     *
     * @return CartInterface[]
     */
    public function getList(?string $filter = null): array
    {
        return [];
    }

    public function merge(self $other, int $count = Loader::LIMIT): static
    {
        return $this;
    }

    protected function load(int $cartId): CartInterface
    {
        return $this->loader->load($cartId);
    }

    public static function create(): self
    {
        return new self(new Loader());
    }
}
"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

fn registration(name: &str) -> String {
    format!(
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, '{name}', __DIR__);\n"
    )
}

/// A store holding the module, with `extra` files besides, and `open`
/// open.
async fn store(extra: &[(&str, &str)], open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let mut files: Vec<(&str, String)> = vec![
        ("app/code/Acme/Shop/registration.php", registration("Acme_Shop")),
        (INTERFACE_PATH, INTERFACE.to_string()),
        (REPOSITORY_PATH, REPOSITORY.to_string()),
        (ACL_PATH, ACL.to_string()),
        (
            "app/code/Acme/Shop/Api/Data/CartInterface.php",
            "<?php\nnamespace Acme\\Shop\\Api\\Data;\ninterface CartInterface {}\n".to_string(),
        ),
        (
            "app/code/Acme/Shop/Model/Loader.php",
            "<?php\nnamespace Acme\\Shop\\Model;\nclass Loader { public const LIMIT = 10; }\n"
                .to_string(),
        ),
        (
            "vendor/composer/autoload_files.php",
            "<?php\n$vendorDir = dirname(__DIR__);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-sales/registration.php',\n);\n".to_string(),
        ),
        (
            "vendor/magento/module-sales/registration.php",
            registration("Magento_Sales"),
        ),
        (
            "vendor/magento/module-sales/Model/Order.php",
            "<?php\nnamespace Magento\\Sales\\Model;\nclass Order { protected function place(): void {} }\n".to_string(),
        ),
    ];
    for &(path, source) in extra {
        match files.iter_mut().find(|(known, _)| *known == path) {
            Some(file) => file.1 = source.to_string(),
            None => files.push((path, source.to_string())),
        }
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in &files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    #[allow(deprecated)] // `root_uri` is what this generation of clients sends
    let params = InitializeParams {
        root_uri: Some(Uri::from_file_path(dir.path()).unwrap()),
        capabilities: ClientCapabilities {
            workspace: Some(WorkspaceClientCapabilities {
                workspace_edit: Some(WorkspaceEditClientCapabilities {
                    resource_operations: Some(vec![ResourceOperationKind::Create]),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    backend.initialize(params).await.unwrap();
    backend.initialized(InitializedParams {}).await;
    for (path, source) in open {
        let language = if path.ends_with(".xml") { "xml" } else { "php" };
        open_document(&backend, &uri_for(&dir, path), language, source).await;
    }
    (backend, dir)
}

/// What an action does: each file it creates and each edit, by the file's
/// path relative to the store.
#[derive(Debug, Default)]
struct Applied {
    created: Vec<String>,
    /// The text each edit inserts, with the line it starts on.
    edits: Vec<(String, u32, String)>,
    /// Where the action's command opens, by path.
    opens: Option<(String, Position)>,
}

impl Applied {
    fn texts_of(&self, path: &str) -> Vec<&str> {
        self.edits
            .iter()
            .filter(|(file, _, _)| file == path)
            .map(|(_, _, text)| text.as_str())
            .collect()
    }

    fn text_of(&self, path: &str) -> &str {
        match self.texts_of(path).as_slice() {
            [text] => text,
            texts => panic!("{} edits to {path} in {self:?}", texts.len()),
        }
    }
}

/// The actions whose title starts with `prefix`, offered at `position` of
/// the open file `path`, and what each does.
fn actions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    position: Position,
    prefix: &str,
) -> Vec<(String, Applied)> {
    let uri = uri_for(dir, path);
    let offered = get_code_actions_at(
        backend,
        uri.as_str(),
        content,
        position.line,
        position.character,
    );
    let root = dunce::canonicalize(dir.path()).unwrap();
    let relative = |uri: &Uri| {
        let file = uri.to_file_path().unwrap();
        let file = dunce::canonicalize(&file).unwrap_or(file.to_path_buf());
        file.strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    find_actions(&offered, prefix)
        .into_iter()
        .map(|action| {
            let mut applied = Applied::default();
            let edit = action.edit.as_ref().expect("an edit");
            for change in edit.document_changes.iter().flatten() {
                match change {
                    DocumentChange::CreateFile(create) => {
                        applied.created.push(relative(&create.uri));
                    }
                    DocumentChange::TextDocumentEdit(edit) => {
                        let file = relative(&edit.text_document.text_document_identifier.uri);
                        for edit in &edit.edits {
                            if let Edit::TextEdit(edit) = edit {
                                applied.edits.push((
                                    file.clone(),
                                    edit.range.start.line,
                                    edit.new_text.clone(),
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
            for (uri, edits) in edit.changes.iter().flatten() {
                for edit in edits {
                    applied.edits.push((
                        relative(uri),
                        edit.range.start.line,
                        edit.new_text.clone(),
                    ));
                }
            }
            if let Some(command) = &action.command {
                let arguments = command.arguments.as_deref().unwrap_or_default();
                if let (Some(uri), Some(position)) = (arguments.first(), arguments.get(1)) {
                    let uri: Uri = serde_json::from_value(uri.clone()).unwrap();
                    let position: Position = serde_json::from_value(position.clone()).unwrap();
                    applied.opens = Some((relative(&uri), position));
                }
            }
            (action.title.clone(), applied)
        })
        .collect()
}

#[tokio::test]
async fn a_service_method_gets_a_route_in_a_new_webapi_xml_and_its_docblock() {
    let (backend, dir) = store(&[], &[(INTERFACE_PATH, INTERFACE)]).await;
    let offered = actions(
        &backend,
        &dir,
        INTERFACE_PATH,
        INTERFACE,
        position_in(INTERFACE, "get(int", 1),
        "Add web API route",
    );
    assert_eq!(offered.len(), 1, "{offered:?}");
    let (title, applied) = &offered[0];
    assert_eq!(
        title,
        "Add web API route for CartRepositoryInterface::get()"
    );
    assert_eq!(applied.created, vec![WEBAPI_PATH.to_string()]);
    let webapi = applied.text_of(WEBAPI_PATH);
    assert_eq!(
        webapi,
        r#"<?xml version="1.0"?>
<routes xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:module:Magento_Webapi:etc/webapi.xsd">
    <route url="/V1/acme-shop/cart/:cartId" method="GET">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="get"/>
        <resources>
            <resource ref="Acme_Shop::carts"/>
        </resources>
    </route>
</routes>
"#
    );
    assert_eq!(
        applied.text_of(INTERFACE_PATH),
        "    /**\n     * @param int $cartId\n     * @return \\Acme\\Shop\\Api\\Data\\CartInterface\n     */\n"
    );
    // The new route opens on its URL.
    assert_eq!(
        applied.opens,
        Some((WEBAPI_PATH.to_string(), Position::new(2, 16)))
    );
}

#[tokio::test]
async fn a_route_goes_at_the_end_of_an_existing_webapi_xml() {
    let webapi = r#"<?xml version="1.0"?>
<routes>
  <route url="/V1/acme/carts/:cartId" method="GET">
    <service class="Acme\Shop\Api\CartRepositoryInterface" method="get"/>
  </route>
</routes>
"#;
    let (backend, dir) = store(
        &[(WEBAPI_PATH, webapi), (ACL_PATH, "<config/>")],
        &[(INTERFACE_PATH, INTERFACE)],
    )
    .await;
    let offered = actions(
        &backend,
        &dir,
        INTERFACE_PATH,
        INTERFACE,
        position_in(INTERFACE, "save(", 1),
        "Add web API route",
    );
    let (_, applied) = &offered[0];
    assert!(applied.created.is_empty());
    // The method has its docblock, and the module no resource of its own.
    assert_eq!(
        applied.edits,
        vec![(
            WEBAPI_PATH.to_string(),
            5,
            "  <route url=\"/V1/acme-shop/cart\" method=\"POST\">\n    <service class=\"Acme\\Shop\\Api\\CartRepositoryInterface\" method=\"save\"/>\n    <resources>\n      <resource ref=\"Magento_Backend::admin\"/>\n    </resources>\n  </route>\n".to_string()
        )]
    );
    assert_eq!(
        applied.opens,
        Some((WEBAPI_PATH.to_string(), Position::new(5, 14)))
    );
}

#[tokio::test]
async fn a_class_method_gets_no_route() {
    let (backend, dir) = store(&[], &[(REPOSITORY_PATH, REPOSITORY)]).await;
    let offered = actions(
        &backend,
        &dir,
        REPOSITORY_PATH,
        REPOSITORY,
        position_in(REPOSITORY, "getList(", 1),
        "Add web API route",
    );
    assert!(offered.is_empty(), "{offered:?}");
}

#[tokio::test]
async fn a_class_whose_interface_is_there_gets_none() {
    let (backend, dir) = store(&[], &[(REPOSITORY_PATH, REPOSITORY)]).await;
    let offered = actions(
        &backend,
        &dir,
        REPOSITORY_PATH,
        REPOSITORY,
        position_in(REPOSITORY, "CartRepository\n", 1),
        "Create service interface",
    );
    assert!(offered.is_empty(), "{offered:?}");
}

#[tokio::test]
async fn the_service_interface_declares_the_public_methods_with_their_docblocks() {
    let (backend, dir) = store(&[], &[(REPOSITORY_PATH, REPOSITORY)]).await;
    // The store's own interface is in the way.
    std::fs::remove_file(dir.path().join(INTERFACE_PATH)).unwrap();
    let offered = actions(
        &backend,
        &dir,
        REPOSITORY_PATH,
        REPOSITORY,
        position_in(REPOSITORY, "CartRepository\n", 1),
        "Create service interface",
    );
    let (_, applied) = &offered[0];
    assert_eq!(
        applied.created,
        vec![INTERFACE_PATH.to_string(), DI_PATH.to_string()]
    );
    assert_eq!(
        applied.text_of(INTERFACE_PATH),
        r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Api;

use Acme\Shop\Model\CartRepository;
use Acme\Shop\Model\Loader;

interface CartRepositoryInterface
{
    /**
     * Load a cart.
     *
     * @param string|null $filter
     * @return \Acme\Shop\Api\Data\CartInterface[]
     */
    public function getList(?string $filter = null): array;

    /**
     * @param \Acme\Shop\Model\CartRepository $other
     * @param int $count
     * @return $this
     */
    public function merge(CartRepository $other, int $count = Loader::LIMIT): static;
}
"#
    );
    assert_eq!(
        applied.texts_of(REPOSITORY_PATH),
        vec![
            "use Acme\\Shop\\Api\\CartRepositoryInterface;\n",
            " implements CartRepositoryInterface",
        ]
    );
    assert_eq!(
        applied.text_of(DI_PATH),
        r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <preference for="Acme\Shop\Api\CartRepositoryInterface" type="Acme\Shop\Model\CartRepository"/>
</config>
"#
    );
    assert_eq!(
        applied.opens,
        Some((INTERFACE_PATH.to_string(), Position::new(17, 20)))
    );
}

#[tokio::test]
async fn a_method_magento_cannot_call_is_made_public() {
    let webapi = r#"<?xml version="1.0"?>
<routes>
    <route url="/V1/acme/carts/:cartId" method="GET">
        <service class="Acme\Shop\Model\CartRepository" method="load"/>
    </route>
    <route url="/V1/acme/orders" method="POST">
        <service class="Magento\Sales\Model\Order" method="place"/>
    </route>
</routes>
"#;
    let (backend, dir) = store(&[(WEBAPI_PATH, webapi)], &[(WEBAPI_PATH, webapi)]).await;
    let offered = actions(
        &backend,
        &dir,
        WEBAPI_PATH,
        webapi,
        position_in(webapi, "\"load\"", 2),
        "Make ",
    );
    assert_eq!(offered.len(), 1, "{offered:?}");
    let (title, applied) = &offered[0];
    assert_eq!(title, "Make CartRepository::load() public");
    assert_eq!(
        applied.edits,
        vec![(REPOSITORY_PATH.to_string(), 27, "public".to_string())]
    );

    // A class Composer installed is not one to edit.
    let offered = actions(
        &backend,
        &dir,
        WEBAPI_PATH,
        webapi,
        position_in(webapi, "\"place\"", 2),
        "Make ",
    );
    assert!(offered.is_empty(), "{offered:?}");
}

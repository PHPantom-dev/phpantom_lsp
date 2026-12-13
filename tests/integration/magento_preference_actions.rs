//! "Create preference" for Magento: the class each creates in a module of
//! the project's own, its registration in the module's `di.xml`, and the
//! module's `<sequence>` when the preference in effect would win over it.

use crate::common::{find_actions, get_code_actions_at, open_document};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Zeta\\Pricing\\": "app/code/Zeta/Pricing/",
        "Magento\\Quote\\": "lib/Magento/Quote/",
        "Magento\\Sales\\": "vendor/magento/module-sales/"
    } }
}"#;

const CART_PATH: &str = "app/code/Acme/Shop/Model/Cart.php";

const CART: &str = r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Magento\Quote\Api\CartRepositoryInterface;
use Magento\Quote\Model\AbstractTotal;
use Magento\Quote\Model\Address;
use Magento\Quote\Model\Quote;

class Cart
{
    public function __construct(
        private CartRepositoryInterface $repository,
        private Quote $quote,
        private Address $address,
        private AbstractTotal $total,
    ) {}
}
"#;

/// A file of a module Composer installed, which offers a preference in each
/// of the project's modules.
const ORDER_PATH: &str = "vendor/magento/module-sales/Model/Order.php";

const ORDER: &str = r#"<?php

declare(strict_types=1);

namespace Magento\Sales\Model;

use Magento\Quote\Api\CartRepositoryInterface;

class Order
{
    public function __construct(private CartRepositoryInterface $repository) {}
}
"#;

const REPOSITORY: &str = r#"<?php
namespace Magento\Quote\Api;

use Magento\Quote\Api\Data\CartInterface;

interface CartRepositoryInterface
{
    public const SCOPE = 'store';

    /**
     * @param int $cartId
     * @return \Magento\Quote\Api\Data\CartInterface
     */
    public function get($cartId);

    public function save(CartInterface $quote, string $scope = self::SCOPE): void;

    public function merge(self $other): static;

    public function parentOf(int $cartId): ?\Magento\Quote\Model\ParentQuote;
}
"#;

const ABSTRACT_TOTAL: &str = r#"<?php
namespace Magento\Quote\Model;

abstract class AbstractTotal
{
    abstract protected function collect(Address $address): bool;

    public function fetch(): array
    {
        return [];
    }
}
"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const MODULE_XML_PATH: &str = "app/code/Acme/Shop/etc/module.xml";

const MODULE_XML: &str = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:Module/etc/module.xsd">
    <module name="Acme_Shop">
        <sequence>
            <module name="Magento_Sales"/>
        </sequence>
    </module>
</config>
"#;

const ZETA_DI_PATH: &str = "app/code/Zeta/Pricing/etc/di.xml";

const ZETA_DI: &str = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <preference for="Magento\Quote\Api\CartRepositoryInterface" type="Zeta\Pricing\Model\Repository"/>
</config>
"#;

const ZETA_MODULE_XML_PATH: &str = "app/code/Zeta/Pricing/etc/module.xml";

fn registration(name: &str) -> String {
    format!(
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, '{name}', __DIR__);\n"
    )
}

fn module_xml(name: &str, sequence: &[&str]) -> String {
    let modules: String = sequence
        .iter()
        .map(|module| format!("            <module name=\"{module}\"/>\n"))
        .collect();
    format!(
        "<?xml version=\"1.0\"?>\n<config>\n    <module name=\"{name}\">\n        <sequence>\n{modules}        </sequence>\n    </module>\n</config>\n"
    )
}

/// A store holding the modules, with `extra` files besides, and `open`
/// open.
async fn store(extra: &[(&str, &str)], open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let mut files: Vec<(&str, String)> = vec![
        ("app/code/Acme/Shop/registration.php", registration("Acme_Shop")),
        (CART_PATH, CART.to_string()),
        (
            "app/code/Zeta/Pricing/registration.php",
            registration("Zeta_Pricing"),
        ),
        (
            "lib/Magento/Quote/Api/CartRepositoryInterface.php",
            REPOSITORY.to_string(),
        ),
        (
            "lib/Magento/Quote/Api/Data/CartInterface.php",
            "<?php\nnamespace Magento\\Quote\\Api\\Data;\ninterface CartInterface {}\n".to_string(),
        ),
        (
            "lib/Magento/Quote/Model/Quote.php",
            "<?php\nnamespace Magento\\Quote\\Model;\nclass Quote {}\n".to_string(),
        ),
        (
            "lib/Magento/Quote/Model/Address.php",
            "<?php\nnamespace Magento\\Quote\\Model;\nfinal class Address {}\n".to_string(),
        ),
        (
            "lib/Magento/Quote/Model/AbstractTotal.php",
            ABSTRACT_TOTAL.to_string(),
        ),
        (
            "vendor/composer/autoload_files.php",
            "<?php\n$vendorDir = dirname(__DIR__);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-sales/registration.php',\n);\n".to_string(),
        ),
        (
            "vendor/magento/module-sales/registration.php",
            registration("Magento_Sales"),
        ),
        (ORDER_PATH, ORDER.to_string()),
    ];
    let mut paths: Vec<&str> = files.iter().map(|(path, _)| *path).collect();
    for &(path, source) in extra {
        if let Some(at) = paths.iter().position(|known| *known == path) {
            files[at].1 = source.to_string();
        } else {
            files.push((path, source.to_string()));
            paths.push(path);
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
}

impl Applied {
    fn text_of(&self, path: &str) -> &str {
        self.edits
            .iter()
            .find(|(file, _, _)| file == path)
            .map(|(_, _, text)| text.as_str())
            .unwrap_or_else(|| panic!("no edit to {path} in {self:?}"))
    }

    fn edit_of(&self, path: &str) -> (u32, &str) {
        self.edits
            .iter()
            .find(|(file, _, _)| file == path)
            .map(|(_, line, text)| (*line, text.as_str()))
            .unwrap_or_else(|| panic!("no edit to {path} in {self:?}"))
    }

    fn edits_file(&self, path: &str) -> bool {
        self.edits.iter().any(|(file, _, _)| file == path)
    }
}

/// The actions offered at `position` of the open file `path` that create
/// a preference, and what each does.
fn actions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    position: Position,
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
        file.strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    find_actions(&offered, "Create preference")
        .into_iter()
        .map(|action| {
            let mut applied = Applied::default();
            let changes = action
                .edit
                .as_ref()
                .and_then(|edit| edit.document_changes.as_ref())
                .expect("document changes");
            for change in changes {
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
            (action.title.clone(), applied)
        })
        .collect()
}

fn titles(offered: &[(String, Applied)]) -> Vec<&str> {
    offered.iter().map(|(title, _)| title.as_str()).collect()
}

#[tokio::test]
async fn a_package_file_offers_an_implementation_in_each_of_the_projects_modules() {
    let (backend, dir) = store(&[], &[(ORDER_PATH, ORDER)]).await;
    let offered = actions(
        &backend,
        &dir,
        ORDER_PATH,
        ORDER,
        position_in(ORDER, "CartRepositoryInterface $repository", 2),
    );
    // Not in Magento_Sales, which Composer installed.
    assert_eq!(
        titles(&offered),
        vec![
            "Create preference for CartRepositoryInterface in Acme_Shop",
            "Create preference for CartRepositoryInterface in Zeta_Pricing",
        ]
    );

    let (_, applied) = &offered[0];
    assert_eq!(
        applied.created,
        vec![
            "app/code/Acme/Shop/Model/CartRepository.php".to_string(),
            DI_PATH.to_string(),
        ]
    );
    assert_eq!(
        applied.text_of("app/code/Acme/Shop/Model/CartRepository.php"),
        r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Magento\Quote\Api\CartRepositoryInterface;
use Magento\Quote\Api\Data\CartInterface;
use Magento\Quote\Model\ParentQuote;

class CartRepository implements CartRepositoryInterface
{
    public function get($cartId): CartInterface
    {
    }

    public function save(CartInterface $quote, string $scope = CartRepositoryInterface::SCOPE): void
    {
    }

    public function merge(CartRepositoryInterface $other): static
    {
    }

    public function parentOf(int $cartId): ?ParentQuote
    {
    }
}
"#
    );
    assert_eq!(
        applied.text_of(DI_PATH),
        r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <preference for="Magento\Quote\Api\CartRepositoryInterface" type="Acme\Shop\Model\CartRepository"/>
</config>
"#
    );

    let (_, zeta) = &offered[1];
    assert_eq!(
        zeta.created[0],
        "app/code/Zeta/Pricing/Model/CartRepository.php"
    );
    assert!(
        zeta.text_of("app/code/Zeta/Pricing/Model/CartRepository.php")
            .contains("namespace Zeta\\Pricing\\Model;\n")
    );
}

#[tokio::test]
async fn a_file_of_one_of_the_projects_modules_offers_that_module_only() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "CartRepositoryInterface $repository", 2),
    );
    assert_eq!(
        titles(&offered),
        vec!["Create preference for CartRepositoryInterface"]
    );
    assert_eq!(
        offered[0].1.created[0],
        "app/code/Acme/Shop/Model/CartRepository.php"
    );
}

#[tokio::test]
async fn a_class_offers_a_subclass_and_a_final_class_nothing() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "Quote $quote", 1),
    );
    let (title, applied) = &offered[0];
    assert_eq!(title, "Create preference for Quote");
    // The subclass shares the class's short name, so its parent is written
    // in full.
    assert_eq!(
        applied.text_of("app/code/Acme/Shop/Model/Quote.php"),
        "<?php\n\ndeclare(strict_types=1);\n\nnamespace Acme\\Shop\\Model;\n\nclass Quote extends \\Magento\\Quote\\Model\\Quote\n{\n}\n"
    );

    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "Address $address", 1),
    );
    assert!(titles(&offered).is_empty(), "{:?}", titles(&offered));
}

#[tokio::test]
async fn an_abstract_class_gets_its_abstract_methods() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "AbstractTotal $total", 1),
    );
    let (_, applied) = &offered[0];
    assert_eq!(
        applied.text_of("app/code/Acme/Shop/Model/AbstractTotal.php"),
        "<?php\n\ndeclare(strict_types=1);\n\nnamespace Acme\\Shop\\Model;\n\nuse Magento\\Quote\\Model\\Address;\n\nclass AbstractTotal extends \\Magento\\Quote\\Model\\AbstractTotal\n{\n    protected function collect(Address $address): bool\n    {\n    }\n}\n"
    );
}

#[tokio::test]
async fn a_preference_a_later_module_declares_sequences_the_chosen_module_after_it() {
    let (backend, dir) = store(
        &[
            (MODULE_XML_PATH, MODULE_XML),
            (ZETA_DI_PATH, ZETA_DI),
            (DI_PATH, "<?xml version=\"1.0\"?>\n<config>\n</config>\n"),
        ],
        &[(ORDER_PATH, ORDER)],
    )
    .await;
    let offered = actions(
        &backend,
        &dir,
        ORDER_PATH,
        ORDER,
        position_in(ORDER, "CartRepositoryInterface $repository", 2),
    );
    assert_eq!(offered.len(), 2, "{:?}", titles(&offered));

    let (_, acme) = &offered[0];
    assert_eq!(
        acme.edit_of(DI_PATH),
        (
            2,
            "    <preference for=\"Magento\\Quote\\Api\\CartRepositoryInterface\" type=\"Acme\\Shop\\Model\\CartRepository\"/>\n"
        )
    );
    assert_eq!(
        acme.edit_of(MODULE_XML_PATH),
        (3, "\n            <module name=\"Zeta_Pricing\"/>")
    );

    // Zeta_Pricing declares the preference in effect: its type changes.
    let (_, zeta) = &offered[1];
    assert_eq!(
        zeta.edit_of(ZETA_DI_PATH),
        (2, "Zeta\\Pricing\\Model\\CartRepository")
    );
    assert!(!zeta.edits_file(ZETA_MODULE_XML_PATH));
}

#[tokio::test]
async fn a_module_without_a_sequence_gets_one() {
    let module = "<?xml version=\"1.0\"?>\n<config>\n    <module name=\"Acme_Shop\"/>\n</config>\n";
    let (backend, dir) = store(
        &[(MODULE_XML_PATH, module), (ZETA_DI_PATH, ZETA_DI)],
        &[(CART_PATH, CART)],
    )
    .await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "CartRepositoryInterface $repository", 2),
    );
    assert_eq!(
        offered[0].1.edit_of(MODULE_XML_PATH),
        (
            2,
            ">\n        <sequence>\n            <module name=\"Zeta_Pricing\"/>\n        </sequence>\n    </module>"
        )
    );
}

#[tokio::test]
async fn a_module_the_declaring_module_loads_after_is_not_offered() {
    let (backend, dir) = store(
        &[
            (ZETA_DI_PATH, ZETA_DI),
            (
                ZETA_MODULE_XML_PATH,
                &module_xml("Zeta_Pricing", &["Acme_Shop"]),
            ),
        ],
        &[(ORDER_PATH, ORDER)],
    )
    .await;
    let offered = actions(
        &backend,
        &dir,
        ORDER_PATH,
        ORDER,
        position_in(ORDER, "CartRepositoryInterface $repository", 2),
    );
    assert_eq!(
        titles(&offered),
        vec!["Create preference for CartRepositoryInterface in Zeta_Pricing"]
    );
}

#[tokio::test]
async fn a_preference_a_module_loaded_before_declares_needs_no_sequence() {
    let sales_di = ZETA_DI.replace("Zeta\\Pricing", "Magento\\Sales");
    let (backend, dir) = store(
        &[
            (MODULE_XML_PATH, &module_xml("Acme_Shop", &[])),
            ("vendor/magento/module-sales/etc/di.xml", &sales_di),
        ],
        &[(CART_PATH, CART)],
    )
    .await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "CartRepositoryInterface $repository", 2),
    );
    let (_, acme) = &offered[0];
    assert!(acme.edits_file(DI_PATH));
    assert!(!acme.edits_file(MODULE_XML_PATH));
}

#[tokio::test]
async fn a_class_name_in_di_xml_offers_a_preference() {
    let di = "<?xml version=\"1.0\"?>\n<config>\n    <type name=\"Magento\\Quote\\Model\\Quote\"/>\n</config>\n";
    let (backend, dir) = store(&[(DI_PATH, di)], &[(DI_PATH, di)]).await;
    let offered = actions(
        &backend,
        &dir,
        DI_PATH,
        di,
        position_in(di, "Model\\Quote", 7),
    );
    let (title, applied) = &offered[0];
    assert_eq!(title, "Create preference for Quote");
    assert_eq!(
        applied.edit_of(DI_PATH),
        (
            3,
            "    <preference for=\"Magento\\Quote\\Model\\Quote\" type=\"Acme\\Shop\\Model\\Quote\"/>\n"
        )
    );
}

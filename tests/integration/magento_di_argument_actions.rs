//! "Give $name through di.xml" for Magento: the `<argument>` written in the
//! module's `di.xml` for a constructor parameter, with the `xsi:type` and
//! value the parameter's type and default give it.

use crate::common::{find_actions, get_code_actions_at, open_document};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Psr\\Log\\": "lib/Psr/Log/",
        "Magento\\Sales\\": "vendor/magento/module-sales/"
    } }
}"#;

const CART_PATH: &str = "app/code/Acme/Shop/Model/Cart.php";

const CART: &str = r#"<?php

namespace Acme\Shop\Model;

use Psr\Log\LoggerInterface;

class Cart
{
    public const LIMIT = 10;

    public function __construct(
        private LoggerInterface $logger,
        private int $limit = self::LIMIT,
        private string $label = 'Cart',
        private bool $enabled = true,
        private array $handlers = [],
        string ...$tags,
    ) {}

    public function add(int $count = 1): void {}
}
"#;

const ORDER_PATH: &str = "vendor/magento/module-sales/Model/Order.php";

const ORDER: &str = r#"<?php
namespace Magento\Sales\Model;

class Order
{
    public function __construct(int $limit = 5) {}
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
        (CART_PATH, CART.to_string()),
        (
            "lib/Psr/Log/LoggerInterface.php",
            "<?php\nnamespace Psr\\Log;\ninterface LoggerInterface {}\n".to_string(),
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
    for &(path, source) in extra {
        files.push((path, source.to_string()));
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

/// What the action offered at `needle` (`inside` bytes in) of the open
/// file `path` does: whether it creates the `di.xml`, and the text it
/// writes there with the line it starts on.  `None` when none is offered.
fn action_at(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
    inside: usize,
) -> Option<(String, bool, u32, String)> {
    let position = position_in(content, needle, inside);
    let offered = get_code_actions_at(
        backend,
        uri_for(dir, path).as_str(),
        content,
        position.line,
        position.character,
    );
    let actions = find_actions(&offered, "Give $");
    assert!(actions.len() <= 1, "more than one action: {actions:?}");
    let action = actions.first()?;
    assert!(action.command.is_some(), "the action opens the di.xml");
    let changes = action
        .edit
        .as_ref()
        .and_then(|edit| edit.document_changes.as_ref())
        .expect("document changes");
    let mut created = false;
    let mut written = None;
    for change in changes {
        match change {
            DocumentChange::CreateFile(create) => {
                assert!(create.uri.as_str().ends_with("etc/di.xml"));
                created = true;
            }
            DocumentChange::TextDocumentEdit(edit) => {
                assert!(
                    edit.text_document
                        .text_document_identifier
                        .uri
                        .as_str()
                        .ends_with("etc/di.xml")
                );
                if let [Edit::TextEdit(edit)] = edit.edits.as_slice() {
                    written = Some((edit.range.start.line, edit.new_text.clone()));
                }
            }
            _ => {}
        }
    }
    let (line, text) = written.expect("an edit to di.xml");
    Some((action.title.clone(), created, line, text))
}

#[tokio::test]
async fn a_class_parameter_creates_the_di_xml() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART)]).await;
    let (title, created, line, text) =
        action_at(&backend, &dir, CART_PATH, CART, "$logger", 2).expect("offered");
    assert_eq!(title, "Give $logger through di.xml");
    assert!(created);
    assert_eq!(line, 0);
    assert_eq!(
        text,
        r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <type name="Acme\Shop\Model\Cart">
        <arguments>
            <argument name="logger" xsi:type="object">Psr\Log\LoggerInterface</argument>
        </arguments>
    </type>
</config>
"#
    );
}

#[tokio::test]
async fn an_argument_joins_the_types_arguments() {
    let di = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <type name="Acme\Shop\Model\Cart">
        <arguments>
            <argument name="label" xsi:type="string">Basket</argument>
        </arguments>
    </type>
</config>
"#;
    let (backend, dir) = store(&[(DI_PATH, di)], &[(CART_PATH, CART)]).await;

    let (_, created, line, text) =
        action_at(&backend, &dir, CART_PATH, CART, "int $limit", 0).expect("offered");
    assert!(!created);
    assert_eq!(line, 3);
    assert_eq!(
        text,
        "\n            <argument name=\"limit\" xsi:type=\"const\">Acme\\Shop\\Model\\Cart::LIMIT</argument>"
    );

    let (_, _, _, text) =
        action_at(&backend, &dir, CART_PATH, CART, "$enabled", 1).expect("offered");
    assert!(text.contains("<argument name=\"enabled\" xsi:type=\"boolean\">true</argument>"));
    let (_, _, _, text) =
        action_at(&backend, &dir, CART_PATH, CART, "$handlers", 1).expect("offered");
    assert!(text.contains("<argument name=\"handlers\" xsi:type=\"array\"></argument>"));

    // Given already.
    assert!(action_at(&backend, &dir, CART_PATH, CART, "$label", 1).is_none());
}

#[tokio::test]
async fn a_module_without_the_type_gets_one() {
    let di = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <preference for="Psr\Log\LoggerInterface" type="Acme\Shop\Model\Logger"/>
</config>
"#;
    let (backend, dir) = store(&[(DI_PATH, di)], &[(CART_PATH, CART)]).await;
    let (_, created, line, text) =
        action_at(&backend, &dir, CART_PATH, CART, "$label", 1).expect("offered");
    assert!(!created);
    assert_eq!(line, 3);
    assert_eq!(
        text,
        "    <type name=\"Acme\\Shop\\Model\\Cart\">\n        <arguments>\n            <argument name=\"label\" xsi:type=\"string\">Cart</argument>\n        </arguments>\n    </type>\n"
    );
}

#[tokio::test]
async fn only_a_constructor_parameter_of_the_projects_own_modules_is_offered() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART), (ORDER_PATH, ORDER)]).await;
    // A method's parameter, a variadic one, and a module Composer installed.
    assert!(action_at(&backend, &dir, CART_PATH, CART, "$count", 1).is_none());
    assert!(action_at(&backend, &dir, CART_PATH, CART, "$tags", 1).is_none());
    assert!(action_at(&backend, &dir, ORDER_PATH, ORDER, "$limit", 1).is_none());
}

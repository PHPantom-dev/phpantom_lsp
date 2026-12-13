//! "Create plugin" and "Create observer" for Magento: the class each
//! creates in the module, and its registration in the module's `di.xml` or
//! `events.xml`, created when the module has none.

use crate::common::{find_actions, get_code_actions_at, open_document};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/",
        "Magento\\Quote\\": "lib/Magento/Quote/",
        "Magento\\Sales\\": "vendor/magento/module-sales/"
    } }
}"#;

const CART_PATH: &str = "app/code/Acme/Shop/Model/Cart.php";

const CART: &str = r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Magento\Framework\Event\ManagerInterface;
use Magento\Quote\Model\Quote;

class Cart
{
    public const LIMIT = 10;

    public function __construct(private Quote $quote, private ManagerInterface $eventManager) {}

    public function fill(Item $item): static
    {
        $this->quote->addProduct($item);
        $this->quote->load();
        $this->quote->secret();
        $this->eventManager->dispatch('acme_cart_filled');
        $this->eventManager->dispatch('acme_cart_emptied');
        return $this;
    }

    public function clear(int $limit = self::LIMIT, string ...$reasons): void
    {
    }
}
"#;

const QUOTE: &str = r#"<?php
namespace Magento\Quote\Model;

use Magento\Quote\Model\Quote\Item;

class Quote
{
    public const MODE = 'full';

    public function addProduct(\Acme\Shop\Model\Item $product, $request = null, string $mode = self::MODE): Item|string
    {
    }

    final public function load(): self {}

    private function secret(): void {}
}
"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <type name="Magento\Quote\Model\Quote">
        <plugin name="acme_cart_limit" type="Acme\Shop\Plugin\CartLimit"/>
    </type>
</config>
"#;

const EVENTS_PATH: &str = "app/code/Acme/Shop/etc/events.xml";

const EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="acme_cart_emptied">
        <observer name="acme_notify" instance="Acme\Shop\Observer\Notify"/>
    </event>
</config>
"#;

const SALES_ORDER_PATH: &str = "vendor/magento/module-sales/Model/Order.php";

const SALES_ORDER: &str = r#"<?php
namespace Magento\Sales\Model;

use Magento\Framework\Event\ManagerInterface;
use Magento\Quote\Model\Quote;

class Order
{
    public function __construct(private ManagerInterface $eventManager) {}

    public function place(Quote $quote): void
    {
        $quote->addProduct(null);
        $this->eventManager->dispatch('sales_order_place_after');
    }
}
"#;

fn registration(name: &str) -> String {
    format!(
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, '{name}', __DIR__);\n"
    )
}

/// A store holding the module, with `extra` files besides, and `open` open.
async fn store(extra: &[(&str, &str)], open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let mut files: Vec<(&str, String)> = vec![
        ("app/code/Acme/Shop/registration.php", registration("Acme_Shop")),
        (CART_PATH, CART.to_string()),
        (
            "app/code/Acme/Shop/Model/Item.php",
            "<?php\nnamespace Acme\\Shop\\Model;\nclass Item {}\n".to_string(),
        ),
        ("lib/Magento/Quote/Model/Quote.php", QUOTE.to_string()),
        (
            "lib/Magento/Quote/Model/Quote/Item.php",
            "<?php\nnamespace Magento\\Quote\\Model\\Quote;\nclass Item {}\n".to_string(),
        ),
        (
            "lib/Magento/Framework/Event/ManagerInterface.php",
            "<?php\nnamespace Magento\\Framework\\Event;\ninterface ManagerInterface {\n    public function dispatch($eventName, array $data = []);\n}\n".to_string(),
        ),
        (
            "vendor/composer/autoload_files.php",
            "<?php\n$vendorDir = dirname(__DIR__);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-sales/registration.php',\n);\n".to_string(),
        ),
        (
            "vendor/magento/module-sales/registration.php",
            registration("Magento_Sales"),
        ),
        (SALES_ORDER_PATH, SALES_ORDER.to_string()),
    ];
    files.extend(
        extra
            .iter()
            .map(|(path, source)| (*path, source.to_string())),
    );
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
    /// The text each edit inserts, with the line it inserts it on.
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
}

/// The titles of the actions offered at `position` of the open file `path`
/// that start with `prefix`, and what each does.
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
        // The module's folder is stored canonically, and a new file's
        // folder may not exist yet to canonicalize.
        let file = uri.to_file_path().unwrap();
        file.strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    find_actions(&offered, prefix)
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

#[tokio::test]
async fn a_call_offers_each_kind_of_plugin_registered_on_the_class_it_is_made_on() {
    let (backend, dir) = store(&[(DI_PATH, DI)], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "addProduct", 3),
        "Create ",
    );
    let titles: Vec<&str> = offered.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            "Create before plugin for Quote::addProduct()",
            "Create after plugin for Quote::addProduct()",
            "Create around plugin for Quote::addProduct()",
        ]
    );

    let (_, before) = &offered[0];
    assert_eq!(
        before.created,
        vec!["app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php"]
    );
    assert_eq!(
        before.text_of("app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php"),
        r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Plugin;

use Acme\Shop\Model\Item;
use Magento\Quote\Model\Quote;

class QuoteAddProductPlugin
{
    public function beforeAddProduct(Quote $subject, Item $product, $request = null, string $mode = Quote::MODE): ?array
    {
        return null;
    }
}
"#
    );
    // Added to the type's existing <type>.
    assert_eq!(
        before.edits[1],
        (
            DI_PATH.to_string(),
            2,
            "\n        <plugin name=\"acme_shop_quote_add_product_plugin\" type=\"Acme\\Shop\\Plugin\\QuoteAddProductPlugin\"/>".to_string()
        )
    );

    let (_, after) = &offered[1];
    assert!(
        after
            .text_of("app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php")
            .contains(
                "    public function afterAddProduct(Quote $subject, \\Magento\\Quote\\Model\\Quote\\Item|string $result, Item $product, $request = null, string $mode = Quote::MODE): \\Magento\\Quote\\Model\\Quote\\Item|string\n    {\n        return $result;\n    }\n"
            ),
    );
    // The parameter's Item is the module's, and the result's is core's.
    assert!(
        after
            .text_of("app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php")
            .contains("use Acme\\Shop\\Model\\Item;\n")
    );

    let (_, around) = &offered[2];
    assert!(
        around
            .text_of("app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php")
            .contains(
                "    public function aroundAddProduct(Quote $subject, callable $proceed, Item $product, $request = null, string $mode = Quote::MODE): \\Magento\\Quote\\Model\\Quote\\Item|string\n    {\n        return $proceed($product, $request, $mode);\n    }\n"
            ),
    );
}

#[tokio::test]
async fn a_short_name_two_classes_share_is_imported_once() {
    let (backend, dir) = store(&[(DI_PATH, DI)], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "addProduct", 3),
        "Create after plugin",
    );
    let text = offered[0]
        .1
        .text_of("app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php")
        .to_string();
    assert!(text.contains("use Acme\\Shop\\Model\\Item;\n"), "{text}");
    assert!(
        !text.contains("use Magento\\Quote\\Model\\Quote\\Item;"),
        "{text}"
    );
    assert!(
        text.contains("\\Magento\\Quote\\Model\\Quote\\Item|string $result"),
        "{text}"
    );
}

#[tokio::test]
async fn a_module_without_a_di_xml_gets_one() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "addProduct", 3),
        "Create before plugin",
    );
    let (_, applied) = &offered[0];
    assert_eq!(
        applied.created,
        vec![
            "app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php".to_string(),
            DI_PATH.to_string(),
        ]
    );
    assert_eq!(
        applied.text_of(DI_PATH),
        r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:ObjectManager/etc/config.xsd">
    <type name="Magento\Quote\Model\Quote">
        <plugin name="acme_shop_quote_add_product_plugin" type="Acme\Shop\Plugin\QuoteAddProductPlugin"/>
    </type>
</config>
"#
    );
}

#[tokio::test]
async fn a_type_without_a_type_element_gets_one_at_the_end() {
    let di =
        "<?xml version=\"1.0\"?>\n<config>\n    <preference for=\"A\" type=\"B\"/>\n</config>\n";
    let (backend, dir) = store(&[(DI_PATH, di)], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "addProduct", 3),
        "Create before plugin",
    );
    assert_eq!(
        offered[0].1.edits[1],
        (
            DI_PATH.to_string(),
            3,
            "    <type name=\"Magento\\Quote\\Model\\Quote\">\n        <plugin name=\"acme_shop_quote_add_product_plugin\" type=\"Acme\\Shop\\Plugin\\QuoteAddProductPlugin\"/>\n    </type>\n".to_string()
        )
    );
}

#[tokio::test]
async fn a_taken_class_name_is_numbered() {
    let (backend, dir) = store(
        &[(
            "app/code/Acme/Shop/Plugin/QuoteAddProductPlugin.php",
            "<?php\n",
        )],
        &[(CART_PATH, CART)],
    )
    .await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "addProduct", 3),
        "Create before plugin",
    );
    assert_eq!(
        offered[0].1.created[0],
        "app/code/Acme/Shop/Plugin/QuoteAddProductPlugin2.php"
    );
}

#[tokio::test]
async fn a_declaration_offers_plugins_with_its_own_class_as_the_subject() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART)]).await;
    let fill = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "fill(", 1),
        "Create after plugin",
    );
    assert_eq!(fill[0].0, "Create after plugin for Cart::fill()");
    let text = fill[0]
        .1
        .text_of("app/code/Acme/Shop/Plugin/CartFillPlugin.php");
    // `static` is the subject, which the plugin's namespace does not hold.
    assert!(
        text.contains("public function afterFill(Cart $subject, Cart $result, Item $item): Cart\n"),
        "{text}"
    );
    assert!(text.contains("use Acme\\Shop\\Model\\Cart;\n"), "{text}");

    let clear = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "clear(", 1),
        "Create ",
    );
    let text = clear[2]
        .1
        .text_of("app/code/Acme/Shop/Plugin/CartClearPlugin.php");
    assert!(
        text.contains(
            "    public function aroundClear(Cart $subject, callable $proceed, int $limit = Cart::LIMIT, string ...$reasons): void\n    {\n        $proceed($limit, ...$reasons);\n    }\n"
        ),
        "{text}"
    );
    let text = clear[1]
        .1
        .text_of("app/code/Acme/Shop/Plugin/CartClearPlugin.php");
    assert!(
        text.contains(
            "    public function afterClear(Cart $subject, $result, int $limit = Cart::LIMIT, string ...$reasons): void\n    {\n    }\n"
        ),
        "{text}"
    );
}

#[tokio::test]
async fn a_method_magento_does_not_intercept_offers_no_plugin() {
    let (backend, dir) = store(&[], &[(CART_PATH, CART)]).await;
    for (needle, inside) in [("load()", 1), ("secret()", 1), ("__construct", 3)] {
        assert!(
            actions(
                &backend,
                &dir,
                CART_PATH,
                CART,
                position_in(CART, needle, inside),
                "Create ",
            )
            .is_empty(),
            "{needle}"
        );
    }
}

#[tokio::test]
async fn a_package_file_offers_each_of_the_projects_modules() {
    let zeta = registration("Zeta_Pricing");
    let extra = [("app/code/Zeta/Pricing/registration.php", zeta.as_str())];
    let (backend, dir) = store(&extra, &[(SALES_ORDER_PATH, SALES_ORDER)]).await;
    let titles = |offered: &[(String, Applied)]| -> Vec<String> {
        offered.iter().map(|(title, _)| title.clone()).collect()
    };

    let plugins = actions(
        &backend,
        &dir,
        SALES_ORDER_PATH,
        SALES_ORDER,
        position_in(SALES_ORDER, "addProduct", 3),
        "Create before plugin",
    );
    // Not in Magento_Sales, which Composer installed.
    assert_eq!(
        titles(&plugins),
        vec![
            "Create before plugin for Quote::addProduct() in Acme_Shop",
            "Create before plugin for Quote::addProduct() in Zeta_Pricing",
        ]
    );
    assert_eq!(
        plugins[1].1.created,
        vec![
            "app/code/Zeta/Pricing/Plugin/QuoteAddProductPlugin.php",
            "app/code/Zeta/Pricing/etc/di.xml",
        ]
    );

    let observers = actions(
        &backend,
        &dir,
        SALES_ORDER_PATH,
        SALES_ORDER,
        position_in(SALES_ORDER, "sales_order_place_after", 3),
        "Create observer",
    );
    assert_eq!(
        titles(&observers),
        vec![
            "Create observer for sales_order_place_after in Acme_Shop",
            "Create observer for sales_order_place_after in Zeta_Pricing",
        ]
    );
    assert_eq!(
        observers[1].1.created,
        vec![
            "app/code/Zeta/Pricing/Observer/SalesOrderPlaceAfter.php",
            "app/code/Zeta/Pricing/etc/events.xml",
        ]
    );

    // A file of one of the project's modules offers that module only.
    let (cart_backend, cart_dir) = store(&extra, &[(CART_PATH, CART)]).await;
    let plugins = actions(
        &cart_backend,
        &cart_dir,
        CART_PATH,
        CART,
        position_in(CART, "addProduct", 3),
        "Create before plugin",
    );
    assert_eq!(
        titles(&plugins),
        vec!["Create before plugin for Quote::addProduct()"]
    );
}

#[tokio::test]
async fn an_event_name_offers_an_observer_attached_in_events_xml() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)], &[(CART_PATH, CART)]).await;
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "acme_cart_filled", 3),
        "Create ",
    );
    assert_eq!(offered.len(), 1);
    let (title, applied) = &offered[0];
    assert_eq!(title, "Create observer for acme_cart_filled");
    assert_eq!(
        applied.created,
        vec!["app/code/Acme/Shop/Observer/AcmeCartFilled.php"]
    );
    assert_eq!(
        applied.text_of("app/code/Acme/Shop/Observer/AcmeCartFilled.php"),
        r#"<?php

declare(strict_types=1);

namespace Acme\Shop\Observer;

use Magento\Framework\Event\Observer;
use Magento\Framework\Event\ObserverInterface;

class AcmeCartFilled implements ObserverInterface
{
    public function execute(Observer $observer): void
    {
    }
}
"#
    );
    assert_eq!(
        applied.edits[1],
        (
            EVENTS_PATH.to_string(),
            5,
            "    <event name=\"acme_cart_filled\">\n        <observer name=\"acme_shop_acme_cart_filled\" instance=\"Acme\\Shop\\Observer\\AcmeCartFilled\"/>\n    </event>\n".to_string()
        )
    );

    // An event the module observes already gets another observer.
    let offered = actions(
        &backend,
        &dir,
        CART_PATH,
        CART,
        position_in(CART, "acme_cart_emptied", 3),
        "Create observer",
    );
    assert_eq!(
        offered[0].1.edits[1],
        (
            EVENTS_PATH.to_string(),
            2,
            "\n        <observer name=\"acme_shop_acme_cart_emptied\" instance=\"Acme\\Shop\\Observer\\AcmeCartEmptied\"/>".to_string()
        )
    );
}

#[tokio::test]
async fn an_event_name_in_events_xml_offers_an_observer() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)], &[(EVENTS_PATH, EVENTS)]).await;
    let offered = actions(
        &backend,
        &dir,
        EVENTS_PATH,
        EVENTS,
        position_in(EVENTS, "acme_cart_emptied", 3),
        "Create observer",
    );
    assert_eq!(offered.len(), 1);
    assert_eq!(
        offered[0].1.created,
        vec!["app/code/Acme/Shop/Observer/AcmeCartEmptied.php"]
    );
}

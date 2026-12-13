//! The classes Magento generates (`FooFactory`, `Foo\Proxy`, …), which no
//! checkout holds, built from the class each is generated for.

use crate::common::{
    hover_text_at, initialize_with_options, message_text, offset_position, open_document,
    position_in, uri_for,
};
use crate::navigation_helpers::definitions_at;
use phpantom_lsp::Backend;

const MAGENTO: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const PLAIN: &str = r#"{
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const SOURCES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/Model/Cart.php",
        "<?php\nnamespace Acme\\Shop\\Model;\n\nclass Cart\n{\n    public function getItemsCount(): int { return 0; }\n}\n",
    ),
    (
        "app/code/Acme/Shop/Api/Data/CartInterface.php",
        "<?php\nnamespace Acme\\Shop\\Api\\Data;\n\ninterface CartInterface\n{\n    public function getId(): ?int;\n}\n",
    ),
];

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";
const CONSUMER: &str = r#"<?php
namespace Acme\Shop\Model;

use Acme\Shop\Api\Data\CartExtensionInterface;
use Acme\Shop\Api\Data\CartInterfaceFactory;

class Checkout
{
    public function __construct(
        private CartFactory $cartFactory,
        private Cart\Proxy $cartProxy,
        private CartInterfaceFactory $cartDataFactory,
        private MissingFactory $missingFactory,
    ) {}

    public function run(CartExtensionInterface $extension): int
    {
        $cart = $this->cartFactory->create();
        $data = $this->cartDataFactory->create();
        $data->getId();
        $cart->checkout();
        return $cart->getItemsCount() + $this->cartProxy->getItemsCount();
    }
}
"#;

async fn store(composer: &str) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), composer).unwrap();
    for (path, content) in SOURCES.iter().chain(&[(CONSUMER_PATH, CONSUMER)]) {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    open_document(&backend, &uri_for(&dir, CONSUMER_PATH), "php", CONSUMER).await;
    (backend, dir)
}

fn diagnostics(backend: &Backend, dir: &tempfile::TempDir) -> Vec<String> {
    let uri = uri_for(dir, CONSUMER_PATH);
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), CONSUMER, &mut out);
    out.iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

#[tokio::test]
async fn generated_classes_are_known_and_typed() {
    let (backend, dir) = store(MAGENTO).await;
    let messages = diagnostics(&backend, &dir);
    let mentions = |name: &str| messages.iter().any(|m| m.contains(name));
    for generated in [
        "CartFactory'",
        "Proxy",
        "CartInterfaceFactory",
        "CartExtensionInterface",
        "getId",
        "getItemsCount",
    ] {
        assert!(!mentions(generated), "{generated}: {messages:#?}");
    }
    // What `create()` makes is checked like any `Cart`.
    assert!(mentions("checkout"), "{messages:#?}");
    // A factory of a class nothing declares is as unknown as the class.
    assert!(mentions("MissingFactory"), "{messages:#?}");

    let position = position_in(CONSUMER, "$cart = ", 1);
    let hover = hover_text_at(
        &backend,
        &uri_for(&dir, CONSUMER_PATH),
        position.line,
        position.character,
    )
    .await
    .unwrap_or_default();
    assert!(hover.contains("Cart"), "{hover}");
}

#[tokio::test]
async fn a_generated_class_goes_to_the_class_it_is_generated_for() {
    let (backend, dir) = store(MAGENTO).await;
    let uri = uri_for(&dir, CONSUMER_PATH);
    let cart = uri_for(&dir, SOURCES[0].0);
    let cart_interface = uri_for(&dir, SOURCES[1].0);
    let at = |needle: &str| {
        offset_position(
            CONSUMER,
            CONSUMER.find(needle).expect("needle should exist") + 1,
        )
    };

    let factory = definitions_at(&backend, &uri, at("CartFactory $cartFactory")).await;
    assert_eq!(
        factory.iter().map(|l| &l.uri).collect::<Vec<_>>(),
        vec![&cart]
    );
    let extension = definitions_at(&backend, &uri, at("CartExtensionInterface $")).await;
    assert_eq!(
        extension.iter().map(|l| &l.uri).collect::<Vec<_>>(),
        vec![&cart_interface]
    );
}

#[tokio::test]
async fn only_magento_projects_generate_classes() {
    let (backend, dir) = store(PLAIN).await;
    let messages = diagnostics(&backend, &dir);
    assert!(
        messages.iter().any(|m| m.contains("CartFactory")),
        "{messages:#?}"
    );
}

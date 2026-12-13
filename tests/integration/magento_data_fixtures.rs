//! Magento integration test data fixtures: a `@magentoDataFixture` tag's
//! file goes to the file, completes a folder at a time, shows the file on
//! hover, and is reported when a module the project has lacks it, and a
//! fixture method goes to the method.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, message_text, open_document,
    position_in, response_labels, uri_for,
};
use crate::navigation_helpers::{definitions_at, references_at};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const TEST_PATH: &str = "app/code/Acme/Shop/Test/Integration/CartTest.php";

const TEST: &str = r#"<?php
namespace Acme\Shop\Test\Integration;

class CartTest
{
    /**
     * @magentoDataFixture Magento/Catalog/_files/product_simple.php
     * @magentoDataFixture Acme_Shop::Test/Integration/_files/cart.php
     * @magentoDataFixtureBeforeTransaction createCart
     */
    public function testCart(): void {}

    /**
     * @magentoApiDataFixture Magento/Catalog/_files/nowhere.php
     * @magentoDataFixture Acme_Shop::Test/Integration/_files/nowhere.php
     * @magentoDataFixture Other_Module::_files/nowhere.php
     * @magentoDataFixture Magento/Sales/_files/nowhere.php
     */
    public function testMissing(): void {}

    public static function createCart(): void {}
}
"#;

const OTHER_TEST_PATH: &str = "app/code/Acme/Shop/Test/Integration/CheckoutTest.php";

const OTHER_TEST: &str = r#"<?php
namespace Acme\Shop\Test\Integration;

/**
 * @magentoDataFixture Acme_Shop::Test/Integration/_files/cart.php
 */
class CheckoutTest
{
}
"#;

const PRODUCT: &str = "dev/tests/integration/testsuite/Magento/Catalog/_files/product_simple.php";
const CART: &str = "app/code/Acme/Shop/Test/Integration/_files/cart.php";

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/code/Magento/Catalog/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Catalog', __DIR__);\n",
    ),
    (TEST_PATH, TEST),
    (OTHER_TEST_PATH, OTHER_TEST),
    (PRODUCT, "<?php\n"),
    (
        "dev/tests/integration/testsuite/Magento/Catalog/_files/product_simple_rollback.php",
        "<?php\n",
    ),
    (CART, "<?php\n"),
    (
        "app/code/Acme/Shop/Test/Integration/_files/cart_rollback.php",
        "<?php\n",
    ),
];

/// A store holding the module and an installed test suite, with `open`
/// open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    for (path, source) in open {
        open_document(&backend, &uri_for(&dir, path), "php", source).await;
    }
    (backend, dir)
}

/// The file `uri` is, relative to the store, with `/` separators.
fn relative(dir: &tempfile::TempDir, uri: &Uri) -> String {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = dunce::canonicalize(uri.to_file_path().unwrap()).unwrap();
    path.strip_prefix(&root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// The files and lines of what go-to-definition finds at `at` in the test.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    at: Position,
) -> Vec<(String, u32)> {
    definitions_at(backend, &uri_for(dir, TEST_PATH), at)
        .await
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect()
}

#[tokio::test]
async fn a_fixture_goes_to_its_file_or_method() {
    let (backend, dir) = store(&[(TEST_PATH, TEST)]).await;
    assert_eq!(
        definitions(
            &backend,
            &dir,
            position_in(TEST, "Magento/Catalog/_files/product_simple.php", 3)
        )
        .await,
        vec![(PRODUCT.to_string(), 0)]
    );
    assert_eq!(
        definitions(
            &backend,
            &dir,
            position_in(TEST, "Test/Integration/_files/cart.php", 3)
        )
        .await,
        vec![(CART.to_string(), 0)]
    );
    let method_line = position_in(TEST, "function createCart", 0).line;
    assert_eq!(
        definitions(&backend, &dir, position_in(TEST, "createCart\n", 2)).await,
        vec![(TEST_PATH.to_string(), method_line)]
    );
}

#[tokio::test]
async fn references_list_every_test_that_names_a_fixture() {
    let (backend, dir) = store(&[(TEST_PATH, TEST), (OTHER_TEST_PATH, OTHER_TEST)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, TEST_PATH),
        position_in(TEST, "Test/Integration/_files/cart.php", 3),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    let mut expected = vec![
        (
            TEST_PATH.to_string(),
            position_in(TEST, "Test/Integration/_files/cart.php", 0).line,
        ),
        (
            OTHER_TEST_PATH.to_string(),
            position_in(OTHER_TEST, "Test/Integration/_files/cart.php", 0).line,
        ),
        (CART.to_string(), 0),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_fixture_completes_a_folder_at_a_time() {
    let (backend, dir) = store(&[]).await;
    let uri = uri_for(&dir, "app/code/Acme/Shop/Test/Integration/NewTest.php");
    let complete = |typed: &str| {
        let backend = &backend;
        let uri = uri.clone();
        let source = format!(
            "<?php\nclass NewTest\n{{\n    /**\n     * @magentoDataFixture {typed}\n     */\n    public function testIt(): void {{}}\n}}\n"
        );
        let line = 4;
        let character = ("     * @magentoDataFixture ".len() + typed.len()) as u32;
        async move {
            open_document(backend, &uri, "php", &source).await;
            response_labels(completion_response(backend, &uri, line, character, None).await)
        }
    };
    // A rollback file is not a fixture of its own, and a test is none.
    assert_eq!(
        complete("Magento/Catalog/_files/").await,
        vec!["product_simple.php"]
    );
    assert_eq!(
        complete("Acme_Shop::Test/Integration/").await,
        vec!["_files/"]
    );
    assert_eq!(complete("Mag").await, vec!["Magento/", "Magento_Catalog::"]);
}

#[tokio::test]
async fn hover_shows_the_file_of_a_fixture() {
    let (backend, dir) = store(&[(TEST_PATH, TEST)]).await;
    let at = position_in(TEST, "Magento/Catalog/_files/product_simple.php", 3);
    let hover = hover_text_at(&backend, &uri_for(&dir, TEST_PATH), at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("Data fixture"), "{hover}");
    assert!(hover.contains(PRODUCT), "{hover}");
}

#[tokio::test]
async fn a_fixture_with_no_file_is_reported_in_a_module_the_project_has() {
    let (backend, dir) = store(&[(TEST_PATH, TEST)]).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, TEST_PATH).as_str(), TEST, &mut out);
    let found: Vec<(u32, String)> = out
        .iter()
        .filter(|d| {
            matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_data_fixture")
        })
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();
    // Neither a module the project lacks, nor a test suite folder of one.
    assert_eq!(
        found,
        vec![
            (
                position_in(TEST, "Magento/Catalog/_files/nowhere.php", 0).line,
                "Unknown data fixture 'Magento/Catalog/_files/nowhere.php'".to_string()
            ),
            (
                position_in(TEST, "Acme_Shop::Test/Integration/_files/nowhere.php", 0).line,
                "Unknown data fixture 'Acme_Shop::Test/Integration/_files/nowhere.php'".to_string()
            ),
        ]
    );
}

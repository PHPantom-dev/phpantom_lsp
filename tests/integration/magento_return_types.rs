//! Return types Magento's docblocks leave wider than the call: the object
//! manager builds the class it is named, and the result factory the result
//! class a `TYPE_*` constant picks.

use crate::common::{
    completion_response, initialize_with_options, message_text, open_document, response_labels,
};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::Uri;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

/// Just enough of the framework, its docblocks as 2.4 declares them.
const FRAMEWORK: &[(&str, &str)] = &[
    (
        "lib/Magento/Framework/ObjectManagerInterface.php",
        "<?php\nnamespace Magento\\Framework;\ninterface ObjectManagerInterface {\n    /**\n     * @param string $type\n     * @param array $arguments\n     * @return mixed\n     */\n    public function create($type, array $arguments = []);\n    /**\n     * @param string $type\n     * @return mixed\n     */\n    public function get($type);\n}\n",
    ),
    (
        "lib/Magento/Framework/ObjectManager/ObjectManager.php",
        "<?php\nnamespace Magento\\Framework\\ObjectManager;\nclass ObjectManager implements \\Magento\\Framework\\ObjectManagerInterface {\n    /**\n     * @param string $type\n     * @param array $arguments\n     * @return mixed\n     */\n    public function create($type, array $arguments = []) {}\n    /**\n     * @param string $type\n     * @return mixed\n     */\n    public function get($type) {}\n}\n",
    ),
    (
        "lib/Magento/Framework/App/ObjectManager.php",
        "<?php\nnamespace Magento\\Framework\\App;\nclass ObjectManager extends \\Magento\\Framework\\ObjectManager\\ObjectManager {\n    /** @return ObjectManager */\n    public static function getInstance() {}\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/ResultInterface.php",
        "<?php\nnamespace Magento\\Framework\\Controller;\ninterface ResultInterface {\n    /** @return $this */\n    public function setHttpResponseCode($httpCode);\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/AbstractResult.php",
        "<?php\nnamespace Magento\\Framework\\Controller;\nabstract class AbstractResult implements ResultInterface {\n    /** @return $this */\n    public function setHttpResponseCode($httpCode) { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/Result/Json.php",
        "<?php\nnamespace Magento\\Framework\\Controller\\Result;\nclass Json extends \\Magento\\Framework\\Controller\\AbstractResult {\n    /** @return $this */\n    public function setData($data, $cycleCheck = false, $options = []) { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/Result/Redirect.php",
        "<?php\nnamespace Magento\\Framework\\Controller\\Result;\nclass Redirect extends \\Magento\\Framework\\Controller\\AbstractResult {\n    /** @return $this */\n    public function setPath($path, array $params = []) { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Result/Page.php",
        "<?php\nnamespace Magento\\Framework\\View\\Result;\nclass Page extends \\Magento\\Framework\\Controller\\AbstractResult {\n    /** @return \\Magento\\Framework\\View\\Page\\Config */\n    public function getConfig() {}\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Page/Config.php",
        "<?php\nnamespace Magento\\Framework\\View\\Page;\nclass Config {\n    public function setKeywords(string $keywords): void {}\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/ResultFactory.php",
        "<?php\nnamespace Magento\\Framework\\Controller;\nclass ResultFactory {\n    const TYPE_JSON     = 'json';\n    const TYPE_RAW      = 'raw';\n    const TYPE_REDIRECT = 'redirect';\n    const TYPE_FORWARD  = 'forward';\n    const TYPE_LAYOUT   = 'layout';\n    const TYPE_PAGE     = 'page';\n    /**\n     * @param string $type\n     * @param array $arguments\n     * @return ResultInterface\n     */\n    public function create($type, array $arguments = []) {}\n}\n",
    ),
    (
        "lib/Magento/Framework/Data/Collection.php",
        "<?php\nnamespace Magento\\Framework\\Data;\nclass Collection {}\n",
    ),
    (
        "lib/Magento/Framework/TestFramework/Unit/Helper/ObjectManager.php",
        "<?php\nnamespace Magento\\Framework\\TestFramework\\Unit\\Helper;\nclass ObjectManager {\n    /**\n     * @param string $className\n     * @param array $arguments\n     * @return object\n     */\n    public function getObject($className, array $arguments = []) {}\n    /**\n     * @param string $className\n     * @param array $data\n     * @return \\stdClass\n     */\n    public function getCollectionMock($className, array $data) {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Cart.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass Cart {\n    public function getItemsCount(): int { return 0; }\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Cart/Collection.php",
        "<?php\nnamespace Acme\\Shop\\Model\\Cart;\nclass Collection extends \\Magento\\Framework\\Data\\Collection {}\n",
    ),
];

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

/// A module class whose `body` runs with an object manager `$om`, a result
/// factory `$results`, the unit test helper `$helper` and a string `$name`
/// in scope.
fn consumer(body: &str) -> String {
    format!(
        r#"<?php
namespace Acme\Shop\Model;

use Magento\Framework\App\ObjectManager;
use Magento\Framework\Controller\ResultFactory;
use Magento\Framework\ObjectManagerInterface;
use Magento\Framework\TestFramework\Unit\Helper\ObjectManager as TestObjectManager;

final class Checkout {{
    public function run(ObjectManagerInterface $om, ResultFactory $results, TestObjectManager $helper, string $name): void {{
{body}
    }}
}}
"#
    )
}

async fn store(content: &str) -> (Backend, tempfile::TempDir, Uri) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FRAMEWORK.iter().chain(&[(CONSUMER_PATH, content)]) {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    let uri = uri_for(&dir, CONSUMER_PATH);
    open_document(&backend, &uri, "php", content).await;
    (backend, dir, uri)
}

/// The messages of every diagnostic in `content`.
fn diagnostics(backend: &Backend, uri: &Uri, content: &str) -> Vec<String> {
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut out);
    out.iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

fn mentions(messages: &[String], needle: &str) -> bool {
    messages.iter().any(|m| m.contains(needle))
}

#[tokio::test]
async fn the_object_manager_returns_the_class_it_is_named() {
    let content = consumer(
        "        $om->get(Cart::class)->getItemsCount();\n        $om->create(Cart::class, [])->getItemsCount();\n        ObjectManager::getInstance()->get(Cart::class)->getItemsCount();\n        $om->get(Cart::class)->checkout();",
    );
    let (backend, _dir, uri) = store(&content).await;
    let messages = diagnostics(&backend, &uri, &content);

    assert!(!mentions(&messages, "getItemsCount"), "{messages:#?}");
    assert!(mentions(&messages, "Cart::checkout"), "{messages:#?}");
}

#[tokio::test]
async fn completion_after_the_object_manager_offers_the_classes_members() {
    let content = consumer("        $om->get(Cart::class)->\n        ;");
    let (backend, _dir, uri) = store(&content).await;
    let at = position_in(&content, "::class)->", "::class)->".len());

    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);

    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("getItemsCount")),
        "expected getItemsCount among {labels:?}"
    );
}

#[tokio::test]
async fn a_name_that_is_no_class_string_is_accepted() {
    // A virtual type is named by a string that is no class, and a name built
    // at runtime is any string: neither is reported, and what they return
    // is only known to be an object.
    let content = consumer(
        "        $om->get('Acme\\Shop\\Model\\Logger')->info('x');\n        $om->create($name)->anything();",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(diagnostics(&backend, &uri, &content), Vec::<String>::new());
}

#[tokio::test]
async fn a_name_that_is_no_string_is_still_reported() {
    let content = consumer("        $om->get($helper);\n        $om->create([]);");
    let (backend, _dir, uri) = store(&content).await;
    let messages = diagnostics(&backend, &uri, &content);

    assert_eq!(messages.len(), 2, "{messages:#?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("($type) expects string")),
        "{messages:#?}"
    );
}

#[tokio::test]
async fn the_result_factory_returns_the_class_its_constant_picks() {
    let content = consumer(
        "        $results->create(ResultFactory::TYPE_JSON)->setData([]);\n        $results->create(ResultFactory::TYPE_REDIRECT)->setPath('acme/cart');\n        $results->create(ResultFactory::TYPE_PAGE)->getConfig()->setKeywords('cart');\n        $results->create('json')->setData([]);\n        $results->create(ResultFactory::TYPE_JSON)->setPath('acme/cart');",
    );
    let (backend, _dir, uri) = store(&content).await;
    let messages = diagnostics(&backend, &uri, &content);

    assert_eq!(
        messages,
        vec![
            "Method Magento\\Framework\\Controller\\Result\\Json::setPath() not found".to_string()
        ]
    );
}

#[tokio::test]
async fn a_result_type_known_only_at_runtime_stays_the_interface() {
    let content = consumer("        $results->create($name)->setData([]);");
    let (backend, _dir, uri) = store(&content).await;
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);

    assert_eq!(
        diagnostics(&backend, &uri, &content),
        vec![
            "Method Magento\\Framework\\Controller\\ResultInterface::setData() not found, but subtype Magento\\Framework\\Controller\\Result\\Json declares it"
                .to_string()
        ]
    );
}

#[tokio::test]
async fn the_unit_test_helper_builds_the_class_it_is_named() {
    let content = consumer(
        "        $helper->getObject(Cart::class)->getItemsCount();\n        $helper->getObject(Cart::class)->checkout();",
    );
    let (backend, _dir, uri) = store(&content).await;
    let messages = diagnostics(&backend, &uri, &content);

    assert!(!mentions(&messages, "getItemsCount"), "{messages:#?}");
    assert!(mentions(&messages, "Cart::checkout"), "{messages:#?}");
}

#[tokio::test]
async fn a_collection_mock_must_name_a_collection() {
    let content = consumer(
        "        $helper->getCollectionMock(Cart\\Collection::class, []);\n        $helper->getCollectionMock(Cart::class, []);",
    );
    let (backend, _dir, uri) = store(&content).await;
    let messages = diagnostics(&backend, &uri, &content);

    assert_eq!(messages.len(), 1, "{messages:#?}");
    assert!(mentions(&messages, "Cart"), "{messages:#?}");
    assert!(!mentions(&messages, "Collection::class"), "{messages:#?}");
}

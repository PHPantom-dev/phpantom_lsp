//! Magento core's docblocks that are too loose for the call: fluent
//! `Zend_Db_Select` methods, the escaper, members an interface leaves out,
//! the block and helper factories, and extension attributes.

use crate::common::{initialize_with_options, message_text, open_document, uri_for};

use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::Uri;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": {
        "psr-4": {
            "Acme\\Shop\\": "app/code/Acme/Shop/",
            "Magento\\Framework\\": "lib/Magento/Framework/",
            "Magento\\Store\\": "app/code/Magento/Store/"
        },
        "classmap": ["lib/Zend/"]
    }
}"#;

/// Just enough of the framework, its docblocks as the 2.4.8 release
/// declares them.
const FRAMEWORK: &[(&str, &str)] = &[
    (
        "lib/Zend/Db/Select.php",
        r#"<?php
class Zend_Db_Select {
    /** @return Zend_Db_Select This Zend_Db_Select object. */
    public function from($name, $cols = '*', $schema = null) { return $this; }
    /** @return Zend_Db_Select This Zend_Db_Select object. */
    public function where($cond, $value = null, $type = null) { return $this; }
    /** @return string|null */
    public function assemble() { return null; }
}
"#,
    ),
    (
        "lib/Magento/Framework/DB/Select.php",
        r#"<?php
namespace Magento\Framework\DB;
class Select extends \Zend_Db_Select {
    /** @return $this */
    public function useStraightJoin($flag = true) { return $this; }
}
"#,
    ),
    (
        "lib/Magento/Framework/Phrase.php",
        r#"<?php
namespace Magento\Framework;
class Phrase implements \JsonSerializable {
    public function render(): string { return ''; }
    public function __toString() { return $this->render(); }
    public function jsonSerialize(): mixed { return ''; }
}
"#,
    ),
    (
        "lib/Magento/Framework/Escaper.php",
        r#"<?php
namespace Magento\Framework;
class Escaper {
    /**
     * @param string|array $data
     * @param array|null $allowedTags
     * @return string|array
     */
    public function escapeHtml($data, $allowedTags = null) { return ''; }
    /**
     * @param string $string
     * @param boolean $escapeSingleQuote
     * @return string
     */
    public function escapeHtmlAttr($string, $escapeSingleQuote = true) { return ''; }
}
"#,
    ),
    (
        "lib/Magento/Framework/UrlInterface.php",
        r#"<?php
namespace Magento\Framework;
interface UrlInterface {
    const URL_TYPE_LINK = 'link';
}
"#,
    ),
    (
        "app/code/Magento/Store/Api/Data/StoreInterface.php",
        r#"<?php
namespace Magento\Store\Api\Data;
interface StoreInterface {
    /** @return int */
    public function getId();
}
"#,
    ),
    (
        "lib/Magento/Framework/View/Element/BlockInterface.php",
        r#"<?php
namespace Magento\Framework\View\Element;
interface BlockInterface {
    /** @return string */
    public function toHtml();
}
"#,
    ),
    (
        "lib/Magento/Framework/View/Element/AbstractBlock.php",
        r#"<?php
namespace Magento\Framework\View\Element;
abstract class AbstractBlock implements BlockInterface {
    public function toHtml() { return ''; }
}
"#,
    ),
    (
        "lib/Magento/Framework/View/LayoutInterface.php",
        r#"<?php
namespace Magento\Framework\View;
interface LayoutInterface {
    /**
     * @param  string $type
     * @param  string $name
     * @param  array $arguments
     * @return Element\BlockInterface
     */
    public function createBlock($type, $name = '', array $arguments = []);
    /**
     * @param string|\Magento\Framework\View\Element\AbstractBlock $block
     * @param string $name
     * @param string $parent
     * @param string $alias
     * @return Element\BlockInterface
     */
    public function addBlock($block, $name = '', $parent = '', $alias = '');
}
"#,
    ),
    (
        "lib/Magento/Framework/App/Helper/AbstractHelper.php",
        r#"<?php
namespace Magento\Framework\App\Helper;
abstract class AbstractHelper {}
"#,
    ),
    (
        "lib/Magento/Framework/View/TemplateEngine/Php.php",
        r#"<?php
namespace Magento\Framework\View\TemplateEngine;
class Php {
    /**
     * @param string $className
     * @return \Magento\Framework\App\Helper\AbstractHelper
     * @throws \LogicException
     */
    public function helper($className) {}
}
"#,
    ),
    (
        "lib/Magento/Framework/Api/ExtensionAttributesInterface.php",
        r#"<?php
namespace Magento\Framework\Api;
interface ExtensionAttributesInterface {}
"#,
    ),
    (
        "lib/Magento/Framework/Api/ExtensibleDataInterface.php",
        r#"<?php
namespace Magento\Framework\Api;
interface ExtensibleDataInterface {
    const EXTENSION_ATTRIBUTES_KEY = 'extension_attributes';
    /** @return \Magento\Framework\Api\ExtensionAttributesInterface|null */
    public function getExtensionAttributes();
}
"#,
    ),
    (
        "lib/Magento/Framework/Model/AbstractExtensibleModel.php",
        r#"<?php
namespace Magento\Framework\Model;
abstract class AbstractExtensibleModel implements \Magento\Framework\Api\ExtensibleDataInterface {
    /** @return \Magento\Framework\Api\ExtensionAttributesInterface */
    protected function _getExtensionAttributes() {}
}
"#,
    ),
    (
        "app/code/Acme/Shop/Api/Data/OrderExtensionInterface.php",
        r#"<?php
namespace Acme\Shop\Api\Data;
interface OrderExtensionInterface extends \Magento\Framework\Api\ExtensionAttributesInterface {
    /** @return string|null */
    public function getGiftMessage();
}
"#,
    ),
    (
        "app/code/Acme/Shop/Api/Data/OrderInterface.php",
        r#"<?php
namespace Acme\Shop\Api\Data;
interface OrderInterface extends \Magento\Framework\Api\ExtensibleDataInterface {
    /** @return \Acme\Shop\Api\Data\OrderExtensionInterface|null */
    public function getExtensionAttributes();
}
"#,
    ),
    (
        "app/code/Acme/Shop/Model/Order.php",
        r#"<?php
namespace Acme\Shop\Model;
class Order extends \Magento\Framework\Model\AbstractExtensibleModel implements \Acme\Shop\Api\Data\OrderInterface {
    /** @return \Acme\Shop\Api\Data\OrderExtensionInterface|null */
    public function getExtensionAttributes() {
        return $this->_getExtensionAttributes();
    }
    public function giftMessage(): ?string {
        return $this->_getExtensionAttributes()->getGiftMessage();
    }
}
"#,
    ),
    (
        "app/code/Acme/Shop/Block/Renderer.php",
        r#"<?php
namespace Acme\Shop\Block;
class Renderer extends \Magento\Framework\View\Element\AbstractBlock {
    /** @return $this */
    public function setTemplate(string $template) { return $this; }
}
"#,
    ),
    (
        "app/code/Acme/Shop/Helper/Data.php",
        r#"<?php
namespace Acme\Shop\Helper;
class Data extends \Magento\Framework\App\Helper\AbstractHelper {
    public function isEnabled(): bool { return true; }
}
"#,
    ),
];

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

/// A module class whose `body` runs with each corrected class in scope.
fn consumer(body: &str) -> String {
    format!(
        r#"<?php
namespace Acme\Shop\Model;

use Acme\Shop\Block\Renderer;
use Acme\Shop\Helper\Data;
use Magento\Framework\DB\Select;
use Magento\Framework\Escaper;
use Magento\Framework\Phrase;
use Magento\Framework\View\LayoutInterface;
use Magento\Framework\View\TemplateEngine\Php;
use Magento\Store\Api\Data\StoreInterface;

final class Checkout {{
    public function run(
        Select $select,
        Escaper $escaper,
        Phrase $phrase,
        StoreInterface $store,
        LayoutInterface $layout,
        Php $engine,
        Renderer $renderer
    ): void {{
{body}
    }}

    public function takesString(string $value): void {{}}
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

#[tokio::test]
async fn a_select_chain_keeps_magentos_select() {
    let content = consumer(
        "        $select->from('sales_order')->where('state = ?', 1)->useStraightJoin();\n        $this->takesSelect($select->from('sales_order'));\n    }\n    public function takesSelect(Select $select): void {",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(diagnostics(&backend, &uri, &content), Vec::<String>::new());
}

#[tokio::test]
async fn the_escaper_returns_a_string_for_a_string() {
    let content = consumer(
        "        $this->takesString($escaper->escapeHtml('<b>'));\n        $this->takesString($escaper->escapeHtml($phrase));\n        $this->takesString($escaper->escapeHtml(['<b>']));",
    );
    let (backend, _dir, uri) = store(&content).await;
    let messages = diagnostics(&backend, &uri, &content);

    assert_eq!(messages.len(), 1, "{messages:#?}");
    assert!(messages[0].contains("expects string"), "{messages:#?}");
}

#[tokio::test]
async fn the_store_interface_declares_its_base_url() {
    let content = consumer(
        "        $this->takesString($store->getBaseUrl());\n        $this->takesString($store->getBaseUrl(\\Magento\\Framework\\UrlInterface::URL_TYPE_LINK, true));",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(diagnostics(&backend, &uri, &content), Vec::<String>::new());
}

#[tokio::test]
async fn a_layout_creates_the_block_it_is_named() {
    let content = consumer(
        "        $layout->createBlock(Renderer::class)->setTemplate('Acme_Shop::cart.phtml');\n        $layout->addBlock(Renderer::class)->setTemplate('Acme_Shop::cart.phtml');\n        $layout->addBlock($renderer)->setTemplate('Acme_Shop::cart.phtml');\n        $layout->createBlock('acme.virtual.block')->toHtml();\n        $layout->createBlock(Renderer::class)->render();",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(
        diagnostics(&backend, &uri, &content),
        vec!["Method Acme\\Shop\\Block\\Renderer::render() not found".to_string()]
    );
}

#[tokio::test]
async fn a_template_helper_is_the_helper_it_is_named() {
    let content = consumer(
        "        $engine->helper(Data::class)->isEnabled();\n        $engine->helper(Data::class)->isDisabled();",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(
        diagnostics(&backend, &uri, &content),
        vec!["Method Acme\\Shop\\Helper\\Data::isDisabled() not found".to_string()]
    );
}

#[tokio::test]
async fn extension_attributes_are_typed_by_the_models_data_interface() {
    let (backend, dir, _uri) = store(&consumer("")).await;
    let path = "app/code/Acme/Shop/Model/Order.php";
    let content = FRAMEWORK
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, source)| *source)
        .unwrap();
    let uri = uri_for(&dir, path);
    open_document(&backend, &uri, "php", content).await;

    assert_eq!(diagnostics(&backend, &uri, content), Vec::<String>::new());
}

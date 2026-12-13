//! The variables Magento's template engine hands a `.phtml` template:
//! `$block`, typed by the blocks the layouts and the blocks' own code give
//! the template, `$this`, `$escaper`, `$secureRenderer`, and
//! `$localeFormatter`.

use crate::common::{
    complete_labels_at, hover_text_at, initialize_with_options, message_text, open_document,
};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::Uri;

const MAGENTO: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const PLAIN: &str = r#"{
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const SOURCES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/design/frontend/Acme/luma_child/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::THEME, 'frontend/Acme/luma_child', __DIR__);\n",
    ),
    (
        "app/code/Acme/Shop/Block/Cart.php",
        "<?php\nnamespace Acme\\Shop\\Block;\n\nclass Cart extends \\Magento\\Framework\\View\\Element\\Template\n{\n    public function getCheckoutUrl(): string { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Element/Template.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\n\nclass Template\n{\n    public function getTemplate(): string { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/TemplateEngine/Php.php",
        "<?php\nnamespace Magento\\Framework\\View\\TemplateEngine;\n\nclass Php\n{\n    /** @return \\Magento\\Framework\\Escaper */\n    public function helper(string $className) { return new \\Magento\\Framework\\Escaper(); }\n    /** @return mixed */\n    public function __call(string $method, array $args) { return null; }\n}\n",
    ),
    (
        "lib/Magento/Framework/Escaper.php",
        "<?php\nnamespace Magento\\Framework;\n\nclass Escaper\n{\n    public function escapeHtml(string $data): string { return $data; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Helper/SecureHtmlRenderer.php",
        "<?php\nnamespace Magento\\Framework\\View\\Helper;\n\nclass SecureHtmlRenderer\n{\n    public function renderTag(string $tagName): string { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/Locale/LocaleFormatter.php",
        "<?php\nnamespace Magento\\Framework\\Locale;\n\nclass LocaleFormatter\n{\n    public function formatNumber(int $number): string { return ''; }\n}\n",
    ),
];

const TEMPLATE: &str = r#"<?php
$secureRenderer->renderTag('script');
$localeFormatter->formatNumber(1);
$block->getTemplate();
$block->getCheckoutUrl();
$this->getCheckoutUrl();
$this->helper('X')->escapeHtml('');
?>
<h2><?= $escaper->escapeHtml('') ?></h2>
"#;

const TYPED_TEMPLATE: &str = r#"<?php
/** @var \Acme\Shop\Block\Cart $block */
?>
<a href="<?= $block->getCheckoutUrl() ?>"><?= $block->getTemplate() ?></a>
"#;

const MODULE_TEMPLATE: &str = "app/code/Acme/Shop/view/frontend/templates/cart.phtml";
const THEME_TEMPLATE: &str = "app/design/frontend/Acme/luma_child/Acme_Shop/templates/cart.phtml";
const OTHER_PHTML: &str = "app/code/Acme/Shop/cart.phtml";

async fn store(composer: &str) -> (Backend, tempfile::TempDir) {
    store_with(composer, &[]).await
}

async fn store_with(composer: &str, extra: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), composer).unwrap();
    for (path, content) in SOURCES.iter().chain(extra) {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    (backend, dir)
}

async fn diagnostics(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<String> {
    diagnostics_at(backend, &uri_for(dir, path), content).await
}

async fn diagnostics_at(backend: &Backend, uri: &Uri, content: &str) -> Vec<String> {
    open_document(backend, uri, "php", content).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut out);
    out.iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

async fn hover(backend: &Backend, dir: &tempfile::TempDir, path: &str, needle: &str) -> String {
    let uri = uri_for(dir, path);
    open_document(backend, &uri, "php", TEMPLATE).await;
    let position = position_in(TEMPLATE, needle, 1);
    hover_text_at(backend, &uri, position.line, position.character)
        .await
        .unwrap_or_default()
}

#[tokio::test]
async fn a_template_is_handed_the_engines_variables() {
    let (backend, dir) = store(MAGENTO).await;
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    for path in [MODULE_TEMPLATE, THEME_TEMPLATE] {
        let messages = diagnostics(&backend, &dir, path, TEMPLATE).await;
        let mentions = |name: &str| messages.iter().any(|m| m.contains(name));
        // `$block` is at least a `Template`, which has no `getCheckoutUrl()`.
        assert!(mentions("getCheckoutUrl"), "{path}: {messages:#?}");
        assert_eq!(messages.len(), 1, "{path}: {messages:#?}");

        assert!(
            hover(&backend, &dir, path, "escapeHtml('')")
                .await
                .contains("Escaper"),
            "{path}"
        );
        assert!(
            hover(&backend, &dir, path, "renderTag")
                .await
                .contains("SecureHtmlRenderer"),
            "{path}"
        );
        assert!(
            hover(&backend, &dir, path, "helper(")
                .await
                .contains("class Php"),
            "{path}"
        );
    }

    let position = position_in(TEMPLATE, "escapeHtml('') ?>", 0);
    let labels = complete_labels_at(
        &backend,
        &uri_for(&dir, MODULE_TEMPLATE),
        TEMPLATE,
        position.line,
        position.character,
    )
    .await;
    assert!(
        labels.iter().any(|label| label.starts_with("escapeHtml")),
        "{labels:#?}"
    );
}

/// The editor can reach a template by another spelling of its path than
/// the one the project was scanned under, such as through a symlink.
#[cfg(unix)]
#[tokio::test]
async fn a_template_reached_through_a_symlink_is_a_template() {
    let (backend, dir) = store(MAGENTO).await;
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("store");
    std::os::unix::fs::symlink(dir.path(), &link).unwrap();
    for path in [MODULE_TEMPLATE, THEME_TEMPLATE] {
        let uri = Uri::from_file_path(link.join(path)).unwrap();
        let messages = diagnostics_at(&backend, &uri, TEMPLATE).await;
        assert!(
            messages.iter().any(|m| m.contains("getCheckoutUrl")),
            "{path}: {messages:#?}"
        );
        assert_eq!(messages.len(), 1, "{path}: {messages:#?}");
    }
}

#[tokio::test]
async fn a_var_tag_in_the_template_types_block() {
    let (backend, dir) = store(MAGENTO).await;
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, TYPED_TEMPLATE).await;
    assert!(messages.is_empty(), "{messages:#?}");
}

/// Magento writes a template's `@var` in a plain comment as often as in a
/// docblock, and the comment types its variable the same way.
#[tokio::test]
async fn a_var_tag_in_a_plain_comment_types_the_variable() {
    let items_block = (
        "app/code/Acme/Shop/Block/Items.php",
        "<?php\nnamespace Acme\\Shop\\Block;\n\nclass Items extends \\Magento\\Framework\\View\\Element\\Template\n{\n    public function getItems(): array { return []; }\n}\n",
    );
    let item = (
        "app/code/Acme/Shop/Model/Item.php",
        "<?php\nnamespace Acme\\Shop\\Model;\n\nclass Item\n{\n    public function getSku(): string { return ''; }\n}\n",
    );
    let (backend, dir) = store_with(MAGENTO, &[items_block, item]).await;
    // `getItems()` on the `Template` an untyped `$block` is would only be
    // reported with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    let template = r#"<?php /* @var $block \Acme\Shop\Block\Items */ ?>
<?php foreach ($block->getItems() as $item): ?>
    <?php /* @var \Acme\Shop\Model\Item $item */ ?>
    <?= $item->getSku() ?>
    <?= $item->getPrice() ?>
<?php endforeach; ?>
"#;
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, template).await;
    assert_eq!(
        messages,
        ["Method Acme\\Shop\\Model\\Item::getPrice() not found"],
        "{messages:#?}"
    );

    let position = position_in(template, "getSku", 0);
    let labels = complete_labels_at(
        &backend,
        &uri_for(&dir, MODULE_TEMPLATE),
        template,
        position.line,
        position.character,
    )
    .await;
    assert!(
        labels.iter().any(|label| label.starts_with("getSku")),
        "{labels:#?}"
    );
}

#[tokio::test]
async fn other_files_are_handed_nothing() {
    let (backend, dir) = store(MAGENTO).await;
    assert!(
        !hover(&backend, &dir, OTHER_PHTML, "escapeHtml('')")
            .await
            .contains("Escaper")
    );

    let (backend, dir) = store(PLAIN).await;
    assert!(
        !hover(&backend, &dir, MODULE_TEMPLATE, "escapeHtml('')")
            .await
            .contains("Escaper")
    );
}

const LAYOUT: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const CART_LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceContainer name="content">
            <block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml"/>
        </referenceContainer>
    </body>
</page>
"#;

const SUMMARY_BLOCK: (&str, &str) = (
    "app/code/Acme/Shop/Block/Summary.php",
    "<?php\nnamespace Acme\\Shop\\Block;\n\nclass Summary extends \\Magento\\Framework\\View\\Element\\Template\n{\n    protected $_template = 'summary.phtml';\n    public function getTotal(): int { return 0; }\n}\n",
);

const CART_TEMPLATE: &str = r#"<?php
?>
<a href="<?= $block->getCheckoutUrl() ?>"><?= $block->getTemplate() ?></a>
"#;

#[tokio::test]
async fn the_layout_types_block_by_the_block_that_renders_the_template() {
    let (backend, dir) = store_with(MAGENTO, &[(LAYOUT, CART_LAYOUT)]).await;
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    for path in [MODULE_TEMPLATE, THEME_TEMPLATE] {
        let messages = diagnostics(&backend, &dir, path, CART_TEMPLATE).await;
        assert!(messages.is_empty(), "{path}: {messages:#?}");

        let uri = uri_for(&dir, path);
        let position = position_in(CART_TEMPLATE, "getCheckoutUrl", 0);
        let labels = complete_labels_at(
            &backend,
            &uri,
            CART_TEMPLATE,
            position.line,
            position.character,
        )
        .await;
        assert!(
            labels
                .iter()
                .any(|label| label.starts_with("getCheckoutUrl")),
            "{path}: {labels:#?}"
        );
    }

    // An admin template of the same name is not rendered by the storefront's
    // block.
    let admin = "app/code/Acme/Shop/view/adminhtml/templates/cart.phtml";
    let messages = diagnostics(&backend, &dir, admin, CART_TEMPLATE).await;
    assert!(
        messages.iter().any(|m| m.contains("getCheckoutUrl")),
        "{messages:#?}"
    );
}

#[tokio::test]
async fn a_var_tag_still_types_block_over_the_layout() {
    let (backend, dir) = store_with(MAGENTO, &[(LAYOUT, CART_LAYOUT), SUMMARY_BLOCK]).await;
    let template = r#"<?php
/** @var \Acme\Shop\Block\Summary $block */
?>
<?= $block->getTotal() ?>
"#;
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, template).await;
    assert!(messages.is_empty(), "{messages:#?}");
}

#[tokio::test]
async fn a_blocks_own_template_types_block() {
    let (backend, dir) = store_with(MAGENTO, &[SUMMARY_BLOCK]).await;
    let summary = "app/code/Acme/Shop/view/frontend/templates/summary.phtml";
    let template = "<?php\n?>\n<?= $block->getTotal() ?>\n";
    let messages = diagnostics(&backend, &dir, summary, template).await;
    assert!(messages.is_empty(), "{messages:#?}");
}

#[tokio::test]
async fn an_edit_to_the_layout_or_the_block_retypes_block() {
    let (backend, dir) = store_with(MAGENTO, &[SUMMARY_BLOCK]).await;
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, CART_TEMPLATE).await;
    assert!(
        messages.iter().any(|m| m.contains("getCheckoutUrl")),
        "{messages:#?}"
    );

    // A layout file on disk, edited in the editor.
    let layout_path = dir.path().join(LAYOUT);
    std::fs::create_dir_all(layout_path.parent().unwrap()).unwrap();
    std::fs::write(&layout_path, "<page/>\n").unwrap();
    let layout = uri_for(&dir, LAYOUT);
    open_document(&backend, &layout, "xml", CART_LAYOUT).await;
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, CART_TEMPLATE).await;
    assert!(messages.is_empty(), "{messages:#?}");

    // The block now names the template itself, so it renders it too.
    let total = "<?php\n?>\n<?= $block->getTotal() ?>\n";
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, total).await;
    assert!(
        messages.iter().any(|m| m.contains("getTotal")),
        "{messages:#?}"
    );
    let block = uri_for(&dir, SUMMARY_BLOCK.0);
    open_document(
        &backend,
        &block,
        "php",
        &SUMMARY_BLOCK
            .1
            .replace("'summary.phtml'", "'Acme_Shop::cart.phtml'"),
    )
    .await;
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, total).await;
    assert!(messages.is_empty(), "{messages:#?}");
}

const DATA_OBJECT_TEMPLATE: (&str, &str) = (
    "lib/Magento/Framework/View/Element/Template.php",
    "<?php\nnamespace Magento\\Framework\\View\\Element;\n\nclass Template\n{\n    public function getTemplate(): string { return ''; }\n    /** @return mixed */\n    public function getData($key = '', $index = null) { return null; }\n    /** @return mixed */\n    public function __call($method, $args) { return null; }\n}\n",
);

const VIEW_MODEL: (&str, &str) = (
    "app/code/Acme/Shop/ViewModel/Cart.php",
    "<?php\nnamespace Acme\\Shop\\ViewModel;\n\nclass Cart\n{\n    public function getItemCount(): int { return 0; }\n}\n",
);

const ARGUMENTS_LAYOUT: &str = r#"<?xml version="1.0"?>
<page xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <body>
        <referenceContainer name="content">
            <block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml">
                <arguments>
                    <argument name="view_model" xsi:type="object">\Acme\Shop\ViewModel\Cart</argument>
                    <argument name="checkout_url" xsi:type="object">Acme\Shop\ViewModel\Cart</argument>
                    <argument name="item_limit" xsi:type="number">10</argument>
                </arguments>
            </block>
        </referenceContainer>
        <referenceBlock name="acme.cart">
            <arguments>
                <argument name="heading" xsi:type="string" translate="true">Your cart</argument>
            </arguments>
        </referenceBlock>
    </body>
</page>
"#;

#[tokio::test]
async fn the_layouts_arguments_type_the_blocks_data() {
    let (backend, dir) = store_with(
        MAGENTO,
        &[(LAYOUT, ARGUMENTS_LAYOUT), DATA_OBJECT_TEMPLATE, VIEW_MODEL],
    )
    .await;
    let template = r#"<?php
$byKey = $block->getData('view_model');
$byGetter = $block->getViewModel();
$heading = $block->getHeading();
$limit = $block->getData('item_limit');
$url = $block->getCheckoutUrl();
$unknown = $block->getData('missing');
$byKey->getItemCount();
$byGetter->getItemCount();
$block->getViewModel()->getItemCount();
$block->getData('view_model')->getItemTotal();
"#;
    let messages = diagnostics(&backend, &dir, MODULE_TEMPLATE, template).await;
    assert_eq!(messages.len(), 1, "{messages:#?}");
    assert!(messages[0].contains("getItemTotal"), "{messages:#?}");

    let uri = uri_for(&dir, MODULE_TEMPLATE);
    let hover_on = async |needle: &str| {
        let position = position_in(template, needle, 1);
        hover_text_at(&backend, &uri, position.line, position.character)
            .await
            .unwrap_or_default()
    };
    assert!(hover_on("$byKey").await.contains("Cart"));
    assert!(hover_on("$byGetter").await.contains("Cart"));
    // A reference to the block gives it arguments too.
    assert!(hover_on("$heading").await.contains("string"));
    assert!(hover_on("$limit").await.contains("numeric-string"));
    // A method the block declares keeps its own type.
    let url = hover_on("$url").await;
    assert!(url.contains("string") && !url.contains("Cart"), "{url}");
    assert!(!hover_on("$unknown").await.contains("Cart"));

    // The argument names complete after `getData('`.
    let completed = "<?php\n$block->getData('";
    let labels = complete_labels_at(&backend, &uri, completed, 1, 17).await;
    assert_eq!(
        labels,
        vec!["view_model", "checkout_url", "item_limit", "heading"],
        "{labels:#?}"
    );
}

#[tokio::test]
async fn a_block_given_no_argument_makes_it_nullable() {
    let other = "app/code/Acme/Shop/view/frontend/layout/acme_cart_other.xml";
    let (backend, dir) = store_with(
        MAGENTO,
        &[
            (LAYOUT, ARGUMENTS_LAYOUT),
            (
                other,
                r#"<page><body><block name="acme.cart.plain" template="Acme_Shop::cart.phtml"/></body></page>"#,
            ),
            DATA_OBJECT_TEMPLATE,
            VIEW_MODEL,
        ],
    )
    .await;
    let template = "<?php\n$model = $block->getViewModel();\n";
    let uri = uri_for(&dir, MODULE_TEMPLATE);
    open_document(&backend, &uri, "php", template).await;
    let position = position_in(template, "$model", 1);
    let text = hover_text_at(&backend, &uri, position.line, position.character)
        .await
        .unwrap_or_default();
    assert!(text.contains("Cart") && text.contains("null"), "{text}");
}

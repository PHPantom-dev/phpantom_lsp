//! The variables Magento's template engine hands a `.phtml` template:
//! `$block`, `$this`, `$escaper`, `$secureRenderer`, and `$localeFormatter`.

use crate::common::{
    complete_labels_at, hover_text_at, initialize_with_options, message_text, open_document,
};
use crate::drupal_services::{position_in, uri_for};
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
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), composer).unwrap();
    for (path, content) in SOURCES {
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

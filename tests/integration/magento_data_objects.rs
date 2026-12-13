//! The magic accessors `DataObject::__call()` and `SessionManager::__call()`
//! answer: `set*()` and `uns*()` return the object, `has*()` a `bool`, and
//! a name outside the four prefixes throws.

use crate::common::{
    completion_response, initialize_with_options, markup_hover_at, message_text, open_document,
    response_labels,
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

/// Enough of the framework, `__call` as 2.4 declares it.
const FRAMEWORK: &[(&str, &str)] = &[
    (
        "lib/Magento/Framework/DataObject.php",
        r#"<?php
namespace Magento\Framework;
class DataObject {
    /**
     * @param string|array $key
     * @param mixed $value
     * @return $this
     */
    public function setData($key, $value = null) { return $this; }
    /**
     * @param string $key
     * @param string|int $index
     * @return mixed
     */
    public function getData($key = '', $index = null) {}
    /**
     * @param string $method
     * @param array $args
     * @return mixed
     * @throws \Magento\Framework\Exception\LocalizedException
     */
    public function __call($method, $args) {}
}
"#,
    ),
    (
        "lib/Magento/Framework/Model/AbstractModel.php",
        r#"<?php
namespace Magento\Framework\Model;
abstract class AbstractModel extends \Magento\Framework\DataObject {
    /** @return $this */
    public function save() { return $this; }
}
"#,
    ),
    (
        "lib/Magento/Framework/Session/Storage.php",
        r#"<?php
namespace Magento\Framework\Session;
class Storage extends \Magento\Framework\DataObject {}
"#,
    ),
    (
        "lib/Magento/Framework/Session/SessionManager.php",
        r#"<?php
namespace Magento\Framework\Session;
class SessionManager {
    /** @return $this */
    public function start() { return $this; }
    /**
     * @param string $method
     * @param array $args
     * @return mixed
     * @throws \InvalidArgumentException
     */
    public function __call($method, $args) {}
}
"#,
    ),
    (
        "app/code/Acme/Shop/Model/Quote.php",
        r#"<?php
namespace Acme\Shop\Model;
/**
 * @method int getItemsQty()
 * @method void setNote(string $note)
 */
class Quote extends \Magento\Framework\Model\AbstractModel {
    public function collectTotals(): static { return $this; }
}
"#,
    ),
    (
        "app/code/Acme/Shop/Model/Proxy.php",
        r#"<?php
namespace Acme\Shop\Model;
class Proxy extends \Magento\Framework\DataObject {
    public function __call($method, $args) { return null; }
}
"#,
    ),
    (
        "app/code/Acme/Shop/Model/Session.php",
        r#"<?php
namespace Acme\Shop\Model;
class Session extends \Magento\Framework\Session\SessionManager {}
"#,
    ),
];

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

/// A module class whose `body` runs with a quote `$quote`, a data object
/// that overrides `__call` `$proxy`, and a session `$session` in scope.
fn consumer(body: &str) -> String {
    format!(
        r#"<?php
declare(strict_types=1);

namespace Acme\Shop\Model;

final class Checkout {{
    public function run(Quote $quote, Proxy $proxy, Session $session): void {{
{body}
    }}

    public function label(string $label): void {{}}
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
async fn setters_and_unsetters_return_the_object() {
    let content = consumer(
        "        $quote->setStatus('pending')->setCustomerId(1)->save();\n        $quote->unsCouponCode()->collectTotals()->setCouponCod('X');\n        $quote->setStatus('pending')->checkout();",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(
        diagnostics(&backend, &uri, &content),
        vec!["Method Acme\\Shop\\Model\\Quote::checkout() not found".to_string()]
    );
}

#[tokio::test]
async fn completion_after_a_setter_offers_the_classes_members() {
    let content = consumer("        $quote->setStatus('pending')->\n        ;");
    let (backend, _dir, uri) = store(&content).await;
    let at = position_in(&content, "'pending')->", "'pending')->".len());

    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);

    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("collectTotals")),
        "expected collectTotals among {labels:?}"
    );
}

#[tokio::test]
async fn has_returns_a_bool_and_get_stays_mixed() {
    let content = consumer(
        "        $this->label($quote->hasCouponCode());\n        $this->label($quote->getCouponCode());",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(
        diagnostics(&backend, &uri, &content),
        vec!["Argument 1 ($label) expects string, got bool".to_string()]
    );
}

#[tokio::test]
async fn hover_shows_what_the_accessor_returns() {
    let content = consumer(
        "        $saved = $quote->setStatus('pending');\n        $known = $quote->hasCouponCode();",
    );
    let (backend, _dir, uri) = store(&content).await;

    let at = position_in(&content, "$saved", 1);
    let saved = markup_hover_at(&backend, &uri, at.line, at.character).await;
    assert!(saved.contains("Quote"), "{saved}");
    let at = position_in(&content, "$known", 1);
    let known = markup_hover_at(&backend, &uri, at.line, at.character).await;
    assert!(known.contains("bool"), "{known}");
}

#[tokio::test]
async fn a_declared_method_keeps_its_own_signature() {
    let content = consumer(
        "        $this->label($quote->getItemsQty());\n        $quote->setNote('gift')->save();",
    );
    let (backend, _dir, uri) = store(&content).await;
    let mut messages = diagnostics(&backend, &uri, &content);
    messages.sort();

    assert_eq!(
        messages,
        vec![
            "Argument 1 ($label) expects string, got int".to_string(),
            "Cannot call method save() on void".to_string(),
        ]
    );
}

#[tokio::test]
async fn a_name_outside_the_four_prefixes_is_reported() {
    // `__call` compares the first three characters as written, so a
    // capitalised prefix misses too.
    let content = consumer(
        "        $quote->applyCoupon('X');\n        $quote->GetStatus();\n        $quote->setCouponCod('X');\n        $quote->getData('status');",
    );
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(
        diagnostics(&backend, &uri, &content),
        vec![
            "Method Acme\\Shop\\Model\\Quote::applyCoupon() not found".to_string(),
            "Method Acme\\Shop\\Model\\Quote::GetStatus() not found".to_string(),
        ]
    );
}

#[tokio::test]
async fn a_class_that_overrides_call_is_left_alone() {
    let content =
        consumer("        $proxy->applyCoupon('X');\n        $proxy->setStatus('x')->anything();");
    let (backend, _dir, uri) = store(&content).await;

    assert_eq!(diagnostics(&backend, &uri, &content), Vec::<String>::new());
}

#[tokio::test]
async fn a_session_answers_the_same_prefixes() {
    let content = consumer(
        "        $session->setCartId(1)->start();\n        $this->label($session->hasCartId());\n        $session->clearCart();",
    );
    let (backend, _dir, uri) = store(&content).await;
    let mut messages = diagnostics(&backend, &uri, &content);
    messages.sort();

    assert_eq!(
        messages,
        vec![
            "Argument 1 ($label) expects string, got bool".to_string(),
            "Method Acme\\Shop\\Model\\Session::clearCart() not found".to_string(),
        ]
    );
}

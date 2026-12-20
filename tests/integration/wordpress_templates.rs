//! The variables WooCommerce's template loader hands a template, typed by
//! the calls that render it.

use crate::common::{
    complete_labels_at, create_psr4_workspace, goto_definition_at, hover_text_at, open_document,
    position_in, relative_path, uri_for,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "autoload": { "psr-4": { "Acme\\Shop\\": "src/" } }
}"#;

const ORDER_PHP: &str = r#"<?php
namespace Acme\Shop;

class Order
{
    public function get_billing_first_name(): string { return ''; }
}
"#;

const REFUND_PHP: &str = r#"<?php
namespace Acme\Shop;

class Refund
{
    public function get_reason(): string { return ''; }
}
"#;

/// An email names its template in a property, the way each of
/// WooCommerce's emails does.
const EMAIL_PHP: &str = r#"<?php
namespace Acme\Shop;

class CompletedOrderEmail
{
    public $template_html;

    public function __construct(private Order $order)
    {
        $this->template_html = 'emails/customer-completed-order.php';
    }

    public function get_content_html(): string
    {
        return wc_get_template_html(
            $this->template_html,
            array(
                'order'         => $this->order,
                'email'         => $this,
                'sent_to_admin' => false,
            )
        );
    }
}
"#;

/// WooCommerce's emails declare the object they are about with no class,
/// and each one's `trigger()` stores what it was handed there.
const BASE_EMAIL_PHP: &str = r#"<?php
namespace Acme\Shop;

abstract class BaseEmail
{
    /** @var object|bool */
    public $object;
}
"#;

const PROCESSING_EMAIL_PHP: &str = r#"<?php
namespace Acme\Shop;

class ProcessingOrderEmail extends BaseEmail
{
    public function trigger($order_id, $order = false): void
    {
        if (is_a($order, Order::class)) {
            $this->object = $order;
        }
    }

    public function get_content_html(): string
    {
        return wc_get_template_html('emails/customer-processing-order.php', ['order' => $this->object]);
    }
}
"#;

const PROCESSING_TEMPLATE: &str = r#"<?php
echo $order->get_billing_first_name();
"#;

const REFUND_EMAIL_PHP: &str = r#"<?php
namespace Acme\Shop;

class RefundEmail
{
    public function send(Refund $refund): void
    {
        wc_get_template('emails/customer-completed-order.php', ['order' => $refund]);
    }
}
"#;

/// A plugin rendering its own template, which a theme overrides under the
/// template path the call gives.
const CARD_PHP: &str = r#"<?php
namespace Acme\Shop;

class Card
{
    public function render(Order $order): void
    {
        $args = ['order' => $order, 'columns' => 3];
        wc_get_template('card.php', $args, 'acme-shop/', plugin_dir_path(__FILE__) . '../views/');
    }
}
"#;

const EMAIL_TEMPLATE: &str = r#"<?php
defined('ABSPATH') || exit;

echo $order->get_billing_first_name();
echo $email->get_content_html();
"#;

const CARD_TEMPLATE: &str = r#"<?php
echo $order->get_billing_first_name();
echo $columns;
"#;

const DOCUMENTED_TEMPLATE: &str = r#"<?php
/** @var \Acme\Shop\Refund $order */
echo $order->get_reason();
"#;

const RECURSIVE_TEMPLATE: &str = r#"<?php
echo $depth;
wc_get_template('loop.php', ['depth' => $depth + 1]);
"#;

/// A template rendering another from its top level, with what it was
/// handed itself.
const ORDER_TEMPLATE: &str = r#"<?php
$order = new \Acme\Shop\Order();
foreach ([$order] as $item) {
    wc_get_template('order/item.php', ['order' => $order, 'item' => $item, 'email' => $email]);
}
"#;

const ITEM_TEMPLATE: &str = r#"<?php
echo $order->get_billing_first_name();
echo $item->get_billing_first_name();
echo $email->get_content_html();
"#;

const FILES: &[(&str, &str)] = &[
    ("src/Order.php", ORDER_PHP),
    ("src/Refund.php", REFUND_PHP),
    ("src/CompletedOrderEmail.php", EMAIL_PHP),
    ("src/RefundEmail.php", REFUND_EMAIL_PHP),
    ("src/BaseEmail.php", BASE_EMAIL_PHP),
    ("src/ProcessingOrderEmail.php", PROCESSING_EMAIL_PHP),
    (
        "templates/emails/customer-processing-order.php",
        PROCESSING_TEMPLATE,
    ),
    ("src/Card.php", CARD_PHP),
    (
        "templates/emails/customer-completed-order.php",
        EMAIL_TEMPLATE,
    ),
    (
        "theme/woocommerce/emails/customer-completed-order.php",
        EMAIL_TEMPLATE,
    ),
    ("lib/emails/customer-completed-order.php", EMAIL_TEMPLATE),
    ("views/card.php", CARD_TEMPLATE),
    ("theme/acme-shop/card.php", CARD_TEMPLATE),
    ("theme/woocommerce/card.php", CARD_TEMPLATE),
    ("templates/loop.php", RECURSIVE_TEMPLATE),
    ("templates/order/details.php", ORDER_TEMPLATE),
    ("templates/order/item.php", ITEM_TEMPLATE),
];

fn workspace() -> (Backend, tempfile::TempDir) {
    let (backend, dir) = create_psr4_workspace(COMPOSER, FILES);
    backend.ensure_workspace_indexed();
    (backend, dir)
}

async fn hover(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
) -> String {
    let uri = uri_for(dir, path);
    open_document(backend, &uri, "php", content).await;
    let position = position_in(content, needle, 1);
    hover_text_at(backend, &uri, position.line, position.character)
        .await
        .unwrap_or_default()
}

#[tokio::test]
async fn a_template_is_handed_what_its_callers_pass() {
    let (backend, dir) = workspace();
    for path in [
        "templates/emails/customer-completed-order.php",
        "theme/woocommerce/emails/customer-completed-order.php",
    ] {
        let order = hover(&backend, &dir, path, EMAIL_TEMPLATE, "$order->").await;
        assert!(order.contains("Order"), "{path}: {order}");
        assert!(order.contains("Refund"), "{path}: {order}");
        let email = hover(&backend, &dir, path, EMAIL_TEMPLATE, "$email->").await;
        assert!(email.contains("CompletedOrderEmail"), "{path}: {email}");
    }

    // A file no call renders is handed nothing.
    let path = "lib/emails/customer-completed-order.php";
    let order = hover(&backend, &dir, path, EMAIL_TEMPLATE, "$order->").await;
    assert!(!order.contains("Acme"), "{path}: {order}");
}

#[tokio::test]
async fn a_template_is_handed_the_class_an_email_stores_in_a_loosely_declared_property() {
    let (backend, dir) = workspace();
    let path = "templates/emails/customer-processing-order.php";
    let order = hover(&backend, &dir, path, PROCESSING_TEMPLATE, "$order->").await;
    assert!(order.contains("Order"), "{order}");
}

#[tokio::test]
async fn a_call_names_the_folders_its_template_is_looked_up_in() {
    let (backend, dir) = workspace();
    for path in ["views/card.php", "theme/acme-shop/card.php"] {
        let order = hover(&backend, &dir, path, CARD_TEMPLATE, "$order->").await;
        assert!(order.contains("Order"), "{path}: {order}");
        assert!(!order.contains("Refund"), "{path}: {order}");
        let columns = hover(&backend, &dir, path, CARD_TEMPLATE, "$columns").await;
        assert!(columns.contains("$columns = 3"), "{path}: {columns}");
    }
    // The call gives the theme a template path of its own.
    let path = "theme/woocommerce/card.php";
    let order = hover(&backend, &dir, path, CARD_TEMPLATE, "$order->").await;
    assert!(!order.contains("Acme"), "{path}: {order}");
}

#[tokio::test]
async fn a_template_rendering_another_hands_it_its_own_scope() {
    let (backend, dir) = workspace();
    let path = "templates/order/item.php";
    for needle in ["$order->", "$item->"] {
        let ty = hover(&backend, &dir, path, ITEM_TEMPLATE, needle).await;
        assert!(ty.contains("Order"), "{needle}: {ty}");
    }
}

#[tokio::test]
async fn a_docblock_in_the_template_wins() {
    let (backend, dir) = workspace();
    let path = "templates/emails/customer-completed-order.php";
    let order = hover(&backend, &dir, path, DOCUMENTED_TEMPLATE, "$order->").await;
    assert!(order.contains("Refund"), "{order}");
    assert!(!order.contains("Order "), "{order}");
}

#[tokio::test]
async fn a_template_that_renders_itself_is_still_typed() {
    let (backend, dir) = workspace();
    let depth = hover(
        &backend,
        &dir,
        "templates/loop.php",
        RECURSIVE_TEMPLATE,
        "$depth;",
    )
    .await;
    assert!(depth.contains("$depth"), "{depth}");
}

#[tokio::test]
async fn a_template_variable_goes_to_the_keys_that_pass_it() {
    let (backend, dir) = workspace();
    let path = "templates/emails/customer-completed-order.php";
    let uri = uri_for(&dir, path);
    open_document(&backend, &uri, "php", EMAIL_TEMPLATE).await;
    let position = position_in(EMAIL_TEMPLATE, "$order->", 1);
    let Some(DefinitionResponse::Definition(Definition::LocationList(locations))) =
        goto_definition_at(&backend, &uri, position.line, position.character).await
    else {
        panic!("no definition");
    };
    let mut found: Vec<(String, u32)> = locations
        .iter()
        .map(|location| {
            (
                relative_path(&dir, &location.uri),
                location.range.start.line,
            )
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("src/CompletedOrderEmail.php".to_string(), 17),
            ("src/RefundEmail.php".to_string(), 7),
        ]
    );
}

#[tokio::test]
async fn a_template_variable_completes() {
    let (backend, dir) = workspace();
    let path = "templates/emails/customer-completed-order.php";
    let content = "<?php\necho $or\n";
    let position = position_in(content, "$or", 3);
    let labels = complete_labels_at(
        &backend,
        &uri_for(&dir, path),
        content,
        position.line,
        position.character,
    )
    .await;
    assert!(labels.iter().any(|label| label == "$order"), "{labels:#?}");

    let labels = complete_labels_at(
        &backend,
        &uri_for(&dir, "lib/emails/customer-completed-order.php"),
        content,
        position.line,
        position.character,
    )
    .await;
    assert!(!labels.iter().any(|label| label == "$order"), "{labels:#?}");
}

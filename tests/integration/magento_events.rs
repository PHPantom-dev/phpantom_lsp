//! Magento event names: completion, navigation, Find References, and hover
//! between the event manager's `dispatch()` and the `events.xml` files that
//! observe the event, the modules in `vendor/` included, the lens on an
//! observer, and the observers Magento cannot run.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, message_text, open_document,
    rename, rename_result, response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/",
        "Magento\\Sales\\": "vendor/magento/module-sales/"
    } }
}"#;

const EVENTS_PATH: &str = "app/code/Acme/Shop/etc/events.xml";

const EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="acme_cart_checked_out">
        <observer name="acme_notify" instance="Acme\Shop\Observer\Notify"/>
        <observer name="acme_plain" instance="Acme\Shop\Model\Plain"/>
        <observer name="acme_off" instance="Acme\Shop\Model\Plain" disabled="true"/>
        <observer name="acme_missing" instance="Acme\Shop\Observer\Missing"/>
        <observer name="acme_virtual" instance="acmeNotifyVirtual"/>
    </event>
    <event name="sal"/>
    <event name="acme_cart_emptied">
        <observer name="acme_emptied" instance="Acme\Shop\Observer\Notify"/>
    </event>
</config>
"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config>
    <virtualType name="acmeNotifyVirtual" type="Acme\Shop\Model\Plain"/>
</config>
"#;

const CHECKOUT_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

const CHECKOUT: &str = r#"<?php
namespace Acme\Shop\Model;

use Magento\Framework\Event\ManagerInterface;

class Checkout
{
    public function __construct(private ManagerInterface $eventManager, private Other $other) {}

    public function run(): void
    {
        $this->eventManager->dispatch('acme_cart_checked_out', ['cart' => $this]);
        $this->eventManager->dispatch('acme_nobody_listens');
        $this->other->dispatch('acme_cart_checked_out');
        $this->eventManager->dispatch('');
        $this->eventManager->dispatch('acme_cart_emptied');
        $this->eventManager->dispatch('sales_quote_reloaded');
    }
}
"#;

const NOTIFY_PATH: &str = "app/code/Acme/Shop/Observer/Notify.php";

const NOTIFY: &str = r#"<?php
namespace Acme\Shop\Observer;

use Magento\Framework\Event\Observer;
use Magento\Framework\Event\ObserverInterface;

class Notify implements ObserverInterface
{
    public function execute(Observer $observer): void {}
}
"#;

const SALES_EVENTS_PATH: &str = "vendor/magento/module-sales/etc/frontend/events.xml";

const SALES_EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="acme_cart_checked_out">
        <observer name="acme_notify" disabled="true"/>
        <observer name="sales_track" instance="Magento\Sales\Observer\Track"/>
    </event>
    <event name="sales_quote_save">
        <observer name="sales_quote" instance="Magento\Sales\Observer\Track"/>
    </event>
</config>
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/code/Acme/Shop/etc/module.xml",
        "<?xml version=\"1.0\"?>\n<config><module name=\"Acme_Shop\"/></config>\n",
    ),
    (EVENTS_PATH, EVENTS),
    (DI_PATH, DI),
    (CHECKOUT_PATH, CHECKOUT),
    (NOTIFY_PATH, NOTIFY),
    (
        "app/code/Acme/Shop/Model/Plain.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass Plain {\n    public function execute(): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Other.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass Other {\n    public function dispatch(string $name): void {}\n}\n",
    ),
    (
        "lib/Magento/Framework/Event/ManagerInterface.php",
        "<?php\nnamespace Magento\\Framework\\Event;\ninterface ManagerInterface {\n    public function dispatch($eventName, array $data = []);\n}\n",
    ),
    (
        "lib/Magento/Framework/Event/ObserverInterface.php",
        "<?php\nnamespace Magento\\Framework\\Event;\ninterface ObserverInterface {\n    public function execute(Observer $observer);\n}\n",
    ),
    (
        "lib/Magento/Framework/Event/Observer.php",
        "<?php\nnamespace Magento\\Framework\\Event;\nclass Observer {}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-sales/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-sales/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Sales', __DIR__);\n",
    ),
    (SALES_EVENTS_PATH, SALES_EVENTS),
    (
        "vendor/magento/module-sales/Model/Quote.php",
        "<?php\nnamespace Magento\\Sales\\Model;\nclass Quote {\n    public function reload(): void {\n        $this->_eventManager->dispatch(\"sales_quote_reloaded\");\n    }\n}\n",
    ),
];

/// A store holding the module and a core module in `vendor/`, with `open`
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
        let language = if path.ends_with(".xml") { "xml" } else { "php" };
        open_document(&backend, &uri_for(&dir, path), language, source).await;
    }
    (backend, dir)
}

/// The file `location` is in, relative to the store, with `/` separators.
fn relative(dir: &tempfile::TempDir, location: &Location) -> String {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = dunce::canonicalize(location.uri.to_file_path().unwrap()).unwrap();
    path.strip_prefix(&root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn line_of(content: &str, needle: &str) -> u32 {
    position_in(content, needle, 0).line
}

#[tokio::test]
async fn a_dispatched_event_goes_to_every_events_xml_that_observes_it() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let found = definitions_at(
        &backend,
        &uri_for(&dir, CHECKOUT_PATH),
        position_in(CHECKOUT, "acme_cart_checked_out", 3),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|location| (relative(&dir, location), location.range.start.line))
        .collect();
    found.sort();

    assert_eq!(
        found,
        vec![
            (
                EVENTS_PATH.to_string(),
                line_of(EVENTS, "acme_cart_checked_out")
            ),
            (
                SALES_EVENTS_PATH.to_string(),
                line_of(SALES_EVENTS, "acme_cart_checked_out")
            ),
        ]
    );
}

#[tokio::test]
async fn an_observed_event_goes_to_the_places_that_dispatch_it() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;
    let found = definitions_at(
        &backend,
        &uri_for(&dir, EVENTS_PATH),
        position_in(EVENTS, "acme_cart_checked_out", 3),
    )
    .await;
    let found: Vec<(String, u32)> = found
        .iter()
        .map(|location| (relative(&dir, location), location.range.start.line))
        .collect();

    // The call on a class that is no event manager names no event.
    assert_eq!(
        found,
        vec![(
            CHECKOUT_PATH.to_string(),
            line_of(CHECKOUT, "dispatch('acme_cart_checked_out'")
        )]
    );
}

#[tokio::test]
async fn references_list_the_dispatches_and_the_observing_events_xml() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, CHECKOUT_PATH),
        position_in(CHECKOUT, "acme_cart_checked_out", 3),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| {
            let location = Location {
                uri: uri.clone(),
                range: Range::default(),
            };
            (relative(&dir, &location), *line)
        })
        .collect();
    found.sort();

    assert_eq!(
        found,
        vec![
            (
                CHECKOUT_PATH.to_string(),
                line_of(CHECKOUT, "dispatch('acme_cart_checked_out'")
            ),
            (
                EVENTS_PATH.to_string(),
                line_of(EVENTS, "acme_cart_checked_out")
            ),
            (
                SALES_EVENTS_PATH.to_string(),
                line_of(SALES_EVENTS, "acme_cart_checked_out")
            ),
        ]
    );
}

#[tokio::test]
async fn dispatch_completes_the_observed_event_names() {
    let source = CHECKOUT.replace("dispatch('acme_nobody_listens')", "dispatch('sa')");
    let (backend, dir) = store(&[(CHECKOUT_PATH, &source)]).await;
    let uri = uri_for(&dir, CHECKOUT_PATH);
    let at = position_in(&source, "dispatch('sa')", "dispatch('sa".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        labels.contains(&"sales_quote_save".to_string()),
        "{labels:?}"
    );
    assert!(
        !labels.contains(&"acme_cart_checked_out".to_string()),
        "{labels:?}"
    );

    // Not on a class that is no event manager.
    let source = CHECKOUT.replace(
        "$this->other->dispatch('acme_cart_checked_out')",
        "$this->other->dispatch('sa')",
    );
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(&source, "dispatch('sa')", "dispatch('sa".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        !labels.contains(&"sales_quote_save".to_string()),
        "{labels:?}"
    );
}

#[tokio::test]
async fn an_events_xml_completes_the_names_other_modules_observe() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;
    let uri = uri_for(&dir, EVENTS_PATH);
    let at = position_in(EVENTS, "<event name=\"sal\"", "<event name=\"sal".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["sales_quote_save".to_string()]);
}

#[tokio::test]
async fn hover_on_a_dispatched_event_lists_its_observers() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let uri = uri_for(&dir, CHECKOUT_PATH);
    let at = position_in(CHECKOUT, "acme_cart_checked_out", 3);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains(
            "5 observers:\n\n- `acme_notify`: `\\Acme\\Shop\\Observer\\Notify`\n- `acme_plain`: `\\Acme\\Shop\\Model\\Plain`\n- `acme_missing`: `\\Acme\\Shop\\Observer\\Missing`\n- `acme_virtual`: `\\acmeNotifyVirtual`\n- `acme_notify` is disabled in the `frontend` area\n- `sales_track`: `\\Magento\\Sales\\Observer\\Track`, in the `frontend` area"
        ),
        "{hover}"
    );

    let at = position_in(CHECKOUT, "acme_nobody_listens", 3);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("No observer in the project observes it"),
        "{hover}"
    );
}

#[tokio::test]
async fn an_event_nothing_observes_is_not_reported() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, CHECKOUT_PATH).as_str(), CHECKOUT, &mut out);
    let messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages
            .iter()
            .all(|message| !message.contains("acme_nobody_listens")),
        "{messages:?}"
    );
}

#[tokio::test]
async fn an_observer_that_is_no_observer_interface_is_reported() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(&dir, EVENTS_PATH).as_str(), EVENTS, &mut out);
    let messages: Vec<(u32, String)> = out
        .iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_observer"),
        )
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();

    // A disabled observer never runs, and a class that does not load is
    // not known to be wrong.
    assert_eq!(
        messages,
        vec![
            (
                line_of(EVENTS, "acme_plain"),
                "Magento never runs the observer 'acme_plain': Acme\\Shop\\Model\\Plain does not implement Magento\\Framework\\Event\\ObserverInterface".to_string()
            ),
            (
                line_of(EVENTS, "acme_virtual"),
                "Magento never runs the observer 'acme_virtual': Acme\\Shop\\Model\\Plain does not implement Magento\\Framework\\Event\\ObserverInterface".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn an_observer_has_a_lens_to_the_places_that_dispatch_its_event() {
    let (backend, dir) = store(&[(NOTIFY_PATH, NOTIFY)]).await;
    let lenses = backend
        .handle_code_lens(uri_for(&dir, NOTIFY_PATH).as_str(), NOTIFY)
        .unwrap_or_default();
    let lens = lenses
        .iter()
        .find_map(|lens| {
            lens.command
                .as_ref()
                .filter(|command| command.title.contains("acme_cart_checked_out"))
        })
        .expect("a lens on the observer");

    assert_eq!(lens.title, "Dispatched: acme_cart_checked_out");
    let target: Uri = serde_json::from_value(lens.arguments.as_ref().unwrap()[0].clone()).unwrap();
    let location = Location {
        uri: target,
        range: Range::default(),
    };
    assert_eq!(relative(&dir, &location), CHECKOUT_PATH);
}

/// Each file and line `edit` changes, sorted, each change being to
/// `new_text`.
fn edited_lines(
    dir: &tempfile::TempDir,
    edit: WorkspaceEdit,
    new_text: &str,
) -> Vec<(String, u32)> {
    let mut edited: Vec<(String, u32)> = edit
        .changes
        .unwrap_or_default()
        .into_iter()
        .flat_map(|(uri, edits)| {
            let file = relative(
                dir,
                &Location {
                    uri,
                    range: Range::default(),
                },
            );
            edits.into_iter().map(move |edit| {
                assert_eq!(edit.new_text, new_text);
                (file.clone(), edit.range.start.line)
            })
        })
        .collect();
    edited.sort();
    edited
}

#[tokio::test]
async fn renaming_an_event_renames_its_dispatches_and_observers() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT), (EVENTS_PATH, EVENTS)]).await;
    let expected = vec![
        (
            CHECKOUT_PATH.to_string(),
            line_of(CHECKOUT, "'acme_cart_emptied'"),
        ),
        (
            EVENTS_PATH.to_string(),
            line_of(EVENTS, "\"acme_cart_emptied\""),
        ),
    ];
    for (path, content) in [(CHECKOUT_PATH, CHECKOUT), (EVENTS_PATH, EVENTS)] {
        let at = position_in(content, "acme_cart_emptied", 3);
        let edit = rename(
            &backend,
            &uri_for(&dir, path),
            at.line,
            at.character,
            "acme_cart_cleared",
        )
        .await
        .expect("the event should be renamed");
        assert_eq!(edited_lines(&dir, edit, "acme_cart_cleared"), expected);
    }
}

#[tokio::test]
async fn an_event_fired_or_observed_outside_the_project_is_not_renamed() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT), (EVENTS_PATH, EVENTS)]).await;
    // A module in `vendor/` observes it.
    let at = position_in(CHECKOUT, "acme_cart_checked_out", 3);
    let result = rename_result(
        &backend,
        &uri_for(&dir, CHECKOUT_PATH),
        at.line,
        at.character,
        "acme_done",
    )
    .await;
    assert!(matches!(result, Ok(None)), "{result:?}");

    // Nothing in the project dispatches it.
    let at = position_in(EVENTS, "\"sal\"", 1);
    let result = rename_result(
        &backend,
        &uri_for(&dir, EVENTS_PATH),
        at.line,
        at.character,
        "sale",
    )
    .await;
    assert!(matches!(result, Ok(None)), "{result:?}");

    // A module in `vendor/` dispatches it too.
    let at = position_in(CHECKOUT, "sales_quote_reloaded", 3);
    let refused = rename_result(
        &backend,
        &uri_for(&dir, CHECKOUT_PATH),
        at.line,
        at.character,
        "sales_quote_refreshed",
    )
    .await;
    assert!(refused.is_err(), "{refused:?}");

    // And an event name has no spaces.
    let at = position_in(CHECKOUT, "acme_cart_emptied", 3);
    let refused = rename_result(
        &backend,
        &uri_for(&dir, CHECKOUT_PATH),
        at.line,
        at.character,
        "acme cart",
    )
    .await;
    assert!(refused.is_err(), "{refused:?}");
}

const ADMIN_EVENTS_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/events.xml";

const ADMIN_EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="acme_cart_checked_out">
        <observer name="acme_notify" disabled="true"/>
        <observer name="acme_notfy" disabled="true"/>
        <observer name="sales_track" disabled="true"/>
        <observer name="sales_quote" disabled="true"/>
        <observer name="acme_admin" disabled="true"/>
        <observer name="acme_admin" instance="Acme\Shop\Observer\Notify"/>
    </event>
    <event name="ACME_CART_EMPTIED">
        <observer name="acme_emptied" disabled="true"/>
    </event>
</config>
"#;

fn disabled_observer_diagnostics(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(dir, path).as_str(), content, &mut out);
    out.iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_observer"),
        )
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_disabled_observer_that_names_none_is_reported() {
    let (backend, dir) = store(&[(ADMIN_EVENTS_PATH, ADMIN_EVENTS)]).await;

    // A global observer, or one the file itself declares, is turned off; a
    // misspelt name, one of another area, and one of another event are
    // not.  Event names are compared as Magento lowercases them.
    assert_eq!(
        disabled_observer_diagnostics(&backend, &dir, ADMIN_EVENTS_PATH, ADMIN_EVENTS),
        vec![
            (
                line_of(ADMIN_EVENTS, "acme_notfy"),
                "No observer 'acme_notfy' of the event 'acme_cart_checked_out' is declared globally or in the adminhtml area, so this disables nothing".to_string()
            ),
            (
                line_of(ADMIN_EVENTS, "sales_track"),
                "No observer 'sales_track' of the event 'acme_cart_checked_out' is declared globally or in the adminhtml area, so this disables nothing".to_string()
            ),
            (
                line_of(ADMIN_EVENTS, "sales_quote"),
                "No observer 'sales_quote' of the event 'acme_cart_checked_out' is declared globally or in the adminhtml area, so this disables nothing".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn a_core_module_disabling_a_global_observer_in_its_area_is_not_reported() {
    let (backend, dir) = store(&[(SALES_EVENTS_PATH, SALES_EVENTS)]).await;

    assert_eq!(
        disabled_observer_diagnostics(&backend, &dir, SALES_EVENTS_PATH, SALES_EVENTS),
        vec![]
    );
}

#[tokio::test]
async fn a_global_disable_reaches_an_observer_only_an_area_declares() {
    let global = EVENTS.replace(
        "<event name=\"sal\"/>",
        "<event name=\"acme_cart_checked_out\">\n        <observer name=\"sales_track\" disabled=\"true\"/>\n        <observer name=\"sales_trak\" disabled=\"true\"/>\n    </event>",
    );
    let (backend, dir) = store(&[(EVENTS_PATH, &global)]).await;

    // Each area's configuration is merged over the global one, so the
    // storefront's observer is turned off.
    assert_eq!(
        disabled_observer_diagnostics(&backend, &dir, EVENTS_PATH, &global)
            .into_iter()
            .filter(|(_, message)| message.contains("disables nothing"))
            .collect::<Vec<_>>(),
        vec![(
            line_of(&global, "sales_trak"),
            "No observer 'sales_trak' of the event 'acme_cart_checked_out' is declared, so this disables nothing".to_string()
        )]
    );
}

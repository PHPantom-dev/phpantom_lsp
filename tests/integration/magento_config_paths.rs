//! Magento configuration paths: completion, navigation, Find References,
//! and hover between the scope configuration's `getValue()` and
//! `isSetFlag()`, the constants that hold a path, the admin fields of
//! `system.xml`, and the defaults of `config.xml`, the modules in `vendor/`
//! and the files a `system.xml` includes among them.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, message_text, open_document,
    response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const SYSTEM_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/system.xml";

const SYSTEM: &str = r#"<?xml version="1.0"?>
<config>
    <system>
        <section id="acme_shop">
            <label>Acme Shop</label>
            <group id="checkout">
                <label>Checkout</label>
                <field id="limit" type="text">
                    <label>Order limit</label>
                </field>
                <field id="enabled" type="select">
                    <label>Enabled</label>
                </field>
            </group>
        </section>
    </system>
</config>
"#;

const CONFIG_PATH: &str = "app/code/Acme/Shop/etc/config.xml";

const CONFIG: &str = r#"<?xml version="1.0"?>
<config>
    <default>
        <acme_shop>
            <checkout>
                <limit>10</limit>
                <enabled>1</enabled>
            </checkout>
        </acme_shop>
    </default>
</config>
"#;

const SETTINGS_PATH: &str = "app/code/Acme/Shop/Model/Settings.php";

const SETTINGS: &str = r#"<?php
namespace Acme\Shop\Model;

use Magento\Framework\App\Config\ScopeConfigInterface;

class Settings
{
    public const XML_PATH_LIMIT = 'acme_shop/checkout/limit';
    public const LABEL = 'acme_shop/checkout/limit';

    public function __construct(private ScopeConfigInterface $scopeConfig, private Other $other) {}

    public function limit(): int
    {
        return (int) $this->scopeConfig->getValue('acme_shop/checkout/limit', 'store');
    }

    public function run(): void
    {
        $this->scopeConfig->isSetFlag('acme_shop/checkout/enabled');
        $this->scopeConfig->getValue('acme_shop/checkout/set_elsewhere');
        $this->scopeConfig->getValue('payment/card/active');
        $this->scopeConfig->getValue('acme_shop/checkout/extra');
        $this->other->getValue('acme_shop/checkout/limit');
    }
}
"#;

const PAYMENT_SYSTEM_PATH: &str = "vendor/magento/module-payment/etc/adminhtml/system.xml";

const PAYMENT_SYSTEM: &str = r#"<?xml version="1.0"?>
<config>
    <system>
        <section id="payment">
            <label>Payment Methods</label>
            <include path="Magento_Payment::system/card.xml"/>
        </section>
        <section id="acme_shop">
            <group id="checkout">
                <field id="extra"><label>Extra</label></field>
            </group>
        </section>
    </system>
</config>
"#;

const CARD_PATH: &str = "vendor/magento/module-payment/etc/adminhtml/system/card.xml";

const CARD: &str = r#"<?xml version="1.0"?>
<include>
    <group id="card">
        <label>Card</label>
        <field id="active"><label>Enabled</label></field>
    </group>
</include>
"#;

const PAYMENT_CONFIG_PATH: &str = "vendor/magento/module-payment/etc/config.xml";

const PAYMENT_CONFIG: &str = r#"<?xml version="1.0"?>
<config>
    <default>
        <payment><card><active>0</active><title>Card</title></card></payment>
        <acme_shop><checkout><limit>5</limit></checkout></acme_shop>
    </default>
</config>
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/code/Acme/Shop/etc/module.xml",
        "<?xml version=\"1.0\"?>\n<config><module name=\"Acme_Shop\"><sequence><module name=\"Magento_Payment\"/></sequence></module></config>\n",
    ),
    (SYSTEM_PATH, SYSTEM),
    (CONFIG_PATH, CONFIG),
    (SETTINGS_PATH, SETTINGS),
    (
        "app/code/Acme/Shop/Model/Other.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass Other {\n    public function getValue(string $path): mixed { return null; }\n}\n",
    ),
    (
        "lib/Magento/Framework/App/Config/ScopeConfigInterface.php",
        "<?php\nnamespace Magento\\Framework\\App\\Config;\ninterface ScopeConfigInterface {\n    public function getValue($path, $scopeType = 'default', $scopeCode = null);\n    public function isSetFlag($path, $scopeType = 'default', $scopeCode = null);\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-payment/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-payment/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Payment', __DIR__);\n",
    ),
    (PAYMENT_SYSTEM_PATH, PAYMENT_SYSTEM),
    (CARD_PATH, CARD),
    (PAYMENT_CONFIG_PATH, PAYMENT_CONFIG),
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

/// The file `uri` is, relative to the store, with `/` separators.
fn relative(dir: &tempfile::TempDir, uri: &Uri) -> String {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = dunce::canonicalize(uri.to_file_path().unwrap()).unwrap();
    path.strip_prefix(&root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn line_of(content: &str, needle: &str) -> u32 {
    position_in(content, needle, 0).line
}

/// The files and lines of what go-to-definition finds a few bytes into
/// the first string `needle` holds in the file at `path`, sorted.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
) -> Vec<(String, u32)> {
    let offset = needle.find('\'').map_or(0, |quote| quote + 3);
    let found = definitions_at(
        backend,
        &uri_for(dir, path),
        position_in(content, needle, offset),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn a_read_path_goes_to_its_admin_field_and_its_defaults() {
    let (backend, dir) = store(&[(SETTINGS_PATH, SETTINGS)]).await;
    let found = definitions(
        &backend,
        &dir,
        SETTINGS_PATH,
        SETTINGS,
        "getValue('acme_shop/checkout/limit'",
    )
    .await;
    assert_eq!(
        found,
        vec![
            (SYSTEM_PATH.to_string(), line_of(SYSTEM, "id=\"limit\"")),
            (CONFIG_PATH.to_string(), line_of(CONFIG, "<limit>")),
            (
                PAYMENT_CONFIG_PATH.to_string(),
                line_of(PAYMENT_CONFIG, "<limit>")
            ),
        ]
    );
}

#[tokio::test]
async fn a_constant_that_holds_a_path_goes_to_its_declarations() {
    let (backend, dir) = store(&[(SETTINGS_PATH, SETTINGS)]).await;
    let found = definitions(
        &backend,
        &dir,
        SETTINGS_PATH,
        SETTINGS,
        "'acme_shop/checkout/limit';\n    public const LABEL",
    )
    .await;
    assert!(
        found.contains(&(SYSTEM_PATH.to_string(), line_of(SYSTEM, "id=\"limit\""))),
        "{found:?}"
    );

    // A constant not named for a path holds a string, not a path.
    let found = definitions(
        &backend,
        &dir,
        SETTINGS_PATH,
        SETTINGS,
        "LABEL = 'acme_shop",
    )
    .await;
    assert!(
        found.iter().all(|(path, _)| !path.ends_with(".xml")),
        "{found:?}"
    );
}

#[tokio::test]
async fn a_path_an_included_file_declares_goes_to_that_file() {
    let (backend, dir) = store(&[(SETTINGS_PATH, SETTINGS)]).await;
    let found = definitions(
        &backend,
        &dir,
        SETTINGS_PATH,
        SETTINGS,
        "getValue('payment/card/active'",
    )
    .await;
    assert_eq!(
        found,
        vec![
            (CARD_PATH.to_string(), line_of(CARD, "id=\"active\"")),
            (
                PAYMENT_CONFIG_PATH.to_string(),
                line_of(PAYMENT_CONFIG, "<active>")
            ),
        ]
    );
}

#[tokio::test]
async fn references_list_the_reads_the_constants_and_the_declarations() {
    let (backend, dir) = store(&[(SYSTEM_PATH, SYSTEM)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, SYSTEM_PATH),
        position_in(SYSTEM, "\"limit\"", 2),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();

    // The call on a class that is no scope configuration reads no path,
    // and neither does a constant not named for one.
    assert_eq!(
        found,
        vec![
            (
                SETTINGS_PATH.to_string(),
                line_of(SETTINGS, "XML_PATH_LIMIT")
            ),
            (
                SETTINGS_PATH.to_string(),
                line_of(SETTINGS, "getValue('acme_shop/checkout/limit'")
            ),
            (SYSTEM_PATH.to_string(), line_of(SYSTEM, "id=\"limit\"")),
            (CONFIG_PATH.to_string(), line_of(CONFIG, "<limit>")),
            (
                PAYMENT_CONFIG_PATH.to_string(),
                line_of(PAYMENT_CONFIG, "<limit>")
            ),
        ]
    );
}

#[tokio::test]
async fn get_value_completes_the_declared_paths() {
    let source = SETTINGS.replace(
        "getValue('acme_shop/checkout/set_elsewhere')",
        "getValue('pay')",
    );
    let (backend, dir) = store(&[(SETTINGS_PATH, &source)]).await;
    let uri = uri_for(&dir, SETTINGS_PATH);
    let at = position_in(&source, "getValue('pay')", "getValue('pay".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        labels.contains(&"payment/card/active".to_string()),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"payment/card/title".to_string()),
        "{labels:?}"
    );

    // Not on a class that is no scope configuration.
    let source = SETTINGS.replace(
        "$this->other->getValue('acme_shop/checkout/limit')",
        "$this->other->getValue('pay')",
    );
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(&source, "getValue('pay')", "getValue('pay".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        !labels.contains(&"payment/card/active".to_string()),
        "{labels:?}"
    );
}

#[tokio::test]
async fn a_path_constant_completes_the_declared_paths() {
    let source = SETTINGS.replace(
        "XML_PATH_LIMIT = 'acme_shop/checkout/limit'",
        "XML_PATH_LIMIT = 'acme'",
    );
    let (backend, dir) = store(&[(SETTINGS_PATH, &source)]).await;
    let uri = uri_for(&dir, SETTINGS_PATH);
    let at = position_in(&source, "= 'acme'", "= 'acme".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        labels.contains(&"acme_shop/checkout/limit".to_string()),
        "{labels:?}"
    );

    let at = position_in(&source, "LABEL = 'acme", "LABEL = 'acme".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        !labels.contains(&"acme_shop/checkout/enabled".to_string()),
        "{labels:?}"
    );
}

#[tokio::test]
async fn hover_shows_the_field_label_and_the_default() {
    let (backend, dir) = store(&[(SETTINGS_PATH, SETTINGS)]).await;
    let uri = uri_for(&dir, SETTINGS_PATH);
    let at = position_in(SETTINGS, "getValue('acme_shop/checkout/limit'", 12);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    // The default of the module loaded last wins.
    assert!(
        hover.contains("Admin field: Acme Shop › Checkout › Order limit\n\nDefault: `10`"),
        "{hover}"
    );

    // A module that adds a field to another's section takes its labels.
    let at = position_in(SETTINGS, "checkout/extra", 0);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("Admin field: Acme Shop › Checkout › Extra"),
        "{hover}"
    );

    let at = position_in(SETTINGS, "set_elsewhere", 0);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("No admin field or default declares it"),
        "{hover}"
    );
}

#[tokio::test]
async fn a_path_nothing_declares_is_not_reported() {
    let (backend, dir) = store(&[(SETTINGS_PATH, SETTINGS)]).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, SETTINGS_PATH).as_str(), SETTINGS, &mut out);
    let messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages
            .iter()
            .all(|message| !message.contains("set_elsewhere")),
        "{messages:?}"
    );
}

#[tokio::test]
async fn an_included_file_reads_its_fields_where_it_is_included() {
    let (backend, dir) = store(&[(CARD_PATH, CARD)]).await;
    let uri = uri_for(&dir, CARD_PATH);
    let at = position_in(CARD, "\"active\"", 2);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("Admin field: Payment Methods › Card › Enabled\n\nDefault: `0`"),
        "{hover}"
    );
}

/// The labels and details completion offers at the end of `needle`, written
/// in place of `from` in the file at `path` holding `content`.
async fn structure_items(
    path: &str,
    content: &str,
    from: &str,
    needle: &str,
    back: usize,
) -> Vec<(String, Option<String>)> {
    let source = content.replacen(from, needle, 1);
    let (backend, dir) = store(&[(path, &source)]).await;
    let uri = uri_for(&dir, path);
    let at = position_in(
        &source,
        &source[content.find(from).unwrap()..],
        needle.len() - back,
    );
    crate::common::response_items(
        completion_response(&backend, &uri, at.line, at.character, None).await,
    )
    .unwrap_or_default()
    .into_iter()
    .map(|item| (item.label, item.detail))
    .collect()
}

fn item(label: &str, detail: &str) -> (String, Option<String>) {
    (label.to_string(), Some(detail.to_string()))
}

#[tokio::test]
async fn a_system_xml_completes_the_sections_groups_and_fields_at_its_depth() {
    assert_eq!(
        structure_items(
            SYSTEM_PATH,
            SYSTEM,
            "<system>",
            "<system><section id=\"\"/>",
            3
        )
        .await,
        vec![
            item("acme_shop", "Acme Shop"),
            item("payment", "Payment Methods")
        ]
    );
    assert_eq!(
        structure_items(
            SYSTEM_PATH,
            SYSTEM,
            "<label>Acme Shop</label>",
            "<label>Acme Shop</label><group id=\"\"/>",
            3
        )
        .await,
        vec![item("checkout", "Checkout")]
    );
    assert_eq!(
        structure_items(
            SYSTEM_PATH,
            SYSTEM,
            "<field id=\"limit\" type=\"text\">",
            "<field id=\"e\" type=\"text\">",
            15,
        )
        .await,
        vec![item("enabled", "Enabled"), item("extra", "Extra")]
    );
    // A file a `system.xml` includes is read where it is included.
    assert_eq!(
        structure_items(
            CARD_PATH,
            CARD,
            "<label>Card</label>",
            "<label>Card</label><field id=\"\"/>",
            3
        )
        .await,
        vec![item("active", "Enabled")]
    );
}

#[tokio::test]
async fn a_config_xml_default_completes_the_path_one_element_at_a_time() {
    assert_eq!(
        structure_items(CONFIG_PATH, CONFIG, "<default>", "<default><", 0).await,
        vec![
            item("acme_shop", "Acme Shop"),
            item("payment", "Payment Methods")
        ]
    );
    assert_eq!(
        structure_items(CONFIG_PATH, CONFIG, "<limit>", "<e", 0).await,
        vec![item("enabled", "Enabled"), item("extra", "Extra")]
    );
    // Not outside `<default>`.
    assert_eq!(
        structure_items(CONFIG_PATH, CONFIG, "<default>", "<acme<default>", 8).await,
        Vec::new()
    );
}

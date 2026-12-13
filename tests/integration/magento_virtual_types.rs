//! A Magento virtual type wherever it is named: the `di.xml` files, PHP's
//! `::class`, and the strings the object manager's `get()` and `create()`
//! are given.  Find References lists them all, and a rename of one the
//! project declares renames them together.

use crate::common::{
    completion_response, edits_for_uri, hover_text_at, initialize_with_options, open_document,
    prepare_rename, rename, rename_result, response_labels,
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

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <virtualType name="Acme\Shop\Model\Logger" type="Acme\Shop\Model\BaseLogger"/>
    <virtualType name="acmeAuditLogger" type="Acme\Shop\Model\Logger"/>
    <type name="Acme\Shop\Model\CartRepository">
        <arguments>
            <argument name="logger" xsi:type="object">acmeAuditLogger</argument>
            <argument name="base" xsi:type="object">Acme\Shop\Model\Logger</argument>
            <argument name="sales" xsi:type="object">salesLogger</argument>
        </arguments>
    </type>
</config>
"#;

const SALES_DI_PATH: &str = "vendor/magento/module-sales/etc/di.xml";

const SALES_DI: &str = r#"<?xml version="1.0"?>
<config>
    <virtualType name="salesLogger" type="Acme\Shop\Model\BaseLogger"/>
</config>
"#;

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

const CONSUMER: &str = r#"<?php
namespace Acme\Shop\Model;

use Magento\Framework\ObjectManagerInterface;

final class Checkout {
    public function run(ObjectManagerInterface $om): void {
        $om->get('acmeAuditLogger')->info('x');
        $om->create('\Acme\Shop\Model\Logger')->info('x');
        $om->get(Logger::class)->info('x');
        $om->get('salesLogger')->info('x');
        $om->create('Acme\Shop\Model\BaseLogger')->info('x');
        $om->get(BaseLogger::class)->info('x');
    }
}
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
    (DI_PATH, DI),
    (CONSUMER_PATH, CONSUMER),
    (
        "app/code/Acme/Shop/Model/BaseLogger.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass BaseLogger {\n    public function info(string $message): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/CartRepository.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass CartRepository {\n    public function __construct(BaseLogger $logger, BaseLogger $base, BaseLogger $sales) {}\n}\n",
    ),
    (
        "lib/Magento/Framework/ObjectManagerInterface.php",
        "<?php\nnamespace Magento\\Framework;\ninterface ObjectManagerInterface {\n    /**\n     * @param string $type\n     * @param array $arguments\n     * @return mixed\n     */\n    public function create($type, array $arguments = []);\n    /**\n     * @param string $type\n     * @return mixed\n     */\n    public function get($type);\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-sales/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-sales/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Sales', __DIR__);\n",
    ),
    (SALES_DI_PATH, SALES_DI),
];

/// A store holding the module and a core module in `vendor/`, with `open`
/// also written and open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES.iter().chain(open) {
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

/// What a search found, as the file relative to the store and the line.
fn found_in(dir: &tempfile::TempDir, found: &[(Uri, u32)]) -> Vec<(String, u32)> {
    let root = dunce::canonicalize(dir.path()).unwrap();
    found
        .iter()
        .map(|(uri, line)| {
            let path = dunce::canonicalize(uri.to_file_path().unwrap()).unwrap();
            let relative = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (relative, *line)
        })
        .collect()
}

/// The line `needle` is on in `content`.
fn line_of(content: &str, needle: &str) -> u32 {
    position_in(content, needle, 0).line
}

/// The text each edit of `edits` writes, and where in `content` it starts.
fn written(content: &str, edits: &[TextEdit]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = edits
        .iter()
        .map(|edit| {
            let line = content.lines().nth(edit.range.start.line as usize).unwrap();
            let after = &line[edit.range.start.character as usize..];
            (after.to_string(), edit.new_text.clone())
        })
        .collect();
    out.sort();
    out
}

#[tokio::test]
async fn a_virtual_type_is_referenced_wherever_it_is_named() {
    let (backend, dir) = store(&[(DI_PATH, DI), (CONSUMER_PATH, CONSUMER)]).await;
    let expected = vec![
        (
            CONSUMER_PATH.to_string(),
            line_of(CONSUMER, "'acmeAuditLogger'"),
        ),
        (DI_PATH.to_string(), line_of(DI, "\"acmeAuditLogger\"")),
        (DI_PATH.to_string(), line_of(DI, ">acmeAuditLogger<")),
    ];

    // From its declaration, from an argument, and from the string.
    for (path, content, at) in [
        (DI_PATH, DI, position_in(DI, "\"acmeAuditLogger\"", 3)),
        (DI_PATH, DI, position_in(DI, ">acmeAuditLogger<", 3)),
        (
            CONSUMER_PATH,
            CONSUMER,
            position_in(CONSUMER, "'acmeAuditLogger'", 3),
        ),
    ] {
        let found = references_at(&backend, &uri_for(&dir, path), at).await;
        assert_eq!(found_in(&dir, &found), expected, "from {path}: {content}");
    }

    // A namespaced one is a class name in PHP too, and a string may write
    // it with a leading `\`.
    let found = references_at(
        &backend,
        &uri_for(&dir, CONSUMER_PATH),
        position_in(CONSUMER, "Logger::class", 2),
    )
    .await;
    assert_eq!(
        found_in(&dir, &found),
        vec![
            (CONSUMER_PATH.to_string(), line_of(CONSUMER, "'\\Acme")),
            (
                CONSUMER_PATH.to_string(),
                line_of(CONSUMER, "(Logger::class")
            ),
            (
                DI_PATH.to_string(),
                line_of(DI, "\"Acme\\Shop\\Model\\Logger\"")
            ),
            (
                DI_PATH.to_string(),
                line_of(DI, "type=\"Acme\\Shop\\Model\\Logger\"")
            ),
            (
                DI_PATH.to_string(),
                line_of(DI, ">Acme\\Shop\\Model\\Logger<")
            ),
        ]
    );

    // One a module in `vendor/` declares lists that declaration.
    let found = references_at(
        &backend,
        &uri_for(&dir, CONSUMER_PATH),
        position_in(CONSUMER, "'salesLogger'", 3),
    )
    .await;
    assert_eq!(
        found_in(&dir, &found),
        vec![
            (
                CONSUMER_PATH.to_string(),
                line_of(CONSUMER, "'salesLogger'")
            ),
            (DI_PATH.to_string(), line_of(DI, ">salesLogger<")),
            (SALES_DI_PATH.to_string(), line_of(SALES_DI, "salesLogger")),
        ]
    );
}

#[tokio::test]
async fn a_class_is_referenced_by_the_strings_the_object_manager_is_given() {
    let (backend, dir) = store(&[(CONSUMER_PATH, CONSUMER)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, CONSUMER_PATH),
        position_in(CONSUMER, "BaseLogger::class", 2),
    )
    .await;
    let found = found_in(&dir, &found);
    for line in [
        line_of(CONSUMER, "'Acme\\Shop\\Model\\BaseLogger'"),
        line_of(CONSUMER, "(BaseLogger::class"),
    ] {
        assert!(
            found.contains(&(CONSUMER_PATH.to_string(), line)),
            "{found:?}"
        );
    }
}

#[tokio::test]
async fn the_object_manager_string_goes_to_the_virtual_type() {
    let (backend, dir) = store(&[(CONSUMER_PATH, CONSUMER)]).await;
    let uri = uri_for(&dir, CONSUMER_PATH);

    let at = position_in(CONSUMER, "'acmeAuditLogger'", 3);
    let found: Vec<(Uri, u32)> = definitions_at(&backend, &uri, at)
        .await
        .into_iter()
        .map(|location| (location.uri, location.range.start.line))
        .collect();
    assert_eq!(
        found_in(&dir, &found),
        vec![(DI_PATH.to_string(), line_of(DI, "\"acmeAuditLogger\""))]
    );
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap_or_default();
    assert!(hover.contains("Acme\\Shop\\Model\\BaseLogger"), "{hover}");

    // A class is its declaration.
    let at = position_in(CONSUMER, "'Acme\\Shop\\Model\\BaseLogger'", 18);
    let found: Vec<(Uri, u32)> = definitions_at(&backend, &uri, at)
        .await
        .into_iter()
        .map(|location| (location.uri, location.range.start.line))
        .collect();
    assert_eq!(
        found_in(&dir, &found),
        vec![("app/code/Acme/Shop/Model/BaseLogger.php".to_string(), 2)]
    );
}

#[tokio::test]
async fn the_object_manager_string_completes_the_virtual_types() {
    let typing = CONSUMER.replace("get('salesLogger')", "get('acme')");
    let (backend, dir) = store(&[(CONSUMER_PATH, &typing)]).await;
    let at = position_in(&typing, "get('acme')", 9);
    let labels = response_labels(
        completion_response(
            &backend,
            &uri_for(&dir, CONSUMER_PATH),
            at.line,
            at.character,
            None,
        )
        .await,
    );
    assert!(
        labels.iter().any(|label| label == "acmeAuditLogger"),
        "{labels:?}"
    );
}

#[tokio::test]
async fn renaming_a_virtual_type_renames_every_place_it_is_named() {
    let (backend, dir) = store(&[(DI_PATH, DI), (CONSUMER_PATH, CONSUMER)]).await;
    let di = uri_for(&dir, DI_PATH);
    let consumer = uri_for(&dir, CONSUMER_PATH);

    // From the string as from the XML.
    for (uri, at) in [
        (&di, position_in(DI, ">acmeAuditLogger<", 3)),
        (&consumer, position_in(CONSUMER, "'acmeAuditLogger'", 3)),
    ] {
        let Some(PrepareRenameResult::PrepareRenamePlaceholder(prepared)) =
            prepare_rename(&backend, uri, at.line, at.character).await
        else {
            panic!("a rename of the virtual type");
        };
        assert_eq!(prepared.placeholder, "acmeAuditLogger");

        let edit = rename(&backend, uri, at.line, at.character, "acmeAudit")
            .await
            .expect("a rename");
        assert_eq!(
            written(DI, &edits_for_uri(&edit, &di)),
            vec![
                (
                    "acmeAuditLogger\" type=\"Acme\\Shop\\Model\\Logger\"/>".to_string(),
                    "acmeAudit".to_string()
                ),
                (
                    "acmeAuditLogger</argument>".to_string(),
                    "acmeAudit".to_string()
                ),
            ]
        );
        assert_eq!(
            written(CONSUMER, &edits_for_uri(&edit, &consumer)),
            vec![(
                "acmeAuditLogger')->info('x');".to_string(),
                "acmeAudit".to_string()
            )]
        );
    }

    // A namespaced one by the part after its last `\`, from a string written
    // with a leading `\`.
    let at = position_in(CONSUMER, "'\\Acme\\Shop\\Model\\Logger'", 18);
    let Some(PrepareRenameResult::PrepareRenamePlaceholder(prepared)) =
        prepare_rename(&backend, &consumer, at.line, at.character).await
    else {
        panic!("a rename of the virtual type");
    };
    assert_eq!(prepared.placeholder, "Logger");
    let edit = rename(&backend, &consumer, at.line, at.character, "ShopLogger")
        .await
        .expect("a rename");
    assert_eq!(
        written(CONSUMER, &edits_for_uri(&edit, &consumer)),
        vec![
            ("Logger')->info('x');".to_string(), "ShopLogger".to_string()),
            (
                "Logger::class)->info('x');".to_string(),
                "ShopLogger".to_string()
            ),
        ]
    );
    let in_di: Vec<String> = edits_for_uri(&edit, &di)
        .iter()
        .map(|edit| edit.new_text.replace("Acme\\Shop\\Model\\", ""))
        .collect();
    assert_eq!(in_di, vec!["ShopLogger"; 3], "{edit:?}");
}

#[tokio::test]
async fn a_virtual_type_a_package_declares_or_another_name_has_is_not_renamed() {
    let (backend, dir) = store(&[(DI_PATH, DI), (CONSUMER_PATH, CONSUMER)]).await;
    let consumer = uri_for(&dir, CONSUMER_PATH);

    let at = position_in(CONSUMER, "'salesLogger'", 3);
    assert!(
        prepare_rename(&backend, &consumer, at.line, at.character)
            .await
            .is_none()
    );

    let at = position_in(CONSUMER, "'acmeAuditLogger'", 3);
    let refusal = rename_result(&backend, &consumer, at.line, at.character, "salesLogger")
        .await
        .expect_err("a refusal");
    assert!(
        refusal.contains("already a class or a virtual type"),
        "{refusal}"
    );
    let refusal = rename_result(&backend, &consumer, at.line, at.character, "acme.audit")
        .await
        .expect_err("a refusal");
    assert!(
        refusal.contains("not a valid virtual type name"),
        "{refusal}"
    );
}

const FACTORY_PATH: &str = "app/code/Acme/Shop/Model/LoggerFactory.php";

const FACTORY: &str = r#"<?php
namespace Acme\Shop\Model;

use Magento\Framework\ObjectManagerInterface;

final class LoggerFactory {
    public function make(ObjectManagerInterface $om): BaseLogger {
        return $om->create("\\Acme\\Shop\\Model\\BaseLogger");
    }
}
"#;

const BASE_LOGGER_PATH: &str = "app/code/Acme/Shop/Model/BaseLogger.php";

#[tokio::test]
async fn renaming_or_moving_a_class_edits_the_object_manager_strings() {
    let base_logger = FILES
        .iter()
        .find(|(path, _)| *path == BASE_LOGGER_PATH)
        .unwrap()
        .1;
    let (backend, dir) = store(&[
        (CONSUMER_PATH, CONSUMER),
        (FACTORY_PATH, FACTORY),
        (BASE_LOGGER_PATH, base_logger),
    ])
    .await;
    let consumer = uri_for(&dir, CONSUMER_PATH);
    let factory = uri_for(&dir, FACTORY_PATH);
    let declaration = uri_for(&dir, BASE_LOGGER_PATH);
    let at = position_in(base_logger, "BaseLogger {", 0);

    // A rename replaces the part after the last `\`, as it is written.
    let edit = rename(&backend, &declaration, at.line, at.character, "RootLogger")
        .await
        .expect("a rename");
    assert!(
        written(CONSUMER, &edits_for_uri(&edit, &consumer)).contains(&(
            "BaseLogger')->info('x');".to_string(),
            "RootLogger".to_string()
        )),
        "{edit:?}"
    );
    assert!(
        written(FACTORY, &edits_for_uri(&edit, &factory))
            .contains(&("BaseLogger\");".to_string(), "RootLogger".to_string())),
        "{edit:?}"
    );

    // A move writes the whole name, in each string's own escaping.
    let edit = rename(
        &backend,
        &declaration,
        at.line,
        at.character,
        "Acme\\Shop\\Logging\\BaseLogger",
    )
    .await
    .expect("a move");
    assert!(
        written(CONSUMER, &edits_for_uri(&edit, &consumer)).contains(&(
            "Acme\\Shop\\Model\\BaseLogger')->info('x');".to_string(),
            "Acme\\Shop\\Logging\\BaseLogger".to_string()
        )),
        "{edit:?}"
    );
    assert!(
        written(FACTORY, &edits_for_uri(&edit, &factory)).contains(&(
            "Acme\\\\Shop\\\\Model\\\\BaseLogger\");".to_string(),
            "Acme\\\\Shop\\\\Logging\\\\BaseLogger".to_string()
        )),
        "{edit:?}"
    );
}

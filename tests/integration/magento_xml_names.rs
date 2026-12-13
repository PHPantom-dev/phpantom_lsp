//! The methods and classes Magento's XML names: a method named beside its
//! class navigates, shows up in Find References, and renames, a virtual
//! type's included; a GraphQL schema's resolver classes navigate and rename
//! with their backslashes doubled; a class in the namespace of a module
//! the project has that is not there is reported, and so is a method named
//! beside its class that Magento cannot call; the method attribute
//! completes the class's public methods; and every place a class is named
//! completes the classes and namespaces below what is typed.  The other
//! files of `etc`, whose formats are not read, do the same for each value
//! that is a class name with a module's namespace.

use crate::common::{
    completion_response, initialize_with_options, message_text, open_document, rename,
    response_items, response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const CRONTAB_PATH: &str = "app/code/Acme/Shop/etc/crontab.xml";

const CRONTAB: &str = r#"<?xml version="1.0"?>
<config>
    <group id="default">
        <job name="acme_cleanup" instance="Acme\Shop\Cron\Cleanup" method="execute">
            <schedule>0 * * * *</schedule>
        </job>
        <job name="acme_purge" instance="acmePurge" method="run"/>
        <job name="acme_missing" instance="Acme\Shop\Cron\Missing" method="execute"/>
        <job name="acme_elsewhere" instance="Other\Package\Cron\Missing" method="execute"/>
        <job name="acme_generated" instance="Acme\Shop\Cron\CleanupFactory" method="create"/>
        <job name="acme_virtual" instance="Acme\Shop\Cron\VirtualPurge" method="run"/>
    </group>
</config>
"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config>
    <virtualType name="acmePurge" type="Acme\Shop\Cron\Purge"/>
    <virtualType name="Acme\Shop\Cron\VirtualPurge" type="Acme\Shop\Cron\Purge"/>
</config>
"#;

const WEBAPI_PATH: &str = "app/code/Acme/Shop/etc/webapi.xml";

const WEBAPI: &str = r#"<?xml version="1.0"?>
<routes>
    <route url="/V1/acme/carts/:cartId" method="GET">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="getById"/>
    </route>
</routes>
"#;

const SCHEMA_PATH: &str = "app/code/Acme/Shop/etc/schema.graphqls";

const SCHEMA: &str = r#"type Query {
    acmeCart(id: Int!): AcmeCart @resolver(class: "\\Acme\\Shop\\Model\\Resolver\\Cart") @doc(description: "A cart")
    acmeGone: AcmeCart @resolver(class: "Acme\\Shop\\Model\\Resolver\\Gone")
}
"#;

const CLEANUP_PATH: &str = "app/code/Acme/Shop/Cron/Cleanup.php";

const CLEANUP: &str = r#"<?php
namespace Acme\Shop\Cron;

class Cleanup
{
    public function execute(): void {}

    public function executeAll(): void {}

    protected function prepare(): void {}

    public function __construct() {}
}
"#;

const PURGE_PATH: &str = "app/code/Acme/Shop/Cron/Purge.php";

const PURGE: &str = r#"<?php
namespace Acme\Shop\Cron;

class Purge
{
    public function run(): void {}
}
"#;

const MAGIC_PATH: &str = "app/code/Acme/Shop/Cron/Magic.php";

const MAGIC: &str = r#"<?php
namespace Acme\Shop\Cron;

class Magic
{
    public function __call(string $name, array $arguments) {}
}
"#;

const RESOLVER_PATH: &str = "app/code/Acme/Shop/Model/Resolver/Cart.php";

const RESOLVER: &str = r#"<?php
namespace Acme\Shop\Model\Resolver;

class Cart {}
"#;

const INDEXER_PATH: &str = "app/code/Acme/Shop/etc/indexer.xml";

const INDEXER: &str = r#"<?xml version="1.0"?>
<config>
    <indexer id="acme_cart" view_id="acme_cart" class="Acme\Shop\Model\Indexer\Cart">
        <title translate="true">Acme carts</title>
        <fieldset name="cart" source="Acme\Shop\Model\Indexer\Missing"/>
        <saveHandler class="Acme\Shop\Model"/>
    </indexer>
</config>
"#;

const CONFIG_PATH: &str = "app/code/Acme/Shop/etc/config.xml";

const CONFIG: &str = r#"<?xml version="1.0"?>
<config>
    <default>
        <payment>
            <acme_free>
                <model>Acme\Shop\Model\Indexer\Cart</model>
            </acme_free>
        </payment>
    </default>
</config>
"#;

const INDEXER_CLASS_PATH: &str = "app/code/Acme/Shop/Model/Indexer/Cart.php";

const INDEXER_CLASS: &str = r#"<?php
namespace Acme\Shop\Model\Indexer;

class Cart {}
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
    (CRONTAB_PATH, CRONTAB),
    (DI_PATH, DI),
    (WEBAPI_PATH, WEBAPI),
    (SCHEMA_PATH, SCHEMA),
    (CLEANUP_PATH, CLEANUP),
    (PURGE_PATH, PURGE),
    (MAGIC_PATH, MAGIC),
    (RESOLVER_PATH, RESOLVER),
    (INDEXER_PATH, INDEXER),
    (CONFIG_PATH, CONFIG),
    (INDEXER_CLASS_PATH, INDEXER_CLASS),
    (
        "app/code/Acme/Shop/Api/CartRepositoryInterface.php",
        "<?php\nnamespace Acme\\Shop\\Api;\ninterface CartRepositoryInterface {\n    public function getById(int $cartId);\n}\n",
    ),
];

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
        let language = if path.ends_with(".php") { "php" } else { "xml" };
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

async fn definition(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    at: Position,
) -> Vec<(String, u32)> {
    definitions_at(backend, &uri_for(dir, path), at)
        .await
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect()
}

async fn references(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    at: Position,
) -> Vec<(String, u32)> {
    let mut found: Vec<(String, u32)> = references_at(backend, &uri_for(dir, path), at)
        .await
        .iter()
        .map(|(uri, line)| (relative(dir, uri), *line))
        .collect();
    found.sort();
    found
}

/// The edits `edit` makes, as each file's new texts, sorted.
fn edits(dir: &tempfile::TempDir, edit: &WorkspaceEdit) -> Vec<(String, u32, String)> {
    let mut out: Vec<(String, u32, String)> = edit
        .changes
        .as_ref()
        .expect("changes")
        .iter()
        .flat_map(|(uri, edits)| {
            edits.iter().map(|edit| {
                (
                    relative(dir, uri),
                    edit.range.start.line,
                    edit.new_text.clone(),
                )
            })
        })
        .collect();
    out.sort();
    out
}

#[tokio::test]
async fn a_method_beside_its_class_goes_to_the_method() {
    let (backend, dir) = store(&[(CRONTAB_PATH, CRONTAB), (WEBAPI_PATH, WEBAPI)]).await;
    assert_eq!(
        definition(
            &backend,
            &dir,
            CRONTAB_PATH,
            position_in(CRONTAB, "\"execute\"", 3)
        )
        .await,
        vec![(
            CLEANUP_PATH.to_string(),
            line_of(CLEANUP, "function execute")
        )]
    );
    assert_eq!(
        definition(
            &backend,
            &dir,
            WEBAPI_PATH,
            position_in(WEBAPI, "getById", 3)
        )
        .await,
        vec![(
            "app/code/Acme/Shop/Api/CartRepositoryInterface.php".to_string(),
            3
        )]
    );
}

#[tokio::test]
async fn a_method_of_a_virtual_type_goes_to_the_method_of_its_class() {
    let (backend, dir) = store(&[(CRONTAB_PATH, CRONTAB)]).await;
    assert_eq!(
        definition(
            &backend,
            &dir,
            CRONTAB_PATH,
            position_in(CRONTAB, "\"run\"", 2)
        )
        .await,
        vec![(PURGE_PATH.to_string(), line_of(PURGE, "function run"))]
    );
}

#[tokio::test]
async fn references_to_a_method_include_the_xml_that_names_it() {
    let (backend, dir) = store(&[(CLEANUP_PATH, CLEANUP), (PURGE_PATH, PURGE)]).await;
    assert_eq!(
        references(
            &backend,
            &dir,
            CLEANUP_PATH,
            position_in(CLEANUP, "execute", 2)
        )
        .await,
        vec![
            (
                CLEANUP_PATH.to_string(),
                line_of(CLEANUP, "function execute")
            ),
            (CRONTAB_PATH.to_string(), line_of(CRONTAB, "acme_cleanup")),
        ]
    );
    // Both virtual types are of `Purge`.
    assert_eq!(
        references(&backend, &dir, PURGE_PATH, position_in(PURGE, "run", 1)).await,
        vec![
            (PURGE_PATH.to_string(), line_of(PURGE, "function run")),
            (CRONTAB_PATH.to_string(), line_of(CRONTAB, "acme_purge")),
            (CRONTAB_PATH.to_string(), line_of(CRONTAB, "acme_virtual")),
        ]
    );
}

#[tokio::test]
async fn renaming_a_method_renames_it_in_the_xml_from_either_side() {
    let (backend, dir) = store(&[(CLEANUP_PATH, CLEANUP), (CRONTAB_PATH, CRONTAB)]).await;
    let expected = vec![
        (
            CRONTAB_PATH.to_string(),
            line_of(CRONTAB, "acme_cleanup"),
            "clean".to_string(),
        ),
        (
            CLEANUP_PATH.to_string(),
            line_of(CLEANUP, "function execute"),
            "clean".to_string(),
        ),
    ];
    let mut expected_sorted = expected.clone();
    expected_sorted.sort();

    let at = position_in(CLEANUP, "execute", 2);
    let edit = rename(
        &backend,
        &uri_for(&dir, CLEANUP_PATH),
        at.line,
        at.character,
        "clean",
    )
    .await
    .expect("an edit");
    assert_eq!(edits(&dir, &edit), expected_sorted);

    let at = position_in(CRONTAB, "\"execute\"", 3);
    let uri = uri_for(&dir, CRONTAB_PATH);
    assert!(
        crate::common::prepare_rename(&backend, &uri, at.line, at.character)
            .await
            .is_some()
    );
    let edit = rename(&backend, &uri, at.line, at.character, "clean")
        .await
        .expect("an edit");
    assert_eq!(edits(&dir, &edit), expected_sorted);
}

#[tokio::test]
async fn a_graphql_resolver_navigates_and_renames_with_doubled_backslashes() {
    let (backend, dir) = store(&[(SCHEMA_PATH, SCHEMA), (RESOLVER_PATH, RESOLVER)]).await;
    assert_eq!(
        definition(
            &backend,
            &dir,
            SCHEMA_PATH,
            position_in(SCHEMA, "Resolver\\\\Cart", 11)
        )
        .await,
        vec![(RESOLVER_PATH.to_string(), line_of(RESOLVER, "class Cart"))]
    );

    let at = position_in(RESOLVER, "class Cart", 7);
    let edit = rename(
        &backend,
        &uri_for(&dir, RESOLVER_PATH),
        at.line,
        at.character,
        "Basket",
    )
    .await
    .expect("an edit");
    let schema_edits: Vec<String> = edits(&dir, &edit)
        .into_iter()
        .filter(|(path, _, _)| path == SCHEMA_PATH)
        .map(|(_, _, text)| text)
        .collect();
    assert_eq!(
        schema_edits,
        vec!["\\\\Acme\\\\Shop\\\\Model\\\\Resolver\\\\Basket".to_string()]
    );
}

fn unknown_classes(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(dir, path).as_str(), content, &mut out);
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(code)) if code == "unknown_class"))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_class_of_a_module_the_project_has_that_is_not_there_is_reported() {
    let (backend, dir) = store(&[(CRONTAB_PATH, CRONTAB), (SCHEMA_PATH, SCHEMA)]).await;
    // Not one of another package, one Magento generates, or a virtual type.
    assert_eq!(
        unknown_classes(&backend, &dir, CRONTAB_PATH, CRONTAB),
        vec![(
            line_of(CRONTAB, "acme_missing"),
            "Class Acme\\Shop\\Cron\\Missing not found".to_string()
        )]
    );
    assert_eq!(
        unknown_classes(&backend, &dir, SCHEMA_PATH, SCHEMA),
        vec![(
            line_of(SCHEMA, "acmeGone"),
            "Class Acme\\Shop\\Model\\Resolver\\Gone not found".to_string()
        )]
    );
}

fn unknown_members(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(dir, path).as_str(), content, &mut out);
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(code)) if code == "unknown_member"))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_method_magento_cannot_call_is_reported() {
    let crontab = r#"<?xml version="1.0"?>
<config>
    <group id="default">
        <job name="acme_typo" instance="Acme\Shop\Cron\Cleanup" method="exceute"/>
        <job name="acme_case" instance="\Acme\Shop\Cron\Cleanup" method="EXECUTE"/>
        <job name="acme_hidden" instance="Acme\Shop\Cron\Cleanup" method="prepare"/>
        <job name="acme_virtual" instance="acmePurge" method="purge"/>
        <job name="acme_magic" instance="Acme\Shop\Cron\Magic" method="anything"/>
        <job name="acme_generated" instance="Acme\Shop\Cron\CleanupFactory" method="create"/>
        <job name="acme_missing" instance="Acme\Shop\Cron\Missing" method="execute"/>
    </group>
</config>
"#;
    let (backend, dir) = store(&[(CRONTAB_PATH, crontab)]).await;
    // A class that is not there is reported as a class, not for its method.
    assert_eq!(
        unknown_members(&backend, &dir, CRONTAB_PATH, crontab),
        vec![
            (
                line_of(crontab, "acme_typo"),
                "Method Acme\\Shop\\Cron\\Cleanup::exceute() not found".to_string()
            ),
            (
                line_of(crontab, "acme_hidden"),
                "Method Acme\\Shop\\Cron\\Cleanup::prepare() is protected, so Magento cannot call it"
                    .to_string()
            ),
            (
                line_of(crontab, "acme_virtual"),
                "Method Acme\\Shop\\Cron\\Purge::purge() not found".to_string()
            ),
        ]
    );

    // A web API route's method is read by reflection, so `__call` does not
    // answer for it.
    let webapi = r#"<?xml version="1.0"?>
<routes>
    <route url="/V1/acme/carts/:cartId" method="GET">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="getByID"/>
    </route>
    <route url="/V1/acme/carts" method="GET">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="getList"/>
    </route>
    <route url="/V1/acme/magic" method="GET">
        <service class="Acme\Shop\Cron\Magic" method="anything"/>
    </route>
</routes>
"#;
    assert_eq!(
        unknown_members(&backend, &dir, WEBAPI_PATH, webapi),
        vec![
            (
                line_of(webapi, "getList"),
                "Method Acme\\Shop\\Api\\CartRepositoryInterface::getList() not found".to_string()
            ),
            (
                line_of(webapi, "\"anything\""),
                "Method Acme\\Shop\\Cron\\Magic::anything() not found".to_string()
            ),
        ]
    );
    assert!(unknown_members(&backend, &dir, CRONTAB_PATH, CRONTAB).is_empty());
}

#[tokio::test]
async fn the_method_attribute_completes_the_public_methods_of_the_class() {
    let (backend, dir) = store(&[]).await;
    let uri = uri_for(&dir, CRONTAB_PATH);
    // `|` marks the cursor.
    for (written, typed, expected) in [
        (
            "method=\"execute\">",
            "method=\"exe|\">",
            vec!["execute", "executeAll"],
        ),
        ("method=\"run\"/>", "method=\"|\"/>", vec!["run"]),
        // The method written before the class.
        (
            "instance=\"Acme\\Shop\\Cron\\Cleanup\" method=\"execute\">",
            "method=\"exe|\" instance=\"Acme\\Shop\\Cron\\Cleanup\">",
            vec!["execute", "executeAll"],
        ),
    ] {
        let written_now = typed.replace('|', "");
        let source = CRONTAB.replacen(written, &written_now, 1);
        let at = position_in(&source, &written_now, typed.find('|').unwrap());
        open_document(&backend, &uri, "xml", &source).await;
        let labels =
            response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
        assert_eq!(labels, expected, "{typed}");
    }

    let source = WEBAPI.replace("method=\"getById\"", "method=\"get\"");
    let uri = uri_for(&dir, WEBAPI_PATH);
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, "method=\"get\"", "method=\"get".len());
    assert_eq!(
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await),
        vec!["getById"]
    );
    // The route's own method attribute is an HTTP verb, not a method.
    let at = position_in(&source, "method=\"GET\"", "method=\"G".len());
    assert!(
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await)
            .iter()
            .all(|label| label != "getById")
    );
}

/// The completion items at `|` in `typed`, opened as `path`, as each
/// item's label and the text it inserts over the range it replaces.
async fn class_items(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    typed: &str,
) -> Vec<(String, String, String)> {
    let cursor = typed.find('|').unwrap();
    let source = typed.replace('|', "");
    let uri = uri_for(dir, path);
    open_document(backend, &uri, "xml", &source).await;
    let at = position_in(&source, &source[..cursor], cursor);
    let lines: Vec<&str> = source.lines().collect();
    response_items(completion_response(backend, &uri, at.line, at.character, None).await)
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            let Some(CompletionItemTextEdit::TextEdit(edit)) = item.text_edit else {
                panic!("{} has no edit", item.label);
            };
            assert_eq!(edit.range.end, at, "{}", item.label);
            let line = lines[edit.range.start.line as usize];
            let replaced =
                line[edit.range.start.character as usize..at.character as usize].to_string();
            (item.label, replaced, edit.new_text)
        })
        .collect()
}

#[tokio::test]
async fn an_observer_completes_the_classes_below_what_is_typed() {
    let (backend, dir) = store(&[]).await;
    let path = "app/code/Acme/Shop/etc/events.xml";
    let typed = r#"<?xml version="1.0"?>
<config>
    <event name="acme_cart_saved">
        <observer name="acme_cleanup" instance="Acme\Shop\Cron\Cl|"/>
    </event>
</config>
"#;
    let items = class_items(&backend, &dir, path, typed).await;
    assert!(
        items.contains(&(
            "Acme\\Shop\\Cron\\Cleanup".to_string(),
            "Acme\\Shop\\Cron\\Cl".to_string(),
            "Acme\\Shop\\Cron\\Cleanup".to_string()
        )),
        "{items:?}"
    );
    // No virtual types outside a `di.xml`.
    assert!(items.iter().all(|(label, _, _)| label != "acmePurge"));

    // A namespace to drill into.
    let typed = typed.replace("Acme\\Shop\\Cron\\Cl|", "Acme\\Shop\\|");
    let labels: Vec<String> = class_items(&backend, &dir, path, &typed)
        .await
        .into_iter()
        .map(|(label, _, _)| label)
        .collect();
    assert!(
        labels.contains(&"Acme\\Shop\\Cron".to_string()),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Acme\\Shop\\Model".to_string()),
        "{labels:?}"
    );
}

#[tokio::test]
async fn a_cron_job_and_a_source_model_complete_classes() {
    let (backend, dir) = store(&[]).await;
    let typed = CRONTAB.replacen(
        "instance=\"Acme\\Shop\\Cron\\Cleanup\"",
        "instance=\"\\Acme\\Shop\\Cron\\Pu|\"",
        1,
    );
    assert_eq!(
        class_items(&backend, &dir, CRONTAB_PATH, &typed).await,
        vec![(
            "Acme\\Shop\\Cron\\Purge".to_string(),
            "\\Acme\\Shop\\Cron\\Pu".to_string(),
            "\\Acme\\Shop\\Cron\\Purge".to_string()
        )]
    );

    let typed = r#"<?xml version="1.0"?>
<config>
    <system>
        <section id="acme">
            <group id="general">
                <field id="mode">
                    <source_model>Acme\Shop\Cron\Mag|</source_model>
                </field>
            </group>
        </section>
    </system>
</config>
"#;
    let labels: Vec<String> = class_items(
        &backend,
        &dir,
        "app/code/Acme/Shop/etc/adminhtml/system.xml",
        typed,
    )
    .await
    .into_iter()
    .map(|(label, _, _)| label)
    .collect();
    assert_eq!(labels, vec!["Acme\\Shop\\Cron\\Magic".to_string()]);
}

#[tokio::test]
async fn an_xml_site_that_takes_no_class_completes_nothing() {
    let (backend, dir) = store(&[]).await;
    let source = r#"<?xml version="1.0"?>
<config>
    <system>
        <section id="Clea">
        </section>
    </system>
</config>
"#;
    let uri = uri_for(&dir, "app/code/Acme/Shop/etc/adminhtml/system.xml");
    open_document(&backend, &uri, "xml", source).await;
    let at = position_in(source, "id=\"Clea", "id=\"Clea".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(labels.is_empty(), "{labels:?}");
}

#[tokio::test]
async fn a_graphql_resolver_completes_with_doubled_backslashes() {
    let (backend, dir) = store(&[]).await;
    let typed = SCHEMA.replace(
        "\"Acme\\\\Shop\\\\Model\\\\Resolver\\\\Gone\"",
        "\"Acme\\\\Shop\\\\Model\\\\Resolver\\\\Ca|\"",
    );
    assert_ne!(typed, SCHEMA);
    assert_eq!(
        class_items(&backend, &dir, SCHEMA_PATH, &typed).await,
        vec![(
            "Acme\\Shop\\Model\\Resolver\\Cart".to_string(),
            "Acme\\\\Shop\\\\Model\\\\Resolver\\\\Ca".to_string(),
            "Acme\\\\Shop\\\\Model\\\\Resolver\\\\Cart".to_string()
        )]
    );
}

#[tokio::test]
async fn a_di_xml_completes_classes_and_virtual_types_where_it_takes_them() {
    let (backend, dir) = store(&[]).await;
    let typed = DI.replace(
        "<virtualType name=\"acmePurge\" type=\"Acme\\Shop\\Cron\\Purge\"/>",
        "<preference for=\"Acme\\Shop\\Api\\|\" type=\"acmePurge\"/>",
    );
    assert_eq!(
        class_items(&backend, &dir, DI_PATH, &typed).await,
        vec![(
            "Acme\\Shop\\Api\\CartRepositoryInterface".to_string(),
            "Acme\\Shop\\Api\\".to_string(),
            "Acme\\Shop\\Api\\CartRepositoryInterface".to_string()
        )]
    );

    // A plugin's class may be a virtual type; the preference's interface
    // may not.
    let typed = DI.replace(
        "<virtualType name=\"acmePurge\" type=\"Acme\\Shop\\Cron\\Purge\"/>",
        "<type name=\"Acme\\Shop\\Cron\\Cleanup\"><plugin name=\"p\" type=\"acme|\"/></type>\n    <virtualType name=\"acmePurge\" type=\"Acme\\Shop\\Cron\\Purge\"/>",
    );
    let items = class_items(&backend, &dir, DI_PATH, &typed).await;
    assert!(
        items.contains(&(
            "acmePurge".to_string(),
            "acme".to_string(),
            "acmePurge".to_string()
        )),
        "{items:?}"
    );
    assert!(
        items
            .iter()
            .any(|(label, _, _)| label == "Acme\\Shop\\Cron\\Cleanup"),
        "{items:?}"
    );
}

#[tokio::test]
async fn a_service_method_has_a_lens_to_each_route_that_serves_it() {
    let path = "app/code/Acme/Shop/Api/CartRepositoryInterface.php";
    let interface = FILES.iter().find(|(file, _)| *file == path).unwrap().1;
    let (backend, dir) = store(&[(path, interface)]).await;
    let lenses = crate::magento_plugins::lenses_titled(
        &backend,
        &dir,
        path,
        interface,
        "/V1/acme/carts/:cartId",
    );
    assert_eq!(
        lenses,
        vec![(
            line_of(interface, "getById"),
            "GET /V1/acme/carts/:cartId".to_string(),
            vec![(
                WEBAPI_PATH.to_string(),
                line_of(WEBAPI, "/V1/acme/carts/:cartId")
            )]
        )]
    );

    // The interface itself leads to the routes that serve it.
    let lenses =
        crate::magento_plugins::lenses_titled(&backend, &dir, path, interface, "1 web API route");
    assert_eq!(
        lenses,
        vec![(
            line_of(interface, "interface CartRepositoryInterface"),
            "1 web API route".to_string(),
            vec![(
                WEBAPI_PATH.to_string(),
                line_of(WEBAPI, "/V1/acme/carts/:cartId")
            )]
        )]
    );

    // A changed `webapi.xml` is read again.
    let changed = WEBAPI.replace("method=\"GET\"", "method=\"PUT\"");
    open_document(&backend, &uri_for(&dir, WEBAPI_PATH), "xml", &changed).await;
    let lenses = crate::magento_plugins::lenses_titled(
        &backend,
        &dir,
        path,
        interface,
        "/V1/acme/carts/:cartId",
    );
    assert_eq!(lenses.len(), 1, "{lenses:?}");
    assert_eq!(lenses[0].1, "PUT /V1/acme/carts/:cartId");
}

#[tokio::test]
async fn the_other_files_of_etc_name_classes_that_navigate_and_rename() {
    let (backend, dir) =
        store(&[(INDEXER_PATH, INDEXER), (INDEXER_CLASS_PATH, INDEXER_CLASS)]).await;
    let class_line = line_of(INDEXER_CLASS, "class Cart");
    assert_eq!(
        definition(
            &backend,
            &dir,
            INDEXER_PATH,
            position_in(INDEXER, "Indexer\\Cart", 9)
        )
        .await,
        vec![(INDEXER_CLASS_PATH.to_string(), class_line)]
    );
    assert_eq!(
        references(
            &backend,
            &dir,
            INDEXER_CLASS_PATH,
            position_in(INDEXER_CLASS, "class Cart", 7)
        )
        .await,
        vec![
            (INDEXER_CLASS_PATH.to_string(), class_line),
            (CONFIG_PATH.to_string(), line_of(CONFIG, "<model>")),
            (INDEXER_PATH.to_string(), line_of(INDEXER, "<indexer ")),
        ]
    );

    let at = position_in(INDEXER_CLASS, "class Cart", 7);
    let edit = rename(
        &backend,
        &uri_for(&dir, INDEXER_CLASS_PATH),
        at.line,
        at.character,
        "Basket",
    )
    .await
    .expect("an edit");
    let xml_edits: Vec<(String, u32, String)> = edits(&dir, &edit)
        .into_iter()
        .filter(|(path, _, _)| path.ends_with(".xml"))
        .collect();
    assert_eq!(
        xml_edits,
        vec![
            (
                CONFIG_PATH.to_string(),
                line_of(CONFIG, "<model>"),
                "Acme\\Shop\\Model\\Indexer\\Basket".to_string()
            ),
            (
                INDEXER_PATH.to_string(),
                line_of(INDEXER, "<indexer "),
                "Acme\\Shop\\Model\\Indexer\\Basket".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn a_class_the_other_files_of_etc_name_that_is_not_there_is_reported() {
    let (backend, dir) = store(&[(INDEXER_PATH, INDEXER), (CONFIG_PATH, CONFIG)]).await;
    // A namespace is not a class that is missing.
    assert_eq!(
        unknown_classes(&backend, &dir, INDEXER_PATH, INDEXER),
        vec![(
            line_of(INDEXER, "<fieldset"),
            "Class Acme\\Shop\\Model\\Indexer\\Missing not found".to_string()
        )]
    );
    assert!(unknown_classes(&backend, &dir, CONFIG_PATH, CONFIG).is_empty());
    let missing = CONFIG.replace("Indexer\\Cart", "Indexer\\Gone");
    assert_eq!(
        unknown_classes(&backend, &dir, CONFIG_PATH, &missing),
        vec![(
            line_of(&missing, "<model>"),
            "Class Acme\\Shop\\Model\\Indexer\\Gone not found".to_string()
        )]
    );
}

#[tokio::test]
async fn the_other_files_of_etc_complete_classes_once_a_namespace_is_typed() {
    let (backend, dir) = store(&[]).await;
    let typed = CONFIG.replace(
        "<model>Acme\\Shop\\Model\\Indexer\\Cart</model>",
        "<model>Acme\\Shop\\Model\\Indexer\\Ca|</model>",
    );
    assert_eq!(
        class_items(&backend, &dir, CONFIG_PATH, &typed).await,
        vec![(
            "Acme\\Shop\\Model\\Indexer\\Cart".to_string(),
            "Acme\\Shop\\Model\\Indexer\\Ca".to_string(),
            "Acme\\Shop\\Model\\Indexer\\Cart".to_string()
        )]
    );
    // A value with no namespace is not taken for a class.
    let typed = INDEXER.replace("view_id=\"acme_cart\"", "view_id=\"Ca|\"");
    let cursor = typed.find('|').unwrap();
    let source = typed.replace('|', "");
    let uri = uri_for(&dir, INDEXER_PATH);
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, &source[..cursor], cursor);
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        labels.iter().all(|label| !label.contains('\\')),
        "{labels:?}"
    );
}

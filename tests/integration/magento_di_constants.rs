//! The class constants a `di.xml` names in a value of `xsi:type` `const` or
//! `init_parameter`: they navigate, hover with their value, show up in Find
//! References, rename from either side, complete after `::`, and are
//! reported when the class or the constant is not there, or the constant is
//! not public.

use crate::common::{
    completion_response, edits_for_uri, hover_text_at, initialize_with_options, message_text,
    open_document, rename, response_items,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": {
        "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" },
        "classmap": ["lib/"]
    }
}"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <type name="Acme\Shop\Model\Cart">
        <arguments>
            <argument name="indexerId" xsi:type="const">\Acme\Shop\Model\Indexer::INDEXER_ID</argument>
            <argument name="mode" xsi:type="init_parameter">Acme\Shop\Model\Indexer::MODE</argument>
            <argument name="batch" xsi:type="const">Acme\Shop\Model\Indexer::BATCH</argument>
            <argument name="global" xsi:type="const">Indexer::INDEXER_ID</argument>
            <argument name="handlers" xsi:type="array">
                <item name="secret" xsi:type="const">Acme\Shop\Model\Indexer::SECRET</item>
                <item name="typo" xsi:type="const">Acme\Shop\Model\Indexer::INDEXER_DI</item>
                <item name="gone" xsi:type="const">Acme\Shop\Model\Gone::INDEXER_ID</item>
                <item name="pdo" xsi:type="const">PDO::ATTR_ERRMODE</item>
                <item name="lowercase" xsi:type="const">Acme\Shop\Model\Indexer::indexer_id</item>
                <item name="self" xsi:type="const">self::INDEXER_ID</item>
            </argument>
        </arguments>
    </type>
</config>
"#;

const INDEXER_PATH: &str = "app/code/Acme/Shop/Model/Indexer.php";

const INDEXER: &str = r#"<?php
namespace Acme\Shop\Model;

class Indexer extends BaseIndexer implements \Acme\Shop\Api\IndexerInterface
{
    public const INDEXER_ID = 'acme_cart';

    public const INDEXER_LABEL = 'Acme cart';

    private const SECRET = 'hidden';
}
"#;

const BASE_PATH: &str = "app/code/Acme/Shop/Model/BaseIndexer.php";

const BASE: &str = r#"<?php
namespace Acme\Shop\Model;

abstract class BaseIndexer
{
    public const BATCH = 100;
}
"#;

const INTERFACE_PATH: &str = "app/code/Acme/Shop/Api/IndexerInterface.php";

const INTERFACE: &str = r#"<?php
namespace Acme\Shop\Api;

interface IndexerInterface
{
    const MODE = 'MAGE_MODE';
}
"#;

/// A global class with the namespaced one's short name.
const GLOBAL_PATH: &str = "lib/Indexer.php";

const GLOBAL: &str = r#"<?php
class Indexer
{
    public const INDEXER_ID = 'global';
}
"#;

const FILES: &[(&str, &str)] = &[
    (INDEXER_PATH, INDEXER),
    (BASE_PATH, BASE),
    (INTERFACE_PATH, INTERFACE),
    (GLOBAL_PATH, GLOBAL),
];

async fn store(di: &str) -> (Backend, tempfile::TempDir) {
    store_with(Backend::new_test(), di).await
}

async fn store_with(backend: Backend, di: &str) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES.iter().chain([(DI_PATH, di)].iter()) {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    initialize_with_options(&backend, dir.path(), None).await;
    open_document(&backend, &uri_for(&dir, DI_PATH), "xml", di).await;
    (backend, dir)
}

/// The file and line of each location, the file relative to `dir`.
fn places(
    dir: &tempfile::TempDir,
    uris: impl IntoIterator<Item = (Uri, u32)>,
) -> Vec<(String, u32)> {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let mut found: Vec<(String, u32)> = uris
        .into_iter()
        .map(|(uri, line)| {
            let path = dunce::canonicalize(uri.to_file_path().unwrap()).unwrap();
            let relative = path.strip_prefix(&root).unwrap().to_string_lossy();
            (relative.replace('\\', "/"), line)
        })
        .collect();
    found.sort();
    found
}

fn line_of(content: &str, needle: &str) -> u32 {
    position_in(content, needle, 0).line
}

async fn definition(
    backend: &Backend,
    dir: &tempfile::TempDir,
    at: Position,
) -> Vec<(String, u32)> {
    let locations = definitions_at(backend, &uri_for(dir, DI_PATH), at).await;
    places(
        dir,
        locations
            .into_iter()
            .map(|location| (location.uri, location.range.start.line)),
    )
}

#[tokio::test]
async fn a_constant_goes_to_its_declaration_inherited_or_global() {
    let (backend, dir) = store(DI).await;
    let cases = [
        (
            "Indexer::INDEXER_ID",
            "INDEXER_ID",
            (INDEXER_PATH, line_of(INDEXER, "INDEXER_ID =")),
        ),
        (
            "Indexer::MODE",
            "MODE",
            (INTERFACE_PATH, line_of(INTERFACE, "MODE =")),
        ),
        (
            "Indexer::BATCH",
            "BATCH",
            (BASE_PATH, line_of(BASE, "BATCH =")),
        ),
        (
            ">Indexer::INDEXER_ID",
            "INDEXER_ID",
            (GLOBAL_PATH, line_of(GLOBAL, "INDEXER_ID =")),
        ),
    ];
    for (needle, constant, (path, line)) in cases {
        let at = position_in(DI, needle, needle.find(constant).unwrap() + 2);
        assert_eq!(
            definition(&backend, &dir, at).await,
            vec![(path.to_string(), line)],
            "{needle}"
        );
    }
    // The class before the `::`, a global one included.
    let at = position_in(DI, ">Indexer::", 2);
    assert_eq!(
        definition(&backend, &dir, at).await,
        vec![(GLOBAL_PATH.to_string(), line_of(GLOBAL, "class Indexer"))]
    );
}

#[tokio::test]
async fn a_constant_hovers_with_its_value() {
    let (backend, dir) = store(DI).await;
    let at = position_in(DI, "INDEXER_ID</argument>", 2);
    let hover = hover_text_at(&backend, &uri_for(&dir, DI_PATH), at.line, at.character)
        .await
        .expect("a hover");
    assert!(hover.contains("INDEXER_ID = 'acme_cart'"), "{hover}");
}

#[tokio::test]
async fn references_to_a_constant_include_the_di_xml_and_rename_follows() {
    let (backend, dir) = store(DI).await;
    let indexer = uri_for(&dir, INDEXER_PATH);
    open_document(&backend, &indexer, "php", INDEXER).await;

    let at = position_in(INDEXER, "INDEXER_ID =", 2);
    assert_eq!(
        places(&dir, references_at(&backend, &indexer, at).await),
        vec![
            (INDEXER_PATH.to_string(), line_of(INDEXER, "INDEXER_ID =")),
            (DI_PATH.to_string(), line_of(DI, "\"indexerId\"")),
        ]
    );
    // An inherited constant is referenced through the class that inherits it.
    let interface = uri_for(&dir, INTERFACE_PATH);
    open_document(&backend, &interface, "php", INTERFACE).await;
    let at = position_in(INTERFACE, "MODE =", 1);
    assert_eq!(
        places(&dir, references_at(&backend, &interface, at).await),
        vec![
            (INTERFACE_PATH.to_string(), line_of(INTERFACE, "MODE =")),
            (DI_PATH.to_string(), line_of(DI, "\"mode\"")),
        ]
    );

    let di = uri_for(&dir, DI_PATH);
    let from_php = position_in(INDEXER, "INDEXER_ID =", 2);
    let from_xml = position_in(DI, "INDEXER_ID</argument>", 2);
    for (uri, at) in [(&indexer, from_php), (&di, from_xml)] {
        let edit = rename(&backend, uri, at.line, at.character, "CART_INDEXER_ID")
            .await
            .expect("an edit");
        let xml_edits = edits_for_uri(&edit, &di);
        assert_eq!(xml_edits.len(), 1, "{xml_edits:?}");
        assert_eq!(xml_edits[0].new_text, "CART_INDEXER_ID");
        assert_eq!(
            xml_edits[0].range.start,
            position_in(DI, "INDEXER_ID</argument>", 0)
        );
        assert_eq!(edits_for_uri(&edit, &indexer).len(), 1);
    }
}

#[tokio::test]
async fn the_public_constants_of_the_class_complete_after_the_colons() {
    let typing = DI.replace(
        r"Acme\Shop\Model\Indexer::BATCH</argument>",
        r"Acme\Shop\Model\Indexer::IN</argument>",
    );
    let (backend, dir) = store(&typing).await;
    let uri = uri_for(&dir, DI_PATH);
    let at = position_in(&typing, "::IN<", 4);
    let items =
        response_items(completion_response(&backend, &uri, at.line, at.character, None).await)
            .expect("items");
    let labels: Vec<(&str, Option<&str>)> = items
        .iter()
        .map(|item| (item.label.as_str(), item.detail.as_deref()))
        .collect();
    assert_eq!(
        labels,
        vec![
            ("INDEXER_ID", Some("'acme_cart'")),
            ("INDEXER_LABEL", Some("'Acme cart'")),
        ]
    );
    let Some(CompletionItemTextEdit::TextEdit(edit)) = &items[0].text_edit else {
        panic!("a text edit");
    };
    assert_eq!(edit.range.start, position_in(&typing, "::IN<", 2));

    // Every public one, inherited ones included, with nothing typed.
    let at = position_in(&typing, "::IN<", 2);
    let items =
        response_items(completion_response(&backend, &uri, at.line, at.character, None).await)
            .expect("items");
    let mut labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
    labels.sort_unstable();
    assert_eq!(labels, vec!["BATCH", "INDEXER_ID", "INDEXER_LABEL", "MODE"]);
}

#[tokio::test]
async fn the_class_before_the_colons_completes() {
    let typing = DI.replace(
        r"Acme\Shop\Model\Indexer::BATCH</argument>",
        r"Acme\Shop\Model\Ind</argument>",
    );
    let (backend, dir) = store(&typing).await;
    let at = position_in(&typing, "Model\\Ind<", 9);
    let items = response_items(
        completion_response(
            &backend,
            &uri_for(&dir, DI_PATH),
            at.line,
            at.character,
            None,
        )
        .await,
    )
    .expect("items");
    assert!(
        items
            .iter()
            .any(|item| item.label.contains("Indexer")
                && item.kind == Some(CompletionItemKind::Class)),
        "{:?}",
        items.iter().map(|item| &item.label).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn a_constant_magento_cannot_read_is_reported() {
    // With the stubs, for `PDO`.
    let (backend, dir) = store_with(Backend::new_test_with_full_stubs(), DI).await;
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(&dir, DI_PATH).as_str(), DI, &mut out);
    let mut messages: Vec<(u32, String)> = out
        .iter()
        .filter(|d| {
            matches!(&d.code, Some(Code::String(code))
                if code == "unknown_class" || code == "unknown_member")
        })
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();
    messages.sort();
    assert_eq!(
        messages,
        vec![
            (
                line_of(DI, "\"secret\""),
                "Constant Acme\\Shop\\Model\\Indexer::SECRET is private, so Magento cannot read it"
                    .to_string()
            ),
            (
                line_of(DI, "\"typo\""),
                "Constant Acme\\Shop\\Model\\Indexer::INDEXER_DI not found".to_string()
            ),
            (
                line_of(DI, "\"gone\""),
                "Class Acme\\Shop\\Model\\Gone not found".to_string()
            ),
            // Constant names are case-sensitive.
            (
                line_of(DI, "\"lowercase\""),
                "Constant Acme\\Shop\\Model\\Indexer::indexer_id not found".to_string()
            ),
        ]
    );
}

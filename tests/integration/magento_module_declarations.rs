//! Magento module, ACL, and area declarations: a module named otherwise than
//! by its folder, an ACL resource nothing titles or an `id` is missing from,
//! and a configuration file in a folder that is no area.

use crate::common::{initialize_with_options, message_text, open_document};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const REGISTRATION_PATH: &str = "app/code/Acme/Shop/registration.php";
const MODULE_XML_PATH: &str = "app/code/Acme/Shop/etc/module.xml";
const ACL_PATH: &str = "app/code/Acme/Shop/etc/acl.xml";
const OTHER_ACL_PATH: &str = "app/code/Acme/Other/etc/acl.xml";
const EVENTS_PATH: &str = "app/code/Acme/Shop/etc/storefront/events.xml";
const GOOD_EVENTS_PATH: &str = "app/code/Acme/Shop/etc/frontend/events.xml";

const REGISTRATION: &str = "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Store', __DIR__);\n";
const MODULE_XML: &str =
    "<?xml version=\"1.0\"?>\n<config>\n    <module name=\"Acme_Store\"/>\n</config>\n";

const ACL: &str = r#"<?xml version="1.0"?>
<config>
    <acl>
        <resources>
            <resource id="Magento_Backend::admin">
                <resource id="Acme_Shop::orders" title="Orders"/>
                <resource id="Acme_Shop::untitled"/>
                <resource id="Acme_Shop::later"/>
                <resource title="Nameless"/>
            </resource>
        </resources>
    </acl>
</config>
"#;

const OTHER_ACL: &str = r#"<?xml version="1.0"?>
<config>
    <acl>
        <resources>
            <resource id="Magento_Backend::admin">
                <resource id="Acme_Shop::later" title="Later"/>
            </resource>
        </resources>
    </acl>
</config>
"#;

const EVENTS: &str = "<?xml version=\"1.0\"?>\n<config>\n    <event name=\"a\"/>\n</config>\n";

const FILES: &[(&str, &str)] = &[
    (REGISTRATION_PATH, REGISTRATION),
    (MODULE_XML_PATH, MODULE_XML),
    (ACL_PATH, ACL),
    (
        "app/code/Acme/Other/registration.php",
        "<?php\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Other', __DIR__);\n",
    ),
    (OTHER_ACL_PATH, OTHER_ACL),
    (EVENTS_PATH, EVENTS),
    (GOOD_EVENTS_PATH, EVENTS),
];

async fn store() -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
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
    code: &str,
) -> Vec<Diagnostic> {
    let uri = uri_for(dir, path);
    let language = if path.ends_with(".php") { "php" } else { "xml" };
    open_document(backend, &uri, language, content).await;
    let mut out = Vec::new();
    if language == "php" {
        backend.collect_slow_diagnostics(uri.as_str(), content, &mut out);
    } else {
        backend.collect_resource_diagnostics(uri.as_str(), content, &mut out);
    }
    out.retain(|d| matches!(&d.code, Some(Code::String(found)) if found == code));
    out
}

/// The file and new text of each edit the "name the module after its
/// folder" quickfix makes, asked for on `diagnostics` in the file at `path`.
fn folder_fix_edits(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    diagnostics: &[Diagnostic],
) -> Vec<(String, String)> {
    let uri = uri_for(dir, path);
    let actions = backend.handle_code_action(
        uri.as_str(),
        content,
        &CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: uri.as_str().parse().unwrap(),
            },
            range: diagnostics[0].range,
            context: CodeActionContext {
                diagnostics: diagnostics.to_vec(),
                only: None,
                trigger_kind: None,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        },
    );
    let edit = actions
        .iter()
        .find_map(|action| match action {
            CodeActionResponse::CodeAction(action)
                if action.title == "Name the module 'Acme_Shop' after its folder" =>
            {
                action.edit.clone()
            }
            _ => None,
        })
        .expect("the quickfix is offered");
    edit.document_changes
        .expect("the fix edits documents")
        .iter()
        .flat_map(|change| {
            let DocumentChange::TextDocumentEdit(change) = change else {
                panic!("only text edits");
            };
            let name = change
                .text_document
                .text_document_identifier
                .uri
                .as_str()
                .rsplit('/')
                .next()
                .unwrap()
                .to_string();
            change.edits.iter().map(move |edit| match edit {
                Edit::TextEdit(edit) => (name.clone(), edit.new_text.clone()),
                _ => panic!("only plain edits"),
            })
        })
        .collect()
}

#[tokio::test]
async fn a_module_named_otherwise_than_by_its_folder_is_reported_and_fixed() {
    let (backend, dir) = store().await;
    let code = "invalid_magento_module_folder";
    let message = "The folder of this module names it 'Acme_Shop', not 'Acme_Store'";

    let found = diagnostics(&backend, &dir, REGISTRATION_PATH, REGISTRATION, code).await;
    assert_eq!(found.len(), 1);
    assert_eq!(message_text(&found[0].message), message);
    assert_eq!(found[0].range.start.line, 2);

    let xml = diagnostics(&backend, &dir, MODULE_XML_PATH, MODULE_XML, code).await;
    assert_eq!(xml.len(), 1);
    assert_eq!(message_text(&xml[0].message), message);

    let mut written = folder_fix_edits(&backend, &dir, MODULE_XML_PATH, MODULE_XML, &xml);
    written.sort();
    assert_eq!(
        written,
        vec![
            ("module.xml".to_string(), "Acme_Shop".to_string()),
            ("registration.php".to_string(), "Acme_Shop".to_string()),
        ]
    );
}

#[tokio::test]
async fn a_module_xml_that_disagrees_with_its_registration_is_fixed_from_the_folder() {
    let (backend, dir) = store().await;
    // The `module.xml` already says what the folder does, so only the
    // disagreement with `registration.php` is reported on it.
    let module_xml = MODULE_XML.replace("Acme_Store", "Acme_Shop");
    let found = diagnostics(
        &backend,
        &dir,
        MODULE_XML_PATH,
        &module_xml,
        "invalid_magento_module_name",
    )
    .await;
    assert_eq!(found.len(), 1);
    let written = folder_fix_edits(&backend, &dir, MODULE_XML_PATH, &module_xml, &found);
    assert_eq!(
        written,
        vec![("registration.php".to_string(), "Acme_Shop".to_string())]
    );
}

#[tokio::test]
async fn a_correctly_named_module_is_not_reported() {
    let (backend, dir) = store().await;
    let code = "invalid_magento_module_folder";
    let registration = REGISTRATION.replace("Acme_Store", "Acme_Shop");
    let module_xml = MODULE_XML.replace("Acme_Store", "Acme_Shop");
    assert!(
        diagnostics(&backend, &dir, REGISTRATION_PATH, &registration, code)
            .await
            .is_empty()
    );
    assert!(
        diagnostics(&backend, &dir, MODULE_XML_PATH, &module_xml, code)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn an_acl_resource_nothing_titles_or_with_no_id_is_reported() {
    let (backend, dir) = store().await;
    let code = "invalid_magento_acl_declaration";
    let found = diagnostics(&backend, &dir, ACL_PATH, ACL, code).await;
    let lines: Vec<(u32, String)> = found
        .iter()
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();
    assert_eq!(
        lines,
        vec![
            (
                position_in(ACL, "title=\"Nameless\"", 0).line,
                "An ACL resource without an id cannot be granted".to_string()
            ),
            (
                position_in(ACL, "Acme_Shop::untitled", 0).line,
                "No acl.xml gives this ACL resource a title, so the role editor shows it as a blank line"
                    .to_string()
            ),
        ]
    );
    // The resource another module nests its own under needs no title.
    assert!(
        diagnostics(&backend, &dir, OTHER_ACL_PATH, OTHER_ACL, code)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn a_configuration_file_in_a_folder_that_is_no_area_is_reported() {
    let (backend, dir) = store().await;
    let code = "invalid_magento_area_folder";
    let found = diagnostics(&backend, &dir, EVENTS_PATH, EVENTS, code).await;
    assert_eq!(found.len(), 1);
    assert_eq!(
        message_text(&found[0].message),
        "'storefront' is not an area, so Magento never reads this file; the areas are adminhtml, frontend, crontab, webapi_rest, webapi_soap, and graphql"
    );
    assert!(
        diagnostics(&backend, &dir, GOOD_EVENTS_PATH, EVENTS, code)
            .await
            .is_empty()
    );
}

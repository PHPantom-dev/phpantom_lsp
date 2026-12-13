//! Magento static files and email templates: a layout's `<head>` and an
//! `email_templates.xml` lead to every version of the file they name,
//! complete a folder at a time, show the files on hover, and are reported
//! when a module the project has lacks the file.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, message_text, open_document,
    position_in, response_labels, uri_for,
};
use crate::navigation_helpers::{definitions_at, references_at};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <head>
        <css src="Acme_Shop::css/cart.css"/>
        <script src="Acme_Shop::js/cart.js"/>
        <link src="mage/calendar.css"/>
        <remove src="Acme_Shop::css/nowhere.css"/>
        <css src="css/nowhere.css"/>
        <css src="Other_Module::css/nowhere.css"/>
        <css src="https://fonts.example.com/font.css" src_type="url"/>
    </head>
</page>
"#;

const OTHER_LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_view.xml";

const OTHER_LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <head>
        <script src="Acme_Shop::js/cart.js"/>
    </head>
</page>
"#;

const EMAIL_PATH: &str = "app/code/Acme/Shop/etc/email_templates.xml";

const EMAIL: &str = r#"<?xml version="1.0"?>
<config>
    <template id="acme_cart_reminder" label="Cart reminder" file="cart_reminder.html" type="html" module="Acme_Shop" area="frontend"/>
    <template id="acme_cart_notice" label="Cart notice" file="notice.html" type="html" module="Acme_Shop" area="frontend"/>
    <template id="acme_cart_missing" label="Missing" file="cart_reminder.html" type="html" module="Acme_Nowhere" area="frontend"/>
</config>
"#;

const STYLES: &str = "app/code/Acme/Shop/view/frontend/web/css/cart.less";
const SCRIPT: &str = "app/code/Acme/Shop/view/frontend/web/js/cart.js";
const THEME_SCRIPT: &str = "app/design/frontend/Acme/luma_child/Acme_Shop/web/js/cart.js";
const LIB_CALENDAR: &str = "lib/web/mage/calendar.css";
const REMINDER: &str = "app/code/Acme/Shop/view/frontend/email/cart_reminder.html";
const THEME_REMINDER: &str =
    "app/design/frontend/Acme/luma_child/Acme_Shop/email/cart_reminder.html";
const ADMIN_NOTICE: &str = "app/code/Acme/Shop/view/adminhtml/email/notice.html";

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/design/frontend/Acme/luma_child/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::THEME, 'frontend/Acme/luma_child', __DIR__);\n",
    ),
    (
        "app/design/frontend/Acme/luma_child/theme.xml",
        "<theme><title>Luma child</title></theme>\n",
    ),
    (LAYOUT_PATH, LAYOUT),
    (OTHER_LAYOUT_PATH, OTHER_LAYOUT),
    (EMAIL_PATH, EMAIL),
    (STYLES, ""),
    (SCRIPT, ""),
    (THEME_SCRIPT, ""),
    (LIB_CALENDAR, ""),
    (REMINDER, ""),
    (THEME_REMINDER, ""),
    (ADMIN_NOTICE, ""),
];

/// A store holding the module and a theme, with `open` open.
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
        open_document(&backend, &uri_for(&dir, path), "xml", source).await;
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

/// The files of what go-to-definition finds at `at` in the file at `path`,
/// in the order it gives them.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    at: Position,
) -> Vec<String> {
    definitions_at(backend, &uri_for(dir, path), at)
        .await
        .iter()
        .map(|location| relative(dir, &location.uri))
        .collect()
}

#[tokio::test]
async fn a_static_file_goes_to_every_version_a_themes_first() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            position_in(LAYOUT, "js/cart.js", 1)
        )
        .await,
        vec![THEME_SCRIPT.to_string(), SCRIPT.to_string()]
    );
    // A stylesheet compiled from LESS.
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            position_in(LAYOUT, "css/cart.css", 1)
        )
        .await,
        vec![STYLES.to_string()]
    );
    // A file without a module is `lib/web`'s.
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            position_in(LAYOUT, "mage/calendar.css", 1)
        )
        .await,
        vec![LIB_CALENDAR.to_string()]
    );
}

#[tokio::test]
async fn an_email_template_goes_to_the_files_of_its_area() {
    let (backend, dir) = store(&[(EMAIL_PATH, EMAIL)]).await;
    assert_eq!(
        definitions(
            &backend,
            &dir,
            EMAIL_PATH,
            position_in(EMAIL, "cart_reminder.html", 1)
        )
        .await,
        vec![THEME_REMINDER.to_string(), REMINDER.to_string()]
    );
}

#[tokio::test]
async fn references_list_every_layout_that_names_a_static_file() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT), (OTHER_LAYOUT_PATH, OTHER_LAYOUT)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, LAYOUT_PATH),
        position_in(LAYOUT, "js/cart.js", 1),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    let mut expected = vec![
        (
            LAYOUT_PATH.to_string(),
            position_in(LAYOUT, "js/cart.js", 1).line,
        ),
        (
            OTHER_LAYOUT_PATH.to_string(),
            position_in(OTHER_LAYOUT, "js/cart.js", 1).line,
        ),
        (SCRIPT.to_string(), 0),
        (THEME_SCRIPT.to_string(), 0),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_static_file_completes_a_folder_at_a_time() {
    let (backend, dir) = store(&[]).await;
    let uri = uri_for(&dir, LAYOUT_PATH);
    let complete = |source: String| {
        let backend = &backend;
        let uri = uri.clone();
        async move {
            let cursor = source.find('|').unwrap();
            let source = source.replace('|', "");
            open_document(backend, &uri, "xml", &source).await;
            let before = &source[..cursor];
            let line = before.matches('\n').count() as u32;
            let character = (cursor - before.rfind('\n').map_or(0, |at| at + 1)) as u32;
            response_labels(completion_response(backend, &uri, line, character, None).await)
        }
    };
    let head = |element: &str, typed: &str| {
        format!("<page>\n    <head>\n        <{element} src=\"{typed}|\"/>\n    </head>\n</page>\n")
    };
    // The theme's version and the module's are one file.
    assert_eq!(
        complete(head("script", "Acme_Shop::js/")).await,
        vec!["cart.js"]
    );
    // A stylesheet compiled from LESS is offered as the `.css` it becomes.
    assert_eq!(
        complete(head("css", "Acme_Shop::css/")).await,
        vec!["cart.css"]
    );
    assert_eq!(
        complete(head("css", "Acme_Shop::")).await,
        vec!["css/", "js/"]
    );
    // Without a module, the files of `lib/web` and the modules.
    assert_eq!(
        complete(head("css", "")).await,
        vec!["mage/", "Acme_Shop::"]
    );
}

#[tokio::test]
async fn an_email_template_completes_the_files_of_its_module_and_area() {
    let (backend, dir) = store(&[]).await;
    let uri = uri_for(&dir, EMAIL_PATH);
    let source = EMAIL.replace("file=\"notice.html\"", "file=\"\"");
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, "file=\"\"", "file=\"".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["cart_reminder.html"]);
}

#[tokio::test]
async fn hover_lists_the_files_of_an_email_template() {
    let (backend, dir) = store(&[(EMAIL_PATH, EMAIL)]).await;
    let at = position_in(EMAIL, "cart_reminder.html", 1);
    let hover = hover_text_at(&backend, &uri_for(&dir, EMAIL_PATH), at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("Email template"), "{hover}");
    assert!(hover.contains("`cart_reminder.html`"), "{hover}");
    assert!(hover.contains(THEME_REMINDER), "{hover}");
    assert!(!hover.contains("frontend/Acme_Shop::"), "{hover}");
}

/// The diagnostics of `code` the file at `path` holding `content` gets.
fn reported(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    code: &str,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(dir, path).as_str(), content, &mut out);
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(found)) if found == code))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_modules_static_file_with_no_file_is_reported() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    // Neither a file a theme the project lacks may provide, nor one of a
    // module the project lacks.
    assert_eq!(
        reported(&backend, &dir, LAYOUT_PATH, LAYOUT, "invalid_magento_asset"),
        vec![(
            position_in(LAYOUT, "Acme_Shop::css/nowhere.css", 0).line,
            "Unknown static file 'Acme_Shop::css/nowhere.css'".to_string()
        )]
    );
}

#[tokio::test]
async fn an_email_template_with_no_file_in_its_area_is_reported() {
    let (backend, dir) = store(&[(EMAIL_PATH, EMAIL)]).await;
    // The admin area's file serves no storefront email.
    assert_eq!(
        reported(
            &backend,
            &dir,
            EMAIL_PATH,
            EMAIL,
            "invalid_magento_email_template"
        ),
        vec![(
            position_in(EMAIL, "notice.html", 0).line,
            "Unknown email template 'notice.html' of Acme_Shop in the frontend area".to_string()
        )]
    );
    // A module the project lacks is reported as the module.
    assert_eq!(
        reported(&backend, &dir, EMAIL_PATH, EMAIL, "invalid_magento_module"),
        vec![(
            position_in(EMAIL, "Acme_Nowhere", 0).line,
            "Unknown module 'Acme_Nowhere'".to_string()
        )]
    );
}

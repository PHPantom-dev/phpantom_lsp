//! Magento ACL resources: navigation to the `acl.xml` that declares a
//! resource, Find References, completion, hover, rename, and the resources
//! a module's `acl.xml` lacks, in PHP and in the XML files that name them.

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
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const ACL_PATH: &str = "app/code/Acme/Shop/etc/acl.xml";

const ACL: &str = r#"<?xml version="1.0"?>
<config>
    <acl>
        <resources>
            <resource id="Magento_Backend::admin">
                <resource id="Acme_Shop::carts" title="Carts">
                    <resource id="Acme_Shop::carts_delete" title="Delete Carts"/>
                </resource>
            </resource>
        </resources>
    </acl>
</config>
"#;

const CORE_ACL_PATH: &str = "vendor/magento/module-backend/etc/acl.xml";

const CORE_ACL: &str = r#"<?xml version="1.0"?>
<config>
    <acl>
        <resources>
            <resource id="Magento_Backend::admin" title="Magento Admin"/>
        </resources>
    </acl>
</config>
"#;

const CORE_REGISTRATION_PATH: &str = "vendor/magento/module-backend/registration.php";

const MENU_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/menu.xml";

const MENU: &str = r#"<?xml version="1.0"?>
<config>
    <menu>
        <add id="Acme_Shop::cart_menu" title="Carts" module="Acme_Shop" parent="Magento_Backend::admin" resource="Acme_Shop::carts"/>
        <add id="Acme_Shop::lost_menu" title="Lost" module="Acme_Shop" resource="Acme_Shop::lost"/>
    </menu>
</config>
"#;

const SYSTEM_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/system.xml";

const SYSTEM: &str = r#"<?xml version="1.0"?>
<config>
    <system>
        <section id="acme_shop">
            <resource>Acme_Shop::carts</resource>
        </section>
    </system>
</config>
"#;

const WEBAPI_PATH: &str = "app/code/Acme/Shop/etc/webapi.xml";

const WEBAPI: &str = r#"<?xml version="1.0"?>
<routes>
    <route url="/V1/acme/carts" method="DELETE">
        <service class="Acme\Shop\Controller\Adminhtml\Cart\Delete" method="execute"/>
        <resources>
            <resource ref="Acme_Shop::carts_delete"/>
            <resource ref="anonymous"/>
        </resources>
    </route>
</routes>
"#;

const ACTION_PATH: &str = "app/code/Acme/Shop/Controller/Adminhtml/Cart/Delete.php";

const ACTION: &str = r#"<?php
namespace Acme\Shop\Controller\Adminhtml\Cart;

use Magento\Framework\AuthorizationInterface;

class Delete
{
    const ADMIN_RESOURCE = 'Acme_Shop::carts';

    public function __construct(private AuthorizationInterface $authorization) {}

    public function execute(): void
    {
        $this->authorization->isAllowed('Acme_Shop::carts_delete');
        $this->authorization->isAllowed('Magento_Backend::admin');
        $this->authorization->isAllowed('Acme_Shop::nowhere');
        $this->authorization->isAllowed('Magento_Backend::nowhere');
        $this->authorization->isAllowed('Other_Thing::nowhere');
    }
}
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (ACL_PATH, ACL),
    (MENU_PATH, MENU),
    (SYSTEM_PATH, SYSTEM),
    (WEBAPI_PATH, WEBAPI),
    (ACTION_PATH, ACTION),
    (
        "lib/Magento/Framework/AuthorizationInterface.php",
        "<?php\nnamespace Magento\\Framework;\ninterface AuthorizationInterface {\n    public function isAllowed($resource, $privilege = null);\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-backend/registration.php',\n);\n",
    ),
    (
        CORE_REGISTRATION_PATH,
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Backend', __DIR__);\n",
    ),
    (CORE_ACL_PATH, CORE_ACL),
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

/// The position just inside the resource name after the `::` in `needle`.
fn after_module(content: &str, needle: &str) -> Position {
    position_in(content, needle, needle.find("::").unwrap() + 3)
}

/// The files and lines of what go-to-definition finds at `at` in the file
/// at `path`.
async fn definitions(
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

#[tokio::test]
async fn a_resource_goes_to_the_acl_xml_that_declares_it() {
    let (backend, dir) = store(&[
        (ACTION_PATH, ACTION),
        (ACL_PATH, ACL),
        (MENU_PATH, MENU),
        (SYSTEM_PATH, SYSTEM),
        (WEBAPI_PATH, WEBAPI),
    ])
    .await;
    let carts = vec![(ACL_PATH.to_string(), line_of(ACL, "Acme_Shop::carts\""))];
    let delete = vec![(
        ACL_PATH.to_string(),
        line_of(ACL, "Acme_Shop::carts_delete"),
    )];
    let admin = vec![(CORE_ACL_PATH.to_string(), line_of(CORE_ACL, "admin"))];

    let at = after_module(ACTION, "'Acme_Shop::carts'");
    assert_eq!(definitions(&backend, &dir, ACTION_PATH, at).await, carts);
    let at = after_module(ACTION, "isAllowed('Acme_Shop::carts_delete')");
    assert_eq!(definitions(&backend, &dir, ACTION_PATH, at).await, delete);
    let at = after_module(MENU, "resource=\"Acme_Shop::carts\"");
    assert_eq!(definitions(&backend, &dir, MENU_PATH, at).await, carts);
    let at = after_module(SYSTEM, "<resource>Acme_Shop::carts");
    assert_eq!(definitions(&backend, &dir, SYSTEM_PATH, at).await, carts);
    let at = after_module(WEBAPI, "ref=\"Acme_Shop::carts_delete\"");
    assert_eq!(definitions(&backend, &dir, WEBAPI_PATH, at).await, delete);

    // A resource another module's `acl.xml` writes again to nest its own
    // under is declared where it is given its title, in `vendor/`.
    let at = after_module(ACL, "\"Magento_Backend::admin\"");
    assert_eq!(definitions(&backend, &dir, ACL_PATH, at).await, admin);
    let at = after_module(ACTION, "isAllowed('Magento_Backend::admin')");
    assert_eq!(definitions(&backend, &dir, ACTION_PATH, at).await, admin);

    // The module part goes to the module's registration.
    let at = position_in(ACTION, "isAllowed('Magento_Backend::admin')", 13);
    assert_eq!(
        definitions(&backend, &dir, ACTION_PATH, at).await,
        vec![(CORE_REGISTRATION_PATH.to_string(), 3)]
    );
}

#[tokio::test]
async fn references_on_a_declaration_list_every_place_that_names_the_resource() {
    let (backend, dir) = store(&[
        (ACTION_PATH, ACTION),
        (ACL_PATH, ACL),
        (MENU_PATH, MENU),
        (SYSTEM_PATH, SYSTEM),
    ])
    .await;
    let found = references_at(
        &backend,
        &uri_for(&dir, ACL_PATH),
        after_module(ACL, "\"Acme_Shop::carts\""),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    let mut expected = vec![
        (ACL_PATH.to_string(), line_of(ACL, "\"Acme_Shop::carts\"")),
        (ACTION_PATH.to_string(), line_of(ACTION, "ADMIN_RESOURCE")),
        (MENU_PATH.to_string(), line_of(MENU, "\"Acme_Shop::carts\"")),
        (SYSTEM_PATH.to_string(), line_of(SYSTEM, "Acme_Shop::carts")),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn resources_complete_in_php_and_in_xml() {
    let all = vec![
        "Acme_Shop::carts",
        "Acme_Shop::carts_delete",
        "Magento_Backend::admin",
    ];
    let source = ACTION.replace("isAllowed('Other_Thing::nowhere')", "isAllowed('')");
    let (backend, dir) = store(&[(ACTION_PATH, &source)]).await;
    let uri = uri_for(&dir, ACTION_PATH);
    let at = position_in(&source, "isAllowed('')", "isAllowed('".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, all);

    let source = ACTION.replace("'Acme_Shop::carts';", "'Acme_Shop::c';");
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(&source, "'Acme_Shop::c'", "'Acme_Shop::c".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["Acme_Shop::carts", "Acme_Shop::carts_delete"]);

    for (path, content, written, typed) in [
        (
            MENU_PATH,
            MENU,
            "resource=\"Acme_Shop::lost\"",
            "resource=\"Mag\"",
        ),
        (SYSTEM_PATH, SYSTEM, ">Acme_Shop::carts<", ">Mag<"),
        (WEBAPI_PATH, WEBAPI, "ref=\"anonymous\"", "ref=\"Mag\""),
        (
            ACL_PATH,
            ACL,
            "id=\"Acme_Shop::carts_delete\"",
            "id=\"Mag\"",
        ),
    ] {
        let source = content.replace(written, typed);
        let uri = uri_for(&dir, path);
        open_document(&backend, &uri, "xml", &source).await;
        let at = position_in(&source, typed, typed.len() - 1);
        let labels =
            response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
        assert_eq!(labels, vec!["Magento_Backend::admin"], "{path}");
    }
}

#[tokio::test]
async fn hover_shows_the_title_of_a_resource() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION)]).await;
    let at = after_module(ACTION, "isAllowed('Acme_Shop::carts_delete')");
    let hover = hover_text_at(&backend, &uri_for(&dir, ACTION_PATH), at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("Title: Magento Admin › Carts › Delete Carts"),
        "{hover}"
    );
}

/// The messages of the unknown-resource diagnostics in `out`, by line.
fn unknown_resources(out: &[Diagnostic]) -> Vec<(u32, String)> {
    out.iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_acl_resource"),
        )
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_resource_its_modules_acl_xml_lacks_is_reported() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION), (MENU_PATH, MENU)]).await;

    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, ACTION_PATH).as_str(), ACTION, &mut out);
    // A resource of a module no `acl.xml` declares one of is not known to
    // be wrong.
    assert_eq!(
        unknown_resources(&out),
        vec![
            (
                line_of(ACTION, "'Acme_Shop::nowhere'"),
                "Unknown ACL resource 'Acme_Shop::nowhere'".to_string()
            ),
            (
                line_of(ACTION, "'Magento_Backend::nowhere'"),
                "Unknown ACL resource 'Magento_Backend::nowhere'".to_string()
            ),
        ]
    );

    let uri = uri_for(&dir, MENU_PATH);
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri.as_str(), MENU, &mut out);
    assert_eq!(
        unknown_resources(&out),
        vec![(
            line_of(MENU, "Acme_Shop::lost"),
            "Unknown ACL resource 'Acme_Shop::lost'".to_string()
        )]
    );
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
            let file = relative(dir, &uri);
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
async fn renaming_a_resource_renames_it_after_its_module_everywhere() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION), (ACL_PATH, ACL)]).await;
    let at = after_module(ACTION, "'Acme_Shop::carts'");
    let edit = rename(
        &backend,
        &uri_for(&dir, ACTION_PATH),
        at.line,
        at.character,
        "orders",
    )
    .await
    .expect("the resource should be renamed");
    assert_eq!(
        edited_lines(&dir, edit, "orders"),
        vec![
            (
                ACTION_PATH.to_string(),
                line_of(ACTION, "'Acme_Shop::carts'")
            ),
            (ACL_PATH.to_string(), line_of(ACL, "\"Acme_Shop::carts\"")),
            (
                MENU_PATH.to_string(),
                line_of(MENU, "resource=\"Acme_Shop::carts\"")
            ),
            (SYSTEM_PATH.to_string(), line_of(SYSTEM, "Acme_Shop::carts")),
        ]
    );

    // The same rename, started in the `acl.xml`.
    let at = after_module(ACL, "\"Acme_Shop::carts\"");
    let edit = rename(
        &backend,
        &uri_for(&dir, ACL_PATH),
        at.line,
        at.character,
        "orders",
    )
    .await
    .expect("the resource should be renamed from its declaration");
    assert_eq!(edited_lines(&dir, edit, "orders").len(), 4);
}

#[tokio::test]
async fn a_resource_a_module_in_vendor_writes_is_not_renamed() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION)]).await;
    let at = after_module(ACTION, "'Magento_Backend::admin'");
    let result = rename_result(
        &backend,
        &uri_for(&dir, ACTION_PATH),
        at.line,
        at.character,
        "root",
    )
    .await;
    assert!(matches!(result, Ok(None)), "{result:?}");

    // Nor is one no `acl.xml` declares, or one renamed to no resource name.
    let at = after_module(ACTION, "'Acme_Shop::nowhere'");
    let result = rename_result(
        &backend,
        &uri_for(&dir, ACTION_PATH),
        at.line,
        at.character,
        "somewhere",
    )
    .await;
    assert!(matches!(result, Ok(None)), "{result:?}");
    let at = after_module(ACTION, "'Acme_Shop::carts_delete'");
    let refused = rename_result(
        &backend,
        &uri_for(&dir, ACTION_PATH),
        at.line,
        at.character,
        "carts::delete",
    )
    .await;
    assert!(refused.is_err(), "{refused:?}");
}

//! Magento module names: navigation to the `registration.php` that
//! registers the module, Find References, completion, hover, and the names
//! the project lacks, in PHP, in a `module.xml`, and in the module part of a
//! template name.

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

const REGISTRATION_PATH: &str = "app/code/Acme/Shop/registration.php";

const REGISTRATION: &str = "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n";

const CORE_REGISTRATION_PATH: &str = "vendor/magento/module-theme/registration.php";

const MODULE_XML_PATH: &str = "app/code/Acme/Shop/etc/module.xml";

const MODULE_XML: &str = r#"<?xml version="1.0"?>
<config>
    <module name="Acme_Shop">
        <sequence>
            <module name="Magento_Theme"/>
            <module name="Magento_Nowhere"/>
            <module name="Other_Thing"/>
        </sequence>
    </module>
</config>
"#;

const STATUS_PATH: &str = "app/code/Acme/Shop/Model/Status.php";

const STATUS: &str = r#"<?php
namespace Acme\Shop\Model;

use Magento\Framework\Module\Dir;
use Magento\Framework\Module\Dir\Reader;
use Magento\Framework\Module\Manager;

class Status
{
    public function __construct(private Manager $manager, private Dir $dir, private Reader $reader) {}

    public function check(): void
    {
        $this->manager->isEnabled('Magento_Theme');
        $this->manager->isOutputEnabled('Acme_Shop');
        $this->dir->getDir('Magento_Theme', 'etc');
        $this->reader->getModuleDir('etc', 'Acme_Shop');
        $this->dir->getDir('Magento_Nowhere');
        $this->dir->getDir('Other_Thing');
        $this->manager->isEnabled('Magento_Company');
        $this->manager->isEnabled('Other_Thing');
    }
}
"#;

const BLOCK_PATH: &str = "app/code/Acme/Shop/Block/Title.php";

const BLOCK: &str = r#"<?php
namespace Acme\Shop\Block;

use Magento\Framework\View\Element\Template;

class Title extends Template
{
    protected $_template = 'Magento_Theme::html/title.phtml';
}
"#;

const CORE_TEMPLATE: &str = "vendor/magento/module-theme/view/frontend/templates/html/title.phtml";

const FILES: &[(&str, &str)] = &[
    (REGISTRATION_PATH, REGISTRATION),
    (MODULE_XML_PATH, MODULE_XML),
    (STATUS_PATH, STATUS),
    (BLOCK_PATH, BLOCK),
    (
        "lib/Magento/Framework/Module/Manager.php",
        "<?php\nnamespace Magento\\Framework\\Module;\nclass Manager {\n    public function isEnabled($moduleName) { return true; }\n    public function isOutputEnabled($moduleName) { return true; }\n}\n",
    ),
    (
        "lib/Magento/Framework/Module/Dir.php",
        "<?php\nnamespace Magento\\Framework\\Module;\nclass Dir {\n    public function getDir($moduleName, $type = '') { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/Module/Dir/Reader.php",
        "<?php\nnamespace Magento\\Framework\\Module\\Dir;\nclass Reader {\n    public function getModuleDir($type, $moduleName) { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Element/Template.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\nclass Template {\n    public function setTemplate($template) { return $this; }\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-theme/registration.php',\n);\n",
    ),
    (
        CORE_REGISTRATION_PATH,
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Theme', __DIR__);\n",
    ),
    (CORE_TEMPLATE, "<?php /* the title */ ?>\n"),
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

/// The position a few bytes into the first quoted value `needle` holds.
fn inside(content: &str, needle: &str) -> Position {
    let offset = needle.find(['\'', '"']).map_or(0, |quote| quote + 3);
    position_in(content, needle, offset)
}

/// The files and ranges of what go-to-definition finds at `at` in the file
/// at `path`.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    at: Position,
) -> Vec<(String, Range)> {
    definitions_at(backend, &uri_for(dir, path), at)
        .await
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range))
        .collect()
}

/// The range of the module name in the registration of `path`.
fn registration_range(path: &str, name: &str) -> (String, Range) {
    let content = FILES
        .iter()
        .find(|(file, _)| *file == path)
        .map(|(_, content)| *content)
        .unwrap();
    let start = position_in(content, name, 0);
    let end = position_in(content, name, name.len());
    (path.to_string(), Range { start, end })
}

#[tokio::test]
async fn a_module_name_goes_to_its_registration() {
    let (backend, dir) = store(&[
        (STATUS_PATH, STATUS),
        (MODULE_XML_PATH, MODULE_XML),
        (BLOCK_PATH, BLOCK),
    ])
    .await;
    let core = vec![registration_range(CORE_REGISTRATION_PATH, "Magento_Theme")];
    let own = vec![registration_range(REGISTRATION_PATH, "Acme_Shop")];
    // A module in `vendor/`.
    let at = inside(STATUS, "isEnabled('Magento_Theme')");
    assert_eq!(definitions(&backend, &dir, STATUS_PATH, at).await, core);
    let at = inside(STATUS, "getDir('Magento_Theme'");
    assert_eq!(definitions(&backend, &dir, STATUS_PATH, at).await, core);
    // `getModuleDir()` takes the name second.
    let call = "getModuleDir('etc', 'Acme_Shop')";
    let at = position_in(STATUS, call, "getModuleDir('etc', '".len() + 2);
    assert_eq!(definitions(&backend, &dir, STATUS_PATH, at).await, own);
    // A module's own name, and the ones its sequence names.
    let at = inside(MODULE_XML, "name=\"Acme_Shop\"");
    assert_eq!(definitions(&backend, &dir, MODULE_XML_PATH, at).await, own);
    let at = inside(MODULE_XML, "name=\"Magento_Theme\"");
    assert_eq!(definitions(&backend, &dir, MODULE_XML_PATH, at).await, core);
    // The module part of a template name goes to the module, and the rest
    // to the template.
    let at = inside(BLOCK, "'Magento_Theme::html");
    assert_eq!(definitions(&backend, &dir, BLOCK_PATH, at).await, core);
    let at = position_in(BLOCK, "html/title.phtml", 2);
    let found: Vec<String> = definitions(&backend, &dir, BLOCK_PATH, at)
        .await
        .into_iter()
        .map(|(file, _)| file)
        .collect();
    assert_eq!(found, vec![CORE_TEMPLATE.to_string()]);
}

#[tokio::test]
async fn references_on_a_registration_list_every_place_that_names_the_module() {
    let (backend, dir) = store(&[
        (REGISTRATION_PATH, REGISTRATION),
        (STATUS_PATH, STATUS),
        (MODULE_XML_PATH, MODULE_XML),
    ])
    .await;
    let found = references_at(
        &backend,
        &uri_for(&dir, REGISTRATION_PATH),
        inside(REGISTRATION, "'Acme_Shop'"),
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
            MODULE_XML_PATH.to_string(),
            line_of(MODULE_XML, "name=\"Acme_Shop\""),
        ),
        (
            STATUS_PATH.to_string(),
            line_of(STATUS, "isOutputEnabled('Acme_Shop')"),
        ),
        (
            STATUS_PATH.to_string(),
            line_of(STATUS, "getModuleDir('etc', 'Acme_Shop')"),
        ),
        (
            REGISTRATION_PATH.to_string(),
            line_of(REGISTRATION, "'Acme_Shop'"),
        ),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn module_names_complete_in_php_and_in_a_module_xml() {
    let source = STATUS.replace("isEnabled('Other_Thing')", "isEnabled('')");
    let (backend, dir) = store(&[(STATUS_PATH, &source)]).await;
    let uri = uri_for(&dir, STATUS_PATH);
    let at = position_in(&source, "isEnabled('')", "isEnabled('".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["Acme_Shop", "Magento_Theme"]);

    let source = MODULE_XML.replace("name=\"Other_Thing\"", "name=\"Mag\"");
    let uri = uri_for(&dir, MODULE_XML_PATH);
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, "name=\"Mag\"", "name=\"Mag".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["Magento_Theme"]);
}

#[tokio::test]
async fn hover_shows_the_folder_of_a_module() {
    let (backend, dir) = store(&[(STATUS_PATH, STATUS)]).await;
    let at = inside(STATUS, "isEnabled('Magento_Theme')");
    let hover = hover_text_at(&backend, &uri_for(&dir, STATUS_PATH), at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("Folder: `vendor/magento/module-theme`"),
        "{hover}"
    );
}

/// The messages of the unknown-module diagnostics in `out`, by line.
fn unknown_modules(out: &[Diagnostic]) -> Vec<(u32, String)> {
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_module"))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_module_the_project_lacks_is_reported_where_magento_needs_it() {
    let (backend, dir) = store(&[(STATUS_PATH, STATUS), (MODULE_XML_PATH, MODULE_XML)]).await;

    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, STATUS_PATH).as_str(), STATUS, &mut out);
    // `getDir()` throws for a module that is not registered.  A module of a
    // vendor the project has none of is not known to be wrong, and
    // `isEnabled()` asks whether a module is installed.
    assert_eq!(
        unknown_modules(&out),
        vec![(
            line_of(STATUS, "'Magento_Nowhere'"),
            "Unknown module 'Magento_Nowhere'".to_string()
        )]
    );

    // A template of a module that is not there is not found.
    let block = BLOCK.replace("Magento_Theme::html", "Magento_Nowhere::html");
    let block_uri = uri_for(&dir, BLOCK_PATH);
    open_document(&backend, &block_uri, "php", &block).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(block_uri.as_str(), &block, &mut out);
    assert_eq!(
        unknown_modules(&out),
        vec![(
            line_of(&block, "Magento_Nowhere"),
            "Unknown module 'Magento_Nowhere'".to_string()
        )]
    );

    // The module loader skips a module the sequence names that is not
    // installed.
    let uri = uri_for(&dir, MODULE_XML_PATH);
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri.as_str(), MODULE_XML, &mut out);
    assert_eq!(unknown_modules(&out), vec![]);

    // A module declares itself by the name it registers, which is reported
    // as a mismatch rather than as an unknown module.
    let misnamed = MODULE_XML.replace("name=\"Acme_Shop\"", "name=\"Acme_Shopp\"");
    open_document(&backend, &uri, "xml", &misnamed).await;
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri.as_str(), &misnamed, &mut out);
    assert_eq!(unknown_modules(&out), vec![]);
    let mismatched: Vec<(u32, String)> = out
        .iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_module_name"),
        )
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();
    assert_eq!(
        mismatched,
        vec![(
            line_of(&misnamed, "Acme_Shopp"),
            "The module is registered as 'Acme_Shop' in registration.php, so Magento cannot find the folder of 'Acme_Shopp'".to_string()
        )]
    );
}

const ROUTES_PATH: &str = "app/code/Acme/Shop/etc/frontend/routes.xml";

const ROUTES: &str = r#"<?xml version="1.0"?>
<config>
    <router id="standard">
        <route id="acme" frontName="acme">
            <module name="Acme_Shop" before="Magento_Theme"/>
        </route>
    </router>
</config>
"#;

const MENU_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/menu.xml";

const MENU: &str = r#"<?xml version="1.0"?>
<config>
    <menu>
        <add id="Acme_Shop::orders" title="Orders" module="Magento_Theme" resource="Acme_Shop::orders"/>
    </menu>
</config>
"#;

const APP_CONFIG_PATH: &str = "app/etc/config.php";

const APP_CONFIG: &str = "<?php\nreturn [\n    'modules' => [\n        'Acme_Shop' => 1,\n        'Magento_Theme' => 0,\n    ],\n    'scopes' => [],\n];\n";

#[tokio::test]
async fn module_names_lead_to_their_registration_from_routes_menus_and_the_app_config() {
    let (backend, dir) = store(&[
        (ROUTES_PATH, ROUTES),
        (MENU_PATH, MENU),
        (APP_CONFIG_PATH, APP_CONFIG),
    ])
    .await;
    let core = vec![registration_range(CORE_REGISTRATION_PATH, "Magento_Theme")];
    let own = vec![registration_range(REGISTRATION_PATH, "Acme_Shop")];
    let at = inside(ROUTES, "name=\"Acme_Shop\"");
    assert_eq!(definitions(&backend, &dir, ROUTES_PATH, at).await, own);
    let at = inside(ROUTES, "before=\"Magento_Theme\"");
    assert_eq!(definitions(&backend, &dir, ROUTES_PATH, at).await, core);
    let at = inside(MENU, "module=\"Magento_Theme\"");
    assert_eq!(definitions(&backend, &dir, MENU_PATH, at).await, core);
    let at = inside(APP_CONFIG, "'Acme_Shop' => 1");
    assert_eq!(definitions(&backend, &dir, APP_CONFIG_PATH, at).await, own);
    let at = inside(APP_CONFIG, "'Magento_Theme' => 0");
    assert_eq!(definitions(&backend, &dir, APP_CONFIG_PATH, at).await, core);
}

#[tokio::test]
async fn module_names_complete_as_keys_of_the_app_config_modules() {
    let (backend, dir) = store(&[]).await;
    let uri = uri_for(&dir, APP_CONFIG_PATH);
    let complete = async |source: &str, needle: &str, offset: usize| {
        open_document(&backend, &uri, "php", source).await;
        let at = position_in(source, needle, offset);
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await)
    };

    let source = APP_CONFIG.replace("'Magento_Theme' => 0,", "'Mag");
    assert_eq!(complete(&source, "'Mag", 4).await, vec!["Magento_Theme"]);
    // The first key, in the legacy spelling.
    let source = "<?php\nreturn array('modules' => array('', 'Acme_Shop' => 1));\n";
    assert_eq!(
        complete(source, "array(''", "array('".len()).await,
        vec!["Acme_Shop", "Magento_Theme"]
    );
    // A value, and a key of another entry, name no module.
    let source = "<?php\nreturn ['modules' => ['Acme_Shop' => ''], 'scopes' => ['']];\n";
    assert!(complete(source, "=> ''", "=> '".len()).await.is_empty());
    assert!(complete(source, "['']", 2).await.is_empty());
}

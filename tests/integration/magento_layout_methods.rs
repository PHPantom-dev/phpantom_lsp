//! The methods a Magento layout calls: an `<action>`'s method on its block,
//! of the class a `<referenceBlock>` gets from the layout that declares the
//! block, and a `helper` argument's `Class::method`.  They navigate, show up
//! in Find References, rename, and complete the class's public methods, and
//! one Magento cannot call is reported, leaving alone what a block's data
//! accessors answer.

use crate::common::{
    completion_response, initialize_with_options, message_text, open_document, rename,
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

const DEFAULT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/default.xml";

const DEFAULT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceContainer name="header">
            <block class="Acme\Shop\Block\Links" name="acme.links">
                <action method="addLink"/>
            </block>
            <block class="Acme\Shop\Block\Links" name="acme.links.other"/>
            <block class="Acme\Shop\Block\Links" name="acme.links.other"/>
        </referenceContainer>
    </body>
</page>
"#;

const CART_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const CART: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceBlock name="acme.links">
            <action method="setActive">
                <argument name="path" xsi:type="string">acme/cart</argument>
            </action>
            <arguments>
                <argument name="title" xsi:type="helper" helper="Acme\Shop\Helper\Data::getTitle"/>
            </arguments>
        </referenceBlock>
    </body>
</page>
"#;

const LINKS_PATH: &str = "app/code/Acme/Shop/Block/Links.php";

const LINKS: &str = r#"<?php
namespace Acme\Shop\Block;

class Links extends \Magento\Framework\View\Element\Template
{
    public function setActive($path) { return $this; }

    public function addLink() { return $this; }

    protected function prepare() {}
}
"#;

const HELPER_PATH: &str = "app/code/Acme/Shop/Helper/Data.php";

const HELPER: &str = r#"<?php
namespace Acme\Shop\Helper;

class Data
{
    public function getTitle(): string { return ''; }

    protected function secret(): string { return ''; }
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
    (DEFAULT_PATH, DEFAULT),
    (CART_PATH, CART),
    (LINKS_PATH, LINKS),
    (HELPER_PATH, HELPER),
    (
        "lib/Magento/Framework/DataObject.php",
        "<?php\nnamespace Magento\\Framework;\nclass DataObject {\n    public function setData($key, $value = null) { return $this; }\n    public function __call($method, $args) {}\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Element/AbstractBlock.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\nabstract class AbstractBlock extends \\Magento\\Framework\\DataObject {\n    public function toHtml() { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Element/Template.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\nclass Template extends AbstractBlock {\n    public function setTemplate($template) { return $this; }\n}\n",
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

#[tokio::test]
async fn an_action_goes_to_the_method_of_its_block() {
    let (backend, dir) = store(&[(CART_PATH, CART), (DEFAULT_PATH, DEFAULT)]).await;
    // The `<referenceBlock>` names no class, which the declaration gives.
    assert_eq!(
        definition(
            &backend,
            &dir,
            CART_PATH,
            position_in(CART, "\"setActive\"", 3)
        )
        .await,
        vec![(LINKS_PATH.to_string(), line_of(LINKS, "function setActive"))]
    );
    assert_eq!(
        definition(
            &backend,
            &dir,
            DEFAULT_PATH,
            position_in(DEFAULT, "\"addLink\"", 3)
        )
        .await,
        vec![(LINKS_PATH.to_string(), line_of(LINKS, "function addLink"))]
    );
}

#[tokio::test]
async fn a_helper_argument_goes_to_the_helper_method() {
    let (backend, dir) = store(&[(CART_PATH, CART)]).await;
    assert_eq!(
        definition(&backend, &dir, CART_PATH, position_in(CART, "getTitle", 3)).await,
        vec![(
            HELPER_PATH.to_string(),
            line_of(HELPER, "function getTitle")
        )]
    );
}

#[tokio::test]
async fn references_and_renames_of_a_block_method_include_the_layouts() {
    let (backend, dir) = store(&[(LINKS_PATH, LINKS)]).await;
    let at = position_in(LINKS, "setActive", 2);
    let mut found: Vec<(String, u32)> = references_at(&backend, &uri_for(&dir, LINKS_PATH), at)
        .await
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    assert_eq!(
        found,
        vec![
            (LINKS_PATH.to_string(), line_of(LINKS, "function setActive")),
            (CART_PATH.to_string(), line_of(CART, "setActive")),
        ]
    );

    let edit = rename(
        &backend,
        &uri_for(&dir, LINKS_PATH),
        at.line,
        at.character,
        "setCurrent",
    )
    .await
    .expect("an edit");
    let mut edited: Vec<(String, u32, String)> = edit
        .changes
        .expect("changes")
        .iter()
        .flat_map(|(uri, edits)| {
            edits.iter().map(|edit| {
                (
                    relative(&dir, uri),
                    edit.range.start.line,
                    edit.new_text.clone(),
                )
            })
        })
        .collect();
    edited.sort();
    assert_eq!(
        edited,
        vec![
            (
                LINKS_PATH.to_string(),
                line_of(LINKS, "function setActive"),
                "setCurrent".to_string()
            ),
            (
                CART_PATH.to_string(),
                line_of(CART, "setActive"),
                "setCurrent".to_string()
            ),
        ]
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
    let layout = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceBlock name="acme.links">
            <action method="setActive"/>
            <action method="setLabel"/>
            <action method="hasLabel"/>
            <action method="activate"/>
            <action method="prepare"/>
            <action method="prepareLabel"/>
        </referenceBlock>
        <referenceBlock name="acme.unknown">
            <action method="activate"/>
        </referenceBlock>
        <block name="acme.plain">
            <action method="addLabel"/>
        </block>
        <block class="Acme\Shop\Block\Links" name="acme.own">
            <arguments>
                <argument name="a" xsi:type="helper" helper="Acme\Shop\Helper\Data::getTitle"/>
                <argument name="b" xsi:type="helper" helper="Acme\Shop\Helper\Data::getMissing"/>
                <argument name="c" xsi:type="helper" helper="\Acme\Shop\Helper\Data::secret"/>
            </arguments>
        </block>
    </body>
</page>
"#;
    let (backend, dir) = store(&[(CART_PATH, layout)]).await;
    // A data accessor's name is stored as data, and a block whose class
    // the layouts do not give is left alone.
    assert_eq!(
        unknown_members(&backend, &dir, CART_PATH, layout),
        vec![
            (
                line_of(layout, "\"activate\""),
                "Method Acme\\Shop\\Block\\Links::activate() not found".to_string()
            ),
            (
                line_of(layout, "\"prepare\""),
                "Method Acme\\Shop\\Block\\Links::prepare() is protected, so Magento cannot call it"
                    .to_string()
            ),
            (
                line_of(layout, "\"prepareLabel\""),
                "Method Acme\\Shop\\Block\\Links::prepareLabel() not found".to_string()
            ),
            (
                line_of(layout, "\"addLabel\""),
                "Method Magento\\Framework\\View\\Element\\Template::addLabel() not found"
                    .to_string()
            ),
            (
                line_of(layout, "getMissing"),
                "Method Acme\\Shop\\Helper\\Data::getMissing() not found".to_string()
            ),
            (
                line_of(layout, "::secret"),
                "Method Acme\\Shop\\Helper\\Data::secret() is protected, so Magento cannot call it"
                    .to_string()
            ),
        ]
    );
    assert!(unknown_members(&backend, &dir, DEFAULT_PATH, DEFAULT).is_empty());
}

#[tokio::test]
async fn an_action_and_a_helper_complete_the_public_methods() {
    let (backend, dir) = store(&[(DEFAULT_PATH, DEFAULT)]).await;
    let uri = uri_for(&dir, CART_PATH);

    let source = CART.replace("method=\"setActive\"", "method=\"set\"");
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, "method=\"set\"", "method=\"set".len());
    assert_eq!(
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await),
        vec!["setActive", "setData", "setTemplate"]
    );

    let source = CART.replace("Data::getTitle", "Data::get");
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, "Data::get", "Data::get".len());
    assert_eq!(
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await),
        vec!["getTitle"]
    );
}

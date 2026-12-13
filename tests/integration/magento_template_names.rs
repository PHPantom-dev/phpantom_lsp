//! Magento template names: navigation to every version of the template
//! file, Find References, completion, hover, rename, and the names with no
//! file, in a block's `setTemplate()` and `$_template` and in a layout.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, message_text, open_document,
    rename_result, response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const BLOCK_PATH: &str = "app/code/Acme/Shop/Block/Cart.php";

const BLOCK: &str = r#"<?php
namespace Acme\Shop\Block;

use Magento\Framework\View\Element\Template;

class Cart extends Template
{
    protected $_template = 'cart.phtml';

    public function compact(Template $other): void
    {
        $this->setTemplate('cart/compact.phtml');
        $this->setTemplate('Magento_Catalog::product/view.phtml');
        $other->setTemplate('Acme_Shop::cart.phtml');
        $other->setTemplate('other.phtml');
        $this->setTemplate('Other_Module::missing.phtml');
        $this->setTemplate('Magento_Catalog::missing.phtml');
    }
}
"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <block class="Acme\Shop\Block\Cart" name="acme.cart" template="cart.phtml"/>
        <block class="Acme\Shop\Block\Cart" name="acme.sidebar">
            <arguments>
                <argument name="template" xsi:type="string">Acme_Shop::sidebar.phtml</argument>
            </arguments>
        </block>
        <referenceBlock name="product.info" template="Magento_Catalog::product/view.phtml"/>
    </body>
</page>
"#;

const MODULE_TEMPLATE: &str = "app/code/Acme/Shop/view/frontend/templates/cart.phtml";
const THEME_TEMPLATE: &str = "app/design/frontend/Acme/luma_child/Acme_Shop/templates/cart.phtml";
const CORE_TEMPLATE: &str =
    "vendor/magento/module-catalog/view/frontend/templates/product/view.phtml";

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/design/frontend/Acme/luma_child/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::THEME, 'frontend/Acme/luma_child', __DIR__);\n",
    ),
    (BLOCK_PATH, BLOCK),
    (LAYOUT_PATH, LAYOUT),
    (MODULE_TEMPLATE, "<?php /* the cart */ ?>\n"),
    (
        "app/code/Acme/Shop/view/frontend/templates/cart/compact.phtml",
        "<?php /* compact */ ?>\n",
    ),
    (THEME_TEMPLATE, "<?php /* the theme's cart */ ?>\n"),
    (
        "lib/Magento/Framework/View/Element/Template.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\nclass Template {\n    public function setTemplate($template) { return $this; }\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-catalog/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-catalog/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Catalog', __DIR__);\n",
    ),
    (CORE_TEMPLATE, "<?php /* the product */ ?>\n"),
];

/// A store holding the module, a theme, and a core module in `vendor/`,
/// with `open` open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = write_store();
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    open_all(&backend, &dir, open).await;
    (backend, dir)
}

/// [`store`], for an editor that can move files.
async fn store_moving_files(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = write_store();
    let backend = Backend::new_test();
    #[allow(deprecated)] // `root_uri` is what this generation of clients sends
    let params = InitializeParams {
        root_uri: Some(Uri::from_file_path(dir.path()).unwrap()),
        capabilities: ClientCapabilities {
            workspace: Some(WorkspaceClientCapabilities {
                workspace_edit: Some(WorkspaceEditClientCapabilities {
                    resource_operations: Some(vec![ResourceOperationKind::Rename]),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    backend.initialize(params).await.unwrap();
    backend.initialized(InitializedParams {}).await;
    open_all(&backend, &dir, open).await;
    (backend, dir)
}

fn write_store() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    dir
}

async fn open_all(backend: &Backend, dir: &tempfile::TempDir, open: &[(&str, &str)]) {
    for (path, source) in open {
        let language = if path.ends_with(".xml") { "xml" } else { "php" };
        open_document(backend, &uri_for(dir, path), language, source).await;
    }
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

async fn definition_files(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    position: Position,
) -> Vec<String> {
    let mut found: Vec<String> = definitions_at(backend, &uri_for(dir, path), position)
        .await
        .iter()
        .map(|location| relative(dir, &location.uri))
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn a_blocks_template_goes_to_every_version_of_the_file() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)]).await;

    // Without its module, the name is the block's own module's.
    let found = definition_files(
        &backend,
        &dir,
        BLOCK_PATH,
        position_in(BLOCK, "'cart.phtml'", 2),
    )
    .await;
    assert_eq!(found, vec![MODULE_TEMPLATE, THEME_TEMPLATE]);

    let found = definition_files(
        &backend,
        &dir,
        BLOCK_PATH,
        position_in(BLOCK, "cart/compact.phtml", 2),
    )
    .await;
    assert_eq!(
        found,
        vec!["app/code/Acme/Shop/view/frontend/templates/cart/compact.phtml"]
    );

    // A core module's template, in `vendor/`.
    let found = definition_files(
        &backend,
        &dir,
        BLOCK_PATH,
        position_in(
            BLOCK,
            "Magento_Catalog::product",
            "Magento_Catalog::".len() + 2,
        ),
    )
    .await;
    assert_eq!(found, vec![CORE_TEMPLATE]);

    // Another block's template is read with its module only.
    let found = definition_files(
        &backend,
        &dir,
        BLOCK_PATH,
        position_in(BLOCK, "'Acme_Shop::cart.phtml'", "'Acme_Shop::".len() + 1),
    )
    .await;
    assert_eq!(found, vec![MODULE_TEMPLATE, THEME_TEMPLATE]);
    let found = definition_files(
        &backend,
        &dir,
        BLOCK_PATH,
        position_in(BLOCK, "other.phtml", 2),
    )
    .await;
    assert!(found.is_empty(), "{found:?}");
}

#[tokio::test]
async fn a_layouts_template_goes_to_the_file_of_the_blocks_module() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let found = definition_files(
        &backend,
        &dir,
        LAYOUT_PATH,
        position_in(LAYOUT, "template=\"cart.phtml\"", "template=\"".len() + 2),
    )
    .await;
    assert_eq!(found, vec![MODULE_TEMPLATE, THEME_TEMPLATE]);

    let found = definition_files(
        &backend,
        &dir,
        LAYOUT_PATH,
        position_in(
            LAYOUT,
            "Magento_Catalog::product",
            "Magento_Catalog::".len() + 2,
        ),
    )
    .await;
    assert_eq!(found, vec![CORE_TEMPLATE]);
}

#[tokio::test]
async fn references_list_every_name_of_the_template_and_its_files() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, BLOCK_PATH),
        position_in(BLOCK, "'cart.phtml'", 2),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();

    assert_eq!(
        found,
        vec![
            (BLOCK_PATH.to_string(), line_of(BLOCK, "'cart.phtml'")),
            (
                BLOCK_PATH.to_string(),
                line_of(BLOCK, "'Acme_Shop::cart.phtml'")
            ),
            (
                LAYOUT_PATH.to_string(),
                line_of(LAYOUT, "template=\"cart.phtml\"")
            ),
            (MODULE_TEMPLATE.to_string(), 0),
            (THEME_TEMPLATE.to_string(), 0),
        ]
    );
}

#[tokio::test]
async fn set_template_completes_the_template_names() {
    let source = BLOCK.replace("'cart/compact.phtml'", "'ca'");
    let (backend, dir) = store(&[(BLOCK_PATH, &source)]).await;
    let uri = uri_for(&dir, BLOCK_PATH);
    let at = position_in(&source, "setTemplate('ca'", "setTemplate('ca".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(
        labels,
        vec!["cart.phtml".to_string(), "cart/compact.phtml".to_string()]
    );

    let source = BLOCK.replace("'cart/compact.phtml'", "'Magento_'");
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(
        &source,
        "setTemplate('Magento_'",
        "setTemplate('Magento_".len(),
    );
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(
        labels,
        vec!["Magento_Catalog::product/view.phtml".to_string()]
    );

    let source = BLOCK.replace("$_template = 'cart.phtml'", "$_template = 'Acme_Shop::c'");
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(&source, "'Acme_Shop::c'", "'Acme_Shop::c".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(
        labels,
        vec![
            "Acme_Shop::cart.phtml".to_string(),
            "Acme_Shop::cart/compact.phtml".to_string()
        ]
    );
}

#[tokio::test]
async fn a_layout_completes_the_template_names() {
    let source = LAYOUT.replace(
        "template=\"Magento_Catalog::product/view.phtml\"",
        "template=\"Mag\"",
    );
    let (backend, dir) = store(&[(LAYOUT_PATH, &source)]).await;
    let uri = uri_for(&dir, LAYOUT_PATH);
    let at = position_in(&source, "template=\"Mag\"", "template=\"Mag".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(
        labels,
        vec!["Magento_Catalog::product/view.phtml".to_string()]
    );
}

#[tokio::test]
async fn hover_on_a_template_lists_its_files() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)]).await;
    let uri = uri_for(&dir, BLOCK_PATH);
    let at = position_in(BLOCK, "'cart.phtml'", 2);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("Acme_Shop::cart.phtml"), "{hover}");
    assert!(
        hover.contains(&format!("- `{MODULE_TEMPLATE}`\n- `{THEME_TEMPLATE}`")),
        "{hover}"
    );
}

#[tokio::test]
async fn a_template_with_no_file_is_reported_in_a_module_the_project_has() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)]).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, BLOCK_PATH).as_str(), BLOCK, &mut out);
    let messages: Vec<(u32, String)> = out
        .iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_template"),
        )
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();

    // A module the project lacks may well have the template.
    assert_eq!(
        messages,
        vec![(
            line_of(BLOCK, "Magento_Catalog::missing.phtml"),
            "Unknown template 'Magento_Catalog::missing.phtml'".to_string()
        )]
    );
}

#[tokio::test]
async fn a_layouts_template_with_no_file_is_reported() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let uri = uri_for(&dir, LAYOUT_PATH);
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri.as_str(), LAYOUT, &mut out);
    let messages: Vec<(u32, String)> = out
        .iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_template"),
        )
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();
    assert_eq!(
        messages,
        vec![(
            line_of(LAYOUT, "Acme_Shop::sidebar.phtml"),
            "Unknown template 'Acme_Shop::sidebar.phtml'".to_string()
        )]
    );
}

/// The position just inside the template path after the `::` in
/// `needle`, or at its start when it has no module.
fn in_path(content: &str, needle: &str) -> Position {
    let skip = needle.find("::").map_or(1, |at| at + 3);
    position_in(content, needle, skip)
}

#[tokio::test]
async fn renaming_a_template_renames_its_names_and_moves_its_files() {
    let (backend, dir) = store_moving_files(&[(BLOCK_PATH, BLOCK), (LAYOUT_PATH, LAYOUT)]).await;
    let at = in_path(BLOCK, "'cart.phtml'");
    let edit = rename_result(
        &backend,
        &uri_for(&dir, BLOCK_PATH),
        at.line,
        at.character,
        "cart/full.phtml",
    )
    .await
    .expect("the rename should not be refused")
    .expect("the template should be renamed");

    let mut moves = Vec::new();
    let mut edited = Vec::new();
    for change in edit.document_changes.into_iter().flatten() {
        match change {
            DocumentChange::RenameFile(rename) => {
                let new_path = rename.new_uri.to_file_path().unwrap();
                moves.push((
                    relative(&dir, &rename.old_uri),
                    new_path
                        .strip_prefix(dunce::canonicalize(dir.path()).unwrap())
                        .or_else(|_| new_path.strip_prefix(dir.path()))
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                ));
            }
            DocumentChange::TextDocumentEdit(edit) => {
                let file = relative(&dir, &edit.text_document.text_document_identifier.uri);
                for edit in edit.edits {
                    let Edit::TextEdit(edit) = edit else {
                        panic!("an annotated edit");
                    };
                    assert_eq!(edit.new_text, "cart/full.phtml");
                    edited.push((file.clone(), edit.range.start.line));
                }
            }
            other => panic!("unexpected change {other:?}"),
        }
    }
    moves.sort();
    edited.sort();

    // The module's version and the theme's move, and a name written
    // without its module is renamed as written.
    assert_eq!(
        moves,
        vec![
            (
                MODULE_TEMPLATE.to_string(),
                "app/code/Acme/Shop/view/frontend/templates/cart/full.phtml".to_string()
            ),
            (
                THEME_TEMPLATE.to_string(),
                "app/design/frontend/Acme/luma_child/Acme_Shop/templates/cart/full.phtml"
                    .to_string()
            ),
        ]
    );
    assert_eq!(
        edited,
        vec![
            (BLOCK_PATH.to_string(), line_of(BLOCK, "'cart.phtml'")),
            (
                BLOCK_PATH.to_string(),
                line_of(BLOCK, "'Acme_Shop::cart.phtml'")
            ),
            (
                LAYOUT_PATH.to_string(),
                line_of(LAYOUT, "template=\"cart.phtml\"")
            ),
        ]
    );
}

#[tokio::test]
async fn a_template_is_not_renamed_onto_another_or_out_of_vendor() {
    let (backend, dir) = store_moving_files(&[(BLOCK_PATH, BLOCK)]).await;
    let uri = uri_for(&dir, BLOCK_PATH);
    let at = in_path(BLOCK, "'cart.phtml'");
    let refused = rename_result(&backend, &uri, at.line, at.character, "cart/compact.phtml").await;
    assert!(refused.is_err(), "{refused:?}");
    let refused = rename_result(&backend, &uri, at.line, at.character, "../cart.phtml").await;
    assert!(refused.is_err(), "{refused:?}");

    let at = in_path(BLOCK, "'Magento_Catalog::product/view.phtml'");
    let result = rename_result(&backend, &uri, at.line, at.character, "product/page.phtml").await;
    assert!(matches!(result, Ok(None)), "{result:?}");
}

#[tokio::test]
async fn a_template_is_not_renamed_by_an_editor_that_cannot_move_its_files() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)]).await;
    let at = in_path(BLOCK, "'cart.phtml'");
    let result = rename_result(
        &backend,
        &uri_for(&dir, BLOCK_PATH),
        at.line,
        at.character,
        "cart/full.phtml",
    )
    .await;
    assert!(matches!(result, Ok(None)), "{result:?}");
}

//! "Add view model" for a Magento layout block: the class it creates in a
//! module of the project's own, and the `view_model` argument it gives the
//! block.

use crate::common::{find_actions, get_code_actions_at, open_document};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/",
        "Magento\\Checkout\\": "vendor/magento/module-checkout/"
    } }
}"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <block class="Acme\Shop\Block\Cart" name="acme.cart.summary" template="Acme_Shop::cart/summary.phtml"/>
        <block class="Acme\Shop\Block\Cart" name="acme.cart.items">
            <arguments>
                <argument name="limit" xsi:type="number">10</argument>
            </arguments>
        </block>
        <referenceBlock name="acme.cart.totals">
            <action method="setTemplate">
                <argument name="template" xsi:type="string">Acme_Shop::totals.phtml</argument>
            </action>
        </referenceBlock>
        <block name="acme.cart.modelled" template="Acme_Shop::modelled.phtml">
            <arguments>
                <argument name="view_model" xsi:type="object">Acme\Shop\ViewModel\Modelled</argument>
            </arguments>
        </block>
    </body>
</page>
"#;

const THEME_LAYOUT_PATH: &str =
    "app/design/frontend/Acme/luma_child/Magento_Checkout/layout/checkout_cart_index.xml";

const THEME_LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceBlock name="acme.cart.summary" template="Acme_Shop::cart/compact.phtml"/>
        <referenceBlock name="checkout.cart"/>
    </body>
</page>
"#;

const CORE_LAYOUT_PATH: &str =
    "vendor/magento/module-checkout/view/frontend/layout/checkout_cart_index.xml";

const CORE_LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <block class="Magento\Checkout\Block\Cart" name="checkout.cart"/>
    </body>
</page>
"#;

fn registration(kind: &str, name: &str) -> String {
    format!(
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::{kind}, '{name}', __DIR__);\n"
    )
}

/// A store with the module, a theme of its own, and core's checkout, with
/// `open` open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let files: Vec<(&str, String)> = vec![
        (
            "app/code/Acme/Shop/registration.php",
            registration("MODULE", "Acme_Shop"),
        ),
        (
            "app/code/Acme/Shop/Block/Cart.php",
            "<?php\nnamespace Acme\\Shop\\Block;\nclass Cart extends \\Magento\\Framework\\View\\Element\\Template {}\n".to_string(),
        ),
        (
            "app/design/frontend/Acme/luma_child/registration.php",
            registration("THEME", "frontend/Acme/luma_child"),
        ),
        (
            "vendor/composer/autoload_files.php",
            "<?php\n$vendorDir = dirname(__DIR__);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-checkout/registration.php',\n);\n".to_string(),
        ),
        (
            "vendor/magento/module-checkout/registration.php",
            registration("MODULE", "Magento_Checkout"),
        ),
        (
            "vendor/magento/module-checkout/Block/Cart.php",
            "<?php\nnamespace Magento\\Checkout\\Block;\nclass Cart extends \\Magento\\Framework\\View\\Element\\Template {}\n".to_string(),
        ),
        (CORE_LAYOUT_PATH, CORE_LAYOUT.to_string()),
        (LAYOUT_PATH, LAYOUT.to_string()),
        (THEME_LAYOUT_PATH, THEME_LAYOUT.to_string()),
        (
            "lib/Magento/Framework/View/Element/Template.php",
            "<?php\nnamespace Magento\\Framework\\View\\Element;\nclass Template {}\n".to_string(),
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in &files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    #[allow(deprecated)] // `root_uri` is what this generation of clients sends
    let params = InitializeParams {
        root_uri: Some(Uri::from_file_path(dir.path()).unwrap()),
        capabilities: ClientCapabilities {
            workspace: Some(WorkspaceClientCapabilities {
                workspace_edit: Some(WorkspaceEditClientCapabilities {
                    resource_operations: Some(vec![ResourceOperationKind::Create]),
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
    for (path, source) in open {
        open_document(&backend, &uri_for(&dir, path), "xml", source).await;
    }
    (backend, dir)
}

/// What the action offered at `needle` of the open file `path` does: the
/// files it creates, the new class's text, and the edit to the layout with
/// the range it replaces.  `None` when none is offered.
fn view_model_action(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
) -> Option<(String, Vec<String>, String, Range, String)> {
    let position = position_in(content, needle, 1);
    let uri = uri_for(dir, path);
    let offered = get_code_actions_at(
        backend,
        uri.as_str(),
        content,
        position.line,
        position.character,
    );
    let actions = find_actions(&offered, "Add view model");
    assert!(actions.len() <= 1, "more than one action: {actions:?}");
    let action = actions.first()?;
    let root = dunce::canonicalize(dir.path()).unwrap();
    let relative = |uri: &Uri| {
        let file = uri.to_file_path().unwrap();
        file.strip_prefix(&root)
            .or_else(|_| file.strip_prefix(dir.path()))
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut created = Vec::new();
    let mut class = String::new();
    let mut layout_edit = None;
    for change in action
        .edit
        .as_ref()
        .and_then(|edit| edit.document_changes.as_ref())
        .expect("document changes")
    {
        match change {
            DocumentChange::CreateFile(create) => created.push(relative(&create.uri)),
            DocumentChange::TextDocumentEdit(edit) => {
                let file = relative(&edit.text_document.text_document_identifier.uri);
                for edit in &edit.edits {
                    let Edit::TextEdit(edit) = edit else { continue };
                    if file == path {
                        layout_edit = Some((edit.range, edit.new_text.clone()));
                    } else {
                        class = edit.new_text.clone();
                    }
                }
            }
            _ => {}
        }
    }
    let (range, text) = layout_edit.expect("an edit to the layout");
    Some((action.title.clone(), created, class, range, text))
}

#[tokio::test]
async fn an_empty_block_gets_arguments_and_a_new_view_model() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let (title, created, class, range, text) =
        view_model_action(&backend, &dir, LAYOUT_PATH, LAYOUT, "acme.cart.summary").unwrap();
    assert_eq!(title, "Add view model to block 'acme.cart.summary'");
    assert_eq!(
        created,
        vec!["app/code/Acme/Shop/ViewModel/AcmeCartSummary.php"]
    );
    assert_eq!(
        class,
        "<?php\n\ndeclare(strict_types=1);\n\nnamespace Acme\\Shop\\ViewModel;\n\nuse Magento\\Framework\\View\\Element\\Block\\ArgumentInterface;\n\nclass AcmeCartSummary implements ArgumentInterface\n{\n}\n"
    );
    // The `/>` closing the block is replaced.
    assert_eq!(range.start.line, 3);
    assert_eq!(range.start.line, range.end.line);
    assert_eq!(
        text,
        ">\n            \
            <arguments>\n                \
            <argument name=\"view_model\" xsi:type=\"object\">Acme\\Shop\\ViewModel\\AcmeCartSummary</argument>\n            \
            </arguments>\n        \
            </block>"
    );
}

#[tokio::test]
async fn a_block_with_arguments_gets_one_more() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let (_, _, _, range, text) =
        view_model_action(&backend, &dir, LAYOUT_PATH, LAYOUT, "acme.cart.items").unwrap();
    assert_eq!(range.start, range.end);
    assert_eq!(range.start.line, 5);
    assert_eq!(
        text,
        "\n                <argument name=\"view_model\" xsi:type=\"object\">Acme\\Shop\\ViewModel\\AcmeCartItems</argument>"
    );
}

#[tokio::test]
async fn a_reference_with_children_and_no_arguments_gets_them_first() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let (_, _, _, range, text) =
        view_model_action(&backend, &dir, LAYOUT_PATH, LAYOUT, "acme.cart.totals").unwrap();
    assert_eq!(range.start, range.end);
    assert_eq!(range.start.line, 9);
    assert_eq!(
        text,
        "\n            <arguments>\n                <argument name=\"view_model\" xsi:type=\"object\">Acme\\Shop\\ViewModel\\AcmeCartTotals</argument>\n            </arguments>"
    );
}

#[tokio::test]
async fn a_block_with_a_view_model_offers_nothing() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    assert!(view_model_action(&backend, &dir, LAYOUT_PATH, LAYOUT, "acme.cart.modelled").is_none());
}

#[tokio::test]
async fn outside_a_block_tag_offers_nothing() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    assert!(view_model_action(&backend, &dir, LAYOUT_PATH, LAYOUT, "\"limit\"").is_none());
    assert!(view_model_action(&backend, &dir, LAYOUT_PATH, LAYOUT, "<body>").is_none());
}

#[tokio::test]
async fn a_theme_layout_writes_to_the_module_of_the_blocks_class() {
    let (backend, dir) = store(&[(THEME_LAYOUT_PATH, THEME_LAYOUT)]).await;
    let (_, created, _, _, text) = view_model_action(
        &backend,
        &dir,
        THEME_LAYOUT_PATH,
        THEME_LAYOUT,
        "acme.cart.summary",
    )
    .unwrap();
    assert_eq!(
        created,
        vec!["app/code/Acme/Shop/ViewModel/AcmeCartSummary.php"]
    );
    assert!(
        text.ends_with("</arguments>\n        </referenceBlock>"),
        "{text}"
    );
}

#[tokio::test]
async fn a_theme_layout_on_a_core_block_offers_nothing() {
    let (backend, dir) = store(&[(THEME_LAYOUT_PATH, THEME_LAYOUT)]).await;
    assert!(
        view_model_action(
            &backend,
            &dir,
            THEME_LAYOUT_PATH,
            THEME_LAYOUT,
            "checkout.cart"
        )
        .is_none()
    );
}

#[tokio::test]
async fn a_core_modules_layout_offers_nothing() {
    let (backend, dir) = store(&[(CORE_LAYOUT_PATH, CORE_LAYOUT)]).await;
    assert!(
        view_model_action(
            &backend,
            &dir,
            CORE_LAYOUT_PATH,
            CORE_LAYOUT,
            "checkout.cart"
        )
        .is_none()
    );
}

#[tokio::test]
async fn a_taken_class_name_is_numbered() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let taken = dir
        .path()
        .join("app/code/Acme/Shop/ViewModel/AcmeCartSummary.php");
    std::fs::create_dir_all(taken.parent().unwrap()).unwrap();
    std::fs::write(&taken, "<?php\n").unwrap();
    let (_, created, _, _, text) =
        view_model_action(&backend, &dir, LAYOUT_PATH, LAYOUT, "acme.cart.summary").unwrap();
    assert_eq!(
        created,
        vec!["app/code/Acme/Shop/ViewModel/AcmeCartSummary2.php"]
    );
    assert!(text.contains("AcmeCartSummary2</argument>"), "{text}");
}

//! "Extend layout in theme" and "Override layout in theme" for a Magento
//! layout file.

use crate::common::{find_actions_containing, get_code_actions_at, open_document};
use crate::navigation_helpers::uri_for;
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<!-- The cart page. -->
<page xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" layout="1column" xsi:noNamespaceSchemaLocation="urn:magento:framework:View/Layout/etc/page_configuration.xsd">
    <body>
        <block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml"/>
    </body>
</page>
"#;

const LUMA_LAYOUT_PATH: &str =
    "vendor/magento/theme-frontend-luma/Acme_Shop/layout/acme_cart_index.xml";

const LUMA_LAYOUT: &str = r#"<?xml version="1.0"?>
<layout xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="urn:magento:framework:View/Layout/etc/layout_generic.xsd">
    <container name="root"/>
</layout>
"#;

const CHILD: &str = "frontend/Acme/luma_child";
const PLAIN: &str = "frontend/Acme/plain";

fn registration(kind: &str, name: &str) -> String {
    format!(
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::{kind}, '{name}', __DIR__);\n"
    )
}

/// A store with the module, two themes of its own (one inheriting from luma
/// in `vendor/`), and `extra` files, with `open` open.
async fn store(
    extra: &[(&str, &str)],
    open: &[(&str, &str)],
    can_create: bool,
) -> (Backend, tempfile::TempDir) {
    let mut files: Vec<(&str, String)> = vec![
        (
            "app/code/Acme/Shop/registration.php",
            registration("MODULE", "Acme_Shop"),
        ),
        (
            "app/design/frontend/Acme/luma_child/registration.php",
            registration("THEME", CHILD),
        ),
        (
            "app/design/frontend/Acme/luma_child/theme.xml",
            "<theme><parent>Magento/luma</parent></theme>\n".to_string(),
        ),
        (
            "app/design/frontend/Acme/plain/registration.php",
            registration("THEME", PLAIN),
        ),
        (
            "vendor/magento/theme-frontend-luma/registration.php",
            registration("THEME", "frontend/Magento/luma"),
        ),
        (
            "vendor/composer/autoload_files.php",
            "<?php\n$vendorDir = dirname(__DIR__);\nreturn array(\n    'a1' => $vendorDir . '/magento/theme-frontend-luma/registration.php',\n);\n".to_string(),
        ),
        (LAYOUT_PATH, LAYOUT.to_string()),
        (LUMA_LAYOUT_PATH, LUMA_LAYOUT.to_string()),
        (
            "app/code/Acme/Shop/view/frontend/templates/cart.phtml",
            "<?php /* the cart */ ?>\n".to_string(),
        ),
    ];
    files.extend(extra.iter().map(|(path, text)| (*path, text.to_string())));
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in &files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    let resource_operations = can_create.then(|| vec![ResourceOperationKind::Create]);
    #[allow(deprecated)] // `root_uri` is what this generation of clients sends
    let params = InitializeParams {
        root_uri: Some(Uri::from_file_path(dir.path()).unwrap()),
        capabilities: ClientCapabilities {
            workspace: Some(WorkspaceClientCapabilities {
                workspace_edit: Some(WorkspaceEditClientCapabilities {
                    resource_operations,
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
        let language = if path.ends_with(".xml") { "xml" } else { "php" };
        open_document(&backend, &uri_for(&dir, path), language, source).await;
    }
    (backend, dir)
}

/// Each layout action offered in the open file `path`: its title, the file
/// it creates relative to the store, and the text it creates it with.
fn offers(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<(String, String, String)> {
    let uri = uri_for(dir, path);
    let actions = get_code_actions_at(backend, uri.as_str(), content, 0, 0);
    let root = dunce::canonicalize(dir.path()).unwrap();
    let mut found: Vec<(String, String, String)> =
        find_actions_containing(&actions, "layout in theme")
            .into_iter()
            .map(|action| {
                let edit = action.edit.as_ref().expect("an edit");
                let changes = edit.document_changes.as_ref().expect("document changes");
                let mut created = String::new();
                let mut text = String::new();
                for change in changes {
                    match change {
                        DocumentChange::CreateFile(create) => {
                            let file = create.uri.to_file_path().unwrap();
                            created = file
                                .strip_prefix(&root)
                                .unwrap()
                                .to_string_lossy()
                                .replace('\\', "/");
                        }
                        DocumentChange::TextDocumentEdit(edit) => {
                            for edit in &edit.edits {
                                if let Edit::TextEdit(edit) = edit {
                                    text.push_str(&edit.new_text);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                (action.title.clone(), created, text)
            })
            .collect();
    found.sort();
    found
}

fn offer(title: &str, created: &str, text: &str) -> (String, String, String) {
    (title.to_string(), created.to_string(), text.to_string())
}

const EMPTY_PAGE: &str = "<?xml version=\"1.0\"?>\n<page xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"urn:magento:framework:View/Layout/etc/page_configuration.xsd\">\n</page>\n";

#[tokio::test]
async fn a_module_layout_is_extended_or_overridden_in_each_theme() {
    let (backend, dir) = store(&[], &[(LAYOUT_PATH, LAYOUT)], true).await;
    assert_eq!(
        offers(&backend, &dir, LAYOUT_PATH, LAYOUT),
        vec![
            offer(
                "Extend layout in theme 'frontend/Acme/luma_child'",
                "app/design/frontend/Acme/luma_child/Acme_Shop/layout/acme_cart_index.xml",
                EMPTY_PAGE,
            ),
            offer(
                "Extend layout in theme 'frontend/Acme/plain'",
                "app/design/frontend/Acme/plain/Acme_Shop/layout/acme_cart_index.xml",
                EMPTY_PAGE,
            ),
            offer(
                "Override layout in theme 'frontend/Acme/luma_child'",
                "app/design/frontend/Acme/luma_child/Acme_Shop/layout/override/base/acme_cart_index.xml",
                LAYOUT,
            ),
            offer(
                "Override layout in theme 'frontend/Acme/plain'",
                "app/design/frontend/Acme/plain/Acme_Shop/layout/override/base/acme_cart_index.xml",
                LAYOUT,
            ),
        ]
    );
}

#[tokio::test]
async fn a_parent_themes_layout_is_offered_to_the_themes_inheriting_it() {
    let (backend, dir) = store(&[], &[(LUMA_LAYOUT_PATH, LUMA_LAYOUT)], true).await;
    assert_eq!(
        offers(&backend, &dir, LUMA_LAYOUT_PATH, LUMA_LAYOUT),
        vec![
            offer(
                "Extend layout in theme 'frontend/Acme/luma_child'",
                "app/design/frontend/Acme/luma_child/Acme_Shop/layout/acme_cart_index.xml",
                "<?xml version=\"1.0\"?>\n<layout xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"urn:magento:framework:View/Layout/etc/layout_generic.xsd\">\n</layout>\n",
            ),
            offer(
                "Override layout in theme 'frontend/Acme/luma_child'",
                "app/design/frontend/Acme/luma_child/Acme_Shop/layout/override/theme/Magento/luma/acme_cart_index.xml",
                LUMA_LAYOUT,
            ),
        ]
    );
}

#[tokio::test]
async fn a_theme_that_extends_or_overrides_the_layout_is_not_offered() {
    let (backend, dir) = store(
        &[(
            "app/design/frontend/Acme/plain/Acme_Shop/layout/override/base/acme_cart_index.xml",
            "<page/>\n",
        )],
        &[(LAYOUT_PATH, LAYOUT)],
        true,
    )
    .await;
    let titles: Vec<String> = offers(&backend, &dir, LAYOUT_PATH, LAYOUT)
        .into_iter()
        .map(|(title, ..)| title)
        .collect();
    assert_eq!(
        titles,
        vec![
            "Extend layout in theme 'frontend/Acme/luma_child'",
            "Override layout in theme 'frontend/Acme/luma_child'",
        ]
    );
}

#[tokio::test]
async fn nothing_is_offered_to_a_client_that_cannot_create_files() {
    let (backend, dir) = store(&[], &[(LAYOUT_PATH, LAYOUT)], false).await;
    assert!(offers(&backend, &dir, LAYOUT_PATH, LAYOUT).is_empty());
}

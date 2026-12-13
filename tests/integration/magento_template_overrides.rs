//! "Override in theme" for a Magento template: on a template name and in a
//! module's template file, copying the version each of the project's own
//! themes renders into the theme.

use crate::common::{find_actions, get_code_actions_at, open_document};
use crate::navigation_helpers::{position_in, uri_for};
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
    public function compact(): void
    {
        $this->setTemplate('cart/compact.phtml');
        $this->setTemplate('Acme_Shop::cart.phtml');
        $this->setTemplate('Acme_Shop::grid.phtml');
    }
}
"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <block class="Acme\Shop\Block\Cart" name="acme.shared" template="shared.phtml"/>
    </body>
</page>
"#;

const COMPACT: &str = "app/code/Acme/Shop/view/frontend/templates/cart/compact.phtml";
const SHARED: &str = "app/code/Acme/Shop/view/base/templates/shared.phtml";

const CORE_TITLE: &str = "vendor/magento/module-theme/view/frontend/templates/html/title.phtml";

const CHILD: &str = "frontend/Acme/luma_child";
const PLAIN: &str = "frontend/Acme/plain";
const ADMIN: &str = "adminhtml/Acme/admin";

fn registration(kind: &str, name: &str) -> String {
    format!(
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::{kind}, '{name}', __DIR__);\n"
    )
}

/// A store with the module, three themes of its own (one inheriting from
/// a theme in `vendor/` that overrides the compact cart), with `open` open.
async fn store(open: &[(&str, &str)], can_create: bool) -> (Backend, tempfile::TempDir) {
    let files: Vec<(&str, String)> = vec![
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
            "app/design/adminhtml/Acme/admin/registration.php",
            registration("THEME", ADMIN),
        ),
        (
            "vendor/magento/theme-frontend-luma/registration.php",
            registration("THEME", "frontend/Magento/luma"),
        ),
        (
            "vendor/composer/autoload_files.php",
            "<?php\n$vendorDir = dirname(__DIR__);\nreturn array(\n    'a1' => $vendorDir . '/magento/theme-frontend-luma/registration.php',\n    'a2' => $vendorDir . '/magento/module-theme/registration.php',\n);\n".to_string(),
        ),
        (
            "vendor/magento/module-theme/registration.php",
            registration("MODULE", "Magento_Theme"),
        ),
        (CORE_TITLE, "<?php /* core's title */ ?>\n".to_string()),
        (BLOCK_PATH, BLOCK.to_string()),
        (LAYOUT_PATH, LAYOUT.to_string()),
        (COMPACT, "<?php /* compact */ ?>\n".to_string()),
        (SHARED, "<?php /* shared */ ?>\n".to_string()),
        (
            "app/code/Acme/Shop/view/frontend/templates/cart.phtml",
            "<?php /* the cart */ ?>\n".to_string(),
        ),
        (
            "app/design/frontend/Acme/luma_child/Acme_Shop/templates/cart.phtml",
            "<?php /* the child's cart */ ?>\n".to_string(),
        ),
        (
            "vendor/magento/theme-frontend-luma/Acme_Shop/templates/cart/compact.phtml",
            "<?php /* luma's compact */ ?>\n".to_string(),
        ),
        (
            "lib/Magento/Framework/View/Element/Template.php",
            "<?php\nnamespace Magento\\Framework\\View\\Element;\nclass Template {\n    public function setTemplate($template) { return $this; }\n}\n".to_string(),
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

/// Each override offered at `position` of the open file `path`: the theme
/// the title names, the file created relative to the store, and the text
/// it is created with.
fn overrides(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    position: Position,
) -> Vec<(String, String, String)> {
    let uri = uri_for(dir, path);
    let actions = get_code_actions_at(
        backend,
        uri.as_str(),
        content,
        position.line,
        position.character,
    );
    let root = dunce::canonicalize(dir.path()).unwrap();
    let mut found: Vec<(String, String, String)> = find_actions(&actions, "Override in theme")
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
            let theme = action
                .title
                .trim_start_matches("Override in theme '")
                .trim_end_matches('\'')
                .to_string();
            (theme, created, text)
        })
        .collect();
    found.sort();
    found
}

fn offer(theme: &str, created: &str, text: &str) -> (String, String, String) {
    (theme.to_string(), created.to_string(), text.to_string())
}

#[tokio::test]
async fn a_template_name_is_copied_into_each_theme_as_it_renders_it() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)], true).await;
    assert_eq!(
        overrides(
            &backend,
            &dir,
            BLOCK_PATH,
            BLOCK,
            position_in(BLOCK, "cart/compact.phtml", 3)
        ),
        vec![
            // The child inherits luma's version.
            offer(
                CHILD,
                "app/design/frontend/Acme/luma_child/Acme_Shop/templates/cart/compact.phtml",
                "<?php /* luma's compact */ ?>\n",
            ),
            offer(
                PLAIN,
                "app/design/frontend/Acme/plain/Acme_Shop/templates/cart/compact.phtml",
                "<?php /* compact */ ?>\n",
            ),
        ]
    );
}

#[tokio::test]
async fn a_theme_with_its_own_version_is_not_offered() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)], true).await;
    let themes: Vec<String> = overrides(
        &backend,
        &dir,
        BLOCK_PATH,
        BLOCK,
        position_in(BLOCK, "cart.phtml", 3),
    )
    .into_iter()
    .map(|(theme, _, _)| theme)
    .collect();
    assert_eq!(themes, vec![PLAIN.to_string()]);
}

#[tokio::test]
async fn a_template_of_an_area_no_theme_has_is_not_offered() {
    // Only the module's admin area could hold it, and it has none.
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)], true).await;
    assert!(
        overrides(
            &backend,
            &dir,
            BLOCK_PATH,
            BLOCK,
            position_in(BLOCK, "grid.phtml", 3)
        )
        .is_empty()
    );
}

#[tokio::test]
async fn a_layout_offers_the_themes_of_its_own_area() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)], true).await;
    let themes: Vec<String> = overrides(
        &backend,
        &dir,
        LAYOUT_PATH,
        LAYOUT,
        position_in(LAYOUT, "shared.phtml", 3),
    )
    .into_iter()
    .map(|(theme, _, _)| theme)
    .collect();
    assert_eq!(themes, vec![CHILD.to_string(), PLAIN.to_string()]);
}

#[tokio::test]
async fn a_base_template_offers_the_themes_of_every_area() {
    let source = "<?php /* shared */ ?>\n";
    let (backend, dir) = store(&[(SHARED, source)], true).await;
    assert_eq!(
        overrides(&backend, &dir, SHARED, source, Position::new(0, 0)),
        vec![
            offer(
                ADMIN,
                "app/design/adminhtml/Acme/admin/Acme_Shop/templates/shared.phtml",
                source,
            ),
            offer(
                CHILD,
                "app/design/frontend/Acme/luma_child/Acme_Shop/templates/shared.phtml",
                source,
            ),
            offer(
                PLAIN,
                "app/design/frontend/Acme/plain/Acme_Shop/templates/shared.phtml",
                source,
            ),
        ]
    );
}

#[tokio::test]
async fn a_module_template_offers_the_themes_that_render_it() {
    // The child renders luma's version, not the module's.
    let source = "<?php /* compact */ ?>\n";
    let (backend, dir) = store(&[(COMPACT, source)], true).await;
    let themes: Vec<String> = overrides(&backend, &dir, COMPACT, source, Position::new(0, 0))
        .into_iter()
        .map(|(theme, _, _)| theme)
        .collect();
    assert_eq!(themes, vec![PLAIN.to_string()]);
}

#[tokio::test]
async fn nothing_is_offered_to_a_client_that_cannot_create_files() {
    let (backend, dir) = store(&[(BLOCK_PATH, BLOCK)], false).await;
    assert!(
        overrides(
            &backend,
            &dir,
            BLOCK_PATH,
            BLOCK,
            position_in(BLOCK, "cart/compact.phtml", 3)
        )
        .is_empty()
    );
}

#[tokio::test]
async fn a_core_template_in_vendor_is_offered_to_the_projects_themes() {
    let source = "<?php /* core's title */ ?>\n";
    let (backend, dir) = store(&[(CORE_TITLE, source)], true).await;
    let created: Vec<String> = overrides(&backend, &dir, CORE_TITLE, source, Position::new(0, 0))
        .into_iter()
        .map(|(_, created, _)| created)
        .collect();
    assert_eq!(
        created,
        vec![
            "app/design/frontend/Acme/luma_child/Magento_Theme/templates/html/title.phtml",
            "app/design/frontend/Acme/plain/Magento_Theme/templates/html/title.phtml",
        ]
    );
}

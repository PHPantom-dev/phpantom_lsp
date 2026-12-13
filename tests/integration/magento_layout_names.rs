//! Magento layout handles, block names, and block aliases: the types
//! `getBlock()` and `getChildBlock()` return, and navigation, Find
//! References, completion, hover, and rename between the layouts, a module
//! in `vendor/` among them, and the PHP that names them.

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
        "Magento\\Framework\\": "lib/Magento/Framework/",
        "Magento\\Theme\\": "vendor/magento/module-theme/"
    } }
}"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <update handle="acme_cart_compact"/>
    <body>
        <referenceContainer name="content">
            <block class="Acme\Shop\Block\Cart" name="acme.cart" as="cart">
                <block class="Acme\Shop\Block\Totals" name="acme.cart.totals"/>
            </block>
        </referenceContainer>
        <referenceBlock name="page.title"/>
        <move element="acme.cart.totals" destination="content" after="acme.cart"/>
    </body>
</page>
"#;

const COMPACT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_compact.xml";

const CART_PATH: &str = "app/code/Acme/Shop/Block/Cart.php";

const CART: &str = r#"<?php
namespace Acme\Shop\Block;

use Magento\Framework\View\Element\Template;

class Cart extends Template
{
    public function totals()
    {
        $totals = $this->getChildBlock('acme.cart.totals');
        return $totals;
    }

    public function html(): string
    {
        return $this->getChildHtml('acme.cart.totals');
    }
}
"#;

const ACTION_PATH: &str = "app/code/Acme/Shop/Controller/Cart/Index.php";

const ACTION: &str = r#"<?php
namespace Acme\Shop\Controller\Cart;

use Magento\Framework\View\LayoutInterface;
use Magento\Framework\View\Result\Page;

class Index
{
    public function __construct(private LayoutInterface $layout, private Other $other) {}

    public function execute(Page $page): Page
    {
        $title = $this->layout->getBlock('page.title');
        $cart = $this->layout->getBlock('acme.cart');
        $this->layout->getBlock('content');
        $this->layout->getBlock('nowhere');
        $this->other->getBlock('acme.cart');
        $page->addHandle('acme_cart_compact');
        return $page;
    }
}
"#;

const THEME_LAYOUT_PATH: &str = "vendor/magento/module-theme/view/frontend/layout/default.xml";

const THEME_LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceContainer name="main">
            <block class="Magento\Theme\Block\Html\Title" name="page.title" template="Magento_Theme::html/title.phtml"/>
        </referenceContainer>
    </body>
</page>
"#;

const EMPTY_LAYOUT_PATH: &str = "vendor/magento/module-theme/view/base/page_layout/empty.xml";

const EMPTY_LAYOUT: &str = r#"<?xml version="1.0"?>
<layout>
    <container name="root">
        <container name="main" label="Main"/>
        <container name="content" label="Content"/>
    </container>
</layout>
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (LAYOUT_PATH, LAYOUT),
    (
        COMPACT_PATH,
        "<?xml version=\"1.0\"?>\n<page>\n    <body/>\n</page>\n",
    ),
    (CART_PATH, CART),
    (
        "app/code/Acme/Shop/Block/Totals.php",
        "<?php\nnamespace Acme\\Shop\\Block;\nclass Totals extends \\Magento\\Framework\\View\\Element\\Template {\n    public function getGrandTotal(): float { return 0.0; }\n}\n",
    ),
    (ACTION_PATH, ACTION),
    (
        "app/code/Acme/Shop/Controller/Cart/Other.php",
        "<?php\nnamespace Acme\\Shop\\Controller\\Cart;\nclass Other {\n    public function getBlock(string $name): string { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/LayoutInterface.php",
        "<?php\nnamespace Magento\\Framework\\View;\ninterface LayoutInterface {\n    /** @return Element\\BlockInterface|bool */\n    public function getBlock($name);\n    public function getChildBlock($parentName, $alias);\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Element/BlockInterface.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\ninterface BlockInterface {\n    public function toHtml();\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Element/AbstractBlock.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\nabstract class AbstractBlock implements BlockInterface {\n    public function toHtml() { return ''; }\n    /** @return \\Magento\\Framework\\View\\Element\\AbstractBlock|bool */\n    public function getChildBlock($alias) { return false; }\n    /** @return string */\n    public function getChildHtml($alias = '', $useCache = true) { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Element/Template.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\nclass Template extends AbstractBlock {\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Result/Layout.php",
        "<?php\nnamespace Magento\\Framework\\View\\Result;\nclass Layout {\n    /** @return $this */\n    public function addHandle($handleName) { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Result/Page.php",
        "<?php\nnamespace Magento\\Framework\\View\\Result;\nclass Page extends Layout {\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-theme/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-theme/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Theme', __DIR__);\n",
    ),
    (THEME_LAYOUT_PATH, THEME_LAYOUT),
    (EMPTY_LAYOUT_PATH, EMPTY_LAYOUT),
    (
        "vendor/magento/module-theme/Block/Html/Title.php",
        "<?php\nnamespace Magento\\Theme\\Block\\Html;\nclass Title extends \\Magento\\Framework\\View\\Element\\Template {\n    public function setPageTitle($pageTitle) { return $this; }\n}\n",
    ),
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

/// The files and lines of what go-to-definition finds inside the first
/// quoted value `needle` holds in the file at `path`, sorted.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
) -> Vec<(String, u32)> {
    let found = definitions_at(backend, &uri_for(dir, path), inside(content, needle)).await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect();
    found.sort();
    found
}

/// The hover text of the variable `variable` where `needle` starts.
async fn hover_variable(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
) -> String {
    let at = position_in(content, needle, 1);
    hover_text_at(backend, &uri_for(dir, path), at.line, at.character)
        .await
        .unwrap_or_default()
}

#[tokio::test]
async fn get_block_returns_the_class_the_layouts_give_the_name() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION)]).await;
    let title = hover_variable(&backend, &dir, ACTION_PATH, ACTION, "$title =").await;
    assert!(
        title.contains("Title|false") || title.contains("Title | false"),
        "{title}"
    );
    let cart = hover_variable(&backend, &dir, ACTION_PATH, ACTION, "$cart =").await;
    assert!(
        cart.contains("Cart|false") || cart.contains("Cart | false"),
        "{cart}"
    );
}

#[tokio::test]
async fn get_child_block_returns_the_class_of_the_child_by_its_alias() {
    let (backend, dir) = store(&[(CART_PATH, CART)]).await;
    let totals = hover_variable(&backend, &dir, CART_PATH, CART, "$totals =").await;
    assert!(
        totals.contains("Totals|false") || totals.contains("Totals | false"),
        "{totals}"
    );
}

#[tokio::test]
async fn a_block_name_goes_to_the_layouts_that_declare_it() {
    let (backend, dir) = store(&[
        (ACTION_PATH, ACTION),
        (CART_PATH, CART),
        (LAYOUT_PATH, LAYOUT),
    ])
    .await;
    // In a module in `vendor/`.
    assert_eq!(
        definitions(
            &backend,
            &dir,
            ACTION_PATH,
            ACTION,
            "getBlock('page.title')"
        )
        .await,
        vec![(
            THEME_LAYOUT_PATH.to_string(),
            line_of(THEME_LAYOUT, "name=\"page.title\"")
        )]
    );
    // A container a page layout declares.
    assert_eq!(
        definitions(&backend, &dir, ACTION_PATH, ACTION, "getBlock('content')").await,
        vec![(
            EMPTY_LAYOUT_PATH.to_string(),
            line_of(EMPTY_LAYOUT, "name=\"content\"")
        )]
    );
    // An alias is a child's name when it has no `as`.
    assert_eq!(
        definitions(
            &backend,
            &dir,
            CART_PATH,
            CART,
            "getChildHtml('acme.cart.totals')"
        )
        .await,
        vec![(
            LAYOUT_PATH.to_string(),
            line_of(LAYOUT, "name=\"acme.cart.totals\"")
        )]
    );
    // In the layouts, a reference goes to the declaration.
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            LAYOUT,
            "referenceBlock name=\"page.title\""
        )
        .await,
        vec![(
            THEME_LAYOUT_PATH.to_string(),
            line_of(THEME_LAYOUT, "name=\"page.title\"")
        )]
    );
}

#[tokio::test]
async fn a_handle_goes_to_its_layout_file() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION), (LAYOUT_PATH, LAYOUT)]).await;
    let compact = vec![(COMPACT_PATH.to_string(), 0)];
    assert_eq!(
        definitions(
            &backend,
            &dir,
            ACTION_PATH,
            ACTION,
            "addHandle('acme_cart_compact')"
        )
        .await,
        compact
    );
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            LAYOUT,
            "update handle=\"acme_cart_compact\""
        )
        .await,
        compact
    );
}

#[tokio::test]
async fn references_on_a_block_name_list_the_layouts_and_the_php() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION), (LAYOUT_PATH, LAYOUT)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, LAYOUT_PATH),
        inside(LAYOUT, "name=\"acme.cart\""),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    // Not the call on a class that is no layout.
    assert_eq!(
        found,
        vec![
            (
                ACTION_PATH.to_string(),
                line_of(ACTION, "getBlock('acme.cart')")
            ),
            (
                LAYOUT_PATH.to_string(),
                line_of(LAYOUT, "name=\"acme.cart\"")
            ),
            (
                LAYOUT_PATH.to_string(),
                line_of(LAYOUT, "after=\"acme.cart\"")
            ),
        ]
    );
}

#[tokio::test]
async fn get_block_completes_the_names_the_layouts_declare() {
    let source = ACTION.replace("getBlock('nowhere')", "getBlock('')");
    let (backend, dir) = store(&[(ACTION_PATH, &source)]).await;
    let uri = uri_for(&dir, ACTION_PATH);
    let at = position_in(&source, "getBlock('')", "getBlock('".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    for name in ["acme.cart", "acme.cart.totals", "content", "page.title"] {
        assert!(labels.contains(&name.to_string()), "{name}: {labels:?}");
    }

    let source = ACTION.replace("addHandle('acme_cart_compact')", "addHandle('')");
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(&source, "addHandle('')", "addHandle('".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        labels.contains(&"acme_cart_compact".to_string()),
        "{labels:?}"
    );
    assert!(labels.contains(&"default".to_string()), "{labels:?}");
    // A page layout is no handle.
    assert!(!labels.contains(&"empty".to_string()), "{labels:?}");
}

#[tokio::test]
async fn a_layout_completes_block_names_and_handles() {
    let source = LAYOUT.replace(
        "referenceBlock name=\"page.title\"",
        "referenceBlock name=\"\"",
    );
    let (backend, dir) = store(&[(LAYOUT_PATH, &source)]).await;
    let uri = uri_for(&dir, LAYOUT_PATH);
    let at = position_in(
        &source,
        "referenceBlock name=\"\"",
        "referenceBlock name=\"".len(),
    );
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(labels.contains(&"page.title".to_string()), "{labels:?}");
    assert!(labels.contains(&"content".to_string()), "{labels:?}");

    let source = LAYOUT.replace("handle=\"acme_cart_compact\"", "handle=\"\"");
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, "handle=\"\"", "handle=\"".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        labels.contains(&"acme_cart_compact".to_string()),
        "{labels:?}"
    );
}

#[tokio::test]
async fn hover_shows_the_class_of_a_block() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION)]).await;
    let uri = uri_for(&dir, ACTION_PATH);
    let at = inside(ACTION, "getBlock('page.title')");
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("Class: `Magento\\Theme\\Block\\Html\\Title`"),
        "{hover}"
    );
}

#[tokio::test]
async fn renaming_a_block_renames_it_in_the_layouts_and_the_php() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT), (CART_PATH, CART)]).await;
    let at = inside(LAYOUT, "name=\"acme.cart.totals\"");
    let edit = rename(
        &backend,
        &uri_for(&dir, LAYOUT_PATH),
        at.line,
        at.character,
        "acme.cart.summary",
    )
    .await
    .expect("the block should be renamed");
    let mut edited: Vec<(String, u32)> = edit
        .changes
        .unwrap_or_default()
        .into_iter()
        .flat_map(|(uri, edits)| {
            let file = relative(&dir, &uri);
            edits.into_iter().map(move |edit| {
                assert_eq!(edit.new_text, "acme.cart.summary");
                (file.clone(), edit.range.start.line)
            })
        })
        .collect();
    edited.sort();
    // The child has no `as`, so the alias its parent reads it by follows.
    assert_eq!(
        edited,
        vec![
            (
                CART_PATH.to_string(),
                line_of(CART, "getChildBlock('acme.cart.totals')")
            ),
            (
                CART_PATH.to_string(),
                line_of(CART, "getChildHtml('acme.cart.totals')")
            ),
            (
                LAYOUT_PATH.to_string(),
                line_of(LAYOUT, "name=\"acme.cart.totals\"")
            ),
            (
                LAYOUT_PATH.to_string(),
                line_of(LAYOUT, "element=\"acme.cart.totals\"")
            ),
        ]
    );
}

#[tokio::test]
async fn a_block_a_module_in_vendor_declares_is_not_renamed() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let at = inside(LAYOUT, "referenceBlock name=\"page.title\"");
    let result = rename_result(
        &backend,
        &uri_for(&dir, LAYOUT_PATH),
        at.line,
        at.character,
        "page.heading",
    )
    .await;
    assert!(matches!(result, Ok(None)), "{result:?}");
    let refused = rename_result(
        &backend,
        &uri_for(&dir, LAYOUT_PATH),
        inside(LAYOUT, "name=\"acme.cart\"").line,
        inside(LAYOUT, "name=\"acme.cart\"").character,
        "acme cart",
    )
    .await;
    assert!(refused.is_err(), "{refused:?}");
}

#[tokio::test]
async fn a_name_no_layout_declares_is_not_reported() {
    let (backend, dir) = store(&[(ACTION_PATH, ACTION)]).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, ACTION_PATH).as_str(), ACTION, &mut out);
    let messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.iter().all(|message| !message.contains("nowhere")),
        "{messages:?}"
    );
}

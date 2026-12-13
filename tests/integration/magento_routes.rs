//! Magento URL paths: navigation, Find References, completion, and hover
//! between the paths `getUrl()`, `setPath()`, and `_redirect()` take, the
//! routes `routes.xml` declares, and the action classes they reach, a
//! module in `vendor/` among them.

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
        "Magento\\Framework\\": "lib/Magento/Framework/",
        "Magento\\Checkout\\": "vendor/magento/module-checkout/"
    } }
}"#;

const LINKS_PATH: &str = "app/code/Acme/Shop/Model/Links.php";

const LINKS: &str = r#"<?php
namespace Acme\Shop\Model;

use Magento\Framework\Controller\Result\Redirect;
use Magento\Framework\UrlInterface;

class Links
{
    public function __construct(private UrlInterface $urlBuilder, private Other $other) {}

    public function add(int $id): string
    {
        return $this->urlBuilder->getUrl('acme/cart/add', ['id' => $id]);
    }

    public function back(Redirect $redirect): Redirect
    {
        $this->urlBuilder->getUrl('acme/cart/add/id/5');
        $this->urlBuilder->getUrl('*/*/add');
        $this->urlBuilder->getUrl('acme/cart/nowhere');
        $this->other->getUrl('acme/cart/add');
        $this->urlBuilder->getUrl('checkout/cart');
        return $redirect->setPath('acme/cart');
    }
}
"#;

const ADD_PATH: &str = "app/code/Acme/Shop/Controller/Cart/Add.php";

const ADD: &str = r#"<?php
namespace Acme\Shop\Controller\Cart;

use Magento\Framework\App\Action\Action;

class Add extends Action
{
    public function execute()
    {
        return $this->_redirect('acme/cart');
    }
}
"#;

const INDEX_PATH: &str = "app/code/Acme/Shop/Controller/Cart/Index.php";

const INDEX: &str = "<?php\nnamespace Acme\\Shop\\Controller\\Cart;\n\nclass Index extends \\Magento\\Framework\\App\\Action\\Action\n{\n}\n";

const EDIT_PATH: &str = "app/code/Acme/Shop/Controller/Adminhtml/Cart/Edit.php";

const EDIT: &str = "<?php\nnamespace Acme\\Shop\\Controller\\Adminhtml\\Cart;\n\nclass Edit extends \\Magento\\Framework\\App\\Action\\Action\n{\n}\n";

const CHECKOUT_CART_PATH: &str = "vendor/magento/module-checkout/Controller/Cart/Index.php";

const CHECKOUT_CART: &str = "<?php\nnamespace Magento\\Checkout\\Controller\\Cart;\n\nclass Index extends \\Magento\\Framework\\App\\Action\\Action\n{\n}\n";

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/code/Acme/Shop/etc/frontend/routes.xml",
        "<?xml version=\"1.0\"?>\n<config>\n    <router id=\"standard\">\n        <route id=\"acme\" frontName=\"acme\">\n            <module name=\"Acme_Shop\"/>\n        </route>\n    </router>\n</config>\n",
    ),
    (
        "app/code/Acme/Shop/etc/adminhtml/routes.xml",
        "<?xml version=\"1.0\"?>\n<config>\n    <router id=\"admin\">\n        <route id=\"acme_admin\" frontName=\"acme_admin\">\n            <module name=\"Acme_Shop\"/>\n        </route>\n    </router>\n</config>\n",
    ),
    (LINKS_PATH, LINKS),
    (ADD_PATH, ADD),
    (INDEX_PATH, INDEX),
    (EDIT_PATH, EDIT),
    (
        "app/code/Acme/Shop/Controller/Cart/Base.php",
        "<?php\nnamespace Acme\\Shop\\Controller\\Cart;\n\nabstract class Base extends \\Magento\\Framework\\App\\Action\\Action\n{\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Other.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass Other {\n    public function getUrl(string $path): string { return ''; }\n}\n",
    ),
    (
        "lib/Magento/Framework/UrlInterface.php",
        "<?php\nnamespace Magento\\Framework;\ninterface UrlInterface {\n    public function getUrl($routePath = null, $routeParams = null);\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/Result/Redirect.php",
        "<?php\nnamespace Magento\\Framework\\Controller\\Result;\nclass Redirect {\n    public function setPath($path, array $params = []) { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Framework/App/Action/Action.php",
        "<?php\nnamespace Magento\\Framework\\App\\Action;\nabstract class Action {\n    protected function _redirect($path, $arguments = []) { return null; }\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-checkout/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-checkout/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Checkout', __DIR__);\n",
    ),
    (
        "vendor/magento/module-checkout/etc/frontend/routes.xml",
        "<?xml version=\"1.0\"?>\n<config>\n    <router id=\"standard\">\n        <route id=\"checkout\" frontName=\"checkout\">\n            <module name=\"Magento_Checkout\"/>\n        </route>\n    </router>\n</config>\n",
    ),
    (CHECKOUT_CART_PATH, CHECKOUT_CART),
];

/// A store holding the module and a core module in `vendor/`, with `open`
/// open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    store_with(&[], open).await
}

/// [`store`], with the files `extra` added to it or written over its own.
async fn store_with(extra: &[(&str, &str)], open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES.iter().chain(extra) {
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

/// The files and lines of what go-to-definition finds a few bytes into
/// the first string `needle` holds in the file at `path`, sorted.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
) -> Vec<(String, u32)> {
    let offset = needle.find('\'').map_or(0, |quote| quote + 3);
    let found = definitions_at(
        backend,
        &uri_for(dir, path),
        position_in(content, needle, offset),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn a_path_goes_to_the_action_it_reaches() {
    let (backend, dir) = store(&[(LINKS_PATH, LINKS)]).await;
    let add = vec![(ADD_PATH.to_string(), line_of(ADD, "class Add"))];
    assert_eq!(
        definitions(&backend, &dir, LINKS_PATH, LINKS, "getUrl('acme/cart/add',").await,
        add
    );
    // The parts after the action are parameters.
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LINKS_PATH,
            LINKS,
            "getUrl('acme/cart/add/id/5'"
        )
        .await,
        add
    );
    // A missing action is `index`, also in a module in `vendor/`.
    assert_eq!(
        definitions(&backend, &dir, LINKS_PATH, LINKS, "setPath('acme/cart'").await,
        vec![(INDEX_PATH.to_string(), line_of(INDEX, "class Index"))]
    );
    assert_eq!(
        definitions(&backend, &dir, LINKS_PATH, LINKS, "getUrl('checkout/cart'").await,
        vec![(
            CHECKOUT_CART_PATH.to_string(),
            line_of(CHECKOUT_CART, "class Index")
        )]
    );
}

#[tokio::test]
async fn an_action_redirect_goes_to_the_action() {
    let (backend, dir) = store(&[(ADD_PATH, ADD)]).await;
    assert_eq!(
        definitions(&backend, &dir, ADD_PATH, ADD, "_redirect('acme/cart'").await,
        vec![(INDEX_PATH.to_string(), line_of(INDEX, "class Index"))]
    );
}

#[tokio::test]
async fn a_path_naming_the_current_request_names_nothing() {
    let (backend, dir) = store(&[(LINKS_PATH, LINKS)]).await;
    let found = definitions(&backend, &dir, LINKS_PATH, LINKS, "getUrl('*/*/add'").await;
    assert!(found.is_empty(), "{found:?}");
}

#[tokio::test]
async fn references_on_an_action_list_the_paths_that_reach_it() {
    let (backend, dir) = store(&[(ADD_PATH, ADD), (LINKS_PATH, LINKS)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, ADD_PATH),
        position_in(ADD, "class Add", "class A".len()),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    // Not the call on a class that builds no URL, nor the path with a `*`.
    assert_eq!(
        found,
        vec![
            (ADD_PATH.to_string(), line_of(ADD, "class Add")),
            (
                LINKS_PATH.to_string(),
                line_of(LINKS, "getUrl('acme/cart/add',")
            ),
            (
                LINKS_PATH.to_string(),
                line_of(LINKS, "getUrl('acme/cart/add/id/5'")
            ),
        ]
    );
}

#[tokio::test]
async fn references_on_a_path_list_each_spelling_and_the_action() {
    let (backend, dir) = store(&[(ADD_PATH, ADD), (LINKS_PATH, LINKS)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, LINKS_PATH),
        position_in(LINKS, "setPath('acme/cart'", "setPath('ac".len()),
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
            (ADD_PATH.to_string(), line_of(ADD, "_redirect('acme/cart'")),
            (INDEX_PATH.to_string(), line_of(INDEX, "class Index")),
            (
                LINKS_PATH.to_string(),
                line_of(LINKS, "setPath('acme/cart'")
            ),
        ]
    );
}

#[tokio::test]
async fn get_url_completes_the_paths_of_the_routes() {
    let source = LINKS.replace("getUrl('acme/cart/nowhere')", "getUrl('')");
    let (backend, dir) = store(&[(LINKS_PATH, &source)]).await;
    let uri = uri_for(&dir, LINKS_PATH);
    let at = position_in(&source, "getUrl('')", "getUrl('".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    for path in [
        "acme/cart/add",
        "acme/cart/index",
        "acme_admin/cart/edit",
        "checkout/cart/index",
    ] {
        assert!(labels.contains(&path.to_string()), "{path}: {labels:?}");
    }
    // An abstract class in the folder is no action.
    assert!(
        !labels.iter().any(|label| label.ends_with("/base")),
        "{labels:?}"
    );

    // Not on a class that builds no URL.
    let source = LINKS.replace(
        "$this->other->getUrl('acme/cart/add')",
        "$this->other->getUrl('')",
    );
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(&source, "other->getUrl('')", "other->getUrl('".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(!labels.contains(&"acme/cart/add".to_string()), "{labels:?}");
}

#[tokio::test]
async fn hover_shows_the_action() {
    let (backend, dir) = store(&[(LINKS_PATH, LINKS)]).await;
    let uri = uri_for(&dir, LINKS_PATH);
    let at = position_in(LINKS, "getUrl('acme/cart/add',", "getUrl('ac".len());
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("Action: `Acme\\Shop\\Controller\\Cart\\Add`"),
        "{hover}"
    );
}

#[tokio::test]
async fn a_path_no_route_reaches_is_not_reported() {
    let (backend, dir) = store(&[(LINKS_PATH, LINKS)]).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, LINKS_PATH).as_str(), LINKS, &mut out);
    let messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.iter().all(|message| !message.contains("nowhere")),
        "{messages:?}"
    );
}

const ADMIN_ROUTES: &str = "<?xml version=\"1.0\"?>\n<config>\n    <router id=\"admin\">\n        <route id=\"acme_admin\" frontName=\"acme_admin\">\n            <module name=\"Acme_Shop\"/>\n        </route>\n        <route id=\"acme\" frontName=\"acme\">\n            <module name=\"Acme_Shop\"/>\n        </route>\n    </router>\n</config>\n";

const ADMIN_ADD_PATH: &str = "app/code/Acme/Shop/Controller/Adminhtml/Cart/Add.php";

const ADMIN_ADD: &str = "<?php\nnamespace Acme\\Shop\\Controller\\Adminhtml\\Cart;\n\nclass Add extends \\Magento\\Framework\\App\\Action\\Action\n{\n}\n";

const MENU_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/menu.xml";

const MENU: &str = r#"<?xml version="1.0"?>
<config>
    <menu>
        <add id="Acme_Shop::carts" title="Carts" module="Acme_Shop" action="acme/cart/add" resource="Acme_Shop::carts"/>
        <update id="Acme_Shop::edit" action="acme_admin/cart/edit"/>
    </menu>
</config>
"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceBlock name="content">
            <arguments>
                <argument name="add_url" xsi:type="url" path="acme/cart/add"/>
                <argument name="title" xsi:type="string">acme/cart/add</argument>
                <argument name="links" xsi:type="array">
                    <item name="current" xsi:type="url" path="*/*/add"/>
                    <item name="cart" xsi:type="url" path="acme/cart"/>
                </argument>
            </arguments>
        </referenceBlock>
    </body>
</page>
"#;

/// The menu, a frontend layout, and an admin action reached by the same
/// path as a frontend one, through an admin route with the frontend
/// route's ID.
const AREA_FILES: &[(&str, &str)] = &[
    ("app/code/Acme/Shop/etc/adminhtml/routes.xml", ADMIN_ROUTES),
    (ADMIN_ADD_PATH, ADMIN_ADD),
    (MENU_PATH, MENU),
    (LAYOUT_PATH, LAYOUT),
];

/// The files and lines of what go-to-definition finds a few bytes into the
/// value `needle` ends at the opening quote of, in the XML file at `path`.
async fn xml_definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    needle: &str,
) -> Vec<(String, u32)> {
    let found = definitions_at(
        backend,
        &uri_for(dir, path),
        position_in(content, needle, needle.len() + 2),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn a_menu_item_or_a_layout_path_goes_to_the_action_of_its_area() {
    let (backend, dir) = store_with(AREA_FILES, &[(MENU_PATH, MENU), (LAYOUT_PATH, LAYOUT)]).await;
    let admin_add = vec![(ADMIN_ADD_PATH.to_string(), line_of(ADMIN_ADD, "class Add"))];
    let add = vec![(ADD_PATH.to_string(), line_of(ADD, "class Add"))];
    assert_eq!(
        xml_definitions(&backend, &dir, MENU_PATH, MENU, "action=\"").await,
        admin_add
    );
    assert_eq!(
        xml_definitions(
            &backend,
            &dir,
            MENU_PATH,
            MENU,
            "<update id=\"Acme_Shop::edit\" action=\""
        )
        .await,
        vec![(EDIT_PATH.to_string(), line_of(EDIT, "class Edit"))]
    );
    assert_eq!(
        xml_definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            LAYOUT,
            "xsi:type=\"url\" path=\""
        )
        .await,
        add
    );
    assert_eq!(
        xml_definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            LAYOUT,
            "name=\"cart\" xsi:type=\"url\" path=\""
        )
        .await,
        vec![(INDEX_PATH.to_string(), line_of(INDEX, "class Index"))]
    );
    // PHP builds URLs in whichever area runs it.
    let mut both = [add, admin_add].concat();
    both.sort();
    assert_eq!(
        definitions(&backend, &dir, LINKS_PATH, LINKS, "getUrl('acme/cart/add',").await,
        both
    );
    // Neither a string argument nor a path with a `*` is a path.
    for needle in [
        "xsi:type=\"string\">",
        "name=\"current\" xsi:type=\"url\" path=\"",
    ] {
        let found = xml_definitions(&backend, &dir, LAYOUT_PATH, LAYOUT, needle).await;
        assert!(found.is_empty(), "{needle}: {found:?}");
    }
}

#[tokio::test]
async fn references_on_an_action_list_the_xml_of_its_area() {
    let (backend, dir) = store_with(AREA_FILES, &[(MENU_PATH, MENU), (LAYOUT_PATH, LAYOUT)]).await;
    let references = async |path: &str, content: &str| {
        let found = references_at(
            &backend,
            &uri_for(&dir, path),
            position_in(content, "class Add", "class A".len()),
        )
        .await;
        let mut found: Vec<(String, u32)> = found
            .iter()
            .map(|(uri, line)| (relative(&dir, uri), *line))
            .collect();
        found.sort();
        found.dedup();
        found
    };
    let php = |needle: &str| (LINKS_PATH.to_string(), line_of(LINKS, needle));
    assert_eq!(
        references(ADMIN_ADD_PATH, ADMIN_ADD).await,
        vec![
            (ADMIN_ADD_PATH.to_string(), line_of(ADMIN_ADD, "class Add")),
            php("getUrl('acme/cart/add',"),
            php("getUrl('acme/cart/add/id/5'"),
            (
                MENU_PATH.to_string(),
                line_of(MENU, "action=\"acme/cart/add\"")
            ),
        ]
    );
    assert_eq!(
        references(ADD_PATH, ADD).await,
        vec![
            (ADD_PATH.to_string(), line_of(ADD, "class Add")),
            php("getUrl('acme/cart/add',"),
            php("getUrl('acme/cart/add/id/5'"),
            (
                LAYOUT_PATH.to_string(),
                line_of(LAYOUT, "path=\"acme/cart/add\"")
            ),
        ]
    );
}

#[tokio::test]
async fn menu_items_and_layouts_complete_the_paths_of_their_area() {
    let menu = MENU.replace("action=\"acme/cart/add\"", "action=\"\"");
    let layout = LAYOUT.replace("path=\"acme/cart/add\"", "path=\"\"");
    let (backend, dir) =
        store_with(AREA_FILES, &[(MENU_PATH, &menu), (LAYOUT_PATH, &layout)]).await;
    let labels = async |path: &str, content: &str, needle: &str| {
        let at = position_in(content, needle, needle.len());
        response_labels(
            completion_response(&backend, &uri_for(&dir, path), at.line, at.character, None).await,
        )
    };
    let admin = labels(MENU_PATH, &menu, "action=\"").await;
    assert!(admin.contains(&"acme/cart/add".to_string()), "{admin:?}");
    assert!(
        admin.contains(&"acme_admin/cart/edit".to_string()),
        "{admin:?}"
    );
    assert!(!admin.contains(&"acme/cart/index".to_string()), "{admin:?}");

    let frontend = labels(LAYOUT_PATH, &layout, "xsi:type=\"url\" path=\"").await;
    assert!(
        frontend.contains(&"acme/cart/index".to_string()),
        "{frontend:?}"
    );
    assert!(
        frontend.contains(&"checkout/cart/index".to_string()),
        "{frontend:?}"
    );
    assert!(
        !frontend.contains(&"acme_admin/cart/edit".to_string()),
        "{frontend:?}"
    );
}

#[tokio::test]
async fn hover_on_a_menu_item_shows_the_admin_action() {
    let (backend, dir) = store_with(AREA_FILES, &[(MENU_PATH, MENU)]).await;
    let at = position_in(MENU, "action=\"acme", "action=\"ac".len());
    let hover = hover_text_at(&backend, &uri_for(&dir, MENU_PATH), at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains("Action: `Acme\\Shop\\Controller\\Adminhtml\\Cart\\Add`"),
        "{hover}"
    );
    assert!(
        !hover.contains("Action: `Acme\\Shop\\Controller\\Cart\\Add`"),
        "{hover}"
    );
    assert!(!hover.contains("adminhtml:"), "{hover}");
}

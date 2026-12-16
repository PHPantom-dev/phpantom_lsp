//! Web API services Magento cannot describe: a method a route reaches, as
//! the service method or a method of a data interface it takes or returns,
//! with no docblock, no `@return` it can find, or a `@param` type that
//! starts with `null`.

use crate::common::{
    apply_edits, initialize_with_options, line_of, message_text, open_document, uri_for, with_code,
};

use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const CODE: &str = "invalid_magento_webapi_docblock";

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const WEBAPI_PATH: &str = "app/code/Acme/Shop/etc/webapi.xml";

const WEBAPI: &str = r#"<?xml version="1.0"?>
<routes>
    <route url="/V1/acme/carts/:cartId" method="GET">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="getById"/>
    </route>
    <route url="/V1/acme/carts" method="GET">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="getList"/>
    </route>
    <route url="/V1/acme/carts" method="POST">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="save"/>
    </route>
    <route url="/V1/acme/carts/:cartId" method="DELETE">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="deleteById"/>
    </route>
</routes>
"#;

const REPOSITORY_PATH: &str = "app/code/Acme/Shop/Api/CartRepositoryInterface.php";

const REPOSITORY: &str = r#"<?php
namespace Acme\Shop\Api;

use Acme\Shop\Api\Data\CartInterface;

interface CartRepositoryInterface extends RepositoryInterface
{
    public function getById(int $cartId): CartInterface;

    /**
     * @return \Acme\Shop\Api\Data\CartInterface[]
     */
    public function getList(): array;

    /**
     * @param null|\Acme\Shop\Api\Data\CartInterface $cart
     * @return int
     */
    public function save($cart);

    /**
     * {@inheritdoc}
     */
    public function deleteById(int $cartId): bool;

    public function notRouted(): void;
}
"#;

const BASE_PATH: &str = "app/code/Acme/Shop/Api/RepositoryInterface.php";

const BASE: &str = r#"<?php
namespace Acme\Shop\Api;

interface RepositoryInterface
{
    /**
     * @param int $cartId
     * @return bool
     */
    public function deleteById(int $cartId): bool;
}
"#;

const CART_PATH: &str = "app/code/Acme/Shop/Api/Data/CartInterface.php";

const CART: &str = r#"<?php
namespace Acme\Shop\Api\Data;

interface CartInterface
{
    /**
     * @return int|null
     */
    public function getId(): ?int;

    /**
     * @return \Acme\Shop\Api\Data\ItemInterface[]
     */
    public function getItems(): array;

    /**
     * @param string $note
     */
    public function setNote(string $note): static;
}
"#;

const ITEM_PATH: &str = "app/code/Acme/Shop/Api/Data/ItemInterface.php";

const ITEM: &str = r#"<?php
namespace Acme\Shop\Api\Data;

interface ItemInterface
{
    public function getSku(): string;
}
"#;

const HELPER_PATH: &str = "app/code/Acme/Shop/Model/Helper.php";

const HELPER: &str = r#"<?php
namespace Acme\Shop\Model;

class Helper
{
    public function getName(): string { return ''; }
}
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (WEBAPI_PATH, WEBAPI),
    (REPOSITORY_PATH, REPOSITORY),
    (BASE_PATH, BASE),
    (CART_PATH, CART),
    (ITEM_PATH, ITEM),
    (HELPER_PATH, HELPER),
];

async fn store() -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    (backend, dir)
}

/// The diagnostics the PHP file at `path` gets, opened with `content`.
async fn php_diagnostics(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<Diagnostic> {
    let uri = uri_for(dir, path);
    open_document(backend, &uri, "php", content).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut out);
    with_code(out, CODE)
}

fn by_line(diagnostics: &[Diagnostic]) -> Vec<(u32, String)> {
    diagnostics
        .iter()
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn each_reached_method_magento_cannot_describe_is_reported_where_it_is_declared() {
    let (backend, dir) = store().await;
    assert_eq!(
        by_line(&php_diagnostics(&backend, &dir, REPOSITORY_PATH, REPOSITORY).await),
        vec![
            (
                line_of(REPOSITORY, "public function getById"),
                "Acme\\Shop\\Api\\CartRepositoryInterface::getById() has no docblock, so Magento cannot describe it for the web API".to_string()
            ),
            (
                line_of(REPOSITORY, "public function save"),
                "The @param type of $cart in Acme\\Shop\\Api\\CartRepositoryInterface::save() starts with null, so Magento cannot describe it for the web API".to_string()
            ),
        ]
    );
    // A setter of a type a route returns is serialised too.
    assert_eq!(
        by_line(&php_diagnostics(&backend, &dir, CART_PATH, CART).await),
        vec![(
            line_of(CART, "public function setNote"),
            "Acme\\Shop\\Api\\Data\\CartInterface::setNote() has no @return tag, so Magento cannot describe it for the web API".to_string()
        )]
    );
    // Two interfaces down, through a list.
    assert_eq!(
        by_line(&php_diagnostics(&backend, &dir, ITEM_PATH, ITEM).await),
        vec![(
            line_of(ITEM, "public function getSku"),
            "Acme\\Shop\\Api\\Data\\ItemInterface::getSku() has no docblock, so Magento cannot describe it for the web API".to_string()
        )]
    );
    assert_eq!(
        php_diagnostics(&backend, &dir, HELPER_PATH, HELPER).await,
        vec![]
    );
}

#[tokio::test]
async fn each_route_reports_what_it_reaches() {
    let (backend, dir) = store().await;
    let uri = uri_for(&dir, WEBAPI_PATH);
    open_document(&backend, &uri, "xml", WEBAPI).await;
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri.as_str(), WEBAPI, &mut out);
    let get_list = "Magento cannot serve this route: Acme\\Shop\\Api\\Data\\CartInterface::setNote() has no @return tag, so Magento cannot describe it for the web API (and 1 more method)";
    let save = "Magento cannot serve this route: The @param type of $cart in Acme\\Shop\\Api\\CartRepositoryInterface::save() starts with null, so Magento cannot describe it for the web API (and 1 more method)";
    assert_eq!(
        by_line(&with_code(out, CODE)),
        vec![
            (
                line_of(WEBAPI, "\"getById\""),
                "Magento cannot serve this route: Acme\\Shop\\Api\\CartRepositoryInterface::getById() has no docblock, so Magento cannot describe it for the web API (and 2 more methods)".to_string()
            ),
            (line_of(WEBAPI, "\"getList\""), get_list.to_string()),
            (line_of(WEBAPI, "\"save\""), save.to_string()),
        ]
    );
}

fn request(uri: &Uri, diagnostics: Vec<Diagnostic>) -> CodeActionParams {
    CodeActionParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        range: Range::new(Position::new(0, 0), Position::new(100, 0)),
        context: CodeActionContext {
            diagnostics,
            only: Some(vec![CodeActionKind::QuickFix]),
            trigger_kind: None,
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    }
}

/// The source after applying the quick fix offered for each diagnostic.
fn fixed(backend: &Backend, uri: &Uri, source: &str, diagnostics: Vec<Diagnostic>) -> Vec<String> {
    backend
        .handle_code_action(uri.as_str(), source, &request(uri, diagnostics))
        .into_iter()
        .filter_map(|response| match response {
            CodeActionResponse::CodeAction(action)
                if action.title.contains("Magento's web API reads") =>
            {
                let edit = action.edit?;
                let edits = edit.changes?.remove(uri)?;
                Some(apply_edits(source, &edits))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_quick_fix_writes_the_docblock_from_the_native_types() {
    let (backend, dir) = store().await;
    let uri = uri_for(&dir, REPOSITORY_PATH);
    let diagnostics = php_diagnostics(&backend, &dir, REPOSITORY_PATH, REPOSITORY).await;
    let fixes = fixed(&backend, &uri, REPOSITORY, diagnostics);
    // The parameter that starts with null gets no fix.
    assert_eq!(fixes.len(), 1);
    assert!(
        fixes[0].contains(
            "    /**\n     * @param int $cartId\n     * @return \\Acme\\Shop\\Api\\Data\\CartInterface\n     */\n    public function getById(int $cartId): CartInterface;"
        ),
        "{}",
        fixes[0]
    );
    let after = php_diagnostics(&backend, &dir, REPOSITORY_PATH, &fixes[0]).await;
    assert_eq!(after.len(), 1, "{after:?}");

    let uri = uri_for(&dir, CART_PATH);
    let diagnostics = php_diagnostics(&backend, &dir, CART_PATH, CART).await;
    let fixes = fixed(&backend, &uri, CART, diagnostics);
    assert_eq!(fixes.len(), 1);
    assert!(
        fixes[0].contains("     * @param string $note\n     *\n     * @return $this\n     */"),
        "{}",
        fixes[0]
    );
    assert_eq!(
        php_diagnostics(&backend, &dir, CART_PATH, &fixes[0]).await,
        vec![]
    );
}

/// Which methods the routes reach follows an edit that has not been saved.
#[tokio::test]
async fn a_type_an_edit_makes_a_route_return_is_reached() {
    let (backend, dir) = store().await;
    assert_eq!(
        php_diagnostics(&backend, &dir, HELPER_PATH, HELPER).await,
        vec![]
    );
    let edited = REPOSITORY.replace(
        "@return \\Acme\\Shop\\Api\\Data\\CartInterface[]",
        "@return \\Acme\\Shop\\Model\\Helper[]",
    );
    assert_ne!(edited, REPOSITORY);
    php_diagnostics(&backend, &dir, REPOSITORY_PATH, &edited).await;
    assert_eq!(
        by_line(&php_diagnostics(&backend, &dir, HELPER_PATH, HELPER).await),
        vec![(
            line_of(HELPER, "public function getName"),
            "Acme\\Shop\\Model\\Helper::getName() has no docblock, so Magento cannot describe it for the web API".to_string()
        )]
    );
}

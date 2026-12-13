//! Magento plugins: the methods a plugin intercepts, the plugins hover and
//! Find References show for a method, and the plugins Magento never runs
//! or cannot call.

use crate::common::{
    edits_for_uri, hover_text_at, initialize_with_options, message_text, open_document, rename,
};
use crate::navigation_helpers::{position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config>
    <virtualType name="acmeQuote" type="Acme\Shop\Model\Quote"/>
    <type name="Acme\Shop\Model\Quote">
        <plugin name="acme_limit" type="Acme\Shop\Plugin\Limit"/>
        <plugin name="acme_off" type="Acme\Shop\Plugin\Off" disabled="true"/>
    </type>
    <type name="Acme\Shop\Api\RepositoryInterface">
        <plugin name="acme_repository" type="Acme\Shop\Plugin\Repository"/>
    </type>
    <type name="acmeQuote">
        <plugin name="acme_virtual" type="Acme\Shop\Plugin\Virtual"/>
    </type>
    <type name="Acme\Shop\Model\Locked">
        <plugin name="acme_locked" type="Acme\Shop\Plugin\Locked"/>
    </type>
</config>
"#;

const QUOTE_PATH: &str = "app/code/Acme/Shop/Model/Quote.php";

const QUOTE: &str = r#"<?php
namespace Acme\Shop\Model;

class Quote
{
    public function addProduct(Product $product, $request = null) { return $this; }

    public function save(): static { return $this; }

    final public function getId(): int { return 1; }

    public static function make(): self { return new self(); }

    protected function load(): void {}

    public function clear(): void {}
}
"#;

const LIMIT_PATH: &str = "app/code/Acme/Shop/Plugin/Limit.php";

const LIMIT: &str = r#"<?php
namespace Acme\Shop\Plugin;

use Acme\Shop\Model\Product;
use Acme\Shop\Model\Quote;

class Limit
{
    public function beforeAddProduct(Quote $subject, Product $product, $request = null): ?array { return null; }

    public function aroundSave(Quote $subject, callable $proceed): Quote { return $proceed(); }

    public function afterClear(Quote $subject, $result): void {}

    public function afterSave(Quote $subject, string $result): string { return $result; }

    public function beforeMissing(Quote $subject): void {}

    public function afterGetId(Quote $subject, int $result): int { return $result; }

    public function beforeMake(Quote $subject): void {}

    public function afterLoad(Quote $subject): void {}

    public function aroundAddProduct(Product $subject, \Closure $proceed, Product $product) { return $proceed($product); }

    public function helper(): void {}

    protected function beforeHelper(): void {}
}
"#;

const REPOSITORY_PLUGIN_PATH: &str = "app/code/Acme/Shop/Plugin/Repository.php";

const REPOSITORY_PLUGIN: &str = r#"<?php
namespace Acme\Shop\Plugin;

use Acme\Shop\Api\RepositoryInterface;
use Acme\Shop\Model\Product;
use Acme\Shop\Model\Quote;
use Acme\Shop\Model\SpecialQuote;
use Acme\Shop\Model\SpecialRepository;

class Repository
{
    public function beforeSave(RepositoryInterface $subject, Quote $quote, bool $flush): void {}

    public function aroundSave(RepositoryInterface $subject, string $proceed, Quote $quote): void {}

    public function afterSave(RepositoryInterface $subject, $result, Product $quote): void {}

    public function afterDelete(RepositoryInterface $subject, $result, Quote $quote, int $extra): void {}

    public function beforeDelete(SpecialRepository $subject, SpecialQuote $quote): void {}
}
"#;

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

const CONSUMER: &str = r#"<?php
namespace Acme\Shop\Model;

class Checkout
{
    public function run(Quote $quote, SpecialQuote $special, Product $product): void
    {
        $quote->addProduct($product);
        $special->addProduct($product);
        $quote->clear();
    }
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
    (DI_PATH, DI),
    (QUOTE_PATH, QUOTE),
    (LIMIT_PATH, LIMIT),
    (REPOSITORY_PLUGIN_PATH, REPOSITORY_PLUGIN),
    (
        "app/code/Acme/Shop/Model/Product.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass Product {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/SpecialQuote.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass SpecialQuote extends Quote {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/SpecialRepository.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nabstract class SpecialRepository implements \\Acme\\Shop\\Api\\RepositoryInterface {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Locked.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nfinal class Locked {\n    public function save(): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Api/RepositoryInterface.php",
        "<?php\nnamespace Acme\\Shop\\Api;\nuse Acme\\Shop\\Model\\Quote;\ninterface RepositoryInterface {\n    public function save(Quote $quote, bool $flush = false): void;\n    public function delete(Quote $quote): void;\n}\n",
    ),
    (
        "app/code/Acme/Shop/Plugin/Off.php",
        "<?php\nnamespace Acme\\Shop\\Plugin;\nclass Off {\n    public function beforeNothing(): void {}\n    public function beforeAddProduct(): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Plugin/Virtual.php",
        "<?php\nnamespace Acme\\Shop\\Plugin;\nclass Virtual {\n    public function beforeNothing(): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Plugin/Locked.php",
        "<?php\nnamespace Acme\\Shop\\Plugin;\nclass Locked {\n    public function beforeSave(): void {}\n}\n",
    ),
    (CONSUMER_PATH, CONSUMER),
];

/// A store holding the module, with `open` open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    store_with(&[], open).await
}

/// A store holding the module and `extra`, with `open` open.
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

/// The plugin diagnostics of the PHP file at `path`, by line.
fn plugin_diagnostics(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(dir, path).as_str(), content, &mut out);
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_plugin"))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

fn line_of(content: &str, needle: &str) -> u32 {
    position_in(content, needle, 0).line
}

#[tokio::test]
async fn plugin_methods_magento_never_calls_or_cannot_call_are_reported() {
    let (backend, dir) = store(&[(LIMIT_PATH, LIMIT)]).await;

    assert_eq!(
        plugin_diagnostics(&backend, &dir, LIMIT_PATH, LIMIT),
        vec![
            (
                line_of(LIMIT, "afterSave"),
                "$result receives what Acme\\Shop\\Model\\Quote::save() returns, Acme\\Shop\\Model\\Quote, but is typed string".to_string()
            ),
            (
                line_of(LIMIT, "beforeMissing"),
                "Acme\\Shop\\Model\\Quote has no method missing(), so Magento never calls beforeMissing()".to_string()
            ),
            (
                line_of(LIMIT, "afterGetId"),
                "Magento cannot intercept Acme\\Shop\\Model\\Quote::getId(), which is final".to_string()
            ),
            (
                line_of(LIMIT, "beforeMake"),
                "Magento cannot intercept Acme\\Shop\\Model\\Quote::make(), which is static".to_string()
            ),
            (
                line_of(LIMIT, "afterLoad"),
                "Magento cannot intercept Acme\\Shop\\Model\\Quote::load(), which is not public".to_string()
            ),
            (
                line_of(LIMIT, "aroundAddProduct"),
                "The subject $subject is typed Acme\\Shop\\Model\\Product, which Acme\\Shop\\Model\\Quote is not".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn plugin_parameters_must_take_the_intercepted_arguments() {
    let (backend, dir) = store(&[(REPOSITORY_PLUGIN_PATH, REPOSITORY_PLUGIN)]).await;

    assert_eq!(
        plugin_diagnostics(&backend, &dir, REPOSITORY_PLUGIN_PATH, REPOSITORY_PLUGIN),
        vec![
            (
                line_of(REPOSITORY_PLUGIN, "beforeSave"),
                "$flush is required, but a call to Acme\\Shop\\Api\\RepositoryInterface::save() may leave out $flush".to_string()
            ),
            (
                line_of(REPOSITORY_PLUGIN, "aroundSave"),
                "$proceed receives the callable that proceeds, but is typed string".to_string()
            ),
            (
                line_of(REPOSITORY_PLUGIN, "afterSave"),
                "$quote is typed Acme\\Shop\\Model\\Product, but receives $quote, typed Acme\\Shop\\Model\\Quote in Acme\\Shop\\Api\\RepositoryInterface::save()".to_string()
            ),
            (
                line_of(REPOSITORY_PLUGIN, "afterDelete"),
                "$extra is required, but Acme\\Shop\\Api\\RepositoryInterface::delete() takes no argument for it".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn disabled_plugins_and_those_on_a_virtual_or_final_type_are_not_checked_in_php() {
    let off = "app/code/Acme/Shop/Plugin/Off.php";
    let off_source = FILES.iter().find(|(path, _)| *path == off).unwrap().1;
    let virtual_path = "app/code/Acme/Shop/Plugin/Virtual.php";
    let virtual_source = FILES
        .iter()
        .find(|(path, _)| *path == virtual_path)
        .unwrap()
        .1;
    let (backend, dir) = store(&[]).await;

    assert!(plugin_diagnostics(&backend, &dir, off, off_source).is_empty());
    assert!(plugin_diagnostics(&backend, &dir, virtual_path, virtual_source).is_empty());
}

#[tokio::test]
async fn plugins_on_a_virtual_type_or_a_final_class_are_reported_in_di_xml() {
    let (backend, dir) = store(&[(DI_PATH, DI)]).await;
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(&dir, DI_PATH).as_str(), DI, &mut out);
    let messages: Vec<(u32, String)> = out
        .iter()
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();

    assert_eq!(
        messages,
        vec![
            (
                line_of(DI, "Acme\\Shop\\Plugin\\Virtual"),
                "Magento never runs a plugin on the virtual type acmeQuote: register it on Acme\\Shop\\Model\\Quote".to_string()
            ),
            (
                line_of(DI, "Acme\\Shop\\Plugin\\Locked"),
                "Magento cannot intercept the final class Acme\\Shop\\Model\\Locked, so this plugin never runs".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn a_plugin_method_goes_to_the_method_it_intercepts() {
    let (backend, dir) = store(&[(LIMIT_PATH, LIMIT)]).await;
    let response = backend
        .goto_definition(DefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: uri_for(&dir, LIMIT_PATH),
                },
                position: position_in(LIMIT, "beforeAddProduct", 3),
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    let locations = match response {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => vec![location],
        Some(DefinitionResponse::Definition(Definition::LocationList(locations))) => locations,
        other => panic!("unexpected {other:?}"),
    };

    assert_eq!(locations.len(), 1, "{locations:?}");
    let quote = dunce::canonicalize(dir.path().join(QUOTE_PATH)).unwrap();
    let found = dunce::canonicalize(locations[0].uri.to_file_path().unwrap()).unwrap();
    assert_eq!(found, quote);
    assert_eq!(
        locations[0].range.start,
        position_in(QUOTE, "addProduct", 0)
    );
}

#[tokio::test]
async fn hover_on_a_method_lists_the_plugins_that_intercept_it() {
    let (backend, dir) = store(&[(CONSUMER_PATH, CONSUMER)]).await;
    let uri = uri_for(&dir, CONSUMER_PATH);

    let at = position_in(CONSUMER, "addProduct", 2);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(
        hover.contains(
            "Magento plugins intercept it:\n- `\\Acme\\Shop\\Plugin\\Limit::beforeAddProduct()`\n- `\\Acme\\Shop\\Plugin\\Limit::aroundAddProduct()`"
        ),
        "{hover}"
    );
    assert!(!hover.contains("Off"), "{hover}");

    // A plugin on a class runs for the classes below it.
    let at = position_in(CONSUMER, "$special->addProduct", 12);
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("Limit::beforeAddProduct()"), "{hover}");
}

#[tokio::test]
async fn references_on_a_method_include_the_plugin_methods_intercepting_it() {
    let (backend, dir) = store(&[(QUOTE_PATH, QUOTE)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, QUOTE_PATH),
        position_in(QUOTE, "addProduct", 2),
    )
    .await;

    let limit = uri_for(&dir, LIMIT_PATH);
    assert!(
        found.contains(&(limit.clone(), line_of(LIMIT, "beforeAddProduct"))),
        "{found:?}"
    );
    assert!(
        found.contains(&(limit, line_of(LIMIT, "aroundAddProduct"))),
        "{found:?}"
    );
    let off = uri_for(&dir, "app/code/Acme/Shop/Plugin/Off.php");
    assert!(found.iter().all(|(uri, _)| *uri != off), "{found:?}");

    // From a call on an interface's implementation, through the interface.
    let found = references_at(
        &backend,
        &uri_for(&dir, "app/code/Acme/Shop/Api/RepositoryInterface.php"),
        Position::new(4, 21),
    )
    .await;
    let repository = uri_for(&dir, REPOSITORY_PLUGIN_PATH);
    assert!(
        found.contains(&(repository, line_of(REPOSITORY_PLUGIN, "beforeSave"))),
        "{found:?}"
    );
}

#[tokio::test]
async fn renaming_a_method_leaves_its_plugin_methods_alone() {
    let (backend, dir) = store(&[(QUOTE_PATH, QUOTE)]).await;
    let at = position_in(QUOTE, "addProduct", 2);
    let edit = rename(
        &backend,
        &uri_for(&dir, QUOTE_PATH),
        at.line,
        at.character,
        "addItem",
    )
    .await
    .expect("a rename");

    assert!(edits_for_uri(&edit, &uri_for(&dir, LIMIT_PATH)).is_empty());
    assert!(!edits_for_uri(&edit, &uri_for(&dir, CONSUMER_PATH)).is_empty());
}

/// A lens's line, its title, and the file and line of each target.
pub(crate) type LensSummary = (u32, String, Vec<(String, u32)>);

/// The lenses of the file at `path` whose title ends with `suffix`: the
/// line each sits on, its title, and the file and line of each target.
pub(crate) fn lenses_titled(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    suffix: &str,
) -> Vec<LensSummary> {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let relative = |uri: &Uri| {
        let path = dunce::canonicalize(uri.to_file_path().unwrap()).unwrap();
        path.strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    backend
        .handle_code_lens(uri_for(dir, path).as_str(), content)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|lens| {
            let command = lens.command?;
            if !command.title.ends_with(suffix) {
                return None;
            }
            let arguments = command.arguments.unwrap_or_default();
            let targets: Vec<(String, u32)> = match arguments.get(2) {
                Some(locations) => serde_json::from_value::<Vec<Location>>(locations.clone())
                    .unwrap()
                    .iter()
                    .map(|location| (relative(&location.uri), location.range.start.line))
                    .collect(),
                None => {
                    let uri: Uri = serde_json::from_value(arguments[0].clone()).unwrap();
                    let at: Position = serde_json::from_value(arguments[1].clone()).unwrap();
                    vec![(relative(&uri), at.line)]
                }
            };
            Some((lens.range.start.line, command.title, targets))
        })
        .collect()
}

#[tokio::test]
async fn a_method_plugins_intercept_has_a_lens_to_their_methods() {
    let (backend, dir) = store(&[(QUOTE_PATH, QUOTE)]).await;
    let lenses = lenses_titled(&backend, &dir, QUOTE_PATH, QUOTE, "plugin");

    // A disabled plugin and one on a virtual type never run, and Magento
    // leaves a final, a static, and a protected method alone.
    assert_eq!(
        lenses,
        vec![
            (
                line_of(QUOTE, "addProduct"),
                "1 plugin".to_string(),
                vec![
                    (LIMIT_PATH.to_string(), line_of(LIMIT, "beforeAddProduct")),
                    (LIMIT_PATH.to_string(), line_of(LIMIT, "aroundAddProduct")),
                ]
            ),
            (
                line_of(QUOTE, "function save"),
                "1 plugin".to_string(),
                vec![
                    (LIMIT_PATH.to_string(), line_of(LIMIT, "aroundSave")),
                    (LIMIT_PATH.to_string(), line_of(LIMIT, "afterSave")),
                ]
            ),
            (
                line_of(QUOTE, "function clear"),
                "1 plugin".to_string(),
                vec![(LIMIT_PATH.to_string(), line_of(LIMIT, "afterClear"))]
            ),
        ]
    );
}

#[tokio::test]
async fn a_class_plugins_are_registered_on_and_a_plugin_class_have_lenses() {
    let (backend, dir) = store(&[(QUOTE_PATH, QUOTE), (LIMIT_PATH, LIMIT)]).await;

    let lenses = lenses_titled(&backend, &dir, QUOTE_PATH, QUOTE, "plugin class");
    assert_eq!(
        lenses,
        vec![(
            line_of(QUOTE, "class Quote"),
            "1 plugin class".to_string(),
            vec![(LIMIT_PATH.to_string(), line_of(LIMIT, "class Limit"))]
        )]
    );

    let lenses = lenses_titled(&backend, &dir, LIMIT_PATH, LIMIT, "type");
    assert_eq!(
        lenses,
        vec![(
            line_of(LIMIT, "class Limit"),
            "Plugin on 1 type".to_string(),
            vec![(QUOTE_PATH.to_string(), line_of(QUOTE, "class Quote"))]
        )]
    );
}

#[tokio::test]
async fn plugins_on_an_interface_or_a_parent_lens_the_methods_below_it() {
    let interface_path = "app/code/Acme/Shop/Api/RepositoryInterface.php";
    let locked_path = "app/code/Acme/Shop/Model/Locked.php";
    let file = |wanted: &str| FILES.iter().find(|(path, _)| *path == wanted).unwrap().1;
    let interface = file(interface_path);
    let locked = file(locked_path);
    let (backend, dir) = store(&[(interface_path, interface), (locked_path, locked)]).await;
    let lenses: Vec<(u32, String, usize)> =
        lenses_titled(&backend, &dir, interface_path, interface, "plugin")
            .into_iter()
            .map(|(line, title, targets)| (line, title, targets.len()))
            .collect();
    // `beforeDelete()` is written for a class below the interface, but its
    // plugin is registered on the interface, so it runs for every class.
    assert_eq!(
        lenses,
        vec![
            (
                line_of(interface, "function save"),
                "1 plugin".to_string(),
                3
            ),
            (
                line_of(interface, "function delete"),
                "1 plugin".to_string(),
                2
            ),
        ]
    );

    let special_path = "app/code/Acme/Shop/Model/SpecialQuoteLens.php";
    let special = "<?php\nnamespace Acme\\Shop\\Model;\nclass SpecialQuoteLens extends Quote {\n    public function addProduct(Product $product, $request = null) { return $this; }\n}\n";
    open_document(&backend, &uri_for(&dir, special_path), "php", special).await;
    let lenses = lenses_titled(&backend, &dir, special_path, special, "plugin");
    assert_eq!(lenses.len(), 1, "{lenses:?}");
    assert_eq!(lenses[0].0, line_of(special, "addProduct"));

    // A final class is never intercepted.
    assert!(lenses_titled(&backend, &dir, locked_path, locked, "plugin").is_empty());
}

/// A core module in `vendor/` that registers a plugin on the module's
/// repository interface globally and one on its quote in the admin area.
const CORE_FILES: &[(&str, &str)] = &[
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-quote/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-quote/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Quote', __DIR__);\n",
    ),
    (
        "vendor/magento/module-quote/etc/di.xml",
        "<?xml version=\"1.0\"?>\n<config>\n    <type name=\"Acme\\Shop\\Api\\RepositoryInterface\">\n        <plugin name=\"core_repository\" type=\"Acme\\Shop\\Plugin\\Repository\"/>\n    </type>\n</config>\n",
    ),
    (
        "vendor/magento/module-quote/etc/adminhtml/di.xml",
        "<?xml version=\"1.0\"?>\n<config>\n    <type name=\"Acme\\Shop\\Model\\Quote\">\n        <plugin name=\"core_admin\" type=\"Acme\\Shop\\Plugin\\Limit\"/>\n    </type>\n</config>\n",
    ),
];

const FRONTEND_DI_PATH: &str = "app/code/Acme/Shop/etc/frontend/di.xml";

const FRONTEND_DI: &str = r#"<?xml version="1.0"?>
<config>
    <type name="Acme\Shop\Model\SpecialRepository">
        <plugin name="core_repository" disabled="true"/>
        <plugin name="acme_repository" disabled="true"/>
        <plugin name="core_repositry" disabled="true"/>
    </type>
    <type name="Acme\Shop\Model\SpecialQuote">
        <plugin name="acme_limit" disabled="1"/>
        <plugin name="core_admin" disabled="true"/>
        <plugin name="acme_repository" disabled="true"/>
        <plugin name="acme_own" disabled="true"/>
        <plugin name="acme_own" type="Acme\Shop\Plugin\Limit"/>
    </type>
    <type name="Acme\Shop\Model\Missing">
        <plugin name="anything" disabled="true"/>
    </type>
</config>
"#;

/// The plugin diagnostics of the `di.xml` at `path`, by line.
fn di_diagnostics(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(dir, path).as_str(), content, &mut out);
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_plugin"))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_disabled_plugin_that_names_none_is_reported() {
    let (backend, dir) = store_with(CORE_FILES, &[(FRONTEND_DI_PATH, FRONTEND_DI)]).await;

    // A plugin of an ancestor, or one the file itself registers, is turned
    // off; a misspelt name, one of another area, and one of another type
    // are not.  A type that does not load is not known to be wrong.
    assert_eq!(
        di_diagnostics(&backend, &dir, FRONTEND_DI_PATH, FRONTEND_DI),
        vec![
            (
                line_of(FRONTEND_DI, "core_repositry"),
                "No plugin 'core_repositry' is registered on Acme\\Shop\\Model\\SpecialRepository or its ancestors globally or in the frontend area, so this disables nothing".to_string()
            ),
            (
                line_of(FRONTEND_DI, "core_admin"),
                "No plugin 'core_admin' is registered on Acme\\Shop\\Model\\SpecialQuote or its ancestors globally or in the frontend area, so this disables nothing".to_string()
            ),
            (
                FRONTEND_DI[..FRONTEND_DI.rfind("acme_repository").unwrap()].matches('\n').count() as u32,
                "No plugin 'acme_repository' is registered on Acme\\Shop\\Model\\SpecialQuote or its ancestors globally or in the frontend area, so this disables nothing".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn a_disabled_plugin_is_not_checked_without_magentos_own_modules() {
    let (backend, dir) = store(&[(FRONTEND_DI_PATH, FRONTEND_DI)]).await;

    assert_eq!(
        di_diagnostics(&backend, &dir, FRONTEND_DI_PATH, FRONTEND_DI),
        vec![]
    );
}

#[tokio::test]
async fn a_global_disable_reaches_a_plugin_only_an_area_registers() {
    let global = DI.replace(
        "</config>",
        "    <type name=\"Acme\\Shop\\Model\\SpecialQuote\">\n        <plugin name=\"core_admin\" disabled=\"true\"/>\n        <plugin name=\"core_admn\" disabled=\"true\"/>\n    </type>\n</config>",
    );
    let (backend, dir) = store_with(CORE_FILES, &[(DI_PATH, &global)]).await;

    // Each area's configuration is merged over the global one, so the
    // admin area's plugin is turned off.
    assert_eq!(
        di_diagnostics(&backend, &dir, DI_PATH, &global)
            .into_iter()
            .filter(|(_, message)| message.contains("disables nothing"))
            .collect::<Vec<_>>(),
        vec![(
            line_of(&global, "core_admn"),
            "No plugin 'core_admn' is registered on Acme\\Shop\\Model\\SpecialQuote or its ancestors, so this disables nothing".to_string()
        )]
    );
}

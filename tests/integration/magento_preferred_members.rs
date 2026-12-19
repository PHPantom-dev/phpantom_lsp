//! A method an interface lacks, looked up on the class `di.xml` prefers for
//! it: it types the call, completes, and leads to its declaration, and the
//! interface not promising it stays a `subtype-members` report.

use crate::common::{
    complete_labels_at, hover_text_at, initialize_with_options, message_text, open_document,
    position_in, uri_for,
};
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

const DI: &str = r#"<?xml version="1.0"?>
<config>
    <preference for="Magento\Framework\App\RequestInterface" type="Magento\Framework\App\Request\Http"/>
    <preference for="Acme\Shop\Model\Basket" type="Acme\Shop\Model\SpecialBasket"/>
    <preference for="Acme\Shop\Api\LedgerInterface" type="Acme\Shop\Model\OldLedger"/>
</config>
"#;

const HTTP_PATH: &str = "lib/Magento/Framework/App/Request/Http.php";

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/code/Acme/Shop/etc/module.xml",
        "<?xml version=\"1.0\"?>\n<config><module name=\"Acme_Shop\"/></config>\n",
    ),
    ("app/code/Acme/Shop/etc/di.xml", DI),
    (
        "lib/Magento/Framework/App/RequestInterface.php",
        "<?php\nnamespace Magento\\Framework\\App;\ninterface RequestInterface {\n    public function getParam($key, $defaultValue = null);\n}\n",
    ),
    (
        "lib/Magento/Framework/App/Console/Request.php",
        "<?php\nnamespace Magento\\Framework\\App\\Console;\nclass Request implements \\Magento\\Framework\\App\\RequestInterface {\n    public function getParam($key, $defaultValue = null) {}\n}\n",
    ),
    (
        HTTP_PATH,
        "<?php\nnamespace Magento\\Framework\\App\\Request;\nclass Http implements \\Magento\\Framework\\App\\RequestInterface {\n    public function getParam($key, $defaultValue = null) {}\n    public function getPostValue(string $name): PostValue {}\n    public function isPost(): bool {}\n    public static function create(): self {}\n}\n",
    ),
    (
        "lib/Magento/Framework/App/Request/PostValue.php",
        "<?php\nnamespace Magento\\Framework\\App\\Request;\nclass PostValue {\n    public function toArray(): array {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Api/StockInterface.php",
        "<?php\nnamespace Acme\\Shop\\Api;\ninterface StockInterface {}\n",
    ),
    (
        "app/code/Acme/Shop/Api/LedgerInterface.php",
        "<?php\nnamespace Acme\\Shop\\Api;\ninterface LedgerInterface {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/OldLedger.php",
        "<?php\nnamespace Acme\\Shop\\Model;\n/** @deprecated */\nclass OldLedger implements \\Acme\\Shop\\Api\\LedgerInterface {\n    public function post(): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Basket.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass Basket {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/SpecialBasket.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass SpecialBasket extends Basket {\n    public function total(): int {}\n}\n",
    ),
];

const CONTROLLER_PATH: &str = "app/code/Acme/Shop/Controller/Save.php";

const CONTROLLER: &str = r#"<?php
namespace Acme\Shop\Controller;

use Acme\Shop\Api\LedgerInterface;
use Acme\Shop\Api\StockInterface;
use Acme\Shop\Model\Basket;
use Magento\Framework\App\RequestInterface;

final class Save {
    public function execute(
        RequestInterface $request,
        StockInterface $stock,
        Basket $basket,
        LedgerInterface $ledger,
    ): void {
        $request->getPostValue('cart')->toArray();
        $request->getPostValue('cart')->toList();
        $request->isPost();
        $request->getParam('id');
        $stock->reserve();
        $basket->total();
        $ledger->post();
    }
}
"#;

async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES.iter().chain(open) {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    for (path, source) in open {
        open_document(&backend, &uri_for(&dir, path), "php", source).await;
    }
    (backend, dir)
}

fn diagnostics(
    backend: &Backend,
    dir: &tempfile::TempDir,
    content: &str,
) -> Vec<(DiagnosticSeverity, String)> {
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(dir, CONTROLLER_PATH).as_str(), content, &mut out);
    out.iter()
        .map(|d| {
            (
                d.severity.unwrap_or(DiagnosticSeverity::Warning),
                message_text(&d.message).to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_method_the_interface_lacks_types_the_chain_from_its_preference() {
    let (backend, dir) = store(&[(CONTROLLER_PATH, CONTROLLER)]).await;
    let messages = diagnostics(&backend, &dir, CONTROLLER);
    let mentions = |name: &str| messages.iter().any(|(_, m)| m.contains(name));

    assert!(!mentions("getPostValue"), "{messages:#?}");
    assert!(!mentions("isPost"), "{messages:#?}");
    assert!(!mentions("toArray"), "{messages:#?}");
    // The chain goes on through the preference's return type.
    assert!(mentions("PostValue::toList()"), "{messages:#?}");
    // An interface with no preference still lacks the method.
    assert!(mentions("reserve"), "{messages:#?}");
}

#[tokio::test]
async fn the_call_is_checked_against_the_preferences_signature() {
    let source = CONTROLLER.replace("getPostValue('cart')->toList()", "getPostValue()");
    let (backend, dir) = store(&[(CONTROLLER_PATH, &source)]).await;
    let messages = diagnostics(&backend, &dir, &source);

    assert!(
        messages
            .iter()
            .any(|(_, m)| m.contains("Expected 1 argument, got 0")),
        "{messages:#?}"
    );
}

#[tokio::test]
async fn subtype_members_reports_the_interface_not_promising_it() {
    let (backend, dir) = store(&[(CONTROLLER_PATH, CONTROLLER)]).await;
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    let messages = diagnostics(&backend, &dir, CONTROLLER);

    let hint = messages
        .iter()
        .find(|(_, m)| m.contains("getPostValue"))
        .unwrap_or_else(|| panic!("{messages:#?}"));
    assert_eq!(hint.0, DiagnosticSeverity::Hint, "{messages:#?}");
    assert!(
        hint.1
            .contains("Magento\\Framework\\App\\Request\\Http, which di.xml prefers for it"),
        "{messages:#?}"
    );
    // A class is what its value is, whatever subclass is preferred for it,
    // so the subtype that declares it is named instead.
    let total = messages
        .iter()
        .find(|(_, m)| m.contains("total"))
        .unwrap_or_else(|| panic!("{messages:#?}"));
    assert!(total.1.contains("but subtype"), "{messages:#?}");
    // Nor is a preference for a deprecated class, which Magento keeps for
    // the code that still asks for it.
    let post = messages
        .iter()
        .find(|(_, m)| m.contains("post()"))
        .unwrap_or_else(|| panic!("{messages:#?}"));
    assert!(post.1.contains("but subtype"), "{messages:#?}");
    // Still typed: the next call is checked against the preference's type.
    assert!(
        messages
            .iter()
            .any(|(_, m)| m.contains("PostValue::toList()")),
        "{messages:#?}"
    );
}

#[tokio::test]
async fn an_interface_completes_its_preferences_methods() {
    let (backend, dir) = store(&[]).await;
    let source = CONTROLLER.replace("$request->isPost();", "$request->");
    let at = position_in(&source, "$request->\n", 10);
    let labels = complete_labels_at(
        &backend,
        &uri_for(&dir, CONTROLLER_PATH),
        &source,
        at.line,
        at.character,
    )
    .await;

    let offers = |name: &str| labels.iter().any(|label| label.starts_with(name));
    assert!(offers("getParam"), "{labels:#?}");
    assert!(offers("getPostValue"), "{labels:#?}");
    assert!(offers("isPost"), "{labels:#?}");
}

#[tokio::test]
async fn hover_and_definition_reach_the_preferences_method() {
    let (backend, dir) = store(&[(CONTROLLER_PATH, CONTROLLER)]).await;
    let uri = uri_for(&dir, CONTROLLER_PATH);
    let at = position_in(CONTROLLER, "isPost", 2);

    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap_or_default();
    assert!(hover.contains("function isPost(): bool"), "{hover}");
    assert!(hover.contains("Http"), "{hover}");

    let response = backend
        .goto_definition(DefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position: at,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    let location = match response {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => location,
        Some(DefinitionResponse::Definition(Definition::LocationList(locations))) => {
            locations[0].clone()
        }
        other => panic!("unexpected {other:?}"),
    };
    let path = location.uri.to_file_path().unwrap();
    assert!(path.ends_with(HTTP_PATH), "{path:?}");
}

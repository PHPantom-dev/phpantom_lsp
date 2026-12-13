//! Magento's `di.xml`: the class a preference names for an interface, what
//! a virtual type is, the admin area's result classes, and the constructor
//! arguments a type is given.

use crate::common::{
    completion_response, edits_for_uri, hover_text_at, initialize_with_options, message_text,
    open_document, rename, response_labels,
};
use crate::navigation_helpers::{position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/",
        "Magento\\Backend\\": "lib/Magento/Backend/"
    } }
}"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";
const ADMIN_DI_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <preference for="Acme\Shop\Api\CartRepositoryInterface" type="Acme\Shop\Model\CartRepository"/>
    <virtualType name="Acme\Shop\Model\Logger" type="Acme\Shop\Model\BaseLogger">
        <arguments>
            <argument name="name" xsi:type="string">acme</argument>
            <argument name="colour" xsi:type="string">blue</argument>
        </arguments>
    </virtualType>
    <virtualType name="acmeAuditLogger" type="Acme\Shop\Model\Logger"/>
    <type name="Acme\Shop\Model\CartRepository">
        <arguments>
            <argument name="logger" xsi:type="object">acmeAuditLogger</argument>
            <argument name="handlers" xsi:type="array">
                <item name="main" xsi:type="object">Acme\Shop\Model\Missing</item>
                <item name="audit" xsi:type="object">Acme\Shop\Model\Logger</item>
            </argument>
        </arguments>
    </type>
    <type name="Acme\Shop\Api\CartRepositoryInterface">
        <arguments>
            <argument name="anything" xsi:type="string">x</argument>
        </arguments>
    </type>
</config>
"#;

const ADMIN_DI: &str = r#"<?xml version="1.0"?>
<config>
    <preference for="Acme\Shop\Api\CartRepositoryInterface" type="Acme\Shop\Model\AdminCartRepository"/>
</config>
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
    (ADMIN_DI_PATH, ADMIN_DI),
    (
        "app/code/Acme/Shop/Api/CartRepositoryInterface.php",
        "<?php\nnamespace Acme\\Shop\\Api;\ninterface CartRepositoryInterface {\n    public function save(): void;\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/CartRepository.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass CartRepository implements \\Acme\\Shop\\Api\\CartRepositoryInterface {\n    public function __construct(\n        BaseLogger $logger,\n        array $handlers = []\n    ) {}\n    public function save(): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Model/AdminCartRepository.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass AdminCartRepository extends CartRepository {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/BaseLogger.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nclass BaseLogger {\n    public function __construct(string $name, array $handlers = []) {}\n    public function info(string $message): void {}\n}\n",
    ),
    (
        "lib/Magento/Framework/ObjectManagerInterface.php",
        "<?php\nnamespace Magento\\Framework;\ninterface ObjectManagerInterface {\n    /**\n     * @param string $type\n     * @param array $arguments\n     * @return mixed\n     */\n    public function create($type, array $arguments = []);\n    /**\n     * @param string $type\n     * @return mixed\n     */\n    public function get($type);\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/ResultInterface.php",
        "<?php\nnamespace Magento\\Framework\\Controller;\ninterface ResultInterface {}\n",
    ),
    (
        "lib/Magento/Framework/Controller/Result/Redirect.php",
        "<?php\nnamespace Magento\\Framework\\Controller\\Result;\nclass Redirect implements \\Magento\\Framework\\Controller\\ResultInterface {\n    /** @return $this */\n    public function setPath($path) { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Framework/Controller/Result/Forward.php",
        "<?php\nnamespace Magento\\Framework\\Controller\\Result;\nclass Forward implements \\Magento\\Framework\\Controller\\ResultInterface {}\n",
    ),
    (
        "lib/Magento/Framework/Controller/Result/RedirectFactory.php",
        "<?php\nnamespace Magento\\Framework\\Controller\\Result;\nclass RedirectFactory {\n    /** @return Redirect */\n    public function create(array $data = []) {}\n}\n",
    ),
    (
        "lib/Magento/Framework/View/Result/Page.php",
        "<?php\nnamespace Magento\\Framework\\View\\Result;\nclass Page implements \\Magento\\Framework\\Controller\\ResultInterface {}\n",
    ),
    (
        "lib/Magento/Framework/Controller/ResultFactory.php",
        "<?php\nnamespace Magento\\Framework\\Controller;\nclass ResultFactory {\n    const TYPE_REDIRECT = 'redirect';\n    const TYPE_FORWARD  = 'forward';\n    const TYPE_PAGE     = 'page';\n    /**\n     * @param string $type\n     * @param array $arguments\n     * @return ResultInterface\n     */\n    public function create($type, array $arguments = []) {}\n}\n",
    ),
    (
        "lib/Magento/Framework/App/Action/AbstractAction.php",
        "<?php\nnamespace Magento\\Framework\\App\\Action;\nabstract class AbstractAction {\n    /** @var \\Magento\\Framework\\Controller\\Result\\RedirectFactory */\n    protected $resultRedirectFactory;\n    /** @var \\Magento\\Framework\\Controller\\ResultFactory */\n    protected $resultFactory;\n}\n",
    ),
    (
        "lib/Magento/Backend/App/AbstractAction.php",
        "<?php\nnamespace Magento\\Backend\\App;\nabstract class AbstractAction extends \\Magento\\Framework\\App\\Action\\AbstractAction {}\n",
    ),
    (
        "lib/Magento/Backend/Model/View/Result/Page.php",
        "<?php\nnamespace Magento\\Backend\\Model\\View\\Result;\nclass Page extends \\Magento\\Framework\\View\\Result\\Page {\n    /** @return $this */\n    public function setActiveMenu($itemId) { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Backend/Model/View/Result/Redirect.php",
        "<?php\nnamespace Magento\\Backend\\Model\\View\\Result;\nclass Redirect extends \\Magento\\Framework\\Controller\\Result\\Redirect {\n    /** @return $this */\n    public function setRefererOrBaseUrl() { return $this; }\n}\n",
    ),
    (
        "lib/Magento/Backend/Model/View/Result/Forward.php",
        "<?php\nnamespace Magento\\Backend\\Model\\View\\Result;\nclass Forward extends \\Magento\\Framework\\Controller\\Result\\Forward {}\n",
    ),
    (
        "lib/Magento/Backend/Model/View/Result/RedirectFactory.php",
        "<?php\nnamespace Magento\\Backend\\Model\\View\\Result;\nclass RedirectFactory extends \\Magento\\Framework\\Controller\\Result\\RedirectFactory {\n    /** @return Redirect */\n    public function create(array $data = []) {}\n}\n",
    ),
];

const REPOSITORY_PATH: &str = "app/code/Acme/Shop/Model/CartRepository.php";
const BASE_LOGGER_PATH: &str = "app/code/Acme/Shop/Model/BaseLogger.php";

/// The source [`FILES`] gives `path`.
fn file_of(path: &str) -> &'static str {
    FILES
        .iter()
        .find(|(file, _)| *file == path)
        .map(|(_, source)| *source)
        .unwrap()
}

/// A store holding the module and the framework, with `open` also written
/// and open.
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
        let language = if path.ends_with(".xml") { "xml" } else { "php" };
        open_document(&backend, &uri_for(&dir, path), language, source).await;
    }
    (backend, dir)
}

fn php_diagnostics(backend: &Backend, uri: &Uri, content: &str) -> Vec<String> {
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut out);
    out.iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

fn definition_locations(response: Option<DefinitionResponse>) -> Vec<Location> {
    match response {
        None => Vec::new(),
        Some(DefinitionResponse::Definition(Definition::Location(location))) => vec![location],
        Some(DefinitionResponse::Definition(Definition::LocationList(locations))) => locations,
        Some(other) => panic!("unexpected {other:?}"),
    }
}

async fn definition(backend: &Backend, uri: Uri, position: Position) -> Vec<Location> {
    definition_locations(
        backend
            .goto_definition(DefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap(),
    )
}

async fn implementations(backend: &Backend, uri: Uri, position: Position) -> Vec<Location> {
    let response = backend
        .goto_implementation(ImplementationParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    match response {
        None => Vec::new(),
        Some(ImplementationResponse::Definition(Definition::Location(location))) => vec![location],
        Some(ImplementationResponse::Definition(Definition::LocationList(locations))) => locations,
        Some(ImplementationResponse::DefinitionLinkList(_)) => panic!("unexpected location links"),
    }
}

/// The file each location is in, relative to `dir`, with `/` separators.
fn files(dir: &tempfile::TempDir, locations: &[Location]) -> Vec<String> {
    let root = dunce::canonicalize(dir.path()).unwrap();
    locations
        .iter()
        .map(|location| {
            let path = location.uri.to_file_path().unwrap();
            let path = dunce::canonicalize(&path).unwrap_or(path.to_path_buf());
            path.strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

const CONSUMER: &str = r#"<?php
namespace Acme\Shop\Model;

use Acme\Shop\Api\CartRepositoryInterface;
use Magento\Framework\ObjectManagerInterface;

final class Checkout {
    public function run(ObjectManagerInterface $om, CartRepositoryInterface $carts): void {
        $om->get(Logger::class)->info('x');
        $om->create('Acme\Shop\Model\Logger')->info('x');
        $om->get('acmeAuditLogger')->info('x');
        $om->get(Logger::class)->warning('x');
        new Logger();
    }
}
"#;

#[tokio::test]
async fn the_object_manager_builds_the_class_a_virtual_type_is_of() {
    let (backend, dir) = store(&[(CONSUMER_PATH, CONSUMER)]).await;
    let uri = uri_for(&dir, CONSUMER_PATH);

    assert_eq!(
        php_diagnostics(&backend, &uri, CONSUMER),
        vec![
            "Class Acme\\Shop\\Model\\Logger not found".to_string(),
            "Method Acme\\Shop\\Model\\BaseLogger::warning() not found".to_string(),
        ]
    );
}

#[tokio::test]
async fn a_virtual_type_goes_to_its_declaration() {
    let (backend, dir) = store(&[(CONSUMER_PATH, CONSUMER), (DI_PATH, DI)]).await;

    let from_php = definition(
        &backend,
        uri_for(&dir, CONSUMER_PATH),
        position_in(CONSUMER, "Logger::class", 2),
    )
    .await;
    assert_eq!(files(&dir, &from_php), vec![DI_PATH.to_string()]);
    assert_eq!(
        from_php[0].range.start,
        position_in(DI, "Acme\\Shop\\Model\\Logger\" type", 0)
    );

    let from_xml = definition(
        &backend,
        uri_for(&dir, DI_PATH),
        position_in(DI, ">acmeAuditLogger<", 3),
    )
    .await;
    assert_eq!(files(&dir, &from_xml), vec![DI_PATH.to_string()]);
    assert_eq!(
        from_xml[0].range.start,
        position_in(DI, "acmeAuditLogger\" type", 0)
    );
}

#[tokio::test]
async fn an_interface_leads_to_its_preferences_the_area_own_first() {
    let frontend = "app/code/Acme/Shop/Controller/Cart/Save.php";
    let admin = "app/code/Acme/Shop/Controller/Adminhtml/Cart/Save.php";
    let source = |namespace: &str| {
        format!(
            "<?php\nnamespace {namespace};\nclass Save {{\n    public function __construct(\\Acme\\Shop\\Api\\CartRepositoryInterface $carts) {{}}\n}}\n"
        )
    };
    let frontend_source = source("Acme\\Shop\\Controller\\Cart");
    let admin_source = source("Acme\\Shop\\Controller\\Adminhtml\\Cart");
    let (backend, dir) = store(&[(frontend, &frontend_source), (admin, &admin_source)]).await;

    let at = position_in(&frontend_source, "CartRepositoryInterface $carts", 3);
    let from_frontend = implementations(&backend, uri_for(&dir, frontend), at).await;
    assert_eq!(
        files(&dir, &from_frontend),
        vec![
            "app/code/Acme/Shop/Model/CartRepository.php".to_string(),
            "app/code/Acme/Shop/Model/AdminCartRepository.php".to_string(),
        ]
    );

    let at = position_in(&admin_source, "CartRepositoryInterface $carts", 3);
    let from_admin = implementations(&backend, uri_for(&dir, admin), at).await;
    assert_eq!(
        files(&dir, &from_admin),
        vec![
            "app/code/Acme/Shop/Model/AdminCartRepository.php".to_string(),
            "app/code/Acme/Shop/Model/CartRepository.php".to_string(),
        ]
    );
}

#[tokio::test]
async fn hover_on_an_interface_says_which_class_runs() {
    let (backend, dir) = store(&[(CONSUMER_PATH, CONSUMER)]).await;
    let at = position_in(CONSUMER, "CartRepositoryInterface $carts", 3);
    let hover = hover_text_at(
        &backend,
        &uri_for(&dir, CONSUMER_PATH),
        at.line,
        at.character,
    )
    .await
    .unwrap();

    assert!(
        hover.contains("Magento runs `\\Acme\\Shop\\Model\\CartRepository`"),
        "{hover}"
    );
    assert!(
        hover.contains(
            "In the `adminhtml` area, Magento runs `\\Acme\\Shop\\Model\\AdminCartRepository`"
        ),
        "{hover}"
    );
}

#[tokio::test]
async fn an_admin_action_gets_the_backend_results() {
    let admin_path = "app/code/Acme/Shop/Controller/Adminhtml/Cart/Index.php";
    let admin = r#"<?php
namespace Acme\Shop\Controller\Adminhtml\Cart;

use Magento\Framework\Controller\ResultFactory;

class Index extends \Magento\Backend\App\AbstractAction {
    public function execute() {
        $this->resultFactory->create(ResultFactory::TYPE_PAGE)->setActiveMenu('Acme_Shop::carts');
        $this->resultRedirectFactory->create()->setRefererOrBaseUrl();
        $this->resultFactory->create(ResultFactory::TYPE_REDIRECT)->setRefererOrBaseUrl();
    }
}
"#;
    let frontend_path = "app/code/Acme/Shop/Controller/Cart/Index.php";
    let frontend = r#"<?php
namespace Acme\Shop\Controller\Cart;

use Magento\Framework\Controller\ResultFactory;

class Index extends \Magento\Framework\App\Action\AbstractAction {
    public function execute() {
        $this->resultFactory->create(ResultFactory::TYPE_PAGE)->setActiveMenu('Acme_Shop::carts');
        $this->resultRedirectFactory->create()->setPath('acme');
    }
}
"#;
    let (backend, dir) = store(&[(admin_path, admin), (frontend_path, frontend)]).await;
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);

    assert_eq!(
        php_diagnostics(&backend, &uri_for(&dir, admin_path), admin),
        Vec::<String>::new()
    );
    assert_eq!(
        php_diagnostics(&backend, &uri_for(&dir, frontend_path), frontend),
        vec![
            "Method Magento\\Framework\\View\\Result\\Page::setActiveMenu() not found, but subtype Magento\\Backend\\Model\\View\\Result\\Page declares it".to_string()
        ]
    );
}

#[tokio::test]
async fn an_admin_action_result_factory_still_goes_to_its_declaration() {
    let admin_path = "app/code/Acme/Shop/Controller/Adminhtml/Cart/Index.php";
    let admin = "<?php\nnamespace Acme\\Shop\\Controller\\Adminhtml\\Cart;\nclass Index extends \\Magento\\Backend\\App\\AbstractAction {\n    public function execute() {\n        return $this->resultFactory;\n    }\n}\n";
    let (backend, dir) = store(&[(admin_path, admin)]).await;

    let found = definition(
        &backend,
        uri_for(&dir, admin_path),
        position_in(admin, "resultFactory;", 3),
    )
    .await;
    assert_eq!(
        files(&dir, &found),
        vec!["lib/Magento/Framework/App/Action/AbstractAction.php".to_string()]
    );

    let at = position_in(admin, "resultFactory;", 3);
    let hover = hover_text_at(&backend, &uri_for(&dir, admin_path), at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("ResultFactory"), "{hover}");
    assert!(!hover.contains("TResultFactory"), "{hover}");
}

#[tokio::test]
async fn an_argument_goes_to_the_constructor_parameter_it_fills() {
    let (backend, dir) = store(&[
        (DI_PATH, DI),
        (REPOSITORY_PATH, file_of(REPOSITORY_PATH)),
        (BASE_LOGGER_PATH, file_of(BASE_LOGGER_PATH)),
    ])
    .await;

    let parameter = definition(
        &backend,
        uri_for(&dir, DI_PATH),
        position_in(DI, "\"logger\"", 2),
    )
    .await;
    assert_eq!(
        files(&dir, &parameter),
        vec!["app/code/Acme/Shop/Model/CartRepository.php".to_string()]
    );
    assert_eq!(parameter[0].range.start.line, 4);

    // A virtual type's argument fills the constructor of its class.
    let through_virtual = definition(
        &backend,
        uri_for(&dir, DI_PATH),
        position_in(DI, "\"name\" xsi", 2),
    )
    .await;
    assert_eq!(
        files(&dir, &through_virtual),
        vec!["app/code/Acme/Shop/Model/BaseLogger.php".to_string()]
    );
}

#[tokio::test]
async fn a_constructor_parameter_is_referenced_by_its_arguments() {
    let (backend, dir) = store(&[(DI_PATH, DI)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, DI_PATH),
        position_in(DI, "\"logger\"", 2),
    )
    .await;

    let repository = uri_for(&dir, "app/code/Acme/Shop/Model/CartRepository.php");
    assert!(found.contains(&(repository, 4)), "{found:?}");
    assert!(
        found.contains(&(
            uri_for(&dir, DI_PATH),
            position_in(DI, "\"logger\"", 0).line
        )),
        "{found:?}"
    );
}

#[tokio::test]
async fn renaming_a_constructor_parameter_renames_its_arguments() {
    let repository = file_of(REPOSITORY_PATH);
    let (backend, dir) = store(&[(DI_PATH, DI), (REPOSITORY_PATH, repository)]).await;
    let repository_uri = uri_for(&dir, REPOSITORY_PATH);
    let at = position_in(repository, "$logger", 1);

    let found = references_at(&backend, &repository_uri, at).await;
    let argument_line = position_in(DI, "\"logger\"", 0).line;
    assert!(
        found.contains(&(uri_for(&dir, DI_PATH), argument_line)),
        "{found:?}"
    );

    let edit = rename(&backend, &repository_uri, at.line, at.character, "$log")
        .await
        .expect("a rename");
    let xml_edits = edits_for_uri(&edit, &uri_for(&dir, DI_PATH));
    assert_eq!(xml_edits.len(), 1, "{xml_edits:?}");
    assert_eq!(xml_edits[0].new_text, "log");
    assert_eq!(xml_edits[0].range.start, position_in(DI, "\"logger\"", 1));
}

#[tokio::test]
async fn argument_names_classes_and_virtual_types_complete() {
    let typing = DI.replace(
        "<argument name=\"logger\" xsi:type=\"object\">acmeAuditLogger</argument>",
        "<argument name=\"h\" xsi:type=\"object\">acme</argument>",
    );
    let (backend, dir) = store(&[(DI_PATH, &typing)]).await;
    let uri = uri_for(&dir, DI_PATH);

    let at = position_in(&typing, "\"h\"", 2);
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["handlers".to_string()]);

    let at = position_in(&typing, "\"object\">acme<", 13);
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    // The virtual types, and the classes, an object value may name.
    for expected in [
        "Acme\\Shop\\Model\\Logger",
        "acmeAuditLogger",
        "Acme\\Shop\\Model\\BaseLogger",
    ] {
        assert!(labels.iter().any(|label| label == expected), "{labels:?}");
    }
}

#[tokio::test]
async fn arguments_the_constructor_does_not_take_and_unknown_objects_are_reported() {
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
                position_in(DI, "\"colour\"", 0).line,
                "Unknown argument 'colour' for the constructor of Acme\\Shop\\Model\\BaseLogger"
                    .to_string()
            ),
            (
                position_in(DI, "Acme\\Shop\\Model\\Missing", 0).line,
                "Class or virtual type Acme\\Shop\\Model\\Missing not found".to_string()
            ),
        ]
    );
}

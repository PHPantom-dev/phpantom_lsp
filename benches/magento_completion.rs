use criterion::{Criterion, criterion_group, criterion_main};
use phpantom_lsp::Backend;
use std::fmt::Write as _;
use std::fs;
use std::hint::black_box;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// Modules under `app/code`, each with `ENTITIES` entities behind a service
/// contract (data interface, model, resource model, collection, repository,
/// with a table in `db_schema.xml` and an extension attribute), `ACTIONS`
/// frontend actions under one route, `FIELDS` configuration fields with
/// defaults, `EVENTS` events with an observer each, `ACL` ACL resources,
/// and a layout with `BLOCKS` blocks and their templates. Each module's
/// `di.xml` prefers its implementations, declares a virtual type, and
/// plugs into the module before it.
const MODULES: usize = 40;
const ENTITIES: usize = 3;
const ACTIONS: usize = 5;
const FIELDS: usize = 10;
const EVENTS: usize = 5;
const ACL: usize = 5;
const BLOCKS: usize = 5;

/// The root `composer.json` of a Magento checkout, which maps the framework
/// to `lib/internal` and every module to `app/code`.
const COMPOSER: &str = r#"{
    "autoload": {
        "psr-0": { "": ["app/code/", "generated/code/"] },
        "psr-4": { "Magento\\Framework\\": "lib/internal/Magento/Framework/" }
    }
}"#;

/// Just enough of the framework, where a Magento checkout keeps it, for the
/// type engine to tell a model, a resource model, a collection, a block, the
/// event manager, and the configuration reader from any other receiver.
const STUBS: &[(&str, &str)] = &[
    (
        "lib/internal/Magento/Framework/DataObject.php",
        "<?php\nnamespace Magento\\Framework;\nclass DataObject {\n    public function getData($key = '', $index = null) {}\n    /** @return $this */\n    public function setData($key, $value = null) { return $this; }\n    public function __call($method, $args) {}\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Model/AbstractModel.php",
        "<?php\nnamespace Magento\\Framework\\Model;\nabstract class AbstractModel extends \\Magento\\Framework\\DataObject {\n    protected function _init($resourceModel) {}\n    public function getId() {}\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Model/ResourceModel/Db/AbstractDb.php",
        "<?php\nnamespace Magento\\Framework\\Model\\ResourceModel\\Db;\nabstract class AbstractDb {\n    protected function _init($mainTable, $idFieldName) {}\n    /** @return $this */\n    public function load(\\Magento\\Framework\\Model\\AbstractModel $object, $value, $field = null) { return $this; }\n    /** @return $this */\n    public function save(\\Magento\\Framework\\Model\\AbstractModel $object) { return $this; }\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Model/ResourceModel/Db/Collection/AbstractCollection.php",
        "<?php\nnamespace Magento\\Framework\\Model\\ResourceModel\\Db\\Collection;\nabstract class AbstractCollection implements \\IteratorAggregate {\n    protected function _init($model, $resourceModel) {}\n    /** @return $this */\n    public function addFieldToFilter($field, $condition = null) { return $this; }\n    public function getIterator(): \\Traversable { return new \\ArrayIterator([]); }\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Api/ExtensibleDataInterface.php",
        "<?php\nnamespace Magento\\Framework\\Api;\ninterface ExtensibleDataInterface {\n    const EXTENSION_ATTRIBUTES_KEY = 'extension_attributes';\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Event/ManagerInterface.php",
        "<?php\nnamespace Magento\\Framework\\Event;\ninterface ManagerInterface {\n    public function dispatch($eventName, array $data = []);\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Event/ObserverInterface.php",
        "<?php\nnamespace Magento\\Framework\\Event;\ninterface ObserverInterface {\n    public function execute(Observer $observer);\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Event/Observer.php",
        "<?php\nnamespace Magento\\Framework\\Event;\nclass Observer extends \\Magento\\Framework\\DataObject {\n    public function getEvent() {}\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/App/Config/ScopeConfigInterface.php",
        "<?php\nnamespace Magento\\Framework\\App\\Config;\ninterface ScopeConfigInterface {\n    public function getValue($path, $scopeType = 'default', $scopeCode = null);\n    public function isSetFlag($path, $scopeType = 'default', $scopeCode = null);\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/App/Action/HttpGetActionInterface.php",
        "<?php\nnamespace Magento\\Framework\\App\\Action;\ninterface HttpGetActionInterface {\n    public function execute();\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/View/Element/Template.php",
        "<?php\nnamespace Magento\\Framework\\View\\Element;\nclass Template extends \\Magento\\Framework\\DataObject {\n    /** @return $this */\n    public function setTemplate($template) { return $this; }\n    public function getUrl($route = '', $params = []) {}\n}\n",
    ),
    (
        "lib/internal/Magento/Framework/Component/ComponentRegistrar.php",
        "<?php\nnamespace Magento\\Framework\\Component;\nclass ComponentRegistrar {\n    const MODULE = 'module';\n    const THEME = 'theme';\n    public static function register($type, $componentName, $path) {}\n}\n",
    ),
];

const CONSUMER_PATH: &str = "app/code/Acme/Shop/Model/Consumer.php";

const CONSUMER_PHP: &str = r#"<?php
namespace Acme\Shop\Model;

use Acme\Mod1\Api\Entity0RepositoryInterface;
use Acme\Mod1\Model\Entity0;
use Acme\Mod1\Model\ResourceModel\Entity0\Collection;
use Magento\Framework\App\Config\ScopeConfigInterface;
use Magento\Framework\Event\ManagerInterface;

final class Consumer
{
    public function __construct(
        private Entity0RepositoryInterface $repository,
        private Collection $collection,
        private ManagerInterface $events,
        private ScopeConfigInterface $config,
    ) {}

    public function run(Entity0 $model): void
    {
        $this->repository->getById(1)->getS;
        $model->setData('status', 'open')->getS;
        $this->collection->addFieldToFilter('status', 'open')->addO;
        $this->events->dispatch('mod1_');
        $this->config->getValue('mod1/');
    }
}
"#;

const TEMPLATE_PATH: &str = "app/code/Acme/Shop/view/frontend/templates/consumer.phtml";

const TEMPLATE_PHP: &str = r#"<?php
/** @var $block \Acme\Mod1\Block\Block0 */
?>
<p><?= $block->getT ?></p>
"#;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .thread_stack_size(phpantom_lsp::PARSE_WORKER_STACK_SIZE)
        .build()
        .unwrap()
}

/// The XML namespace and schema Magento's own files declare, so the files
/// read like the real ones.
fn xml_root(element: &str, schema: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<{element} xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"urn:magento:{schema}\">\n"
    )
}

/// The files of a store with many modules under `app/code`.
fn generate_store() -> Vec<(String, String)> {
    let mut files = Vec::new();

    for m in 0..MODULES {
        let module = format!("Acme_Mod{m}");
        let ns = format!("Acme\\Mod{m}");
        let dir = format!("app/code/Acme/Mod{m}");

        files.push((
            format!("{dir}/registration.php"),
            format!(
                "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, '{module}', __DIR__);\n"
            ),
        ));

        let mut module_xml = xml_root("config", "framework:Module/etc/module.xsd");
        let _ = writeln!(module_xml, "    <module name=\"{module}\">");
        if m > 0 {
            let _ = writeln!(
                module_xml,
                "        <sequence><module name=\"Acme_Mod{}\"/></sequence>",
                m - 1
            );
        }
        module_xml.push_str("    </module>\n</config>\n");
        files.push((format!("{dir}/etc/module.xml"), module_xml));

        let mut di = xml_root("config", "framework:ObjectManager/etc/config.xsd");
        let mut extension_attributes =
            xml_root("config", "framework:Api/etc/extension_attributes.xsd");
        let mut schema = xml_root(
            "schema",
            "framework:Setup/Declaration/Schema/etc/schema.xsd",
        );

        for e in 0..ENTITIES {
            let entity = format!("Entity{e}");
            let table = format!("acme_mod{m}_entity{e}");

            files.push((
                format!("{dir}/Api/Data/{entity}Interface.php"),
                format!(
                    "<?php\nnamespace {ns}\\Api\\Data;\n\ninterface {entity}Interface extends \\Magento\\Framework\\Api\\ExtensibleDataInterface\n{{\n    public function getId();\n    public function getStatus(): string;\n    /** @return $this */\n    public function setStatus(string $status): self;\n}}\n"
                ),
            ));
            files.push((
                format!("{dir}/Api/{entity}RepositoryInterface.php"),
                format!(
                    "<?php\nnamespace {ns}\\Api;\n\nuse {ns}\\Api\\Data\\{entity}Interface;\n\ninterface {entity}RepositoryInterface\n{{\n    public function getById(int $id): {entity}Interface;\n    public function save({entity}Interface $entity): {entity}Interface;\n}}\n"
                ),
            ));
            files.push((
                format!("{dir}/Model/{entity}.php"),
                format!(
                    "<?php\nnamespace {ns}\\Model;\n\nuse {ns}\\Api\\Data\\{entity}Interface;\n\nclass {entity} extends \\Magento\\Framework\\Model\\AbstractModel implements {entity}Interface\n{{\n    protected function _construct(): void\n    {{\n        $this->_init(ResourceModel\\{entity}::class);\n    }}\n\n    public function getStatus(): string\n    {{\n        return (string) $this->getData('status');\n    }}\n\n    public function setStatus(string $status): {entity}Interface\n    {{\n        return $this->setData('status', $status);\n    }}\n}}\n"
                ),
            ));
            files.push((
                format!("{dir}/Model/ResourceModel/{entity}.php"),
                format!(
                    "<?php\nnamespace {ns}\\Model\\ResourceModel;\n\nclass {entity} extends \\Magento\\Framework\\Model\\ResourceModel\\Db\\AbstractDb\n{{\n    protected function _construct(): void\n    {{\n        $this->_init('{table}', 'entity_id');\n    }}\n}}\n"
                ),
            ));
            files.push((
                format!("{dir}/Model/ResourceModel/{entity}/Collection.php"),
                format!(
                    "<?php\nnamespace {ns}\\Model\\ResourceModel\\{entity};\n\nclass Collection extends \\Magento\\Framework\\Model\\ResourceModel\\Db\\Collection\\AbstractCollection\n{{\n    protected function _construct(): void\n    {{\n        $this->_init(\\{ns}\\Model\\{entity}::class, \\{ns}\\Model\\ResourceModel\\{entity}::class);\n    }}\n\n    /** @return $this */\n    public function addOpenFilter(): self\n    {{\n        return $this->addFieldToFilter('status', 'open');\n    }}\n}}\n"
                ),
            ));
            files.push((
                format!("{dir}/Model/{entity}Repository.php"),
                format!(
                    "<?php\nnamespace {ns}\\Model;\n\nuse {ns}\\Api\\{entity}RepositoryInterface;\nuse {ns}\\Api\\Data\\{entity}Interface;\n\nclass {entity}Repository implements {entity}RepositoryInterface\n{{\n    public function __construct(\n        private {entity}Factory $factory,\n        private ResourceModel\\{entity} $resource,\n    ) {{}}\n\n    public function getById(int $id): {entity}Interface\n    {{\n        $entity = $this->factory->create();\n        $this->resource->load($entity, $id);\n        return $entity;\n    }}\n\n    public function save({entity}Interface $entity): {entity}Interface\n    {{\n        return $entity;\n    }}\n}}\n"
                ),
            ));

            let _ = writeln!(
                di,
                "    <preference for=\"{ns}\\Api\\{entity}RepositoryInterface\" type=\"{ns}\\Model\\{entity}Repository\"/>\n    <preference for=\"{ns}\\Api\\Data\\{entity}Interface\" type=\"{ns}\\Model\\{entity}\"/>"
            );
            let _ = writeln!(
                extension_attributes,
                "    <extension_attributes for=\"{ns}\\Api\\Data\\{entity}Interface\">\n        <attribute code=\"note\" type=\"string\"/>\n    </extension_attributes>"
            );
            let _ = writeln!(
                schema,
                "    <table name=\"{table}\" resource=\"default\" engine=\"innodb\">\n        <column xsi:type=\"int\" name=\"entity_id\" unsigned=\"true\" nullable=\"false\" identity=\"true\"/>\n        <column xsi:type=\"varchar\" name=\"status\" length=\"32\" nullable=\"false\"/>\n        <constraint xsi:type=\"primary\" referenceId=\"PRIMARY\"><column name=\"entity_id\"/></constraint>\n    </table>"
            );
        }

        let _ = writeln!(
            di,
            "    <virtualType name=\"{ns}\\Model\\Logger\" type=\"Magento\\Framework\\Logger\\Monolog\">\n        <arguments>\n            <argument name=\"name\" xsi:type=\"string\">mod{m}</argument>\n        </arguments>\n    </virtualType>"
        );
        if m > 0 {
            let previous = m - 1;
            let _ = writeln!(
                di,
                "    <type name=\"Acme\\Mod{previous}\\Model\\Entity0Repository\">\n        <plugin name=\"mod{m}_plugin\" type=\"{ns}\\Plugin\\Entity0RepositoryPlugin\"/>\n    </type>"
            );
            files.push((
                format!("{dir}/Plugin/Entity0RepositoryPlugin.php"),
                format!(
                    "<?php\nnamespace {ns}\\Plugin;\n\nuse Acme\\Mod{previous}\\Model\\Entity0Repository;\n\nclass Entity0RepositoryPlugin\n{{\n    public function beforeGetById(Entity0Repository $subject, int $id): array\n    {{\n        return [$id];\n    }}\n}}\n"
                ),
            ));
        }
        di.push_str("</config>\n");
        files.push((format!("{dir}/etc/di.xml"), di));
        extension_attributes.push_str("</config>\n");
        files.push((
            format!("{dir}/etc/extension_attributes.xml"),
            extension_attributes,
        ));
        schema.push_str("</schema>\n");
        files.push((format!("{dir}/etc/db_schema.xml"), schema));

        let mut events = xml_root("config", "framework:Event/etc/events.xsd");
        for e in 0..EVENTS {
            let _ = writeln!(
                events,
                "    <event name=\"mod{m}_event{e}\">\n        <observer name=\"mod{m}_observer{e}\" instance=\"{ns}\\Observer\\Observer{e}\"/>\n    </event>"
            );
            files.push((
                format!("{dir}/Observer/Observer{e}.php"),
                format!(
                    "<?php\nnamespace {ns}\\Observer;\n\nuse Magento\\Framework\\Event\\Observer;\n\nclass Observer{e} implements \\Magento\\Framework\\Event\\ObserverInterface\n{{\n    public function execute(Observer $observer): void\n    {{\n        $observer->getEvent();\n    }}\n}}\n"
                ),
            ));
        }
        events.push_str("</config>\n");
        files.push((format!("{dir}/etc/events.xml"), events));

        let mut acl = xml_root("config", "framework:Acl/etc/acl.xsd");
        acl.push_str("    <acl>\n        <resources>\n            <resource id=\"Magento_Backend::admin\">\n");
        for a in 0..ACL {
            let _ = writeln!(
                acl,
                "                <resource id=\"{module}::resource{a}\" title=\"Resource {a}\"/>"
            );
        }
        acl.push_str("            </resource>\n        </resources>\n    </acl>\n</config>\n");
        files.push((format!("{dir}/etc/acl.xml"), acl));

        let mut system = xml_root("config", "module:Magento_Config:etc/system_file.xsd");
        let _ = writeln!(
            system,
            "    <system>\n        <section id=\"mod{m}\">\n            <group id=\"general\">"
        );
        let mut config = xml_root("config", "module:Magento_Store:etc/config.xsd");
        let _ = writeln!(
            config,
            "    <default>\n        <mod{m}>\n            <general>"
        );
        for f in 0..FIELDS {
            let _ = writeln!(
                system,
                "                <field id=\"field{f}\" type=\"text\">\n                    <label>Field {f}</label>\n                </field>"
            );
            let _ = writeln!(config, "                <field{f}>{f}</field{f}>");
        }
        system.push_str("            </group>\n        </section>\n    </system>\n</config>\n");
        config.push_str("            </general>\n        </mod");
        let _ = writeln!(config, "{m}>\n    </default>\n</config>");
        files.push((format!("{dir}/etc/adminhtml/system.xml"), system));
        files.push((format!("{dir}/etc/config.xml"), config));

        let mut routes = xml_root("config", "framework:App/etc/routes.xsd");
        let _ = writeln!(
            routes,
            "    <router id=\"standard\">\n        <route id=\"mod{m}\" frontName=\"mod{m}\">\n            <module name=\"{module}\"/>\n        </route>\n    </router>\n</config>"
        );
        files.push((format!("{dir}/etc/frontend/routes.xml"), routes));
        for a in 0..ACTIONS {
            files.push((
                format!("{dir}/Controller/Index/Action{a}.php"),
                format!(
                    "<?php\nnamespace {ns}\\Controller\\Index;\n\nclass Action{a} implements \\Magento\\Framework\\App\\Action\\HttpGetActionInterface\n{{\n    public function execute()\n    {{\n        return null;\n    }}\n}}\n"
                ),
            ));
        }

        let mut layout = xml_root("page", "framework:View/Layout/etc/page_configuration.xsd");
        layout.push_str("    <body>\n        <referenceContainer name=\"content\">\n");
        for b in 0..BLOCKS {
            let _ = writeln!(
                layout,
                "            <block class=\"{ns}\\Block\\Block{b}\" name=\"mod{m}.block{b}\" template=\"{module}::block{b}.phtml\"/>"
            );
            files.push((
                format!("{dir}/Block/Block{b}.php"),
                format!(
                    "<?php\nnamespace {ns}\\Block;\n\nclass Block{b} extends \\Magento\\Framework\\View\\Element\\Template\n{{\n    public function getTitle(): string\n    {{\n        return 'Block {b}';\n    }}\n}}\n"
                ),
            ));
            files.push((
                format!("{dir}/view/frontend/templates/block{b}.phtml"),
                format!(
                    "<?php\n/** @var $block \\{ns}\\Block\\Block{b} */\n?>\n<h2><?= $block->getTitle() ?></h2>\n"
                ),
            ));
        }
        layout.push_str("        </referenceContainer>\n    </body>\n</page>\n");
        files.push((
            format!("{dir}/view/frontend/layout/mod{m}_index_index.xml"),
            layout,
        ));
    }

    files.push((
        "app/code/Acme/Shop/registration.php".to_string(),
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n".to_string(),
    ));
    files.push((CONSUMER_PATH.to_string(), CONSUMER_PHP.to_string()));
    files.push((TEMPLATE_PATH.to_string(), TEMPLATE_PHP.to_string()));
    files
}

/// A backend over the generated store written to a temporary directory,
/// initialized the way an editor starts it, with the consumers open.
async fn setup_magento_backend() -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let files = generate_store();
    let all = STUBS
        .iter()
        .copied()
        .chain([
            ("composer.json", COMPOSER),
            (".git/HEAD", "ref: refs/heads/main\n"),
            (".gitignore", "/generated/\n"),
            ("bin/magento", "#!/usr/bin/env php\n<?php\n"),
            (
                "app/etc/di.xml",
                "<?xml version=\"1.0\"?>\n<config xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"urn:magento:framework:ObjectManager/etc/config.xsd\"/>\n",
            ),
        ])
        .chain(
            files
                .iter()
                .map(|(path, content)| (path.as_str(), content.as_str())),
        );
    for (path, content) in all {
        let full = dir.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, content).unwrap();
    }

    let backend = Backend::new_test();
    #[allow(deprecated)] // `root_uri` is what this generation of clients sends
    let params = InitializeParams {
        root_uri: Some(Uri::from_file_path(dir.path()).unwrap()),
        ..Default::default()
    };
    backend.initialize(params).await.unwrap();
    backend.initialized(InitializedParams {}).await;
    // A test backend has no client, so `initialized` leaves out the
    // background index that reads the modules' declarations.
    backend.ensure_workspace_indexed();
    for (path, content) in [(CONSUMER_PATH, CONSUMER_PHP), (TEMPLATE_PATH, TEMPLATE_PHP)] {
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri_for(&dir, path),
                    language_id: "php".to_string().into(),
                    version: 1,
                    text: content.to_string(),
                },
            })
            .await;
    }
    (backend, dir)
}

fn uri_for(dir: &tempfile::TempDir, path: &str) -> Uri {
    Uri::from_file_path(dir.path().join(path)).unwrap()
}

/// Completion params with the cursor just before the last character of
/// `needle`'s first occurrence in `content`.
fn params_at(uri: &Uri, content: &str, needle: &str) -> CompletionParams {
    let offset = content.find(needle).expect("needle should exist") + needle.len() - 1;
    let before = &content[..offset];
    let line = before.matches('\n').count() as u32;
    let character = before.rsplit('\n').next().unwrap().len() as u32;
    CompletionParams {
        text_document_position_params: TextDocumentPositionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            position: Position { line, character },
        },
        work_done_progress_params: WorkDoneProgressParams::default(),
        partial_result_params: PartialResultParams::default(),
        context: Some(CompletionContext {
            trigger_kind: CompletionTriggerKind::Invoked,
            trigger_character: None,
        }),
    }
}

fn labels(response: Option<CompletionResponse>) -> Vec<String> {
    let items = match response {
        Some(CompletionResponse::CompletionItemList(items)) => items,
        Some(CompletionResponse::CompletionList(list)) => list.items,
        None => Vec::new(),
    };
    items.into_iter().map(|item| item.label).collect()
}

fn bench_magento_completion(c: &mut Criterion) {
    let runtime = rt();
    let (backend, dir) = runtime.block_on(setup_magento_backend());
    let consumer = uri_for(&dir, CONSUMER_PATH);
    let template = uri_for(&dir, TEMPLATE_PATH);

    // (benchmark, document, its text, the text ending one character past
    // the cursor, a label the completion must offer)
    let cases = [
        (
            "service_contract_member",
            &consumer,
            CONSUMER_PHP,
            "getById(1)->getS;",
            "getStatus",
        ),
        (
            "model_setter_chain",
            &consumer,
            CONSUMER_PHP,
            "setData('status', 'open')->getS;",
            "getStatus",
        ),
        (
            "collection_chain",
            &consumer,
            CONSUMER_PHP,
            "addFieldToFilter('status', 'open')->addO;",
            "addOpenFilter",
        ),
        (
            "template_block_member",
            &template,
            TEMPLATE_PHP,
            "$block->getT ",
            "getTitle",
        ),
    ];

    let mut group = c.benchmark_group("magento_completion");
    for (name, uri, content, needle, expected) in cases {
        let params = params_at(uri, content, needle);
        let request = || {
            runtime
                .block_on(backend.completion(params.clone()))
                .unwrap()
        };

        let offered = labels(request());
        assert!(
            offered.iter().any(|label| label.starts_with(expected)),
            "{name}: expected {expected} among {offered:?}"
        );

        group.bench_function(name, |b| b.iter(|| black_box(request())));
    }
    group.finish();
}

criterion_group!(benches, bench_magento_completion);
criterion_main!(benches);

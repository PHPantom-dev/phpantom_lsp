//! The services Sylius' ResourceBundle registers for each resource, which
//! no service file names.
use crate::common::{open_document, position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "symfony/framework-bundle": "^7.3", "sylius/sylius": "^2.0" },
    "autoload": { "psr-4": {
        "App\\": "src/",
        "Psr\\Container\\": "stubs/psr-container/",
        "Doctrine\\ORM\\": "stubs/doctrine/",
        "Sylius\\Bundle\\ResourceBundle\\": "stubs/resource-bundle/",
        "Sylius\\Resource\\": "stubs/resource/"
    } }
}"#;

const INSTALLED: &str = r#"{ "packages": [ {
    "name": "shop/catalog-bundle",
    "install-path": "../shop/catalog-bundle",
    "autoload": { "psr-4": { "Shop\\Bundle\\": "src/" } }
} ] }"#;

const STUBS: &[(&str, &str)] = &[
    (
        "stubs/psr-container/ContainerInterface.php",
        "<?php\nnamespace Psr\\Container;\ninterface ContainerInterface {\n    public function get(string $id): mixed;\n}\n",
    ),
    (
        "stubs/doctrine/EntityRepository.php",
        "<?php\nnamespace Doctrine\\ORM;\n/** @template T of object */\nclass EntityRepository {\n    /** @return ?T */\n    public function find(mixed $id): ?object { return null; }\n}\n",
    ),
    (
        "stubs/doctrine/EntityManagerInterface.php",
        "<?php\nnamespace Doctrine\\ORM;\ninterface EntityManagerInterface {\n    public function flush(): void;\n}\n",
    ),
    (
        "stubs/resource-bundle/Doctrine/ORM/EntityRepository.php",
        "<?php\nnamespace Sylius\\Bundle\\ResourceBundle\\Doctrine\\ORM;\nclass EntityRepository extends \\Doctrine\\ORM\\EntityRepository {}\n",
    ),
    (
        "stubs/resource-bundle/Controller/ResourceController.php",
        "<?php\nnamespace Sylius\\Bundle\\ResourceBundle\\Controller;\nclass ResourceController {}\n",
    ),
    (
        "stubs/resource/Factory/FactoryInterface.php",
        "<?php\nnamespace Sylius\\Resource\\Factory;\n/** @template T of object */\ninterface FactoryInterface {\n    /** @return T */\n    public function createNew();\n}\n",
    ),
    (
        "stubs/resource/Factory/Factory.php",
        "<?php\nnamespace Sylius\\Resource\\Factory;\nfinal class Factory implements FactoryInterface {\n    public function createNew() { return new \\stdClass(); }\n}\n",
    ),
];

const CONFIGURATION: &str = r#"<?php
namespace Shop\Bundle\DependencyInjection;

use Shop\Bundle\Model\Book;
use Sylius\Resource\Factory\Factory;
use Symfony\Component\Config\Definition\Builder\TreeBuilder;

final class Configuration
{
    public function getConfigTreeBuilder(): TreeBuilder
    {
        $treeBuilder = new TreeBuilder('shop_catalog');
        $rootNode = $treeBuilder->getRootNode();
        $rootNode
            ->children()
                ->scalarNode('driver')->defaultValue(SyliusResourceBundle::DRIVER_DOCTRINE_ORM)->end()
                ->arrayNode('resources')
                    ->children()
                        ->arrayNode('book')
                            ->children()
                                ->arrayNode('classes')
                                    ->children()
                                        ->scalarNode('model')->defaultValue(Book::class)->end()
                                        ->scalarNode('repository')->cannotBeEmpty()->end()
                                        ->scalarNode('factory')->defaultValue(Factory::class)->end()
                                    ->end()
                                ->end()
                            ->end()
                        ->end()
                    ->end()
                ->end()
            ->end();

        return $treeBuilder;
    }
}
"#;

const EXTENSION: &str = r#"<?php
namespace Shop\Bundle\DependencyInjection;

final class ShopCatalogExtension
{
    public function load(array $configs, $container): void
    {
        $config = $this->processConfiguration(new Configuration(), $configs);
        $this->registerResources('shop', $config['driver'], $config['resources'], $container);
    }
}
"#;

const PACKAGES: &str = "shop_catalog:
    resources:
        book:
            classes:
                model: App\\Entity\\Book
sylius_resource:
    resources:
        app.review:
            classes:
                model: App\\Entity\\Review
";

const CONSUMER: &str = r#"<?php
namespace App;

use Psr\Container\ContainerInterface;

function shelve(ContainerInterface $container): void {
    $book = $container->get('shop.repository.book')->find(1);
    $book;
    $review = $container->get('app.factory.review')->createNew();
    $review;
    $manager = $container->get('shop.manager.book');
    $manager;
}
"#;

async fn sylius_project() -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let files: Vec<(&str, &str)> = STUBS
        .iter()
        .copied()
        .chain([
            ("composer.json", COMPOSER),
            ("vendor/composer/installed.json", INSTALLED),
            (
                "vendor/shop/catalog-bundle/src/ShopCatalogBundle.php",
                "<?php\nnamespace Shop\\Bundle;\nfinal class ShopCatalogBundle {}\n",
            ),
            (
                "vendor/shop/catalog-bundle/src/Model/Book.php",
                "<?php\nnamespace Shop\\Bundle\\Model;\nclass Book {}\n",
            ),
            (
                "vendor/shop/catalog-bundle/src/DependencyInjection/Configuration.php",
                CONFIGURATION,
            ),
            (
                "vendor/shop/catalog-bundle/src/DependencyInjection/ShopCatalogExtension.php",
                EXTENSION,
            ),
            ("config/packages/shop.yaml", PACKAGES),
            (
                "src/Entity/Book.php",
                "<?php\nnamespace App\\Entity;\nclass Book extends \\Shop\\Bundle\\Model\\Book {}\n",
            ),
            (
                "src/Entity/Review.php",
                "<?php\nnamespace App\\Entity;\nclass Review {}\n",
            ),
            ("src/consumer.php", CONSUMER),
        ])
        .collect();
    for (path, content) in &files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, content).unwrap();
    }
    let backend = Backend::new_test();
    crate::common::initialize_with_options(&backend, dir.path(), None).await;
    // The workspace walk reads the configuration in the server; here it is
    // opened, as an edited file is.
    open_document(
        &backend,
        &uri_for(&dir, "config/packages/shop.yaml"),
        "yaml",
        PACKAGES,
    )
    .await;
    open_document(
        &backend,
        &uri_for(&dir, "src/consumer.php"),
        "php",
        CONSUMER,
    )
    .await;
    (backend, dir)
}

async fn hover_at(backend: &Backend, dir: &tempfile::TempDir, needle: &str) -> String {
    let at = position_in(CONSUMER, needle, 2);
    crate::common::hover_text_at(
        backend,
        &uri_for(dir, "src/consumer.php"),
        at.line,
        at.character,
    )
    .await
    .unwrap_or_default()
}

#[tokio::test]
async fn a_resource_repository_and_factory_are_typed_by_its_model() {
    let (backend, dir) = sylius_project().await;

    // The application's configuration overrides the model the bundle
    // declares, and the repository ResourceBundle defaults to finds it.
    let hover = hover_at(&backend, &dir, "$book;").await;
    assert!(
        hover.contains("namespace App\\Entity;") && hover.contains(" = ?Book\n"),
        "{hover}"
    );

    // An application resource is named with its application.
    let hover = hover_at(&backend, &dir, "$review;").await;
    assert!(hover.contains(" = Review\n"), "{hover}");

    let hover = hover_at(&backend, &dir, "$manager;").await;
    assert!(hover.contains("EntityManagerInterface"), "{hover}");
}

#[tokio::test]
async fn a_resource_service_is_declared_at_the_resource() {
    let (backend, dir) = sylius_project().await;
    let consumer = uri_for(&dir, "src/consumer.php");
    let response = backend
        .goto_definition(DefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: consumer.clone(),
                },
                position: position_in(CONSUMER, "get('app.factory.review')", 8),
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = response else {
        panic!("{response:?}");
    };
    // The configuration is open, so it is reported under the URI it was
    // opened with.
    let packages = uri_for(&dir, "config/packages/shop.yaml");
    assert_eq!((&location.uri, location.range.start.line), (&packages, 7));

    // An application service no file names is still declared, and one
    // that no resource gives is not.
    let php = "<?php\nfunction f(\\Psr\\Container\\ContainerInterface $c): void {\n    $c->get('app.repository.review');\n    $c->get('app.repository.missing');\n}\n";
    let check = uri_for(&dir, "src/check.php");
    open_document(&backend, &check, "php", php).await;
    let found = crate::common::slow_diagnostic_messages(
        &backend,
        check.as_str(),
        php,
        "invalid_symfony_service",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("app.repository.missing"), "{found:?}");
}

#[tokio::test]
async fn a_changed_resource_configuration_retypes_its_services() {
    let (backend, dir) = sylius_project().await;
    let packages = uri_for(&dir, "config/packages/shop.yaml");
    let changed = PACKAGES.replace("App\\Entity\\Review", "App\\Entity\\Book");
    backend
        .did_change(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                text_document_identifier: TextDocumentIdentifier { uri: packages },
                version: 2,
            },
            content_changes: vec![
                TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                    TextDocumentContentChangeWholeDocument { text: changed },
                ),
            ],
        })
        .await;
    let hover = hover_at(&backend, &dir, "$review;").await;
    assert!(hover.contains(" = Book\n"), "{hover}");
}

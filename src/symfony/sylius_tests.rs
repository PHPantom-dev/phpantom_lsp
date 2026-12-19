use super::*;

const CONFIGURATION: &str = r#"<?php
namespace Shop\Bundle\DependencyInjection;

use Shop\Model\Book;
use Shop\Model as M;
use Sylius\Bundle\ResourceBundle\SyliusResourceBundle;

final class Configuration
{
    public function getConfigTreeBuilder()
    {
        $treeBuilder = new TreeBuilder('shop_catalog');
        $rootNode = $treeBuilder->getRootNode();
        $rootNode
            ->children()
                ->arrayNode('settings')
                    ->useAttributeAsKey('name')
                    ->variablePrototype()->end()
                ->end()
                ->scalarNode('driver')->defaultValue(SyliusResourceBundle::DRIVER_DOCTRINE_ORM)->end()
            ->end();
        $this->addResourcesSection($rootNode);
        return $treeBuilder;
    }

    private function addResourcesSection($node): void
    {
        $node
            ->children()
                ->arrayNode('resources')
                    ->addDefaultsIfNotSet()
                    ->children()
                        ->arrayNode('book')
                            ->children()
                                ->arrayNode('classes')
                                    ->children()
                                        ->scalarNode('model')->defaultValue(Book::class)->end()
                                        ->scalarNode('repository')->cannotBeEmpty()->end()
                                        ->scalarNode('factory')->defaultValue('Shop\Factory\BookFactory')->end()
                                    ->end()
                                ->end()
                                ->arrayNode('translation')
                                    ->children()
                                        ->arrayNode('classes')
                                            ->children()
                                                ->scalarNode('model')->defaultValue(M\BookTranslation::class)->end()
                                            ->end()
                                        ->end()
                                    ->end()
                                ->end()
                            ->end()
                        ->end()
                        ->arrayNode('shelf')
                            ->useAttributeAsKey('name')
                            ->arrayPrototype()
                                ->children()
                                    ->arrayNode('classes')
                                        ->children()
                                            ->scalarNode('repository')->defaultValue(\Shop\Repository\ShelfRepository::class)->end()
                                            ->scalarNode('model')->defaultValue(static::class)->end()
                                        ->end()
                                    ->end()
                                ->end()
                            ->end()
                        ->end()
                    ->end()
                ->end()
            ->end();
    }
}
"#;

const EXTENSION: &str = "<?php\nfinal class ShopExtension {\n    public function load(array $configs, $container) {\n        $this->registerResources('shop', $config['driver'], $config['resources'], $container);\n    }\n}\n";

fn classes(resource: &Resource) -> Vec<(&str, &str)> {
    resource
        .classes
        .iter()
        .map(|(kind, class)| (kind.as_str(), class.as_str()))
        .collect()
}

#[test]
fn a_configuration_declares_its_resources_defaults() {
    let bundle =
        parse_resource_bundle("file:///Configuration.php", CONFIGURATION, EXTENSION).unwrap();
    assert_eq!(bundle.alias, "shop_catalog");
    assert_eq!(bundle.application, "shop");
    assert_eq!(bundle.driver.as_deref(), Some(DRIVER_DOCTRINE_ORM));
    let names: Vec<&str> = bundle.defaults.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["book", "book_translation", "shelf_*"]);
    assert_eq!(
        classes(&bundle.defaults[0]),
        [
            ("model", "Shop\\Model\\Book"),
            ("factory", "Shop\\Factory\\BookFactory")
        ]
    );
    assert_eq!(
        classes(&bundle.defaults[1]),
        [("model", "Shop\\Model\\BookTranslation")]
    );
    // `static::class` names no class.
    assert_eq!(
        classes(&bundle.defaults[2]),
        [("repository", "Shop\\Repository\\ShelfRepository")]
    );
    // Each resource is declared at its innermost key.
    let book = &bundle.defaults[1];
    assert_eq!(
        &CONFIGURATION[book.start as usize..book.end as usize],
        "translation"
    );
}

#[test]
fn a_bundle_whose_extension_registers_no_resources_declares_none() {
    let extension = "<?php\nfinal class ShopExtension {\n    public function load(array $configs, $container) {}\n}\n";
    assert!(parse_resource_bundle("file:///Configuration.php", CONFIGURATION, extension).is_none());
}

/// A configuration's alias, environment, driver, and each resource's name
/// and classes.
type Summary<'a> = (
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    Vec<(&'a str, Vec<(&'a str, &'a str)>)>,
);

#[test]
fn yaml_configures_resources_by_their_nested_keys() {
    let yaml = "shop_catalog:\n    driver: doctrine/orm\n    resources:\n        book:\n            classes:\n                model: \"App\\\\Entity\\\\Book\"\n            translation:\n                classes: { model: 'App\\Entity\\BookTranslation', form: App\\Form }\n        shelf:\n            - ignored\nwhen@test:\n    shop_catalog:\n        resources:\n            book:\n                classes:\n                    model: App\\Test\\Book\nsylius_resource:\n    resources:\n        app.review:\n            driver: doctrine/mongodb-odm\n            classes:\n                model: App\\Entity\\Review\nframework:\n    secret: x\n";
    let configs = parse_resource_yaml(yaml, None);
    let summary: Vec<Summary<'_>> = configs
        .iter()
        .map(|config| {
            (
                config.alias.as_str(),
                config.env.as_deref(),
                config.driver.as_deref(),
                config
                    .resources
                    .iter()
                    .map(|resource| (resource.name.as_str(), classes(resource)))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "shop_catalog",
                None,
                Some("doctrine/orm"),
                vec![
                    ("book", vec![("model", "App\\Entity\\Book")]),
                    (
                        "book_translation",
                        vec![
                            ("model", "App\\Entity\\BookTranslation"),
                            ("form", "App\\Form")
                        ]
                    ),
                ]
            ),
            (
                "shop_catalog",
                Some("test"),
                None,
                vec![("book", vec![("model", "App\\Test\\Book")])]
            ),
            (
                "sylius_resource",
                None,
                None,
                vec![("app.review", vec![("model", "App\\Entity\\Review")])]
            ),
        ]
    );
    assert_eq!(
        configs[2].resources[0].driver.as_deref(),
        Some("doctrine/mongodb-odm")
    );
    let book = &configs[0].resources[0];
    assert_eq!(&yaml[book.start as usize..book.end as usize], "book");
}

/// What `sources` declare, as `kind key => values`.
fn declared(sources: &[(&str, &ResourceSource)]) -> Vec<String> {
    let declarations = resource_declarations(sources);
    let mut out = Vec::new();
    for (uri, generated) in &declarations.files {
        for generated in generated {
            let values: Vec<String> = generated
                .values
                .iter()
                .map(|value| match value {
                    ContainerValue::Class(class) => class.to_string(),
                    ContainerValue::Specialised(ty) => ty.to_string(),
                    other => format!("{other:?}"),
                })
                .collect();
            out.push(format!(
                "{uri} {:?} {} => {}",
                generated.kind,
                generated.key,
                values.join(" | ")
            ));
        }
    }
    out.sort();
    out
}

#[test]
fn the_resources_give_each_their_services_and_parameters() {
    let bundle = ResourceSource::Bundle(
        parse_resource_bundle("file:///Configuration.php", CONFIGURATION, EXTENSION).unwrap(),
    );
    let bundle_yaml = ResourceSource::Config(parse_resource_yaml(
        "shop_catalog:\n    resources:\n        book:\n            classes:\n                repository: Shop\\Repository\\BookRepository\n        loan:\n            classes:\n                model: '%shop.model.book.class%'\n        shelf:\n            wall:\n                classes:\n                    model: Shop\\Model\\WallShelf\n",
        None,
    ));
    let packages = ResourceSource::Config(parse_resource_yaml(
        "shop_catalog:\n    resources:\n        book:\n            classes:\n                model: App\\Entity\\Book\nsylius_resource:\n    resources:\n        app.review:\n            classes:\n                model: App\\Entity\\Review\n        broken:\n            classes:\n                model: App\\Entity\\Broken\n",
        None,
    ));
    let test_packages = ResourceSource::Config(parse_resource_yaml(
        "shop_catalog:\n    resources:\n        book:\n            classes:\n                model: App\\Test\\Book\n",
        Some("test"),
    ));
    let found = declared(&[
        ("file:///Configuration.php", &bundle),
        ("file:///bundle.yml", &bundle_yaml),
        ("file:///packages/shop.yaml", &packages),
        ("file:///packages/test/shop.yaml", &test_packages),
    ]);
    let mut expected = [
        // Every resource of the bundle, under its application.
        "file:///Configuration.php ContainerParameter shop.model.book_translation.class => Shop\\Model\\BookTranslation",
        "file:///Configuration.php ServiceId shop.manager.book_translation => Doctrine\\ORM\\EntityManagerInterface",
        "file:///Configuration.php ServiceId shop.repository.book_translation => Sylius\\Bundle\\ResourceBundle\\Doctrine\\ORM\\EntityRepository<Shop\\Model\\BookTranslation>",
        // A resource the bundle's YAML adds, whose model is another's.
        "file:///bundle.yml ContainerParameter shop.model.loan.class => App\\Entity\\Book | App\\Test\\Book",
        "file:///bundle.yml ServiceId shop.manager.loan => Doctrine\\ORM\\EntityManagerInterface",
        "file:///bundle.yml ServiceId shop.repository.loan => Sylius\\Bundle\\ResourceBundle\\Doctrine\\ORM\\EntityRepository<App\\Entity\\Book> | Sylius\\Bundle\\ResourceBundle\\Doctrine\\ORM\\EntityRepository<App\\Test\\Book>",
        // The prototype's repository fills in what the YAML leaves out.
        "file:///bundle.yml ContainerParameter shop.model.shelf_wall.class => Shop\\Model\\WallShelf",
        "file:///bundle.yml ContainerParameter shop.repository.shelf_wall.class => Shop\\Repository\\ShelfRepository",
        "file:///bundle.yml ServiceId shop.manager.shelf_wall => Doctrine\\ORM\\EntityManagerInterface",
        "file:///bundle.yml ServiceId shop.repository.shelf_wall => Shop\\Repository\\ShelfRepository<Shop\\Model\\WallShelf>",
        // The application's configuration wins over the bundle's, and an
        // environment's gives its services another model.
        "file:///packages/shop.yaml ContainerParameter app.controller.review.class => Sylius\\Bundle\\ResourceBundle\\Controller\\ResourceController",
        "file:///packages/shop.yaml ContainerParameter app.factory.review.class => Sylius\\Resource\\Factory\\Factory",
        "file:///packages/shop.yaml ContainerParameter app.model.review.class => App\\Entity\\Review",
        "file:///packages/shop.yaml ContainerParameter shop.factory.book.class => Shop\\Factory\\BookFactory",
        "file:///packages/shop.yaml ContainerParameter shop.model.book.class => App\\Entity\\Book | App\\Test\\Book",
        "file:///packages/shop.yaml ContainerParameter shop.repository.book.class => Shop\\Repository\\BookRepository",
        "file:///packages/shop.yaml ServiceId app.controller.review => Sylius\\Bundle\\ResourceBundle\\Controller\\ResourceController",
        "file:///packages/shop.yaml ServiceId app.factory.review => Sylius\\Resource\\Factory\\Factory<App\\Entity\\Review>",
        "file:///packages/shop.yaml ServiceId app.manager.review => Doctrine\\ORM\\EntityManagerInterface",
        "file:///packages/shop.yaml ServiceId app.repository.review => Sylius\\Bundle\\ResourceBundle\\Doctrine\\ORM\\EntityRepository<App\\Entity\\Review>",
        "file:///packages/shop.yaml ServiceId shop.factory.book => Shop\\Factory\\BookFactory<App\\Entity\\Book> | Shop\\Factory\\BookFactory<App\\Test\\Book>",
        "file:///packages/shop.yaml ServiceId shop.manager.book => Doctrine\\ORM\\EntityManagerInterface",
        "file:///packages/shop.yaml ServiceId shop.repository.book => Shop\\Repository\\BookRepository<App\\Entity\\Book> | Shop\\Repository\\BookRepository<App\\Test\\Book>",
    ];
    expected.sort_unstable();
    assert_eq!(found, expected);
}

#[test]
fn a_class_that_cannot_be_known_registers_nothing() {
    let bundle = ResourceSource::Bundle(
        parse_resource_bundle("file:///Configuration.php", CONFIGURATION, EXTENSION).unwrap(),
    );
    let packages = ResourceSource::Config(parse_resource_yaml(
        "shop_catalog:\n    driver: doctrine/mongodb-odm\n    resources:\n        book:\n            classes:\n                repository: '%app.book_repository.class%'\n",
        None,
    ));
    let found = declared(&[
        ("file:///Configuration.php", &bundle),
        ("file:///packages/shop.yaml", &packages),
    ]);
    // No default repository or manager under another driver, and no
    // repository from a parameter that is no resource's model.
    assert!(
        !found
            .iter()
            .any(|line| line.contains(".repository.book ") || line.contains(".manager.")),
        "{found:#?}"
    );
    assert!(
        found
            .iter()
            .any(|line| line.contains("ServiceId shop.factory.book =>")),
        "{found:#?}"
    );
}

#[test]
fn a_package_file_under_an_environment_folder_is_for_that_environment() {
    assert_eq!(
        package_env("file:///p/config/packages/test/shop.yaml"),
        Some("test")
    );
    assert_eq!(package_env("file:///p/config/packages/shop.yaml"), None);
}

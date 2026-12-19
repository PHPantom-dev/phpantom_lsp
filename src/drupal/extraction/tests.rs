use super::callback_spans::has_callback_key;
use super::entity_type_spans::{
    CONFIG_STORAGE, CONTENT_STORAGE, DeclaredEntityType, annotation_entity_type,
};
use super::hook_spans::{MODULE_INVOKERS, THEME_INVOKERS};
use super::render_spans::RENDER_API_KEYS;
use super::*;
use crate::drupal::sites::{
    BaseFieldInclude, BaseFieldName, DeclaredParameter, DefaultTarget, FieldTarget,
    ItemPropertySite, MethodScope, PropertyDefinitionsSite,
};
use crate::names::OwnedResolvedNames;
use crate::symbol_map::{ReceiverClass, StringKeyKind};

/// Every invoking method of the module handler and the theme manager,
/// at the argument it names a hook in, reaches a receiver that offers
/// that class's hooks, whichever other table also has the method.
#[test]
fn every_hook_invoker_reaches_its_drupal_class() {
    for (invokers, class) in [
        (
            &MODULE_INVOKERS[..],
            "Drupal\\Core\\Extension\\ModuleHandlerInterface",
        ),
        (
            &THEME_INVOKERS[..],
            "Drupal\\Core\\Theme\\ThemeManagerInterface",
        ),
    ] {
        for invoker in invokers {
            let (receiver, alter) = hook_invocation(invoker.method, invoker.hook)
                .unwrap_or_else(|| panic!("{}#{} names no receiver", invoker.method, invoker.hook));
            assert_eq!(alter, invoker.alter, "{}#{}", invoker.method, invoker.hook);
            assert!(
                receiver
                    .targets()
                    .contains(&(class, StringKeyKind::DrupalHook)),
                "{}#{}: {receiver:?} has no {class} target",
                invoker.method,
                invoker.hook
            );
        }
    }
}

/// Each method that checks or changes a permission reaches the classes
/// that have it, and no other table claims the method first.
#[test]
fn every_permission_method_reaches_its_drupal_classes() {
    for (method, classes) in [
        (
            "hasPermission",
            &[
                "Drupal\\Core\\Session\\AccountInterface",
                "Drupal\\user\\RoleInterface",
                "Drupal\\Core\\Session\\PermissionCheckerInterface",
                "Drupal\\Core\\Session\\CalculatedPermissionsItemInterface",
            ][..],
        ),
        ("grantPermission", &["Drupal\\user\\RoleInterface"][..]),
        ("revokePermission", &["Drupal\\user\\RoleInterface"][..]),
    ] {
        let (receiver, is_write) = crate::symbol_map::extraction::receiver_method(method, 0)
            .unwrap_or_else(|| panic!("{method} names no permission"));
        assert!(!is_write, "{method}");
        for class in classes {
            assert!(
                receiver
                    .targets()
                    .contains(&(*class, StringKeyKind::DrupalPermission)),
                "{method}: {receiver:?} has no {class} target"
            );
        }
        assert!(hook_invocation(method, 0).is_none(), "{method}");
        assert!(
            crate::drupal::route_parameter_call(method).is_none(),
            "{method}"
        );
    }
}

/// Each method that reads a configuration name reaches the classes that
/// have it, and no other table claims the method first.
#[test]
fn every_config_method_reaches_its_drupal_classes() {
    for (method, classes) in [
        ("get", &["Drupal\\Core\\Config\\ConfigFactoryInterface"][..]),
        (
            "getEditable",
            &["Drupal\\Core\\Config\\ConfigFactoryInterface"][..],
        ),
        (
            "loadMultiple",
            &["Drupal\\Core\\Config\\ConfigFactoryInterface"][..],
        ),
        (
            "config",
            &[
                "Drupal\\Core\\Controller\\ControllerBase",
                "Drupal\\Core\\Form\\FormBase",
            ][..],
        ),
    ] {
        let (receiver, is_write) = crate::symbol_map::extraction::receiver_method(method, 0)
            .unwrap_or_else(|| panic!("{method} names no configuration"));
        assert!(!is_write, "{method}");
        for class in classes {
            assert!(
                receiver
                    .targets()
                    .contains(&(*class, StringKeyKind::DrupalConfigName)),
                "{method}: {receiver:?} has no {class} target"
            );
        }
        assert!(hook_invocation(method, 0).is_none(), "{method}");
        assert!(
            crate::drupal::route_parameter_call(method).is_none(),
            "{method}"
        );
    }
}

/// Each configuration name a static call, a `ConfigTarget`, a
/// `#config_target`, or a config form's editable names reads is a span
/// over its own text, and the names a `loadMultiple()` lists are left
/// for the type engine.
#[test]
fn config_name_spans_cover_each_name() {
    let php = r#"<?php
namespace Drupal\acme\Form;
use Drupal\Core\Form\ConfigTarget;
class SettingsForm {
    protected function getEditableConfigNames(): array {
        $unused = ['not.this'];
        return ['acme.a', 'acme.b'];
    }
    public function run($factory): void {
        \Drupal::config('acme.c');
        new ConfigTarget('acme.d', 'key');
        $form = ['#config_target' => 'acme.e:key', '#title' => 'acme.not'];
        $factory->loadMultiple(['acme.f', 'acme.g']);
    }
}
"#;
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    let found: Vec<&str> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalConfigName,
                key,
                ..
            } => {
                let text = &php[span.start as usize..span.end as usize];
                assert_eq!(key, text);
                Some(text)
            }
            _ => None,
        })
        .collect();
    assert_eq!(found, ["acme.a", "acme.b", "acme.c", "acme.d", "acme.e"]);
    let listed: Vec<&str> = map
        .typed_receiver_sites
        .iter()
        .filter(|site| site.receiver == ReceiverClass::ConfigFactory)
        .map(|site| site.key.as_str())
        .collect();
    assert_eq!(listed, ["acme.f", "acme.g"]);
}

/// A configuration key written beside its object's name is a span over
/// its own text, keyed by both, and one a config object reads is left
/// for the type engine, which knows the object.
#[test]
fn config_key_spans_cover_each_key() {
    let php = r#"<?php
namespace Drupal\acme\Form;
use Drupal\Core\Form\ConfigTarget;
class SettingsForm {
    public function run($config): void {
        $form = ['#config_target' => 'acme.a:notify.email'];
        new ConfigTarget('acme.b', 'one');
        new ConfigTarget('acme.c', ['two', 'three']);
        $config->get('four');
        $config->set('five', 1);
        $config->clear('six');
        $config->other('seven');
    }
}
"#;
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    let found: Vec<(&str, &str)> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalConfigKey,
                key,
                ..
            } => Some((&php[span.start as usize..span.end as usize], key.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        found,
        [
            ("notify.email", "acme.a#notify.email"),
            ("one", "acme.b#one"),
            ("two", "acme.c#two"),
            ("three", "acme.c#three"),
        ]
    );
    let sites: Vec<(&str, ReceiverClass)> = map
        .typed_receiver_sites
        .iter()
        .filter(|site| {
            site.receiver
                .targets()
                .iter()
                .any(|(_, kind)| *kind == StringKeyKind::DrupalConfigKey)
        })
        .map(|site| (site.key.as_str(), site.receiver))
        .collect();
    assert_eq!(
        sites,
        [
            ("four", ReceiverClass::ContainerLookup),
            ("five", ReceiverClass::EditableConfigKeys),
            ("six", ReceiverClass::EditableConfigKeys),
        ]
    );
}

/// The field names a fieldable entity's methods take, recorded for the
/// type engine with the name alone, written positionally or by name;
/// a name built at runtime is none, and so is a dotted service ID or
/// configuration name, which no field is named.
#[test]
fn field_names_are_left_for_the_type_engine() {
    let php = r#"<?php
namespace Drupal\acme;
class Reader {
    public function run($node, string $name): void {
        $node->get('title');
        $node->set('body', 'Example');
        $node->hasField('field_tags');
        $node->getFieldDefinition(name: 'uid');
        $node->get($name);
        $node->get('');
        $node->get('acme.settings');
        $node->set('acme.mode', 'Example');
        $node->other('nid');
    }
}
"#;
    let sites_in = |drupal: bool| -> Vec<(String, bool)> {
        let arena = mago_allocator::LocalArena::new();
        let file_id = mago_database::file::FileId::new(b"test.php");
        let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
        let resolver = mago_names::resolver::NameResolver::new(&arena);
        let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
        let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
            program,
            php,
            &names,
            crate::symbol_map::extraction::Frameworks {
                laravel: false,
                symfony: false,
                service_container: drupal,
                drupal,
                twig: false,
                doctrine: false,
                yii_params: false,
                tempest: false,
                magento: false,
            },
            None,
        );
        map.typed_receiver_sites
            .iter()
            .filter(|site| site.receiver == ReceiverClass::FieldableEntity)
            .map(|site| {
                assert_eq!(&php[site.start as usize..site.end as usize], site.key);
                assert!(!site.is_write, "{}", site.key);
                (site.key.clone(), site.is_optional)
            })
            .collect()
    };
    assert_eq!(
        sites_in(true),
        [
            ("title".to_string(), false),
            ("body".to_string(), false),
            ("field_tags".to_string(), true),
            ("uid".to_string(), false),
        ]
    );
    assert!(sites_in(false).is_empty());
}

/// Each method that takes a field name reaches fieldable entities, and
/// the field name site stands beside what the other tables read the
/// call as, so neither shadows the other.
#[test]
fn every_field_name_method_reaches_fieldable_entities() {
    for (method, other) in [
        ("get", Some(ReceiverClass::ContainerLookup)),
        ("set", Some(ReceiverClass::ConfiguratorSet)),
        ("hasField", None),
        ("getFieldDefinition", None),
    ] {
        assert!(
            crate::drupal::fields::field_name_call(method).is_some(),
            "{method}"
        );
        assert!(
            ReceiverClass::FieldableEntity.targets().contains(&(
                crate::drupal::fields::FIELDABLE_ENTITY,
                StringKeyKind::DrupalFieldName
            )),
            "{method}"
        );
        assert_eq!(
            crate::symbol_map::extraction::receiver_method(method, 0).map(|(receiver, _)| receiver),
            other,
            "{method}"
        );
        for (receiver, _) in other.iter().flat_map(|receiver| receiver.targets()) {
            assert_ne!(
                *receiver,
                crate::drupal::fields::FIELDABLE_ENTITY,
                "{method}"
            );
        }
        assert!(hook_invocation(method, 0).is_none(), "{method}");
        assert!(
            crate::drupal::route_parameter_call(method).is_none(),
            "{method}"
        );
    }
    assert!(crate::drupal::fields::field_name_call("getFields").is_none());
}

/// Each permission a requirement, a list, or an entity type names is a
/// span over its own text.
#[test]
fn permission_spans_cover_each_name() {
    let php = r#"<?php
namespace Drupal\acme;
use Drupal\Core\Access\AccessResult;
use Drupal\Core\Entity\Attribute\ContentEntityType;
use Symfony\Component\Routing\Route;
#[ContentEntityType(id: 'acme_note', admin_permission: 'administer acme')]
class Note {
    public function run($account, $route): void {
        new Route('/a', [], ['_permission' => 'a+b']);
        new Route('/a', requirements: ['_permission' => 'c,d+e']);
        $route->setRequirement('_permission', 'f');
        $route->setRequirement('_format', 'json');
        AccessResult::allowedIfHasPermissions($account, ['g', 'h'], 'OR');
        AccessResult::allowedIfHasPermission($account, 'i');
        user_role_grant_permissions('editor', ['j']);
    }
}
"#;
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    let found: Vec<&str> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalPermission,
                key,
                ..
            } => {
                let text = &php[span.start as usize..span.end as usize];
                assert_eq!(key, text);
                Some(text)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        found,
        [
            "administer acme",
            "a",
            "b",
            "c",
            "d+e",
            "f",
            "g",
            "h",
            "i",
            "j"
        ]
    );
}

/// The entity type IDs, classes, and storages `php` declares.
fn declared(php: &str) -> Vec<(String, String, Option<String>)> {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: false,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    map.drupal
        .entity_types
        .iter()
        .map(|site| {
            let id = map
                .spans
                .iter()
                .find_map(|span| match &span.kind {
                    SymbolKind::StringKey {
                        kind: StringKeyKind::DrupalEntityType,
                        key,
                        is_write: true,
                        ..
                    } if span.start == site.start => Some(key.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            (
                id,
                site.class.to_string(),
                site.storage.as_ref().map(ToString::to_string),
            )
        })
        .collect()
}

/// The route names `php`'s route builders declare, and the patterns
/// they keep.
fn built(php: &str) -> (Vec<String>, Vec<String>) {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    let declared = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalRoute,
                key,
                is_write: true,
                ..
            } => Some(key.clone()),
            _ => None,
        })
        .collect();
    (declared, map.drupal.route_patterns.clone())
}

#[test]
fn route_builders_declare_names_and_keep_patterns() {
    let php = r#"<?php
namespace Drupal\search\Routing;
use Symfony\Component\Routing\Route;
use Symfony\Component\Routing\RouteCollection;
class SearchPageRoutes {
    public function routes(RouteCollection $collection, string $id, string $name): array {
        $routes['search.view'] = new Route('/search');
        $routes["search.view_$id"] = new Route('/search/' . $id);
        $routes['search.help_' . $id] = new Route('/help');
        $collection->add('search.literal', new Route('/x'));
        $collection->add('search.called', static::route($id));
        $collection->add("{$name}.bc", new Route('/y'));
        $collection->add($name, new Route('/z'));
        $routes['not_a_route'] = new \ArrayObject();
        $form->add('not_a_route_either');
        $bag->add('nor_this', 1);
        $bag->add($id . '.nor_this', [1]);
        return $routes;
    }
}
"#;
    let (mut declared, mut patterns) = built(php);
    declared.sort();
    patterns.sort();
    assert_eq!(declared, ["search.called", "search.literal", "search.view"]);
    // `"{$name}.bc"` and `$name` start with no written-out text, so
    // they stand for the extension's own routes.
    assert_eq!(patterns, ["search.*", "search.help_*", "search.view_*"]);
}

#[test]
fn routes_held_in_variables_array_literals_and_traits_are_built() {
    let php = r#"<?php
namespace Drupal\layout_builder\Routing;
use Symfony\Component\Routing\{Route, RouteCollection};
trait LayoutRoutes {
    protected function build(RouteCollection $collection, string $prefix): array {
        $route = new Route('/x');
        $routes['layout_builder.held'] = $route;
        $collection->add("$prefix.view", $route);
        $options['not_a_route'] = $prefix;
        return ['layout_builder.literal' => new Route('/y'), 'not_either' => [1]];
    }
}
"#;
    let (mut declared, patterns) = built(php);
    declared.sort();
    assert_eq!(declared, ["layout_builder.held", "layout_builder.literal"]);
    assert_eq!(patterns, ["layout_builder.*"]);
}

/// The route names and aliases `php`'s controllers declare.
fn attribute_routes(php: &str) -> (Vec<String>, Vec<String>) {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    let mut declared: Vec<String> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalRoute,
                key,
                is_write: true,
                ..
            } => Some(key.clone()),
            _ => None,
        })
        .collect();
    declared.sort();
    let mut aliases = map.drupal.route_aliases.clone();
    aliases.sort();
    (declared, aliases)
}

#[test]
fn controllers_alias_single_routes_by_class_and_method() {
    let php = r#"<?php
namespace Drupal\acme\Controller;
use Symfony\Component\Routing\Attribute\Route;
#[Route(path: '/notes', name: 'acme.notes.')]
final class Notes {
    #[Route(path: '/list', name: 'list')]
    public function list(): array { return []; }
    #[Route(path: '/a', name: 'a')]
    #[Route(path: '/b', name: 'b')]
    public function twice(): array { return []; }
    public function none(): array { return []; }
}
#[Route('/about', name: 'acme.about')]
final class About {
    public function __invoke(): array { return []; }
}
abstract class Base {
    #[Route(path: '/base', name: 'acme.base')]
    public function base(): array { return []; }
}
"#;
    let (declared, aliases) = attribute_routes(php);
    assert_eq!(
        declared,
        [
            "acme.about",
            "acme.base",
            "acme.notes.a",
            "acme.notes.b",
            "acme.notes.list"
        ]
    );
    assert_eq!(
        aliases,
        [
            "Drupal\\acme\\Controller\\About",
            "Drupal\\acme\\Controller\\About::__invoke",
            "Drupal\\acme\\Controller\\Notes::list",
        ]
    );
}

/// The route parameter keys `php`'s static calls pass, sorted, and the
/// ones its method calls leave for the type engine to confirm, with the
/// receiver they need.
fn route_parameters(php: &str) -> (Vec<String>, Vec<(String, crate::symbol_map::ReceiverClass)>) {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    let mut passed: Vec<String> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalRouteParameter,
                key,
                is_write: false,
                ..
            } => {
                assert_eq!(
                    key.rsplit('#').next(),
                    php.get(span.start as usize..span.end as usize)
                );
                Some(key.clone())
            }
            _ => None,
        })
        .collect();
    passed.sort();
    let sites = map
        .typed_receiver_sites
        .iter()
        .filter(|site| {
            site.receiver
                .targets()
                .iter()
                .any(|(_, kind)| *kind == StringKeyKind::DrupalRouteParameter)
        })
        .map(|site| (site.key.clone(), site.receiver))
        .collect();
    (passed, sites)
}

#[test]
fn route_calls_pass_the_parameters_of_their_route() {
    let php = r#"<?php
namespace Drupal\acme;
use Drupal\Core\Link;
use Drupal\Core\Url;
final class Links {
    public function run($form_state, $urls, string $id): void {
        Url::fromRoute('acme.note', ['acme_note' => $id, 'mode' => 'full', 0 => 'x']);
        new Url('acme.note', route_parameters: ['acme_note' => 1]);
        Link::createFromRoute('Note', 'acme.note', ['acme_note' => 2]);
        Url::fromRoute($id, ['acme_note' => 3]);
        $form_state->setRedirect('acme.note', ['acme_note' => 4]);
        $urls->generateFromRoute('acme.note', parameters: ['mode' => 'teaser']);
        $form_state->setRedirect('acme.note', 'not_an_array');
        $form_state->other('acme.note', ['nope' => 1]);
    }
}
"#;
    let (passed, sites) = route_parameters(php);
    assert_eq!(
        passed,
        [
            "acme.note#acme_note",
            "acme.note#acme_note",
            "acme.note#acme_note",
            "acme.note#mode",
        ]
    );
    assert_eq!(
        sites,
        [
            (
                "acme.note#acme_note".to_string(),
                crate::symbol_map::ReceiverClass::FormRedirectParameters
            ),
            (
                "acme.note#mode".to_string(),
                crate::symbol_map::ReceiverClass::UrlGeneratorParameters
            ),
        ]
    );
}

/// A call's parameters are confirmed by a receiver of the same classes
/// as its route name, so neither can be read without the other.
#[test]
fn route_parameter_receivers_reach_the_classes_of_the_route_name() {
    let classes = |receiver: crate::symbol_map::ReceiverClass, wanted: StringKeyKind| {
        receiver
            .targets()
            .iter()
            .filter(|(_, kind)| *kind == wanted)
            .map(|(class, _)| *class)
            .collect::<Vec<&str>>()
    };
    for method in [
        "setRedirect",
        "redirect",
        "generateFromRoute",
        "generate",
        "checkNamedRoute",
    ] {
        let (names, _) = crate::symbol_map::extraction::receiver_method(method, 0)
            .unwrap_or_else(|| panic!("{method} names no route"));
        let (parameters, _) = crate::drupal::route_parameter_call(method)
            .unwrap_or_else(|| panic!("{method} passes no parameters"));
        assert_eq!(
            classes(names, StringKeyKind::DrupalRoute),
            classes(parameters, StringKeyKind::DrupalRouteParameter),
            "{method}"
        );
    }
}

#[test]
fn route_attributes_declare_their_parameters_and_routes() {
    let php = r#"<?php
namespace Drupal\acme\Controller;
use Symfony\Component\Routing\Attribute\Route;
#[Route(path: '/notes/{acme_note}', name: 'acme.notes.')]
final class Notes {
    #[Route(path: '/view/{mode}', name: 'view', options: ['parameters' => ['acme_note' => ['type' => 'entity:acme_note']]])]
    public function view($acme_note, string $mode): array { return []; }
}
#[Route('/about/{node}', name: 'acme.about', defaults: ['_entity_view' => 'node.full'])]
final class About {
    public function __invoke(): array { return []; }
}
"#;
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    let declared: Vec<(&str, &str)> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalRouteParameter,
                key,
                is_write: true,
                ..
            } => Some((&php[span.start as usize..span.end as usize], key.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        declared,
        [
            ("acme_note", "acme.notes.view#acme_note"),
            ("mode", "acme.notes.view#mode"),
            ("node", "acme.about#node"),
        ]
    );
    assert_eq!(
        map.drupal.routes,
        [
            DrupalRouteSite {
                name: "acme.notes.view".to_string(),
                path: "/notes/{acme_note}/view/{mode}".to_string(),
                controller: Some("Drupal\\acme\\Controller\\Notes::view".to_string()),
                title_callback: None,
                parameters: vec![DeclaredParameter {
                    name: "acme_note".to_string(),
                    ty: Some("entity:acme_note".to_string()),
                    converted_otherwise: false,
                }],
                defaults: Vec::new(),
                entity_type: None,
            },
            DrupalRouteSite {
                name: "acme.about".to_string(),
                path: "/about/{node}".to_string(),
                controller: Some("Drupal\\acme\\Controller\\About::__invoke".to_string()),
                title_callback: None,
                parameters: Vec::new(),
                defaults: Vec::new(),
                entity_type: Some("node".to_string()),
            },
        ]
    );
}

#[test]
fn an_entity_route_provider_declares_the_routes_it_renames() {
    let php = r#"<?php
namespace Drupal\node\Entity;
use Drupal\Core\Entity\EntityTypeInterface;
use Drupal\Core\Entity\Routing\DefaultHtmlRouteProvider;
class NodeRouteProvider extends DefaultHtmlRouteProvider {
    public function getRoutes(EntityTypeInterface $entity_type) {
        $routes = parent::getRoutes($entity_type);
        $addFormRoute = $routes->get('entity.node.add_form');
        $routes->remove('entity.node.add_form');
        $routes->add('node.add', $addFormRoute);
        return $routes;
    }
}
"#;
    assert_eq!(built(php), (vec!["node.add".to_string()], Vec::new()));
}

#[test]
fn a_file_without_symfony_routes_builds_none() {
    let php = "<?php\nnamespace Drupal\\acme;\nclass Cart {\n    public function run($items) { $items->add('acme.thing', 1); }\n}\n";
    assert_eq!(built(php), (Vec::new(), Vec::new()));
}

#[test]
fn api_files_document_hooks_after_the_hook_prefix() {
    let php = "<?php\nfunction hook_form_alter(&$form) {}\nfunction other_thing() {}\n";
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let extract = |file: crate::drupal::hooks::DrupalFile| {
        crate::symbol_map::extraction::extract_symbol_map_for_file(
            program,
            php,
            &names,
            crate::symbol_map::extraction::Frameworks {
                laravel: false,
                symfony: false,
                service_container: true,
                drupal: true,
                twig: false,
                doctrine: false,
                yii_params: false,
                tempest: false,
                magento: false,
            },
            None,
            file,
            false,
        )
    };
    let map = extract(crate::drupal::hooks::DrupalFile::Api);
    let name = php.find("hook_form_alter").unwrap() as u32;
    assert!(matches!(
        map.lookup(name).map(|span| &span.kind),
        Some(SymbolKind::FunctionCall { .. })
    ));
    assert!(matches!(
        map.lookup(name + 6).map(|span| &span.kind),
        Some(SymbolKind::StringKey { kind: StringKeyKind::DrupalHook, key, is_write: true, .. }) if key == "form_alter"
    ));
    let other = extract(crate::drupal::hooks::DrupalFile::Other);
    assert!(other.spans.iter().all(|span| !matches!(
        span.kind,
        SymbolKind::StringKey {
            kind: StringKeyKind::DrupalHook,
            ..
        }
    )));
}

/// The entity type declarations `php` makes.
fn entity_type_sites(php: &str) -> Vec<EntityTypeSite> {
    drupal_index_map(php).drupal.entity_types
}

/// The symbol map the workspace index makes of `php` in a Drupal
/// project.
fn drupal_index_map(php: &str) -> crate::symbol_map::SymbolMap {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: false,
            drupal: true,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    )
}

/// A base field's name as written, the text the name spans, its field
/// type, and its target.
type ReadField = (BaseFieldName, String, String, Option<FieldTarget>);

/// Each base field method of `php`: its class or trait, its name, the
/// fields it creates, and the methods it calls.
fn base_fields(php: &str) -> Vec<(String, String, Vec<ReadField>, Vec<BaseFieldInclude>)> {
    drupal_index_map(php)
        .drupal
        .fields
        .map(|fields| fields.base_field_methods)
        .unwrap_or_default()
        .into_iter()
        .map(|site| {
            let fields = site
                .fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        php[field.start as usize..field.end as usize].to_string(),
                        field.field_type.clone(),
                        field.target.clone(),
                    )
                })
                .collect();
            (
                site.owner.to_string(),
                site.method.to_string(),
                fields,
                site.includes,
            )
        })
        .collect()
}

#[test]
fn property_definitions_keep_their_properties_and_parent() {
    let php = r#"<?php
namespace Drupal\acme\Plugin\Field\FieldType;
use Drupal\Core\Field\FieldStorageDefinitionInterface;
use Drupal\Core\TypedData\DataDefinition;
use Drupal\Core\TypedData\DataReferenceDefinition;
class PictureItem extends AttachmentItem {
    public static function propertyDefinitions(FieldStorageDefinitionInterface $definition) {
        $properties = parent::propertyDefinitions($definition);
        unset($properties['display'], $properties['description'], $settings['other']);
        $target = DataDefinition::create('integer')->setLabel(new Label('@label', ['@label' => 'ID']));
        $properties['target_id'] = $target;
        $properties['entity'] = DataReferenceDefinition::create('entity')
            ->setLabel('Picture')
            ->setComputed(TRUE);
        $properties['alt'] = (DataDefinition::create('string'));
        $settings['ignored'] = 'x';
        $properties['nested']['ignored'] = DataDefinition::create('string');
        return $properties;
    }
    public function label() {
        $properties['ignored'] = DataDefinition::create('string');
        return $properties;
    }
}
class PlainItem {
    public static function propertyDefinitions(FieldStorageDefinitionInterface $definition) {
        return [];
    }
}
"#;
    let property = |name: &str, data_type: Option<&str>| ItemPropertySite {
        name: name.to_string(),
        data_type: data_type.map(str::to_string),
    };
    assert_eq!(
        drupal_index_map(php)
            .drupal
            .fields
            .map(|fields| fields.field_items)
            .unwrap_or_default(),
        [
            FieldItemSite {
                owner: crate::atom::atom("Drupal\\acme\\Plugin\\Field\\FieldType\\PictureItem"),
                property_definitions: Some(PropertyDefinitionsSite {
                    properties: vec![
                        property("target_id", None),
                        property("entity", Some("entity")),
                        property("alt", Some("string")),
                    ],
                    removed: vec!["display".to_string(), "description".to_string()],
                    takes_parent: true,
                }),
                default_target: None,
            },
            FieldItemSite {
                owner: crate::atom::atom("Drupal\\acme\\Plugin\\Field\\FieldType\\PlainItem"),
                property_definitions: Some(PropertyDefinitionsSite {
                    properties: Vec::new(),
                    removed: Vec::new(),
                    takes_parent: false,
                }),
                default_target: None,
            },
        ]
    );
}

#[test]
fn default_storage_settings_keep_their_target() {
    let php = r#"<?php
namespace Drupal\acme\Plugin\Field\FieldType;
class AttachmentItem extends ReferenceItem {
    public static function defaultStorageSettings() {
        return [
            'target_type' => 'file',
            'display_field' => FALSE,
        ] + parent::defaultStorageSettings();
    }
}
class PictureItem extends AttachmentItem {
    public static function defaultStorageSettings() {
        return ['default_image' => ['alt' => '']] + parent::defaultStorageSettings();
    }
}
class ReferenceItem {
    public static function defaultStorageSettings() {
        return [
            'target_type' => \Drupal::moduleHandler()->moduleExists('node') ? 'node' : 'user',
        ] + parent::defaultStorageSettings();
    }
}
class PlainItem {
    public static function defaultStorageSettings() {
        return ['max_length' => 255];
    }
}
class MediaItem extends PlainItem {
    public static function defaultStorageSettings() {
        return parent::defaultStorageSettings() + ['target_type' => 'media'];
    }
}
class NodeItem {
    const SETTINGS = ['max_length' => 255];
    public static function defaultStorageSettings() {
        return static::SETTINGS + ['target_type' => 'node'];
    }
}
"#;
    let targets: Vec<(String, Option<DefaultTarget>)> = drupal_index_map(php)
        .drupal
        .fields
        .map(|fields| fields.field_items)
        .unwrap_or_default()
        .into_iter()
        .map(|site| (site.owner.to_string(), site.default_target))
        .collect();
    let class = |name: &str| format!("Drupal\\acme\\Plugin\\Field\\FieldType\\{name}");
    assert_eq!(
        targets,
        [
            (
                class("AttachmentItem"),
                Some(DefaultTarget::Declared(Some("file".to_string())))
            ),
            (
                class("PictureItem"),
                Some(DefaultTarget::FromParent { otherwise: None })
            ),
            (class("ReferenceItem"), Some(DefaultTarget::Declared(None))),
            (
                class("MediaItem"),
                Some(DefaultTarget::FromParent {
                    otherwise: Some(Some("media".to_string()))
                })
            ),
            (
                class("NodeItem"),
                Some(DefaultTarget::Declared(Some("node".to_string())))
            ),
        ]
    );
}

#[test]
fn base_fields_follow_the_bundle_entity_type() {
    let php = r#"<?php
namespace Drupal\acme\Entity;
use Drupal\Core\Entity\EntityTypeInterface;
use Drupal\Core\Field\BaseFieldDefinition;
abstract class Base {
    public static function baseFieldDefinitions(EntityTypeInterface $entity_type) {
        $fields = [];
        if ($entity_type->hasKey('bundle')) {
            if ($bundle_entity_type_id = $entity_type->getBundleEntityType()) {
                $fields[$entity_type->getKey('bundle')] = BaseFieldDefinition::create('entity_reference')
                    ->setSetting('target_type', $bundle_entity_type_id);
            }
            else {
                $fields[$entity_type->getKey('bundle')] = BaseFieldDefinition::create('string');
            }
        }
        $fields['kind'] = BaseFieldDefinition::create('entity_reference')
            ->setSetting('target_type', $entity_type->getBundleEntityType());
        return $fields;
    }
}
"#;
    let fields: Vec<(String, Option<FieldTarget>, Option<bool>)> = drupal_index_map(php)
        .drupal
        .fields
        .map(|fields| fields.base_field_methods)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|site| site.fields)
        .map(|field| (field.field_type, field.target, field.bundle_condition))
        .collect();
    assert_eq!(
        fields,
        [
            (
                "entity_reference".to_string(),
                Some(FieldTarget::BundleEntityType),
                Some(true)
            ),
            ("string".to_string(), None, Some(false)),
            (
                "entity_reference".to_string(),
                Some(FieldTarget::BundleEntityType),
                None
            ),
        ]
    );
}

#[test]
fn entity_types_keep_their_bundle_entity_type() {
    let attribute = r#"<?php
namespace Drupal\acme\Entity;
use Drupal\Core\Entity\Attribute\ContentEntityType;
#[ContentEntityType(id: 'acme_note', bundle_entity_type: 'acme_note_type')]
class Note {}
"#;
    let annotation = r#"<?php
namespace Drupal\acme\Entity;
/**
 * @ContentEntityType(
 *   id = "acme_memo",
 *   bundle_entity_type = "acme_memo_type",
 * )
 */
class Memo {}
"#;
    for (php, bundle) in [
        (attribute, "acme_note_type"),
        (annotation, "acme_memo_type"),
    ] {
        let sites = entity_type_sites(php);
        assert_eq!(
            sites
                .first()
                .and_then(|site| site.bundle_entity_type.as_deref()),
            Some(bundle)
        );
    }
}

#[test]
fn base_field_methods_keep_their_fields_and_includes() {
    let php = r#"<?php
namespace Drupal\acme\Entity;
use Drupal\Core\Entity\ContentEntityBase;
use Drupal\Core\Entity\EntityTypeInterface;
use Drupal\Core\Field\BaseFieldDefinition;
class Note extends ContentEntityBase {
    public static function baseFieldDefinitions(EntityTypeInterface $entity_type) {
        $fields = parent::baseFieldDefinitions($entity_type);
        $fields += static::ownerBaseFieldDefinitions($entity_type);
        $fields['title'] = BaseFieldDefinition::create('string')
            ->setLabel('Title')
            ->setRequired(TRUE);
        $fields[$entity_type->getKey('bundle')] = BaseFieldDefinition::create('entity_reference')
            ->setSetting('target_type', 'acme_note_type');
        $fields[$entity_type->getRevisionMetadataKey('revision_user')] = BaseFieldDefinition::create('entity_reference');
        $fields['title']->setDisplayOptions('form', ['weight' => 1]);
        $fields[$name] = BaseFieldDefinition::create('string');
        $fields['other'] = \Other\BaseFieldDefinition::create('string');
        $fields['no_type'] = BaseFieldDefinition::create($type);
        return $fields;
    }
    public function label() {
        $fields['ignored'] = BaseFieldDefinition::create('string');
    }
}
trait OwnerTrait {
    public static function ownerBaseFieldDefinitions(EntityTypeInterface $entity_type) {
        return [
            $entity_type->getKey('owner') => BaseFieldDefinition::create('entity_reference')
                ->setSetting('target_type', 'user')
                ->setLabel('Owner'),
        ];
    }
}
class Page extends Note {
    public static function baseFieldDefinitions(EntityTypeInterface $entity_type) {
        return parent::baseFieldDefinitions($entity_type) + self::publishedBaseFieldDefinitions($entity_type);
    }
}
"#;
    let key = |name: &str| BaseFieldName::Key(name.to_string());
    let include = |scope, method: &str| BaseFieldInclude {
        scope,
        method: crate::atom::atom(method),
    };
    assert_eq!(
        base_fields(php),
        [
            (
                "Drupal\\acme\\Entity\\Note".to_string(),
                "baseFieldDefinitions".to_string(),
                vec![
                    (
                        BaseFieldName::Literal("title".to_string()),
                        "title".to_string(),
                        "string".to_string(),
                        None
                    ),
                    (
                        key("bundle"),
                        "$entity_type->getKey('bundle')".to_string(),
                        "entity_reference".to_string(),
                        Some(FieldTarget::EntityType("acme_note_type".to_string()))
                    ),
                    (
                        BaseFieldName::RevisionMetadataKey("revision_user".to_string()),
                        "$entity_type->getRevisionMetadataKey('revision_user')".to_string(),
                        "entity_reference".to_string(),
                        None
                    ),
                ],
                vec![
                    include(MethodScope::Parent, "baseFieldDefinitions"),
                    include(MethodScope::Static, "ownerBaseFieldDefinitions"),
                ],
            ),
            (
                "Drupal\\acme\\Entity\\OwnerTrait".to_string(),
                "ownerBaseFieldDefinitions".to_string(),
                vec![(
                    key("owner"),
                    "$entity_type->getKey('owner')".to_string(),
                    "entity_reference".to_string(),
                    Some(FieldTarget::EntityType("user".to_string()))
                )],
                vec![],
            ),
            (
                "Drupal\\acme\\Entity\\Page".to_string(),
                "baseFieldDefinitions".to_string(),
                vec![],
                vec![
                    include(MethodScope::Parent, "baseFieldDefinitions"),
                    include(MethodScope::Self_, "publishedBaseFieldDefinitions"),
                ],
            ),
        ]
    );
}

#[test]
fn a_field_type_keeps_its_list_class() {
    let php = r#"<?php
namespace Drupal\acme\Plugin\Field\FieldType;
use Drupal\acme\ExampleList;
use Drupal\Core\Field\Attribute\FieldType;
#[FieldType(id: 'acme_listed', list_class: ExampleList::class)]
class ListedItem {}
#[FieldType(id: 'acme_plain')]
class PlainItem {}
/**
 * @FieldType(
 *   id = "acme_legacy",
 *   label = @Translation("Legacy"),
 *   list_class = "\Drupal\acme\LegacyList",
 * )
 */
class LegacyItem {}
"#;
    let found: Vec<(String, Option<String>)> = drupal_index_map(php)
        .drupal
        .plugins
        .iter()
        .map(|site| {
            (
                site.id.clone(),
                site.list_class.map(|class| class.to_string()),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                "acme_listed".to_string(),
                Some("Drupal\\acme\\ExampleList".to_string())
            ),
            ("acme_plain".to_string(), None),
            (
                "acme_legacy".to_string(),
                Some("Drupal\\acme\\LegacyList".to_string())
            ),
        ]
    );
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[test]
fn an_attribute_keeps_the_keys_and_translatability() {
    let php = r#"<?php
namespace Drupal\acme\Entity;
use Drupal\Core\Entity\Attribute\ContentEntityType;
#[ContentEntityType(
  id: 'acme_note',
  entity_keys: ['id' => 'nid', 'owner' => 'uid', 'bundle' => ''],
  revision_metadata_keys: ['revision_user' => 'revision_uid'],
  translatable: TRUE,
)]
class Note {}
"#;
    let sites = entity_type_sites(php);
    assert_eq!(sites.len(), 1);
    let site = &sites[0];
    assert_eq!(
        site.keys,
        pairs(&[("id", "nid"), ("owner", "uid"), ("bundle", "")])
    );
    assert_eq!(
        site.revision_metadata_keys,
        pairs(&[("revision_user", "revision_uid")])
    );
    assert!(site.translatable);
    assert!(site.content);
}

#[test]
fn an_annotation_keeps_the_keys_and_translatability() {
    let php = r#"<?php
namespace Drupal\acme\Entity;
/**
 * @ContentEntityType(
 *   id = "acme_page",
 *   label = @Translation("Page"),
 *   entity_keys = {
 *     "id" = "pid",
 *     "revision" = "vid",
 *   },
 *   revision_metadata_keys = {
 *     "revision_log_message" = "revision_log"
 *   },
 *   translatable = TRUE,
 * )
 */
class Page {}
"#;
    let sites = entity_type_sites(php);
    assert_eq!(sites.len(), 1);
    let site = &sites[0];
    assert_eq!(site.keys, pairs(&[("id", "pid"), ("revision", "vid")]));
    assert_eq!(
        site.revision_metadata_keys,
        pairs(&[("revision_log_message", "revision_log")])
    );
    assert!(site.translatable);
    assert!(site.content);
}

#[test]
fn an_entity_type_is_untranslatable_unless_it_says_so() {
    let php = r#"<?php
namespace Drupal\acme\Entity;
use Drupal\Core\Entity\Attribute\ConfigEntityType;
use Drupal\Core\Entity\Attribute\ContentEntityType;
#[ConfigEntityType(id: 'acme_type', entity_keys: ['id' => 'id'])]
class Type {}
#[ContentEntityType(id: 'acme_log', translatable: FALSE)]
class Log {}
/**
 * @ContentEntityType(id = "acme_entry", translatable = FALSE)
 */
class Entry {}
"#;
    let sites = entity_type_sites(php);
    assert_eq!(sites.len(), 3);
    assert!(sites.iter().all(|site| !site.translatable));
    assert_eq!(
        sites.iter().map(|site| site.content).collect::<Vec<_>>(),
        [false, true, true]
    );
    assert_eq!(sites[0].keys, pairs(&[("id", "id")]));
}

#[test]
fn an_attribute_declares_the_id_class_and_storage() {
    let php = "<?php\nnamespace Drupal\\node\\Entity;\nuse Drupal\\Core\\Entity\\Attribute\\ContentEntityType;\nuse Drupal\\node\\NodeStorage;\n#[ContentEntityType(\n  id: 'node',\n  handlers: ['storage' => NodeStorage::class, 'form' => ['default' => 'X']],\n)]\nclass Node {}\n";
    assert_eq!(
        declared(php),
        vec![(
            "node".to_string(),
            "Drupal\\node\\Entity\\Node".to_string(),
            Some("Drupal\\node\\NodeStorage".to_string())
        )]
    );
}

#[test]
fn a_config_attribute_without_handlers_gets_config_storage() {
    let php = "<?php\nnamespace Drupal\\acme\\Entity;\nuse Drupal\\Core\\Entity\\Attribute\\ConfigEntityType;\n#[ConfigEntityType(id: 'acme_preset')]\nclass Preset {}\n";
    assert_eq!(
        declared(php),
        vec![(
            "acme_preset".to_string(),
            "Drupal\\acme\\Entity\\Preset".to_string(),
            Some(CONFIG_STORAGE.to_string())
        )]
    );
}

#[test]
fn an_annotation_declares_too_and_another_attribute_does_not() {
    let php = "<?php\nnamespace Drupal\\flag\\Entity;\n/**\n * @ConfigEntityType(\n *   id = \"flag\",\n * )\n */\nclass Flag {}\n#[\\Other\\ContentEntityType(id: 'nope')]\nclass Other {}\n";
    assert_eq!(
        declared(php),
        vec![(
            "flag".to_string(),
            "Drupal\\flag\\Entity\\Flag".to_string(),
            Some(CONFIG_STORAGE.to_string())
        )]
    );
}

#[test]
fn annotations_give_the_id_and_the_storage_handler() {
    let doc = "/**\n * @ContentEntityType(\n *   id = \"redirect\",\n *   label = @Translation(\"Redirect\"),\n *   handlers = {\n *     \"list_builder\" = \"Drupal\\redirect\\RedirectListBuilder\",\n *     \"storage\" = \"\\Drupal\\redirect\\RedirectStorage\",\n *     \"form\" = {\n *       \"id\" = \"nested\"\n *     }\n *   },\n *   entity_keys = {\n *     \"id\" = \"rid\"\n *   }\n * )\n */";
    let DeclaredEntityType {
        id,
        start,
        end,
        storage,
        ..
    } = annotation_entity_type(doc, 100).unwrap();
    assert_eq!(id, "redirect");
    assert_eq!(
        &doc[(start - 100) as usize..(end - 100) as usize],
        "redirect"
    );
    assert_eq!(
        storage.as_deref(),
        Some("Drupal\\redirect\\RedirectStorage")
    );
}

#[test]
fn an_annotation_without_handlers_gets_its_kinds_storage() {
    let doc = "/**\n * @ConfigEntityType(id = \"flag\", label = @Translation(\"Flag\"))\n */";
    let DeclaredEntityType { id, storage, .. } = annotation_entity_type(doc, 0).unwrap();
    assert_eq!(id, "flag");
    assert_eq!(storage.as_deref(), Some(CONFIG_STORAGE));
}

#[test]
fn a_nested_annotations_pairs_are_its_own() {
    let doc = "/**\n * @ContentEntityType(\n *   label = @Translation(\"Note\", id = \"other\"),\n *   id = \"note\",\n *   extra = @Bar(handlers = {\"storage\" = \"Wrong\"}),\n * )\n */";
    let DeclaredEntityType { id, storage, .. } = annotation_entity_type(doc, 0).unwrap();
    assert_eq!(id, "note");
    assert_eq!(storage.as_deref(), Some(CONTENT_STORAGE));
}

#[test]
fn a_doc_comment_without_an_entity_type_declares_none() {
    assert!(annotation_entity_type("/** @see EntityType(id = \"x\") */", 0).is_none());
}

/// The symbol map of `php` in a Drupal project, or in another one.
fn map_of(php: &str, drupal: bool) -> crate::symbol_map::SymbolMap {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: drupal,
            drupal,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    )
}

/// The render elements `php` declares, each with the ID's text and its
/// class.
fn elements(php: &str) -> Vec<(String, String, String)> {
    let map = map_of(php, true);
    map.drupal
        .plugin_classes
        .iter()
        .filter_map(|site| {
            let span = map.spans.iter().find(|span| {
                span.start == site.start
                    && matches!(
                        span.kind,
                        SymbolKind::StringKey {
                            kind: StringKeyKind::DrupalRenderElement,
                            is_write: true,
                            ..
                        }
                    )
            })?;
            let SymbolKind::StringKey { key, .. } = &span.kind else {
                return None;
            };
            Some((
                key.clone(),
                php[span.start as usize..span.end as usize].to_string(),
                site.class.to_string(),
            ))
        })
        .collect()
}

/// The render element names `php` reads, in source order.
fn element_reads(php: &str, drupal: bool) -> Vec<String> {
    map_of(php, drupal)
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::DrupalRenderElement,
                key,
                is_write: false,
                ..
            } => {
                assert_eq!(&php[span.start as usize..span.end as usize], key);
                Some(key.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn render_and_form_element_attributes_declare_their_ids() {
    let php = "<?php\nnamespace Drupal\\acme\\Element;\nuse Drupal\\Core\\Render\\Attribute\\RenderElement;\nuse Drupal\\Core\\Render\\Attribute\\FormElement;\n#[RenderElement('acme_card')]\nclass Card {}\n#[FormElement(id: 'acme_input')]\nclass Input {}\n#[\\Drupal\\Core\\Render\\Attribute\\RenderElement('acme_badge')]\nclass Badge {}\n";
    assert_eq!(
        elements(php),
        vec![
            (
                "acme_card".to_string(),
                "acme_card".to_string(),
                "Drupal\\acme\\Element\\Card".to_string()
            ),
            (
                "acme_input".to_string(),
                "acme_input".to_string(),
                "Drupal\\acme\\Element\\Input".to_string()
            ),
            (
                "acme_badge".to_string(),
                "acme_badge".to_string(),
                "Drupal\\acme\\Element\\Badge".to_string()
            ),
        ]
    );
}

#[test]
fn element_annotations_declare_by_position_or_by_id() {
    let php = "<?php\nnamespace Drupal\\acme\\Element;\n/**\n * Provides a card.\n *\n * @RenderElement(\"acme_card\")\n */\nclass Card {}\n/**\n * @FormElement(id = \"acme_input\")\n */\nclass Input {}\n/**\n * @see RenderElement(\"nope\")\n */\nclass Nope {}\n";
    assert_eq!(
        elements(php),
        vec![
            (
                "acme_card".to_string(),
                "acme_card".to_string(),
                "Drupal\\acme\\Element\\Card".to_string()
            ),
            (
                "acme_input".to_string(),
                "acme_input".to_string(),
                "Drupal\\acme\\Element\\Input".to_string()
            ),
        ]
    );
}

/// An attribute is matched by the class its name resolves to, so a
/// class of the same short name elsewhere declares nothing.
#[test]
fn another_render_element_attribute_declares_nothing() {
    let imported = "<?php\nnamespace Drupal\\acme\\Element;\nuse Acme\\Attribute\\RenderElement;\n#[RenderElement('acme_card')]\nclass Card {}\n";
    let unimported =
        "<?php\nnamespace Drupal\\acme\\Element;\n#[RenderElement('acme_card')]\nclass Card {}\n";
    assert!(elements(imported).is_empty());
    assert!(elements(unimported).is_empty());
}

#[test]
fn an_element_with_attribute_and_annotation_declares_once() {
    let php = "<?php\nnamespace Drupal\\acme\\Element;\nuse Drupal\\Core\\Render\\Attribute\\RenderElement;\n/**\n * @RenderElement(\"acme_card\")\n */\n#[RenderElement('acme_card')]\nclass Card {}\n";
    assert_eq!(elements(php).len(), 1);
}

#[test]
fn type_keys_of_render_arrays_read_element_names() {
    let php = "<?php\nfunction build(array $form, string $type): array {\n    $form['name']['#type'] = 'textfield';\n    $form[\"#type\"] = \"form\";\n    $form['other']['#type'] .= 'nope';\n    $form['dynamic']['#type'] = $type;\n    $form['type'] = 'not_an_element';\n    return [\n        '#type' => 'details',\n        'inner' => array('#type' => 'container', '#title' => 'not_an_element'),\n        '#theme' => 'not_an_element',\n        'computed' => ['#type' => $type],\n    ];\n}\n";
    assert_eq!(
        element_reads(php, true),
        ["textfield", "form", "details", "container"]
    );
    assert!(element_reads(php, false).is_empty());
}

/// The theme hook and variable spans `php` reads, as kind, key, and
/// text, read as a Drupal project's file or not.
fn render_array_reads(php: &str, drupal: bool) -> Vec<(StringKeyKind, String, String)> {
    map_of(php, drupal)
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey { kind, key, .. }
                if matches!(
                    kind,
                    StringKeyKind::DrupalThemeHook | StringKeyKind::DrupalThemeHookVariable
                ) =>
            {
                Some((
                    *kind,
                    key.clone(),
                    php[span.start as usize..span.end as usize].to_string(),
                ))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn render_arrays_name_theme_hooks_and_pass_their_variables() {
    let php = r#"<?php
$build = [
  '#theme' => 'acme_greeting',
  '#name' => $name,
  '#' => 1,
  'child' => ['#theme' => ['acme_box__wide', 'acme_box'], '#label' => 'x'],
  '#theme_wrappers' => ['container', 'acme_panel' => ['#title' => 'y']],
];
$build['more']['#theme'] = 'item_list';
"#;
    let hook = |key: &str| {
        (
            StringKeyKind::DrupalThemeHook,
            key.to_string(),
            key.to_string(),
        )
    };
    assert_eq!(
        render_array_reads(php, true),
        vec![
            hook("acme_greeting"),
            (
                StringKeyKind::DrupalThemeHookVariable,
                "acme_greeting#name".to_string(),
                "#name".to_string()
            ),
            hook("acme_box__wide"),
            hook("acme_box"),
            hook("container"),
            hook("acme_panel"),
            hook("item_list"),
        ]
    );
    assert!(render_array_reads(php, false).is_empty());
}

/// A render array whose `#theme` is one name renders that hook's
/// templates with its other `#` keys, without the `#`.
#[test]
fn a_theme_render_array_passes_its_hash_keys_to_the_hooks_templates() {
    let php = r#"<?php
$build = [
  '#theme' => 'acme_greeting',
  '#name' => $name,
  '#' => 1,
  '#not-a-name' => 2,
  '#cache' => ['max-age' => 0],
  '#weight' => 5,
  'child' => ['#theme' => ['acme_box__wide', 'acme_box'], '#label' => 'x'],
];
$build['more']['#theme'] = 'item_list';
"#;
    assert!(RENDER_API_KEYS.is_sorted());
    let map = map_of(php, true);
    // The renderer's own keys pass nothing.
    assert!(!map.spans.iter().any(|span| matches!(
        &span.kind,
        SymbolKind::StringKey { kind: StringKeyKind::DrupalThemeHookVariable, key, .. }
            if key.ends_with("#cache") || key.ends_with("#weight")
    )));
    let sites: Vec<(String, Vec<(String, String)>)> = map
        .twig
        .contexts
        .iter()
        .map(|site| {
            let start = site.template_start as usize;
            let hook = &php[start..start + php[start..].find('\'').unwrap()];
            let vars = site
                .vars
                .iter()
                .map(|var| {
                    assert_eq!(&php[var.start as usize..var.end as usize], &*var.name);
                    let value = match var.value {
                        crate::twig::sites::TwigContextValue::Expression { start, end } => {
                            php[start as usize..end as usize].to_string()
                        }
                        other => format!("{other:?}"),
                    };
                    (var.name.to_string(), value)
                })
                .collect();
            (hook.to_string(), vars)
        })
        .collect();
    assert_eq!(
        sites,
        vec![(
            "acme_greeting".to_string(),
            vec![("name".to_string(), "$name".to_string())]
        )]
    );
    assert!(map_of(php, false).twig.contexts.is_empty());
}

#[test]
fn a_callback_key_is_one_a_quote_opens_and_closes() {
    for (php, expected) in [
        ("$form['#submit'][] = 'x';", true),
        ("['#ajax' => []]", true),
        ("[\"#lazy_builder\" => []]", true),
        ("$form['#value_callback'] = 'x';", true),
        ("$form['#submitted'] = 1;", false),
        ("# submit, '#type' => 'x'", false),
        ("#[Hook('form_alter')]", false),
    ] {
        assert_eq!(has_callback_key(php), expected, "{php}");
    }
}

/// The text each callback span of `php` covers, with what it names:
/// `subject::method` for a method and `function name` for a function.
fn callbacks(php: &str, drupal: bool) -> Vec<(String, String)> {
    let map = map_of(php, drupal);
    let source = map.source(php).expect("the map's own source");
    map.spans
        .iter()
        .filter_map(|span| {
            let named = match &span.kind {
                SymbolKind::MemberAccess {
                    subject_text,
                    member_name,
                    is_array_callable: true,
                    ..
                } => format!("{}::{member_name}", subject_text.as_str(source)),
                SymbolKind::FunctionCall {
                    name,
                    callback: Some(crate::symbol_map::CallbackOrigin::Drupal),
                    ..
                } => format!("function {name}"),
                _ => return None,
            };
            Some((
                php[span.start as usize..span.end as usize].to_string(),
                named,
            ))
        })
        .collect()
}

#[test]
fn each_callback_shape_names_its_method_or_function() {
    let php = r#"<?php
namespace Acme;
$form['#submit'][] = '::save';
$form['#validate'] = ['\Acme\Helper::check', Helper::class . '::check', 'acme_check', 'acme.checker:check'];
$form['x']['#ajax']['callback'] = static::class . '::refresh';
$form['y'] = ['#ajax' => ['callback' => __CLASS__ . '::refresh'], 'callback' => '::nothing'];
$form['#lazy_builder'] = ['Acme\Builder::build', ['::argument']];
$form['#value_callback'] = self::class . '::value';
$form['#markup'] = '::nothing';
$joined = static::class . '::nothing';
"#;
    let expected = [
        ("save", "static::save"),
        ("check", "\\Acme\\Helper::check"),
        ("check", "Helper::check"),
        ("acme_check", "function \\acme_check"),
        ("check", "\\Drupal::service('acme.checker')::check"),
        ("refresh", "static::refresh"),
        ("refresh", "self::refresh"),
        ("build", "\\Acme\\Builder::build"),
        ("value", "self::value"),
    ];
    let found = callbacks(php, true);
    assert_eq!(
        found
            .iter()
            .map(|(text, named)| (text.as_str(), named.as_str()))
            .collect::<Vec<_>>(),
        expected
    );
    // Outside Drupal only the strings PHP itself can call name a method.
    assert_eq!(
        callbacks(php, false),
        [
            ("check".to_string(), "\\Acme\\Helper::check".to_string()),
            ("build".to_string(), "\\Acme\\Builder::build".to_string()),
        ]
    );
}

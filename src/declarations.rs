//! The files that declare a name some framework reads as a string: a
//! service ID, a route, a translation key, a template, a hook, a
//! configuration path.
//!
//! Every declaration is a
//! [`StringKey`](crate::symbol_map::SymbolKind::StringKey) span with
//! `is_write` set in some file's symbol map, or a configurator call whose
//! receiver only the type engine can confirm (a
//! [`TypedReceiverSite`](crate::symbol_map::TypedReceiverSite) with
//! `is_write` set).  The few files holding one are tracked here, so the
//! declared names are read from those maps rather than from a second index.
//! What only one framework knows about a name (Symfony's bundles and route
//! imports, Drupal's configuration, Magento's layouts) is asked of that
//! framework's facade.

use std::collections::HashSet;

use parking_lot::RwLock;
use tower_lsp_server::gen_lsp_types::{Location, Range};

use crate::Backend;
use crate::symbol_map::{KeyFramework, StringKeyKind, SymbolKind, SymbolMap};
use crate::text_position::LineIndex;

/// The files whose symbol maps declare a name (see
/// [`declares_names`]).
#[derive(Default)]
pub(crate) struct DeclarationIndex {
    pub(crate) uris: RwLock<HashSet<String>>,
}

/// Whether `map` declares a service ID, a container parameter, a route, a
/// translation key, a template, a Twig filter or function, a configuration
/// key, an event listener, a Messenger bus, a Drupal entity type, a Drupal
/// route, or a Drupal hook, outright or through a configurator call still
/// to be confirmed, or registers a Messenger handler, or imports routes, or
/// declares a Twig loader, or carries a Tempest route attribute.
///
/// Only the kinds `enabled` takes count: outside Symfony, a project that
/// uses Twig declares its templates, filters, and functions and nothing
/// else.  A Yii route is
/// counted whether it has a name or not, for the arguments its handler
/// reads from its path, and so is a Yii DI definition, for the class it
/// binds.
fn declares_names(map: &SymbolMap, enabled: impl Fn(StringKeyKind) -> bool) -> bool {
    let counts = |kind: StringKeyKind| match kind.framework() {
        KeyFramework::ServiceContainer
        | KeyFramework::Symfony
        | KeyFramework::Twig
        | KeyFramework::Yii
        | KeyFramework::Drupal
        | KeyFramework::Magento => enabled(kind),
        KeyFramework::Dotenv
        | KeyFramework::Laravel
        | KeyFramework::WordPress
        | KeyFramework::Tempest => false,
    };
    map.symfony.declares_names(&enabled)
        || map.tempest_routes.declares_routes()
        || (!map.routes.is_empty() && enabled(StringKeyKind::YiiRoute))
        || (map.yii.writes_definitions() && enabled(StringKeyKind::YiiDefinitionArgument))
        || (map.declares_twig_loader && enabled(StringKeyKind::TwigTemplate))
        || (map.yii.sets_unread_view_parameters() && enabled(StringKeyKind::YiiViewParameter))
        || (map.drupal.builds_route_names() && enabled(StringKeyKind::DrupalRoute))
        || map.spans.iter().any(|span| {
            matches!(
                &span.kind,
                SymbolKind::StringKey {
                    kind,
                    is_write: true,
                    ..
                } if counts(*kind)
            )
        })
        || map
            .typed_receiver_sites
            .iter()
            .any(|site| site.is_write && site.receiver.names_any(counts))
}

impl Backend {
    /// Whether the framework a string key of `kind` belongs to is the one
    /// this project uses.
    pub(crate) fn string_key_kind_enabled(&self, kind: StringKeyKind) -> bool {
        match kind.framework() {
            KeyFramework::Dotenv => {
                self.is_symfony_project() || self.resolved_class_cache.read().is_laravel_enabled()
            }
            KeyFramework::Laravel => self.resolved_class_cache.read().is_laravel_enabled(),
            KeyFramework::ServiceContainer => self.reads_service_container(),
            KeyFramework::Symfony => self.is_symfony_project(),
            KeyFramework::Twig => self.is_twig_project(),
            KeyFramework::Yii => self.is_yii_project(),
            KeyFramework::Drupal => self.is_drupal_project(),
            KeyFramework::Magento => self.is_magento_project(),
            // The hook functions' names are WordPress's own, and a project
            // that calls them is a WordPress one whatever its
            // `composer.json` says, or whether it has one at all.
            KeyFramework::WordPress | KeyFramework::Tempest => true,
        }
    }

    /// Keep the set of declaring files in step with a published symbol map.
    ///
    /// Dependencies are never part of the project's own configuration, so a
    /// vendor file that happens to be parsed is left out.
    pub(crate) fn note_declarations(&self, uri: &str, map: &SymbolMap) {
        if !self.reads_service_container()
            && !self.is_twig_project()
            && !self.is_yii_project()
            && !self.is_tempest_project()
            && !self.is_magento_project()
        {
            return;
        }
        let declares = declares_names(map, |kind| self.string_key_kind_enabled(kind))
            && !self.is_closed_drupal_test_fixture(uri)
            && !self
                .workspace
                .vendor_uri_prefixes
                .lock()
                .iter()
                .any(|prefix| uri.starts_with(prefix.as_str()));
        self.note_drupal_routes(uri, Some(map));
        self.note_drupal_theme_hook_sources(uri, Some(map));
        self.note_drupal_library_builder_sources(uri, Some(map));
        self.note_drupal_plugin_sources(uri, Some(map));
        self.note_drupal_entity_type_test_sources(uri, Some(map));
        self.note_drupal_field_sources(uri, Some(map));
        self.note_drupal_theme_suggestions(map);
        let was_declaring = self.declarations.uris.read().contains(uri);
        if was_declaring || map.symfony.keys_events_by_constant() {
            self.forget_symfony_event_constant_names();
        }
        // Only take the write lock when the answer changes.
        if was_declaring != declares {
            let mut uris = self.declarations.uris.write();
            if declares {
                uris.insert(uri.to_string());
            } else {
                uris.remove(uri);
            }
        }
        // After the declaring files, which the hook index is read from, so
        // that one read after it is dropped sees this file.
        self.note_drupal_hook_declarations(uri, Some(map));
        // After the declaring files: a lookup that reads the container's
        // new generation builds its index from them.
        self.note_container_declarations(uri, declares.then_some(map));
    }

    /// Forget a file that no longer exists.
    pub(crate) fn forget_declarations(&self, uri: &str) {
        let _fields = self.drupal_field_flush();
        self.note_drupal_routes(uri, None);
        self.note_drupal_theme_hook_sources(uri, None);
        self.note_drupal_library_builder_sources(uri, None);
        self.note_drupal_plugin_sources(uri, None);
        self.note_drupal_entity_type_test_sources(uri, None);
        self.note_drupal_field_sources(uri, None);
        if self.declarations.uris.read().contains(uri) {
            self.declarations.uris.write().remove(uri);
            self.forget_symfony_event_constant_names();
        }
        self.note_drupal_hook_declarations(uri, None);
        self.note_container_declarations(uri, None);
    }

    /// Whether the file at `uri` declares a name
    /// [`Self::visit_declaring_symbol_maps`] visits it for.
    pub(crate) fn is_declaring_uri(&self, uri: &str) -> bool {
        self.declarations.uris.read().contains(uri)
    }

    /// Visit the symbol map of every file that declares a name, in a
    /// stable order.
    pub(crate) fn visit_declaring_symbol_maps(&self, mut visit: impl FnMut(&str, &SymbolMap)) {
        let mut uris: Vec<String> = self.declarations.uris.read().iter().cloned().collect();
        uris.sort_unstable();
        for uri in uris {
            if let Some(map) = self.symbol_map_for(&uri) {
                visit(&uri, &map);
            }
        }
    }

    /// Visit every declaration of a `kind` key: the file and its symbol
    /// map, the span's byte range, and the key.  A route is visited under
    /// each name the imports that load it give it, and a service ID,
    /// parameter, translation key, or template the installed bundles
    /// declare after the project's own.
    pub(crate) fn visit_declarations(
        &self,
        kind: StringKeyKind,
        mut visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        self.visit_project_declarations(kind, &mut visit);
        self.visit_bundle_declarations(kind, &mut visit);
        self.visit_sylius_resource_declarations(kind, &mut visit);
        self.visit_magento_event_declarations(kind, &mut visit);
        self.visit_magento_config_path_declarations(kind, visit);
    }

    /// [`Self::visit_declarations`], leaving out what the installed
    /// bundles declare.
    fn visit_project_declarations(
        &self,
        kind: StringKeyKind,
        mut visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        // The configurator calls are confirmed in their own files, whose
        // offsets have nothing to do with the file a diagnostic pass may be
        // checking on this thread, so neither of its caches may answer for
        // them.
        let _isolated = (
            crate::type_engine::variable::forward_walk::suspend_diagnostic_scope(),
            crate::type_engine::resolver::with_isolated_chain_cache(),
        );
        if kind == StringKeyKind::SymfonyRoute {
            self.visit_symfony_route_declarations(visit);
            return;
        }
        let mut uris: Vec<String> = self.declarations.uris.read().iter().cloned().collect();
        uris.sort_unstable();
        // Only Symfony declares names through calls the type engine has to
        // confirm.  A Drupal project records the calls that invoke its
        // hooks, but hooks have an index of their own (see
        // `crate::drupal::hooks`), which is not read here.
        let needs_typed = match kind.framework() {
            KeyFramework::Dotenv | KeyFramework::Drupal | KeyFramework::Magento => false,
            KeyFramework::ServiceContainer => self.is_symfony_project(),
            KeyFramework::Laravel
            | KeyFramework::Symfony
            | KeyFramework::Twig
            | KeyFramework::Yii
            | KeyFramework::WordPress
            | KeyFramework::Tempest => true,
        };
        let mut event_constants =
            (kind == StringKeyKind::SymfonyEvent).then(|| self.symfony_event_constant_reader());
        for uri in uris {
            let Some(map) = self.symbol_map_for(&uri) else {
                continue;
            };
            let typed = if needs_typed {
                self.typed_receiver_spans_for(&uri, &map)
            } else {
                std::sync::Arc::default()
            };
            for span in map.spans.iter().chain(typed.iter()) {
                if let SymbolKind::StringKey {
                    kind: span_kind,
                    key,
                    is_write: true,
                    ..
                } = &span.kind
                    && *span_kind == kind
                {
                    visit(&uri, &map, span.start, span.end, key);
                }
            }
            if let Some(reader) = &mut event_constants {
                reader.visit(&uri, &map, &mut visit);
            }
        }
    }

    /// Every service ID, container parameter, route name, translation key
    /// (with its domain),
    /// translation domain, or template the project declares, sorted.
    pub(crate) fn declared_names(&self, kind: StringKeyKind) -> Vec<String> {
        self.declared_names_except(kind, None)
    }

    /// Whether the project declares a Twig loader of its own, which can
    /// serve template names no file under the Twig roots holds.
    pub(crate) fn declares_twig_loader(&self) -> bool {
        let mut declares = false;
        self.visit_declaring_symbol_maps(|_, map| declares |= map.declares_twig_loader);
        declares
    }

    /// The service IDs or parameters the project's own configuration
    /// declares, sorted, leaving out the installed bundles'.
    pub(crate) fn project_declared_names(&self, kind: StringKeyKind) -> Vec<String> {
        let mut names = Vec::new();
        self.visit_project_declarations(kind, |_, _, _, _, key| {
            names.push(key.to_string());
        });
        // The application's own Sylius resources give it services
        // (`app.repository.book`) that no file names.
        self.visit_sylius_resource_declarations(kind, |_, _, _, _, key| {
            names.push(key.to_string());
        });
        names.sort_unstable();
        names.dedup();
        names
    }

    /// [`Self::declared_names`], leaving out the declaration that
    /// starts at `except` (a file and an offset): the one being typed,
    /// which an event listener's subscription is.
    pub(crate) fn declared_names_except(
        &self,
        kind: StringKeyKind,
        except: Option<(&str, u32)>,
    ) -> Vec<String> {
        // Configuration names are declared by files no symbol map reads.
        if kind == StringKeyKind::DrupalConfigName {
            return self.drupal_config_names();
        }
        // A URL path is declared by an action class and a route together.
        if kind == StringKeyKind::MagentoUrlPath {
            return self.magento_url_paths();
        }
        // The layouts of every module declare a layout's names, and a
        // handle is declared by a file.
        if matches!(
            kind,
            StringKeyKind::MagentoBlock
                | StringKeyKind::MagentoBlockAlias
                | StringKeyKind::MagentoLayoutHandle
        ) {
            return self.magento_layout_declared_names(kind);
        }
        // A module is declared by the `registration.php` the component map
        // was read from.
        if kind == StringKeyKind::MagentoModule {
            return self.magento_module_names();
        }
        if kind == StringKeyKind::MagentoAclResource {
            return self.magento_acl_resource_names();
        }
        if kind == StringKeyKind::MagentoMenuItem {
            return self.magento_menu_item_names();
        }
        if kind == StringKeyKind::MagentoTable {
            return self.magento_table_names();
        }
        if kind == StringKeyKind::MagentoUiComponent {
            return self.magento_ui_component_names();
        }
        // A class is written as `Foo::class`, so a string the object manager
        // is given names a virtual type, which the `di.xml` files declare.
        if kind == StringKeyKind::MagentoObjectType {
            return self.magento_virtual_type_names();
        }
        if kind == StringKeyKind::TranslationDomain {
            return self.symfony_translation_domains();
        }
        let mut names = Vec::new();
        {
            // A parameter set under a name built at runtime is declared as a
            // pattern (`app.*`), which is no name anyone writes, and a route
            // is named after its controller (`App\Controller\Foo::bar`) as
            // well as by its own name, which is the one to offer.
            let is_unlisted = |key: &str| match kind {
                StringKeyKind::ContainerParameter => key.ends_with('*'),
                StringKeyKind::SymfonyRoute => key.contains('\\'),
                _ => false,
            };
            self.visit_declarations(kind, |uri, _, start, _, key| {
                if except != Some((uri, start)) && !is_unlisted(key) {
                    names.push(key.to_string());
                }
            });
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Where the project declares the service ID, container parameter,
    /// route name, translation key, translation domain, or template `key`.
    ///
    /// A service declared under its own class name is that class, and its
    /// ID is spelled as one: one with no declaration of its own (the usual
    /// autowired service) resolves to the class.  A translation domain is
    /// declared by the catalogues named after it.
    pub(crate) fn declaration_locations(&self, kind: StringKeyKind, key: &str) -> Vec<Location> {
        if kind == StringKeyKind::TranslationDomain {
            return self.symfony_domain_locations(key);
        }
        let mut found: Vec<(String, u32, u32)> = Vec::new();
        let mut collect = |uri: &str, _: &SymbolMap, start, end, declared: &str| {
            if declared == key {
                found.push((uri.to_string(), start, end));
            }
        };
        if kind == StringKeyKind::SymfonyTranslation {
            // The project's own catalogues override a bundle's message.
            let mut declared_by_project = false;
            self.visit_project_declarations(kind, |uri, map, start, end, declared| {
                declared_by_project |= declared == key;
                collect(uri, map, start, end, declared);
            });
            if !declared_by_project {
                self.visit_bundle_declarations(kind, collect);
            }
        } else {
            self.visit_declarations(kind, collect);
        }

        // Visited file by file, so each file's text is read once.
        let mut locations = Vec::with_capacity(found.len());
        for group in found.chunk_by(|a, b| a.0 == b.0) {
            let uri = &group[0].0;
            let (Some(parsed), Some(content)) =
                (crate::util::parse_url(uri), self.get_file_content_arc(uri))
            else {
                continue;
            };
            let lines = LineIndex::new(&content);
            for (_, start, end) in group {
                locations.push(Location {
                    uri: parsed.clone(),
                    range: Range {
                        start: lines.position(*start as usize),
                        end: lines.position(*end as usize),
                    },
                });
            }
        }

        if locations.is_empty()
            && kind == StringKeyKind::ServiceId
            && key.contains('\\')
            && let Some(location) = self.class_declaration_location(key)
        {
            locations.push(location);
        }
        locations
    }
}

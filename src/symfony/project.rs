//! What Symfony support keeps for the project, and the names it reads from
//! the files that declare one (see [`crate::declarations`]).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use parking_lot::RwLock;
use tower_lsp_server::gen_lsp_types::{Location, Range};

use super::{
    bundle_templates, bundles, container, form_options, kernel, route_world, sylius, translations,
};
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolMap};

/// What Symfony support keeps for the project beyond its files' symbol
/// maps.
#[derive(Default)]
pub(crate) struct SymfonyState {
    /// The routing files of dependencies, read from disk.
    pub(super) foreign_routing: route_world::ForeignRoutingFiles,
    /// The service IDs and parameters the installed bundles declare, once
    /// read.
    /// Held while they are read, so the workers that ask at once read them
    /// once.
    pub(super) bundle_declarations:
        parking_lot::Mutex<Option<std::sync::Arc<bundles::BundleDeclarations>>>,
    /// Each service ID's and parameter's declarations, by name.
    pub(super) container_index: container::ContainerIndexState,
    /// The Sylius resources the bundles and the application configure.
    pub(super) sylius: sylius::SyliusState,
    /// The catalogues the installed bundles ship.
    pub(super) bundle_catalogues: translations::BundleCatalogues,
    /// The templates the installed bundles ship.
    pub(super) bundle_templates: bundle_templates::BundleTemplates,
    /// The translation domains an undeclared key is reported in.
    pub(super) judged_translation_domains: translations::JudgedDomains,
    /// The form types and type extensions the installed packages declare.
    pub(super) vendor_form_classes: form_options::VendorFormClasses,
    /// Where the project's kernels keep their configuration.
    pub(super) kernel_config: RwLock<kernel::KernelConfig>,
    /// The names of the class constants subscribers key their maps by,
    /// built when first asked for and dropped when a file that keys by one
    /// changes.
    pub(super) event_constant_names: RwLock<Option<std::sync::Arc<crate::atom::AtomSet>>>,
}

/// The classes the constant keys of one lookup of event names have loaded,
/// by name, each fully resolved, or `None` when it does not load.
type EventConstantClasses = crate::atom::AtomMap<Option<Arc<crate::types::ClassInfo>>>;

/// Reads the event names the subscriptions keyed by a class constant
/// declare, file by file, loading each constant's class once.
pub(crate) struct EventConstantReader<'b> {
    backend: &'b Backend,
    loader: Box<crate::class_lookup::ResolvedClassLoader<'b>>,
    classes: EventConstantClasses,
}

impl EventConstantReader<'_> {
    /// Visit the event names the file `uri`'s subscriptions keyed by a
    /// class constant declare, the way [`Backend::visit_declarations`]
    /// visits a declaration.
    pub(crate) fn visit(
        &mut self,
        uri: &str,
        map: &SymbolMap,
        visit: &mut impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        for key in &map.symfony.event_constant_keys {
            if let Some(value) =
                self.backend
                    .event_constant_value(key, &self.loader, &mut self.classes)
            {
                visit(uri, map, key.start, key.end, &value);
            }
        }
    }
}

impl Backend {
    /// Whether the project builds a Symfony service container; see
    /// [`Backend::is_symfony`](crate::Backend::is_symfony).
    pub(crate) fn is_symfony_project(&self) -> bool {
        self.is_symfony.load(Ordering::Relaxed)
    }

    /// Record whether the project builds a Symfony service container, once
    /// the workspace's `composer.json` files have been read.
    pub(crate) fn set_is_symfony(&self, is_symfony: bool) {
        self.is_symfony.store(is_symfony, Ordering::Relaxed);
    }

    /// The names of the class constants the project's subscribers key their
    /// maps by, of any class.
    pub(crate) fn event_constant_names(&self) -> Arc<crate::atom::AtomSet> {
        if let Some(names) = self.symfony.event_constant_names.read().as_ref() {
            return Arc::clone(names);
        }
        let mut names = crate::atom::AtomSet::default();
        self.visit_declaring_symbol_maps(|_, map| {
            names.extend(
                map.symfony
                    .event_constant_keys
                    .iter()
                    .map(|key| key.constant),
            );
        });
        let names = Arc::new(names);
        *self.symfony.event_constant_names.write() = Some(Arc::clone(&names));
        names
    }

    /// Drop the names [`Self::event_constant_names`] built, when a file that
    /// declares a name changes.
    pub(crate) fn forget_symfony_event_constant_names(&self) {
        if self.symfony.event_constant_names.read().is_some() {
            *self.symfony.event_constant_names.write() = None;
        }
    }

    /// A reader of the event names subscriptions keyed by a class constant
    /// declare.
    pub(crate) fn symfony_event_constant_reader(&self) -> EventConstantReader<'_> {
        EventConstantReader {
            backend: self,
            loader: Box::new(self.resolved_class_loader_with(&[])),
            classes: EventConstantClasses::default(),
        }
    }

    /// How many listeners subscribe to the event `name`: every declaration
    /// of it is a subscription, and a subscription may list several.
    pub(crate) fn symfony_event_listener_count(&self, name: &str) -> usize {
        let mut listeners = 0;
        self.visit_declarations(StringKeyKind::SymfonyEvent, |_, map, start, _, declared| {
            if declared == name {
                listeners += map.symfony.event_listeners_at(start);
            }
        });
        listeners
    }

    /// Visit every event subscription keyed by a class constant that holds
    /// a plain string, among the ones `wanted` keeps: the file, the key, and
    /// the event name it declares.  Only the keys kept load their class.
    pub(crate) fn visit_event_constant_keys(
        &self,
        wanted: impl Fn(&super::EventConstantKey) -> bool,
        mut visit: impl FnMut(&str, &super::EventConstantKey, &str),
    ) {
        if !self.string_key_kind_enabled(StringKeyKind::SymfonyEvent) {
            return;
        }
        let loader = self.resolved_class_loader_with(&[]);
        let mut classes = EventConstantClasses::default();
        self.visit_declaring_symbol_maps(|uri, map| {
            for key in map
                .symfony
                .event_constant_keys
                .iter()
                .filter(|key| wanted(key))
            {
                if let Some(value) = self.event_constant_value(key, &loader, &mut classes) {
                    visit(uri, key, &value);
                }
            }
        });
    }

    /// The event name a subscription keyed by a class constant declares:
    /// the constant's value, when it is a plain string literal.  The class
    /// is read with what it inherits, so a constant from a parent or an
    /// interface counts.
    fn event_constant_value(
        &self,
        key: &super::EventConstantKey,
        loader: &crate::class_lookup::ResolvedClassLoader<'_>,
        classes: &mut EventConstantClasses,
    ) -> Option<String> {
        let class = classes
            .entry(key.class)
            .or_insert_with(|| {
                let class = loader(crate::class_lookup::Fqn::new(key.class.as_str()))?;
                Some(crate::virtual_members::resolve_class_fully_cached(
                    &class,
                    loader,
                    &self.resolved_class_cache,
                ))
            })
            .as_ref()?;
        let constant = class.get_constant(key.constant.as_str())?;
        if constant.is_enum_case {
            return None;
        }
        let value = constant.value.as_deref()?.trim();
        // A constant's initializer cannot interpolate, so a double-quoted
        // string is a plain one too, with its escapes decoded.
        crate::text_scan::unquote_php_string(value)?;
        crate::text_scan::decode_php_string_literal(value).map(std::borrow::Cow::into_owned)
    }

    /// Visit every route the project declares, under each name the imports
    /// that load it give it (see [`route_world`]).
    pub(crate) fn visit_symfony_route_declarations(
        &self,
        visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        let world = self.symfony_route_world();
        self.visit_route_declarations(&world, visit);
    }

    /// Every route name the project declares, sorted, with the world they
    /// were read from, which tells which of the names nothing declares
    /// are mistakes.
    pub(crate) fn symfony_routes(&self) -> (Vec<String>, route_world::RouteWorld) {
        // See `visit_declarations`.
        let _isolated = (
            crate::type_engine::variable::forward_walk::suspend_diagnostic_scope(),
            crate::type_engine::resolver::with_isolated_chain_cache(),
        );
        let world = self.symfony_route_world();
        let mut names = Vec::new();
        self.visit_route_declarations(&world, |_, _, _, _, name| names.push(name.to_string()));
        names.sort_unstable();
        names.dedup();
        (names, world)
    }

    /// Every translation domain the project declares, sorted.
    pub(crate) fn symfony_translation_domains(&self) -> Vec<String> {
        let mut names = Vec::new();
        self.visit_declarations(StringKeyKind::SymfonyTranslation, |_, _, _, _, key| {
            let (domain, _) = translations::split_translation_key(key);
            if names.last().is_none_or(|last: &String| last != domain) {
                names.push(domain.to_string());
            }
        });
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The messages the project declares in the translation domain
    /// `domain`, sorted.
    pub(crate) fn symfony_translation_messages(&self, domain: &str) -> Vec<String> {
        let mut messages = Vec::new();
        self.visit_declarations(StringKeyKind::SymfonyTranslation, |_, _, _, _, key| {
            let (declared, message) = translations::split_translation_key(key);
            if declared == domain {
                messages.push(message.to_string());
            }
        });
        messages.sort_unstable();
        messages.dedup();
        messages
    }

    /// The catalogues that declare the translation domain `domain`, each
    /// located at its start: the project's own, or else the ones the
    /// installed bundles ship.
    pub(crate) fn symfony_domain_locations(&self, domain: &str) -> Vec<Location> {
        let mut uris: Vec<String> = self
            .declarations
            .uris
            .read()
            .iter()
            .filter(|uri| translations::catalogue_domain(uri) == Some(domain))
            .cloned()
            .collect();
        if uris.is_empty() && self.is_symfony_project() {
            uris.extend(
                self.symfony_bundle_catalogues()
                    .iter()
                    .map(|(uri, _)| uri)
                    .filter(|uri| translations::catalogue_domain(uri) == Some(domain))
                    .cloned(),
            );
        }
        uris.sort_unstable();
        uris.iter()
            .filter_map(|uri| crate::util::parse_url(uri))
            .map(|uri| Location {
                uri,
                range: Range::default(),
            })
            .collect()
    }
}

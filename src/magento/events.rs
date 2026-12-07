//! Magento's events: the names each module's `events.xml` attaches
//! observers to, and the event manager's `dispatch()` calls that fire them.
//!
//! ```xml
//! <event name="acme_cart_checked_out">
//!     <observer name="acme_notify" instance="Acme\Shop\Observer\Notify"/>
//! </event>
//! ```
//!
//! A module's `etc/events.xml` holds the global configuration and its
//! `etc/<area>/events.xml` an area's, merged over it.  Magento merges the
//! observers of one event by name, so a later declaration of an observer
//! replaces its class or disables it.
//!
//! The names are [`StringKeyKind::MagentoEvent`] keys: an `<event>`
//! declares one and a `dispatch()` reads one, so completion, navigation,
//! and Find References go through the same string-key paths as every other
//! framework's names.  The `events.xml` files of the modules in `vendor/`,
//! which no workspace walk reads, are read here for every module the
//! component map lists, on first use, and kept until one of them or the
//! module order changes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{
    CompletionResponse, Diagnostic, DiagnosticSeverity, Location, Position, Range,
};

use super::Area;
use super::di::{di_name, module_config_paths};
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolMap, SymbolSpan};
use crate::types::ClassLikeKind;
use crate::xml::{XmlEvent, read};

/// The file name of the event configuration.
pub(crate) const EVENTS_FILE: &str = "events.xml";

/// What an observer's class has to implement for Magento to run it.
const OBSERVER_INTERFACE: &str = "Magento\\Framework\\Event\\ObserverInterface";

/// Diagnostic code for an observer Magento cannot run.
pub(crate) const INVALID_MAGENTO_OBSERVER_CODE: &str = "invalid_magento_observer";

/// Whether `uri` names an `events.xml`.
pub(crate) fn is_events_uri(uri: &str) -> bool {
    uri.ends_with("/events.xml")
}

/// The class an observer names, without a leading `\`, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Instance {
    pub(crate) class: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// One `<observer>` of an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ObserverEntry {
    pub(crate) name: String,
    /// Where the name is written.
    pub(crate) name_start: usize,
    pub(crate) name_end: usize,
    pub(crate) name_range: Range,
    pub(crate) instance: Option<Instance>,
    /// Whether it says `disabled="true"`, which is the only spelling
    /// Magento's converter takes.
    pub(crate) disabled: bool,
}

/// One `<event>`: its name, where the name is written, and its observers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EventEntry {
    pub(crate) name: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) observers: Vec<ObserverEntry>,
}

/// Read the events `content`, an `events.xml`, attaches observers to, as
/// `Event\Config\Converter` reads them: every `<event>` with a name, and
/// each `<observer>` directly inside it that has a name.
pub(crate) fn read_events(content: &str) -> Vec<EventEntry> {
    let mut events = Vec::new();
    let mut open: Option<EventEntry> = None;
    // How deep inside the open event the reader is, so that only its own
    // children count as its observers.
    let mut depth = 0usize;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) if element.name() == "event" && open.is_none() => {
                let Some(name) = element.attribute(&["name"]) else {
                    continue;
                };
                if name.value.is_empty() {
                    continue;
                }
                let entry = EventEntry {
                    name: name.value.into_owned(),
                    start: name.start,
                    end: name.end,
                    observers: Vec::new(),
                };
                if element.is_empty {
                    events.push(entry);
                } else {
                    open = Some(entry);
                    depth = 0;
                }
            }
            XmlEvent::Start(element) => {
                let Some(entry) = open.as_mut() else {
                    continue;
                };
                if depth == 0
                    && element.name() == "observer"
                    && let Some(name) = element.attribute(&["name"])
                {
                    let instance = element.attribute(&["instance"]).and_then(|value| {
                        let value = value.trimmed(content)?;
                        let class = di_name(&value.value);
                        (!class.is_empty()).then(|| Instance {
                            class: class.to_string(),
                            start: value.end - class.len(),
                            end: value.end,
                        })
                    });
                    entry.observers.push(ObserverEntry {
                        name_start: name.start,
                        name_end: name.end,
                        name_range: crate::text_position::byte_range_to_lsp_range(
                            content, name.start, name.end,
                        ),
                        name: name.value.into_owned(),
                        instance,
                        disabled: element
                            .attribute(&["disabled"])
                            .is_some_and(|value| value.value == "true"),
                    });
                }
                if !element.is_empty {
                    depth += 1;
                }
            }
            XmlEvent::End("event") if depth == 0 => {
                if let Some(entry) = open.take() {
                    events.push(entry);
                }
            }
            XmlEvent::End(_) if open.is_some() => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    events.extend(open);
    events
}

/// The spans of the event names `content`, an `events.xml`, declares, and
/// of the names of their observers.
pub(crate) fn event_spans(content: &str) -> Vec<SymbolSpan> {
    let events = read_events(content);
    let mut spans: Vec<SymbolSpan> = events
        .iter()
        .map(|event| SymbolSpan {
            start: event.start as u32,
            end: event.end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::MagentoEvent,
                key: event.name.clone(),
                is_write: true,
                is_optional: false,
            },
        })
        .collect();
    let positions = events
        .iter()
        .flat_map(|event| &event.observers)
        .map(|observer| (observer.name_start, observer.name_end));
    spans.extend(super::declaration_names::name_spans(
        super::declaration_names::NamedKind::Observer,
        observer_declarations("", None, &events)
            .zip(positions)
            .map(|(declaration, (start, end))| (declaration, start, end)),
    ));
    spans
}

/// Where the event name being typed at `cursor` starts, when `cursor` is
/// inside the `name` attribute of an `<event>` tag.
fn event_name_start(content: &str, cursor: usize) -> Option<usize> {
    let before = content.get(..cursor)?;
    let tag = before.rfind('<')?;
    let inside = &before[tag + 1..];
    if inside.contains('>') {
        return None;
    }
    let rest = inside.strip_prefix("event")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let at = rest.rfind("name")?;
    if !rest[..at].ends_with(char::is_whitespace) {
        return None;
    }
    let value = rest[at + "name".len()..].trim_start().strip_prefix('=')?;
    let value = value.trim_start();
    let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let typed = &value[1..];
    if typed.contains(quote) {
        return None;
    }
    Some(cursor - typed.len())
}

/// One `events.xml` in load order: its URI, the area it configures (`None`
/// for the global configuration), what it declares, and its spans.
struct EventsSource {
    uri: String,
    area: Option<Area>,
    events: Vec<EventEntry>,
    map: Arc<SymbolMap>,
}

/// The events of every `events.xml` a project loads.
#[derive(Default)]
pub(crate) struct EventsConfig {
    sources: Vec<EventsSource>,
    /// The events each class observes, by the class an observer names (a
    /// virtual type's being its class), as (source, event) indices.
    observed_by: HashMap<String, Vec<(u32, u32)>>,
}

impl EventsConfig {
    /// Every `<observer>` of every `events.xml`, in load order.
    pub(crate) fn observer_declarations(
        &self,
    ) -> impl Iterator<Item = super::declaration_names::NameDeclaration<'_>> {
        self.sources
            .iter()
            .flat_map(|source| observer_declarations(&source.uri, source.area, &source.events))
    }
}

/// The `<observer>`s of `events`, those of the `events.xml` at `uri`, which
/// configures `area`.
pub(crate) fn observer_declarations<'a>(
    uri: &'a str,
    area: Option<Area>,
    events: &'a [EventEntry],
) -> impl Iterator<Item = super::declaration_names::NameDeclaration<'a>> {
    events.iter().flat_map(move |event| {
        event
            .observers
            .iter()
            .map(move |observer| super::declaration_names::NameDeclaration {
                uri,
                area,
                owner: &event.name,
                name: &observer.name,
                class: observer
                    .instance
                    .as_ref()
                    .map(|instance| instance.class.as_str()),
                disabled: observer.disabled,
                range: observer.name_range,
            })
    })
}

/// What the project's `events.xml` files declare, kept between requests.
#[derive(Default)]
pub(crate) struct EventsState {
    config: RwLock<Option<Arc<EventsConfig>>>,
    /// Held while the configuration is assembled, so that it is read once.
    building: Mutex<()>,
}

impl EventsState {
    /// Forget everything, for a change to an `events.xml`, to the modules,
    /// or to their order.
    pub(crate) fn clear(&self) {
        *self.config.write() = None;
    }
}

/// An observer as the merged configuration of one scope has it.
struct MergedObserver<'a> {
    class: Option<&'a str>,
    disabled: bool,
}

impl Backend {
    /// What the `events.xml` files of the workspace's Magento projects
    /// declare.  Empty outside a Magento project.
    pub(super) fn magento_events(&self) -> Arc<EventsConfig> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.events;
        if let Some(config) = state.config.read().as_ref() {
            return Arc::clone(config);
        }
        let _building = state.building.lock();
        if let Some(config) = state.config.read().as_ref() {
            return Arc::clone(config);
        }
        let config = Arc::new(self.assemble_events_config());
        *state.config.write() = Some(Arc::clone(&config));
        config
    }

    fn assemble_events_config(&self) -> EventsConfig {
        let components = self.magento_components();
        let sequences = self.module_sequences(&components);
        let paths: Vec<(PathBuf, Option<Area>)> = module_config_paths(
            &components,
            |module| sequences.get(&module.name).cloned().unwrap_or_default(),
            EVENTS_FILE,
        );
        let sources: Vec<EventsSource> = paths
            .into_iter()
            .filter_map(|(path, area)| {
                let uri = crate::util::path_to_uri(&path);
                let content = self.content_at_path(&path)?;
                let events = read_events(&content);
                let mut map = SymbolMap {
                    spans: event_spans(&content),
                    source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
                    ..SymbolMap::default()
                };
                map.rebuild_span_indices();
                Some(EventsSource {
                    uri,
                    area,
                    events,
                    map: Arc::new(map),
                })
            })
            .collect();
        let mut observed_by: HashMap<String, Vec<(u32, u32)>> = HashMap::new();
        for (at, source) in sources.iter().enumerate() {
            for (index, event) in source.events.iter().enumerate() {
                for observer in &event.observers {
                    let Some(instance) = &observer.instance else {
                        continue;
                    };
                    let class = self
                        .magento_virtual_type_class(&instance.class)
                        .unwrap_or_else(|| instance.class.clone());
                    let known = observed_by.entry(class).or_default();
                    if !known.contains(&(at as u32, index as u32)) {
                        known.push((at as u32, index as u32));
                    }
                }
            }
        }
        EventsConfig {
            sources,
            observed_by,
        }
    }

    /// Forget what a changed `events.xml` or `module.xml` declared, so that
    /// the configuration is read again on next use, and the classes a
    /// changed `di.xml` may make the virtual types observers name.
    pub(crate) fn note_magento_events_change(&self, uri: &str) {
        if is_events_uri(uri) || uri.ends_with("/module.xml") || super::di::is_di_uri(uri) {
            self.magento.events.clear();
        }
    }

    /// Visit every declaration of a Magento event name the `events.xml`
    /// files make that no file of the workspace index holds, as
    /// [`Self::visit_symfony_declarations`] visits them: the modules in
    /// `vendor/`, and the project's own before the index has them.
    pub(crate) fn visit_magento_event_declarations(
        &self,
        kind: StringKeyKind,
        mut visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        if kind != StringKeyKind::MagentoEvent || !self.is_magento_project() {
            return;
        }
        let config = self.magento_events();
        let spellings = self.declaring_uri_spellings();
        for source in &config.sources {
            if self.is_declaring_component_uri(&source.uri, &spellings) {
                continue;
            }
            for event in &source.events {
                visit(
                    &source.uri,
                    &source.map,
                    event.start as u32,
                    event.end as u32,
                    &event.name,
                );
            }
        }
    }

    /// The places in the workspace that dispatch the event `name`.
    pub(crate) fn magento_event_dispatch_locations(&self, name: &str) -> Vec<Location> {
        let kind = StringKeyKind::MagentoEvent;
        let reference_key = crate::reference_index::string_key_reference_key(kind, name);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        crate::virtual_members::laravel::find_laravel_string_key_references(
            self, &kind, name, "", &snapshot, false,
        )
    }

    /// The `events.xml` files that observe the event `name`, those in
    /// `vendor/` included.
    pub(crate) fn magento_event_observer_uris(&self, name: &str) -> Vec<String> {
        self.magento_events()
            .sources
            .iter()
            .filter(|source| {
                source
                    .events
                    .iter()
                    .any(|event| event.name.eq_ignore_ascii_case(name))
            })
            .map(|source| source.uri.clone())
            .collect()
    }

    /// The events the class `fqn` observes, each with where an
    /// `events.xml` attaches it, the first declaration of each name.
    pub(crate) fn magento_events_observed_by(&self, fqn: &str) -> Vec<(String, Location)> {
        if !self.is_magento_project() {
            return Vec::new();
        }
        let config = self.magento_events();
        let mut out: Vec<(String, Location)> = Vec::new();
        for (source, event) in config.observed_by.get(di_name(fqn)).into_iter().flatten() {
            let source = &config.sources[*source as usize];
            let event = &source.events[*event as usize];
            if out
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(&event.name))
            {
                continue;
            }
            let Some(uri) = crate::util::parse_url(&source.uri) else {
                continue;
            };
            let range = self
                .get_file_content_arc(&source.uri)
                .map(|content| {
                    crate::text_position::byte_range_to_lsp_range(&content, event.start, event.end)
                })
                .unwrap_or_default();
            out.push((event.name.clone(), Location { uri, range }));
        }
        out
    }

    /// The hover text of the event `name`: the observers Magento runs for
    /// it, the global ones first, then what each area changes.
    pub(crate) fn magento_event_detail(&self, name: &str) -> String {
        let config = self.magento_events();
        // Each scope's observers by name, in the order they are first
        // declared.  Magento merges an area's configuration over the global
        // one, so an area's lines below only say what it changes.
        let mut global: Vec<(&str, MergedObserver<'_>)> = Vec::new();
        let mut areas: Vec<(Area, Vec<(&str, MergedObserver<'_>)>)> = Vec::new();
        for source in &config.sources {
            let scope = match source.area {
                None => &mut global,
                Some(area) => match areas.iter().position(|(known, _)| *known == area) {
                    Some(at) => &mut areas[at].1,
                    None => {
                        areas.push((area, Vec::new()));
                        &mut areas.last_mut().expect("just pushed").1
                    }
                },
            };
            for event in &source.events {
                if !event.name.eq_ignore_ascii_case(name) {
                    continue;
                }
                for observer in &event.observers {
                    let merged = match scope.iter().position(|(known, _)| *known == observer.name) {
                        Some(at) => &mut scope[at].1,
                        None => {
                            scope.push((
                                observer.name.as_str(),
                                MergedObserver {
                                    class: None,
                                    disabled: false,
                                },
                            ));
                            &mut scope.last_mut().expect("just pushed").1
                        }
                    };
                    if let Some(instance) = &observer.instance {
                        merged.class = Some(instance.class.as_str());
                    }
                    merged.disabled = observer.disabled;
                }
            }
        }
        // Each line, and whether it names an observer that runs rather
        // than one an area disables.
        let mut lines: Vec<(bool, String)> = Vec::new();
        for (observer, merged) in &global {
            if let (Some(class), false) = (merged.class, merged.disabled) {
                lines.push((true, format!("- `{observer}`: `\\{class}`")));
            }
        }
        for (area, scope) in &areas {
            for (observer, merged) in scope {
                let in_global = global.iter().find(|(known, _)| known == observer);
                let class = merged
                    .class
                    .or_else(|| in_global.and_then(|(_, global)| global.class));
                let area = area.folder();
                if merged.disabled {
                    if in_global.is_some_and(|(_, global)| !global.disabled) {
                        lines.push((
                            false,
                            format!("- `{observer}` is disabled in the `{area}` area"),
                        ));
                    }
                } else if let Some(class) = class
                    && in_global
                        .is_none_or(|(_, global)| global.disabled || global.class != Some(class))
                {
                    lines.push((
                        true,
                        format!("- `{observer}`: `\\{class}`, in the `{area}` area"),
                    ));
                }
            }
        }
        if lines.is_empty() {
            return "No observer in the project observes it".to_string();
        }
        let heading = match lines.iter().filter(|(runs, _)| *runs).count() {
            1 => "1 observer:".to_string(),
            count => format!("{count} observers:"),
        };
        let lines: Vec<String> = lines.into_iter().map(|(_, line)| line).collect();
        format!("{heading}\n\n{}", lines.join("\n"))
    }

    /// Complete the event name of an `<event>` in an `events.xml` with the
    /// names other `events.xml` files observe.
    pub(crate) fn magento_events_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() || !is_events_uri(uri) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = event_name_start(content, cursor)?;
        self.symfony_key_response(
            uri,
            StringKeyKind::MagentoEvent,
            content,
            start,
            cursor,
            position,
        )
    }

    /// Report the observers of an `events.xml` whose class Magento cannot
    /// run: one that does not implement `ObserverInterface`.  An observer
    /// whose class or one of its ancestors does not load is left alone, as
    /// is a disabled one, which never runs.
    pub(crate) fn collect_magento_events_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_magento_project() || !is_events_uri(uri) {
            return;
        }
        let events = read_events(content);
        let loader = self.resolved_class_loader_with(&[]);
        for event in &events {
            for observer in &event.observers {
                let Some(instance) = observer.instance.as_ref().filter(|_| !observer.disabled)
                else {
                    continue;
                };
                let class_name = self
                    .magento_virtual_type_class(&instance.class)
                    .unwrap_or_else(|| instance.class.clone());
                let Some(class) = loader(Fqn::new(&class_name)) else {
                    continue;
                };
                // The object manager builds an interface's preference, which
                // is the class to judge.
                if class.kind == ClassLikeKind::Interface
                    || crate::class_lookup::is_subtype_of(&class, OBSERVER_INTERFACE, &loader)
                    || crate::diagnostics::member_lookup::has_unloadable_ancestor(&class, &loader)
                {
                    continue;
                }
                let Some(range) =
                    self.offset_range_to_lsp_range(uri, content, instance.start, instance.end)
                else {
                    continue;
                };
                out.push(crate::diagnostics::helpers::make_diagnostic(
                    range,
                    DiagnosticSeverity::Warning,
                    INVALID_MAGENTO_OBSERVER_CODE,
                    format!(
                        "Magento never runs the observer '{}': {} does not implement {OBSERVER_INTERFACE}",
                        observer.name,
                        class.fqn()
                    ),
                ));
            }
        }
        self.collect_disabled_observer_diagnostics(uri, content, &events, out);
        self.collect_replaced_observer_diagnostics(uri, content, out);
    }

    /// Report the observers `events`, those of the `events.xml` at `uri`,
    /// disable by a name no `events.xml` gives an observer of their event
    /// where the declaration reaches it: an area's file reaches the global
    /// observers and its area's, and a global file every one, since each
    /// area's configuration is merged over the global one.  Such a
    /// declaration turns nothing off, and Magento says nothing.
    ///
    /// Left alone until Magento's own modules are installed, since theirs
    /// are the observers a project turns off.
    fn collect_disabled_observer_diagnostics(
        &self,
        uri: &str,
        content: &str,
        events: &[EventEntry],
        out: &mut Vec<Diagnostic>,
    ) {
        let disables = || {
            events.iter().flat_map(|event| {
                event
                    .observers
                    .iter()
                    .filter(|observer| observer.disabled && observer.instance.is_none())
                    .map(move |observer| (event, observer))
            })
        };
        if disables().next().is_none() || !self.magento_core_installed() {
            return;
        }
        let area = Area::of_config_uri(uri);
        let config = self.magento_events();
        let gives = |events: &[EventEntry], event_name: &str, observer_name: &str| {
            events.iter().any(|event| {
                event.name.eq_ignore_ascii_case(event_name)
                    && event.observers.iter().any(|observer| {
                        observer.name == observer_name && observer.instance.is_some()
                    })
            })
        };
        for (event, observer) in disables() {
            if gives(events, &event.name, &observer.name)
                || config
                    .sources
                    .iter()
                    .filter(|source| area.is_none() || source.area.is_none() || source.area == area)
                    .any(|source| gives(&source.events, &event.name, &observer.name))
            {
                continue;
            }
            let Some(range) = self.offset_range_to_lsp_range(
                uri,
                content,
                observer.name_start,
                observer.name_end,
            ) else {
                continue;
            };
            let scope = area
                .map(|area| format!(" globally or in the {} area", area.folder()))
                .unwrap_or_default();
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                INVALID_MAGENTO_OBSERVER_CODE,
                format!(
                    "No observer '{}' of the event '{}' is declared{scope}, so this disables nothing",
                    observer.name, event.name
                ),
            ));
        }
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;

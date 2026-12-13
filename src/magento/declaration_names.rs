//! The names of plugins and observers: a plugin is known by its name on the
//! type it is registered on, and an observer by its name on its event.
//!
//! ```xml
//! <!-- Acme_Shop's etc/events.xml -->
//! <event name="catalog_product_save_after">
//!     <observer name="inventory" instance="Acme\Shop\Observer\Sync"/>
//! </event>
//! ```
//!
//! Magento merges the configuration by those names (the `idAttributes` of
//! `ObjectManager\Config\Reader\Dom` and `Event\Config\Reader`): a later
//! declaration of a name on the same type or event changes the earlier one,
//! and one that gives another class replaces it, so the earlier class never
//! runs.  The files are merged in module order, each area's over the global
//! configuration, and within one file a later declaration of a name
//! replaces an earlier one too.
//!
//! The names are [`StringKeyKind::MagentoPlugin`] and
//! [`StringKeyKind::MagentoObserver`] keys, `Owner::name` (see
//! [`name_key`]), which every declaration writes.  The name of a
//! declaration leads to the declarations it is merged over, and Find
//! References lists every declaration of the name on its type or event.

use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity, Location, Range};

use super::Area;
use super::di::di_name;
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};

/// Diagnostic code for a plugin declaration that replaces another one's
/// class.
pub(crate) const REPLACED_MAGENTO_PLUGIN_CODE: &str = "replaced_magento_plugin";

/// Diagnostic code for an observer declaration that replaces another one's
/// class.
pub(crate) const REPLACED_MAGENTO_OBSERVER_CODE: &str = "replaced_magento_observer";

/// Which of the two named declarations a name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NamedKind {
    /// A `<plugin>` of a `di.xml`, named on its type.
    Plugin,
    /// An `<observer>` of an `events.xml`, named on its event.
    Observer,
}

impl NamedKind {
    /// The kind of string key its names are.
    pub(crate) fn of_string_key(kind: StringKeyKind) -> Option<Self> {
        match kind {
            StringKeyKind::MagentoPlugin => Some(Self::Plugin),
            StringKeyKind::MagentoObserver => Some(Self::Observer),
            _ => None,
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Observer => "observer",
        }
    }

    /// What the name is on: `on Acme\Cart` or `of the event 'acme_saved'`.
    fn owner_phrase(self, owner: &str) -> String {
        match self {
            Self::Plugin => format!("on {owner}"),
            Self::Observer => format!("of the event '{owner}'"),
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Plugin => REPLACED_MAGENTO_PLUGIN_CODE,
            Self::Observer => REPLACED_MAGENTO_OBSERVER_CODE,
        }
    }
}

/// The key of the name `name` on `owner`, a type or an event.  Neither a
/// class nor an event name holds `::`.
pub(crate) fn name_key(owner: &str, name: &str) -> String {
    format!("{owner}::{name}")
}

/// The owner and the name of the key `key`.
pub(crate) fn split_name_key(key: &str) -> Option<(&str, &str)> {
    key.split_once("::")
}

/// One declaration of a plugin or an observer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NameDeclaration<'a> {
    /// The file that makes it.
    pub(crate) uri: &'a str,
    /// The area that file configures, `None` for the global configuration.
    pub(crate) area: Option<Area>,
    /// The type or the event the name is on.
    pub(crate) owner: &'a str,
    pub(crate) name: &'a str,
    /// The class it gives, as the file writes it.
    pub(crate) class: Option<&'a str>,
    pub(crate) disabled: bool,
    /// Where its name is written.
    pub(crate) range: Range,
}

impl NameDeclaration<'_> {
    fn location(&self) -> Option<Location> {
        Some(Location {
            uri: crate::util::parse_url(self.uri)?,
            range: self.range,
        })
    }

    fn is_named(&self, owner: &str, name: &str) -> bool {
        self.owner == owner && self.name == name
    }

    /// Whether this declaration is merged over `earlier`, one that comes
    /// before it in load order: one of the same name in the same
    /// configuration, or in the global one, which each area's is merged
    /// over.
    fn is_merged_over(&self, earlier: &NameDeclaration<'_>) -> bool {
        self.is_named(earlier.owner, earlier.name)
            && (earlier.area.is_none() || earlier.area == self.area)
    }
}

/// Whether two classes a configuration file writes are the same.
fn same_class(a: &str, b: &str) -> bool {
    di_name(a).eq_ignore_ascii_case(di_name(b))
}

/// The spans of the names `declarations`, those of one file, write.
pub(crate) fn name_spans<'a>(
    kind: NamedKind,
    declarations: impl Iterator<Item = (NameDeclaration<'a>, usize, usize)>,
) -> Vec<SymbolSpan> {
    let string_key_kind = match kind {
        NamedKind::Plugin => StringKeyKind::MagentoPlugin,
        NamedKind::Observer => StringKeyKind::MagentoObserver,
    };
    declarations
        .filter(|(declaration, ..)| !declaration.owner.is_empty() && !declaration.name.is_empty())
        .map(|(declaration, start, end)| SymbolSpan {
            start: start as u32,
            end: end as u32,
            kind: SymbolKind::StringKey {
                kind: string_key_kind,
                key: name_key(declaration.owner, declaration.name),
                is_write: true,
                is_optional: false,
            },
        })
        .collect()
}

impl Backend {
    /// Call `visit` with every declaration of `kind` the project's
    /// configuration files make, in load order.
    fn with_magento_name_declarations<R>(
        &self,
        kind: NamedKind,
        visit: impl FnOnce(&mut dyn Iterator<Item = NameDeclaration<'_>>) -> R,
    ) -> R {
        match kind {
            NamedKind::Plugin => {
                let config = self.magento_di();
                visit(&mut config.plugin_declarations())
            }
            NamedKind::Observer => {
                let config = self.magento_events();
                visit(&mut config.observer_declarations())
            }
        }
    }

    /// Where the name `key` of `kind` (a plugin's or an observer's) is
    /// declared, in load order: every declaration of it on its type or
    /// event.
    pub(crate) fn magento_name_locations(&self, kind: StringKeyKind, key: &str) -> Vec<Location> {
        let Some(kind) = NamedKind::of_string_key(kind) else {
            return Vec::new();
        };
        let Some((owner, name)) = split_name_key(key) else {
            return Vec::new();
        };
        if !self.is_magento_project() {
            return Vec::new();
        }
        self.with_magento_name_declarations(kind, |declarations| {
            declarations
                .filter(|declaration| declaration.is_named(owner, name))
                .filter_map(|declaration| declaration.location())
                .collect()
        })
    }

    /// The places that name `key`: every declaration of it, those the
    /// workspace index holds first.
    pub(crate) fn magento_name_references(
        &self,
        string_key_kind: StringKeyKind,
        key: &str,
    ) -> Vec<Location> {
        let reference_key = crate::reference_index::string_key_reference_key(string_key_kind, key);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        let mut locations =
            crate::references::find_string_key_usages(&string_key_kind, key, self, &snapshot, true);
        // An open file's URI is the client's spelling of the path, which on
        // Windows can differ from the canonical one the configuration holds.
        for location in self.magento_name_locations(string_key_kind, key) {
            let canonical = crate::util::canonical_uri(location.uri.as_str());
            if !locations.iter().any(|found| {
                found.range == location.range
                    && (found.uri == location.uri
                        || crate::util::canonical_uri(found.uri.as_str()) == canonical)
            }) {
                locations.push(location);
            }
        }
        locations
    }

    /// Go to the declarations the declaration of the name `key` at
    /// `offset` in `uri` is merged over.  A declaration that is merged over
    /// none leads to itself, which editors take as a cue to list its
    /// references.  `None` when `kind` is not that of a plugin's or an
    /// observer's name.
    pub(crate) fn magento_name_definitions(
        &self,
        kind: StringKeyKind,
        key: &str,
        uri: &str,
        offset: u32,
    ) -> Option<Vec<Location>> {
        let kind = NamedKind::of_string_key(kind)?;
        Some(self.name_definitions(kind, key, uri, offset))
    }

    fn name_definitions(
        &self,
        kind: NamedKind,
        key: &str,
        uri: &str,
        offset: u32,
    ) -> Vec<Location> {
        let Some((owner, name)) = split_name_key(key) else {
            return Vec::new();
        };
        let Some(content) = self.get_file_content_arc(uri) else {
            return Vec::new();
        };
        let position = crate::text_position::offset_to_position(&content, offset as usize);
        let own = self.own_name_declarations(kind, uri, &content);
        let Some(at) = own.declarations().iter().position(|declaration| {
            declaration.is_named(owner, name)
                && declaration.range.start <= position
                && position <= declaration.range.end
        }) else {
            return Vec::new();
        };
        let declarations = own.declarations();
        let current = declarations[at];
        let canonical = crate::util::canonical_uri(uri);
        let mut locations: Vec<Location> = self
            .merged_over(kind, (uri, &canonical), &declarations, at, true)
            .iter()
            .filter_map(OwnedDeclaration::location)
            .collect();
        if locations.is_empty() {
            locations.extend(current.location());
        }
        locations
    }

    /// What the file at `uri`, of `kind`, declares, read from `content`.
    fn own_name_declarations(&self, kind: NamedKind, uri: &str, content: &str) -> OwnDeclarations {
        match kind {
            NamedKind::Plugin => OwnDeclarations::Plugins {
                uri: uri.to_string(),
                area: Area::of_config_uri(uri),
                file: super::di::read_di_file(content),
            },
            NamedKind::Observer => OwnDeclarations::Observers {
                uri: uri.to_string(),
                area: Area::of_config_uri(uri),
                events: super::events::read_events(content),
            },
        }
    }

    /// The declarations `own[at]`, one the file at `uri` makes, is merged
    /// over, in load order, owned so that they outlive the configuration.
    ///
    /// With `changes`, a global declaration that gives no class, which only
    /// disables the name or changes what it sets, reaches every area's
    /// declarations too: Magento merges each area's configuration over the
    /// global one key by key, so what the area leaves unset the global one
    /// gives it.  A class an area gives always wins over the global one.
    ///
    /// They are taken from the project's configuration, where the file has
    /// its place in load order.  A file the configuration does not read (in
    /// no module the project registers) is merged over its own earlier
    /// declarations only.
    ///
    /// `file` is the file's URI as given and as spelled canonically.
    fn merged_over(
        &self,
        kind: NamedKind,
        file: (&str, &str),
        own: &[NameDeclaration<'_>],
        at: usize,
        changes: bool,
    ) -> Vec<OwnedDeclaration> {
        let current = own[at];
        let (uri, canonical) = file;
        let is_this_file =
            |other: &str| other == uri || crate::util::canonical_uri(other) == canonical;
        let reaches_areas = changes && current.area.is_none() && current.class.is_none();
        let from_config: Option<Vec<OwnedDeclaration>> =
            self.with_magento_name_declarations(kind, |declarations| {
                let mut merged_over: Vec<OwnedDeclaration> = Vec::new();
                let mut found = false;
                for declaration in declarations {
                    if !declaration.is_named(current.owner, current.name) {
                        continue;
                    }
                    if is_this_file(declaration.uri) && declaration.range == current.range {
                        found = true;
                    } else if (!found && current.is_merged_over(&declaration))
                        || (reaches_areas && declaration.area.is_some())
                    {
                        merged_over.push(OwnedDeclaration::of(&declaration));
                    }
                    if found && !reaches_areas {
                        break;
                    }
                }
                found.then_some(merged_over)
            });
        from_config.unwrap_or_else(|| {
            own[..at]
                .iter()
                .filter(|declaration| current.is_merged_over(declaration))
                .map(OwnedDeclaration::of)
                .collect()
        })
    }

    /// Report each declaration of `content`, the configuration file of
    /// `kind` at `uri`, that gives a class where an earlier declaration of
    /// its name gave another one, which then never runs.  A declaration that
    /// gives the same class, gives none (to change a sort order, say), or
    /// disables the name replaces it on purpose and is left alone, and so
    /// does one that replaces its own module's from another file, as a
    /// module gives an area a class of its own.
    fn collect_replaced_name_diagnostics(
        &self,
        kind: NamedKind,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let own = self.own_name_declarations(kind, uri, content);
        let declarations = own.declarations();
        fn gives_class<'a>(declaration: &NameDeclaration<'a>) -> Option<&'a str> {
            declaration.class.filter(|_| !declaration.disabled)
        }
        if !declarations
            .iter()
            .any(|declaration| gives_class(declaration).is_some())
        {
            return;
        }
        let canonical = crate::util::canonical_uri(uri);
        let components = self.magento_components();
        let module_of = |uri: &str| {
            crate::util::uri_to_path(uri).and_then(|path| {
                components
                    .module_at(&path)
                    .map(|module| module.name.clone())
            })
        };
        let own_module = module_of(uri);
        for (at, declaration) in declarations.iter().enumerate() {
            let Some(class) = gives_class(declaration) else {
                continue;
            };
            let earlier = self.merged_over(kind, (uri, &canonical), &declarations, at, false);
            let Some(replaced) = earlier.iter().rev().find(|earlier| earlier.class.is_some())
            else {
                continue;
            };
            let replaced_class = replaced.class.as_deref().unwrap_or_default();
            if same_class(replaced_class, class) {
                continue;
            }
            let noun = kind.noun();
            let name = declaration.name;
            let owner = kind.owner_phrase(declaration.owner);
            let same_file =
                replaced.uri == uri || crate::util::canonical_uri(&replaced.uri) == canonical;
            let declarer = module_of(&replaced.uri);
            if !same_file && declarer.is_some() && declarer == own_module {
                continue;
            }
            let message = if same_file {
                format!(
                    "This file already declares the {noun} '{name}' {owner}, so this declaration replaces it and {} never runs",
                    di_name(replaced_class)
                )
            } else {
                let declarer = declarer.unwrap_or_else(|| {
                    if replaced.uri.ends_with("/app/etc/di.xml") {
                        "app/etc/di.xml".to_string()
                    } else {
                        "another module".to_string()
                    }
                });
                let scope = match (replaced.area, declaration.area) {
                    (None, Some(area)) => format!(" in the {} area", area.folder()),
                    _ => String::new(),
                };
                format!(
                    "This replaces the {noun} '{name}' {declarer} declares {owner}{scope}, so {} never runs",
                    di_name(replaced_class)
                )
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                declaration.range,
                DiagnosticSeverity::Warning,
                kind.code(),
                message,
            ));
        }
    }

    /// Report the plugins of the `di.xml` `content` at `uri` that replace
    /// another plugin's class.
    pub(crate) fn collect_replaced_plugin_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        self.collect_replaced_name_diagnostics(NamedKind::Plugin, uri, content, out);
    }

    /// Report the observers of the `events.xml` `content` at `uri` that
    /// replace another observer's class.
    pub(crate) fn collect_replaced_observer_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        self.collect_replaced_name_diagnostics(NamedKind::Observer, uri, content, out);
    }

    /// The hover text of the name `key`: what it is on, then each
    /// declaration of it in load order, with the module that makes it.
    /// What the hover of a plugin's or an observer's name shows: the name
    /// without what it is on, the label, and the detail.
    pub(crate) fn magento_named_hover<'k>(
        &self,
        kind: crate::symbol_map::StringKeyKind,
        key: &'k str,
    ) -> (&'k str, &'static str, String) {
        let shown = split_name_key(key).map_or(key, |(_, name)| name);
        let named = NamedKind::of_string_key(kind).expect("a plugin or an observer");
        let label = match named {
            NamedKind::Plugin => "Plugin",
            NamedKind::Observer => "Observer",
        };
        (shown, label, self.magento_name_detail(named, key))
    }

    pub(crate) fn magento_name_detail(&self, kind: NamedKind, key: &str) -> String {
        let Some((owner, name)) = split_name_key(key) else {
            return String::new();
        };
        let components = self.magento_components();
        let lines: Vec<String> = self.with_magento_name_declarations(kind, |declarations| {
            declarations
                .filter(|declaration| declaration.is_named(owner, name))
                .map(|declaration| {
                    let declarer = crate::util::uri_to_path(declaration.uri)
                        .and_then(|path| {
                            components
                                .module_at(&path)
                                .map(|module| module.name.clone())
                        })
                        .unwrap_or_else(|| "app/etc".to_string());
                    let scope = declaration
                        .area
                        .map(|area| format!(", in the `{}` area", area.folder()))
                        .unwrap_or_default();
                    let what = match (declaration.class, declaration.disabled) {
                        (_, true) => "disables it".to_string(),
                        (Some(class), false) => format!("`\\{}`", di_name(class)),
                        (None, false) => "changes it".to_string(),
                    };
                    format!("- {declarer}{scope}: {what}")
                })
                .collect()
        });
        let heading = match kind {
            NamedKind::Plugin => format!("On `\\{owner}`"),
            NamedKind::Observer => format!("Of the event `{owner}`"),
        };
        if lines.is_empty() {
            return heading;
        }
        format!("{heading}\n\n{}", lines.join("\n"))
    }
}

/// What one configuration file declares, for the views of
/// [`OwnDeclarations::declarations`] to borrow from.
enum OwnDeclarations {
    Plugins {
        uri: String,
        area: Option<Area>,
        file: super::di::DiFile,
    },
    Observers {
        uri: String,
        area: Option<Area>,
        events: Vec<super::events::EventEntry>,
    },
}

impl OwnDeclarations {
    fn declarations(&self) -> Vec<NameDeclaration<'_>> {
        match self {
            Self::Plugins { uri, area, file } => {
                super::di::plugin_declarations(uri, *area, file).collect()
            }
            Self::Observers { uri, area, events } => {
                super::events::observer_declarations(uri, *area, events).collect()
            }
        }
    }
}

/// A [`NameDeclaration`] that owns what it holds.
struct OwnedDeclaration {
    uri: String,
    area: Option<Area>,
    class: Option<String>,
    range: Range,
}

impl OwnedDeclaration {
    fn of(declaration: &NameDeclaration<'_>) -> Self {
        Self {
            uri: declaration.uri.to_string(),
            area: declaration.area,
            class: declaration.class.map(str::to_string),
            range: declaration.range,
        }
    }

    fn location(&self) -> Option<Location> {
        Some(Location {
            uri: crate::util::parse_url(&self.uri)?,
            range: self.range,
        })
    }
}

#[cfg(test)]
#[path = "declaration_names_tests.rs"]
mod tests;

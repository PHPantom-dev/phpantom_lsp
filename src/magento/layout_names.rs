//! Layout handles, block names, and block aliases.
//!
//! ```xml
//! <!-- view/frontend/layout/acme_cart_index.xml: the handle acme_cart_index -->
//! <update handle="acme_cart_compact"/>
//! <referenceContainer name="content">
//!     <block class="Acme\Shop\Block\Cart" name="acme.cart" as="cart"/>
//! </referenceContainer>
//! <move element="acme.cart" destination="sidebar.main" before="-"/>
//! ```
//!
//! ```php
//! $layout->getBlock('acme.cart');      // Acme\Shop\Block\Cart|false
//! $block->getChildHtml('cart');
//! $resultPage->addHandle('acme_cart_compact');
//! ```
//!
//! A layout file is a handle, named by its file name, which `<update>` and
//! `addHandle()` load.  A `<block>`, a `<container>`, and a `<uiComponent>`
//! declare an element by its `name`, which `<referenceBlock>`,
//! `<referenceContainer>`, `<move>`, and a sibling's `before` and `after`
//! refer to, and `getBlock()` looks up.  An element is its parent's child
//! by its alias, its `as` or else its name (`Structure::_insertChild()`),
//! which `getChildBlock()` and `getChildHtml()` take; a `<move>` with an
//! `as` gives the element it moves another one.  The names are
//! [`StringKeyKind::MagentoBlock`], [`StringKeyKind::MagentoBlockAlias`],
//! and [`StringKeyKind::MagentoLayoutHandle`] keys.
//!
//! What every layout declares is read from the layout index (see
//! [`super::layout`]), which covers the modules in `vendor/` and the page
//! layouts that declare the containers a page starts with, so `getBlock()`
//! returns the classes the layouts give the name.  A name the layouts do
//! not declare is not reported: a theme removing an optional block refers
//! to one that may not be there, and a block can be added in PHP.

use std::collections::HashMap;
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{CompletionResponse, Location, Position};

use super::Area;
use super::di::DiConfig;
use super::layout::{LayoutIndex, MAX_BLOCK_CLASSES, Named};
use crate::Backend;
use crate::atom::atom;
use crate::class_lookup::ResolvedClassLoader;
use crate::php_type::PhpType;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::types::ClassInfo;
use crate::xml::{Element, XmlEvent, read};

/// What `getBlock()` is called on.
const LAYOUT_INTERFACE: &str = "Magento\\Framework\\View\\LayoutInterface";

/// What `getChildBlock()` with an alias alone is called on.
const ABSTRACT_BLOCK: &str = "Magento\\Framework\\View\\Element\\AbstractBlock";

/// What a name a layout file writes is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutNameKind {
    /// The name of a block or container.
    Block,
    /// The alias an element is its parent's child by.
    Alias,
    /// A handle.
    Handle,
}

impl LayoutNameKind {
    pub(crate) fn key_kind(self) -> StringKeyKind {
        match self {
            Self::Block => StringKeyKind::MagentoBlock,
            Self::Alias => StringKeyKind::MagentoBlockAlias,
            Self::Handle => StringKeyKind::MagentoLayoutHandle,
        }
    }

    pub(crate) fn of(kind: StringKeyKind) -> Option<Self> {
        match kind {
            StringKeyKind::MagentoBlock => Some(Self::Block),
            StringKeyKind::MagentoBlockAlias => Some(Self::Alias),
            StringKeyKind::MagentoLayoutHandle => Some(Self::Handle),
            _ => None,
        }
    }
}

/// A block name, alias, or handle a layout file writes, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutName {
    pub(crate) kind: LayoutNameKind,
    pub(crate) name: String,
    pub(crate) start: u32,
    pub(crate) end: u32,
    /// Whether it declares the name: an element's `name`, or the `as` that
    /// gives one an alias.
    pub(crate) declares: bool,
    /// For a declared alias, the name of the element it is the alias of,
    /// when the element has one.
    pub(crate) element: Option<String>,
    /// Whether it is no text of its own: the alias an element written
    /// without `as` has, which is its name and written where its name is.
    pub(crate) implicit: bool,
    /// Whether it is the `name` of a `<uiComponent>`, which also names the
    /// component it places (see [`super::ui_components`]).
    pub(crate) ui_component: bool,
}

/// Whether `name` is one a layout element can be given: the schema's
/// `elementNameType`, a letter or digit followed by letters, digits, `_`,
/// `-`, and `.`.
pub(crate) fn is_valid_block_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

/// Whether `value`, a `before` or `after`, names a sibling: `-` and `*`
/// put the element first or last instead.
fn names_sibling(value: &str) -> bool {
    value != "-" && value != "*"
}

/// Add the name the attribute `attribute` of `element` writes to `out`,
/// and return it.  A `before` or `after` of `-` or `*` names no sibling.
fn push_name(
    element: &Element<'_>,
    content: &str,
    (kind, attribute, declares): (LayoutNameKind, &str, bool),
    of: Option<String>,
    out: &mut Vec<LayoutName>,
) -> Option<String> {
    let found = element
        .attribute(&[attribute])
        .and_then(|value| value.trimmed(content))?;
    if kind == LayoutNameKind::Block && !declares && !names_sibling(&found.value) {
        return None;
    }
    let name = found.value.into_owned();
    out.push(LayoutName {
        kind,
        name: name.clone(),
        start: found.start as u32,
        end: found.end as u32,
        declares,
        element: of,
        implicit: false,
        ui_component: false,
    });
    Some(name)
}

/// Add the names `element`, a tag of a layout file, writes to `out`.
pub(crate) fn read_element_names(element: &Element<'_>, content: &str, out: &mut Vec<LayoutName>) {
    use LayoutNameKind::{Alias, Block, Handle};
    let read = |name: (LayoutNameKind, &str, bool), of: Option<String>, out: &mut _| {
        push_name(element, content, name, of, out)
    };
    match element.name() {
        tag @ ("block" | "container" | "uiComponent") => {
            let name = read((Block, "name", true), None, out);
            if tag == "uiComponent"
                && name.is_some()
                && let Some(declared) = out.last_mut()
            {
                declared.ui_component = true;
            }
            if read((Alias, "as", true), name.clone(), out).is_none()
                && let Some(name) = name
            {
                // Without `as`, the element's name is its alias.
                let declared = out.last().cloned().expect("the name was just read");
                out.push(LayoutName {
                    kind: Alias,
                    element: Some(name),
                    implicit: true,
                    ui_component: false,
                    ..declared
                });
            }
            read((Block, "before", false), None, out);
            read((Block, "after", false), None, out);
        }
        "referenceBlock" | "referenceContainer" | "remove" => {
            read((Block, "name", false), None, out);
        }
        "move" => {
            let moved = read((Block, "element", false), None, out);
            read((Block, "destination", false), None, out);
            read((Block, "before", false), None, out);
            read((Block, "after", false), None, out);
            read((Alias, "as", true), moved, out);
        }
        "update" => {
            read((Handle, "handle", false), None, out);
        }
        _ => {}
    }
}

/// The spans of the block names, aliases, and handles `content`, a layout
/// file, writes.  A `<uiComponent>`'s name is the component it places,
/// which is what leads somewhere: the element it declares is found by the
/// layout index.
pub(crate) fn layout_name_spans(content: &str) -> Vec<SymbolSpan> {
    let mut names = Vec::new();
    for event in read(content) {
        if let XmlEvent::Start(element) = event {
            read_element_names(&element, content, &mut names);
        }
    }
    names
        .into_iter()
        .filter(|name| !name.implicit)
        .map(|name| SymbolSpan {
            start: name.start,
            end: name.end,
            kind: if name.ui_component {
                SymbolKind::StringKey {
                    kind: StringKeyKind::MagentoUiComponent,
                    key: name.name,
                    is_write: false,
                    is_optional: false,
                }
            } else {
                SymbolKind::StringKey {
                    kind: name.kind.key_kind(),
                    key: name.name,
                    is_write: name.declares,
                    is_optional: false,
                }
            },
        })
        .collect()
}

/// The kind of name being typed at `cursor` in a layout file, and where it
/// starts: inside an attribute that names a block, an alias, or a handle.
fn layout_name_start(content: &str, cursor: usize) -> Option<(LayoutNameKind, usize)> {
    let crate::xml::TypingSite::Attribute {
        element,
        attribute,
        start,
    } = crate::xml::typing_site(content, cursor)?
    else {
        return None;
    };
    let kind = match (element, attribute) {
        ("block" | "container" | "move", "before" | "after")
        | ("referenceBlock" | "referenceContainer" | "remove", "name")
        | ("move", "element" | "destination") => LayoutNameKind::Block,
        ("update", "handle") => LayoutNameKind::Handle,
        _ => return None,
    };
    Some((kind, start))
}

/// Where a layout file declares a name.
#[derive(Clone, Copy, Debug)]
struct Declared {
    /// The index of the file among the layout index's sources.
    source: u32,
    start: u32,
    end: u32,
}

/// What every layout declares: the block names, the aliases, the handles,
/// and the classes of each block name.
#[derive(Default)]
pub(crate) struct LayoutNames {
    /// The index and the `di.xml` configuration it was read from.
    read_from: Option<(Arc<LayoutIndex>, Arc<DiConfig>)>,
    blocks: HashMap<String, Vec<Declared>>,
    /// Each declaration of an alias, with the element it names.
    aliases: HashMap<String, Vec<(Declared, Option<String>)>>,
    /// The layout files of each handle.
    handles: HashMap<String, Vec<u32>>,
    /// The classes each block name may be (see [`Named::classes`]), a
    /// virtual type taken as its class.  Empty for a container.
    classes: HashMap<String, Vec<String>>,
    /// Where each UI component is placed by a `<uiComponent>`.
    ui_components: HashMap<String, Vec<Declared>>,
}

impl LayoutNames {
    fn read(index: &Arc<LayoutIndex>, di: &Arc<DiConfig>) -> Self {
        let mut names = Self {
            read_from: Some((Arc::clone(index), Arc::clone(di))),
            ..Self::default()
        };
        let mut named: HashMap<&str, Named<'_>> = HashMap::new();
        let chains = super::layout::theme_chains(&index.components);
        for (at, source) in index.sources.iter().enumerate() {
            let at = at as u32;
            if let Some(handle) = &source.handle {
                names.handles.entry(handle.clone()).or_default().push(at);
            }
            for name in &source.file.names {
                let declared = Declared {
                    source: at,
                    start: name.start,
                    end: name.end,
                };
                if name.ui_component {
                    names
                        .ui_components
                        .entry(name.name.clone())
                        .or_default()
                        .push(declared);
                }
                match name.kind {
                    LayoutNameKind::Block if name.declares => {
                        names
                            .blocks
                            .entry(name.name.clone())
                            .or_default()
                            .push(declared);
                    }
                    LayoutNameKind::Alias if name.declares => {
                        names
                            .aliases
                            .entry(name.name.clone())
                            .or_default()
                            .push((declared, name.element.clone()));
                    }
                    _ => {}
                }
            }
            // A file every theme loads an override of instead gives its
            // blocks no class, though its names are still declarations.
            if !super::layout::is_loaded(source, &chains) {
                continue;
            }
            for block in &source.file.blocks {
                if let Some(name) = block.name.as_deref() {
                    named.entry(name).or_default().add(block);
                }
            }
        }
        for (name, known) in named {
            let classes: Vec<String> = known
                .classes()
                .into_iter()
                .map(|class| {
                    di.virtual_type_class(class, None)
                        .unwrap_or_else(|| class.to_string())
                })
                .fold(Vec::new(), |mut out, class| {
                    if !out.contains(&class) {
                        out.push(class);
                    }
                    out
                });
            if !classes.is_empty() {
                names.classes.insert(name.to_string(), classes);
            }
        }
        names
    }

    fn is_read_from(&self, index: &Arc<LayoutIndex>, di: &Arc<DiConfig>) -> bool {
        self.read_from
            .as_ref()
            .is_some_and(|(known, known_di)| Arc::ptr_eq(known, index) && Arc::ptr_eq(known_di, di))
    }

    /// The classes the block `name` may be: `None` when the layouts give
    /// it none, or more than a union is any help with.
    pub(crate) fn block_classes(&self, name: &str) -> Option<&[String]> {
        self.classes
            .get(name)
            .map(Vec::as_slice)
            .filter(|classes| !classes.is_empty() && classes.len() <= MAX_BLOCK_CLASSES)
    }

    /// The classes the child of the alias `alias` may be, the blocks of
    /// every element with that alias.  `None` when one of them has no name
    /// to read its class by, when none is a block, and when there are more
    /// than a union is any help with.
    pub(crate) fn alias_classes(&self, alias: &str) -> Option<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        for (_, element) in self.aliases.get(alias)? {
            for class in self.classes.get(element.as_deref()?).into_iter().flatten() {
                if !out.contains(class) {
                    out.push(class.clone());
                }
            }
        }
        (!out.is_empty() && out.len() <= MAX_BLOCK_CLASSES).then_some(out)
    }

    /// Whether the alias `name` is only ever the alias of the element of
    /// that name, so that renaming the element renames the alias.
    pub(crate) fn alias_follows_name(&self, name: &str) -> bool {
        self.aliases.get(name).is_some_and(|aliases| {
            aliases
                .iter()
                .all(|(_, element)| element.as_deref() == Some(name))
        })
    }

    /// Every name of `kind` the layouts declare, sorted.
    pub(crate) fn names(&self, kind: LayoutNameKind) -> Vec<String> {
        let mut names: Vec<String> = match kind {
            LayoutNameKind::Block => self.blocks.keys().cloned().collect(),
            LayoutNameKind::Alias => self.aliases.keys().cloned().collect(),
            LayoutNameKind::Handle => self.handles.keys().cloned().collect(),
        };
        names.sort_unstable();
        names
    }

    /// Each declaration of the `kind` name `key` loaded where a layout of
    /// `area` is, every one when no declaration is: the file, and the byte
    /// range of the name, empty at the start for a handle's file.
    fn declarations(
        &self,
        kind: LayoutNameKind,
        key: &str,
        area: Option<Area>,
    ) -> Vec<(&str, u32, u32)> {
        let all = self.all_declarations(kind, key);
        let Some(area) = area.filter(|area| *area != Area::Base) else {
            return all
                .into_iter()
                .map(|(uri, start, end, _)| (uri, start, end))
                .collect();
        };
        let serves = |declared: Area| declared == Area::Base || declared == area;
        let keep_all = !all.iter().any(|(.., declared)| serves(*declared));
        all.into_iter()
            .filter(|(.., declared)| keep_all || serves(*declared))
            .map(|(uri, start, end, _)| (uri, start, end))
            .collect()
    }

    /// Each declaration of the `kind` name `key`, with the area of its file.
    fn all_declarations(&self, kind: LayoutNameKind, key: &str) -> Vec<(&str, u32, u32, Area)> {
        let Some((index, _)) = &self.read_from else {
            return Vec::new();
        };
        let source = |at: u32| &index.sources[at as usize];
        let uri = |at: u32| source(at).uri.as_str();
        let area = |at: u32| source(at).area;
        match kind {
            LayoutNameKind::Block => self
                .blocks
                .get(key)
                .into_iter()
                .flatten()
                .map(|declared| {
                    let at = declared.source;
                    (uri(at), declared.start, declared.end, area(at))
                })
                .collect(),
            LayoutNameKind::Alias => self
                .aliases
                .get(key)
                .into_iter()
                .flatten()
                .map(|(declared, _)| {
                    let at = declared.source;
                    (uri(at), declared.start, declared.end, area(at))
                })
                .collect(),
            LayoutNameKind::Handle => self
                .handles
                .get(key)
                .into_iter()
                .flatten()
                .map(|at| (uri(*at), 0, 0, area(*at)))
                .collect(),
        }
    }

    /// Each `<uiComponent>` that places the component `name`: the layout
    /// file and the byte range of the name.
    pub(crate) fn ui_component_placements(&self, name: &str) -> Vec<(&str, u32, u32)> {
        let Some((index, _)) = &self.read_from else {
            return Vec::new();
        };
        self.ui_components
            .get(name)
            .into_iter()
            .flatten()
            .map(|placed| {
                let uri = index.sources[placed.source as usize].uri.as_str();
                (uri, placed.start, placed.end)
            })
            .collect()
    }

    /// The names of the elements with the alias `alias`.
    fn alias_elements(&self, alias: &str) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for (_, element) in self.aliases.get(alias).into_iter().flatten() {
            if let Some(element) = element.as_deref()
                && !out.contains(&element)
            {
                out.push(element);
            }
        }
        out
    }
}

impl Backend {
    /// What the layouts of the workspace's Magento projects declare.  Empty
    /// outside a Magento project.
    pub(crate) fn magento_layout_names(&self) -> Arc<LayoutNames> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let index = self.magento_layout_index();
        let di = self.magento_di();
        let state = &self.magento.layout;
        let mut known = state.names.lock();
        if let Some(names) = known.as_ref()
            && names.is_read_from(&index, &di)
        {
            return Arc::clone(names);
        }
        let names = Arc::new(LayoutNames::read(&index, &di));
        *known = Some(Arc::clone(&names));
        names
    }

    /// The type `getBlock('name')` on a layout, or `getChildBlock('alias')`
    /// on a block, returns: the classes the layouts give the blocks it
    /// finds, or `false` when the block is not there.  `None` for another
    /// call, a receiver that is not every time such a layout or block, and
    /// a name the layouts give no block class.
    pub(crate) fn magento_block_call_type<'c>(
        &self,
        method_name: &str,
        key: &str,
        receivers: impl IntoIterator<Item = &'c ClassInfo>,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<PhpType> {
        let (kind, owner) = if method_name.eq_ignore_ascii_case("getBlock") {
            (LayoutNameKind::Block, LAYOUT_INTERFACE)
        } else if method_name.eq_ignore_ascii_case("getChildBlock") {
            (LayoutNameKind::Alias, ABSTRACT_BLOCK)
        } else {
            return None;
        };
        if !self.is_magento_project() {
            return None;
        }
        let mut any = false;
        for class in receivers {
            if !crate::class_lookup::is_subtype_of(class, owner, class_loader) {
                return None;
            }
            any = true;
        }
        if !any {
            return None;
        }
        let names = self.magento_layout_names();
        let classes = match kind {
            LayoutNameKind::Block => names.block_classes(key)?.to_vec(),
            _ => names.alias_classes(key)?,
        };
        let mut members: Vec<PhpType> = classes
            .iter()
            .map(|class| PhpType::named(atom(class)))
            .collect();
        members.push(PhpType::false_());
        Some(PhpType::union(members))
    }

    /// Every name of the kind `kind` the layouts declare, sorted.
    pub(crate) fn magento_layout_declared_names(&self, kind: StringKeyKind) -> Vec<String> {
        match LayoutNameKind::of(kind) {
            Some(kind) => self.magento_layout_names().names(kind),
            None => Vec::new(),
        }
    }

    /// Where the layouts loaded with the file at `uri` declare the name
    /// `key` of the kind `kind`, as go-to-definition lists them: those of
    /// the file's area when it is a layout or a template of one, and every
    /// one from elsewhere.
    pub(crate) fn magento_layout_name_definitions(
        &self,
        kind: StringKeyKind,
        key: &str,
        uri: &str,
    ) -> Vec<Location> {
        let area =
            crate::util::uri_to_path(uri).and_then(|path| self.magento_components().area_of(&path));
        self.magento_layout_name_locations_in(kind, key, area)
    }

    /// Where the layouts declare the name `key` of the kind `kind`: each
    /// element's name or alias, or the start of each file of a handle.
    pub(crate) fn magento_layout_name_locations(
        &self,
        kind: StringKeyKind,
        key: &str,
    ) -> Vec<Location> {
        self.magento_layout_name_locations_in(kind, key, None)
    }

    /// The ranges `found` lists, each a file and a byte range in it, as
    /// locations.
    pub(crate) fn magento_byte_range_locations(
        &self,
        mut found: Vec<(&str, u32, u32)>,
    ) -> Vec<Location> {
        found.sort_by(|a, b| a.0.cmp(b.0));
        let mut locations: Vec<Location> = Vec::with_capacity(found.len());
        for group in found.chunk_by(|a, b| a.0 == b.0) {
            let uri = group[0].0;
            let Some(parsed) = crate::util::parse_url(uri) else {
                continue;
            };
            let Some(content) = self.get_file_content_arc(uri) else {
                continue;
            };
            let lines = crate::text_position::LineIndex::new(&content);
            for (_, start, end) in group {
                let location = Location {
                    uri: parsed.clone(),
                    range: tower_lsp_server::gen_lsp_types::Range {
                        start: lines.position(*start as usize),
                        end: lines.position(*end as usize),
                    },
                };
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// [`Self::magento_layout_name_locations`], of the layouts of `area`.
    fn magento_layout_name_locations_in(
        &self,
        kind: StringKeyKind,
        key: &str,
        area: Option<Area>,
    ) -> Vec<Location> {
        let Some(kind) = LayoutNameKind::of(kind) else {
            return Vec::new();
        };
        let names = self.magento_layout_names();
        let mut found = names.declarations(kind, key, area);
        if kind != LayoutNameKind::Handle {
            return self.magento_byte_range_locations(found);
        }
        found.sort_by(|a, b| a.0.cmp(b.0));
        found.dedup_by(|a, b| a.0 == b.0);
        found
            .into_iter()
            .filter_map(|(uri, ..)| crate::util::parse_url(uri))
            .map(|parsed| crate::definition::point_location(parsed, Position::new(0, 0)))
            .collect()
    }

    /// The places in the workspace that name `key` of the kind `kind`, and
    /// its declarations when `include_declaration` holds.  A block's name
    /// is also the alias of an element written without `as`, so the
    /// places that take the alias refer to the block when no other element
    /// has it.
    pub(crate) fn magento_layout_name_references(
        &self,
        kind: StringKeyKind,
        key: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let mut kinds = vec![kind];
        if kind == StringKeyKind::MagentoBlock
            && self.magento_layout_names().alias_follows_name(key)
        {
            kinds.push(StringKeyKind::MagentoBlockAlias);
        }
        let mut locations: Vec<Location> = Vec::new();
        for kind in kinds {
            let reference_key = crate::reference_index::string_key_reference_key(kind, key);
            let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
            let mut found = crate::virtual_members::laravel::find_string_key_usages(
                &kind, key, self, &snapshot, false,
            );
            if include_declaration {
                found.extend(self.magento_layout_name_locations(kind, key));
            }
            for location in found {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The hover text of the name `key` of the kind `kind`: the classes of
    /// a block, the elements of an alias, and the files of a handle.
    pub(crate) fn magento_layout_name_detail(&self, kind: StringKeyKind, key: &str) -> String {
        let Some(kind) = LayoutNameKind::of(kind) else {
            return String::new();
        };
        let names = self.magento_layout_names();
        match kind {
            LayoutNameKind::Block => {
                let declared = names.blocks.get(key).map_or(0, Vec::len);
                if declared == 0 {
                    return "No layout declares it".to_string();
                }
                let mut lines: Vec<String> = names
                    .classes
                    .get(key)
                    .into_iter()
                    .flatten()
                    .map(|class| format!("Class: `{class}`"))
                    .collect();
                if lines.is_empty() {
                    lines.push("A container".to_string());
                }
                lines.push(match declared {
                    1 => "Declared once in the layouts".to_string(),
                    count => format!("Declared {count} times in the layouts"),
                });
                lines.join("\n\n")
            }
            LayoutNameKind::Alias => {
                let elements = names.alias_elements(key);
                if elements.is_empty() {
                    return "No layout gives an element this alias".to_string();
                }
                elements
                    .iter()
                    .map(|element| format!("Alias of `{element}`"))
                    .collect::<Vec<_>>()
                    .join("\n\n")
            }
            LayoutNameKind::Handle => {
                let files = names.declarations(kind, key, None);
                if files.is_empty() {
                    return "No layout file is there".to_string();
                }
                files
                    .iter()
                    .map(|(uri, _, _)| {
                        let shown = self.workspace_relative_path(uri).unwrap_or_else(|| {
                            crate::util::uri_to_path(uri)
                                .map(|path| path.to_string_lossy().into_owned())
                                .unwrap_or_else(|| uri.to_string())
                        });
                        format!("- `{shown}`")
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
    }

    /// Complete a block name or a handle in a layout file: in a
    /// `<referenceBlock>`'s or `<referenceContainer>`'s `name`, a sibling's
    /// `before` or `after`, a `<move>`'s `element` and `destination`, and an
    /// `<update>`'s `handle`.
    pub(crate) fn magento_layout_name_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project()
            || super::xml_names::xml_kind(uri) != Some(super::xml_names::XmlKind::Layout)
        {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let (kind, start) = layout_name_start(content, cursor)?;
        let kind = kind.key_kind();
        self.symfony_names_response(
            kind,
            self.magento_layout_declared_names(kind),
            content,
            start,
            cursor,
            position,
        )
    }
}

#[cfg(test)]
#[path = "layout_names_tests.rs"]
mod tests;

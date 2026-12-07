//! Admin menu items: the `Vendor_Module::name` a `menu.xml` gives each item
//! of the admin's menu.
//!
//! ```xml
//! <!-- etc/adminhtml/menu.xml -->
//! <menu>
//!     <add id="Acme_Shop::orders" title="Orders" parent="Magento_Sales::sales"
//!          action="acme/order/index" resource="Acme_Shop::orders"/>
//!     <update id="Magento_Sales::sales_order" title="All Orders"/>
//!     <remove id="Magento_Backend::system_currency"/>
//! </menu>
//! ```
//!
//! An item is a [`StringKeyKind::MagentoMenuItem`] key.  Its id is spelled
//! like an ACL resource, and is often the same string, but it is a name of
//! its own: an `<add>` declares it, and another item's `parent`, an
//! `<update id>`, and a `<remove id>` read it.  The module part of an id is
//! a module name (see [`super::module_names`]).  The menu builder applies
//! every `<update>` of an item after its `<add>`, so an `<update>` that
//! gives a title or a parent overrides the `<add>`'s.
//!
//! The `menu.xml` of every module the component map lists is read on first
//! use, those in `vendor/` included, and kept until one of them or a module
//! changes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{CompletionResponse, Location, Position};

use super::acl::{is_menu_uri, is_resource_id, push_module_name_spans};
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolSpan};
use crate::xml::{TypingSite, XmlEvent, read};

/// What a `menu.xml` element does to the item it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuCommand {
    Add,
    Update,
    Remove,
}

impl MenuCommand {
    fn of(element: &str) -> Option<Self> {
        match element {
            "add" => Some(Self::Add),
            "update" => Some(Self::Update),
            "remove" => Some(Self::Remove),
            _ => None,
        }
    }
}

/// A byte range of a `menu.xml` and the item id written there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Written {
    pub(crate) id: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// An `<add>`, `<update>`, or `<remove>` a `menu.xml` writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Command {
    pub(crate) command: MenuCommand,
    pub(crate) id: Written,
    pub(crate) title: Option<String>,
    pub(crate) parent: Option<Written>,
}

/// Read the commands `content`, a `menu.xml`, writes, in source order.
/// One whose id is not spelled like an item's is left out, and so is a
/// `parent` that is not.
pub(crate) fn read_menu(content: &str) -> Vec<Command> {
    let item = |element: &crate::xml::Element<'_>, name: &str| {
        element
            .attribute(&[name])
            .and_then(|value| value.trimmed(content))
            .filter(|value| is_resource_id(&value.value))
            .map(|value| Written {
                id: value.value.into_owned(),
                start: value.start,
                end: value.end,
            })
    };
    read(content)
        .filter_map(|event| match event {
            XmlEvent::Start(element) => {
                let command = MenuCommand::of(element.name())?;
                let id = item(&element, "id")?;
                let (title, parent) = if command == MenuCommand::Remove {
                    (None, None)
                } else {
                    (
                        element
                            .attribute(&["title"])
                            .and_then(|title| title.trimmed(content))
                            .map(|title| title.value.into_owned()),
                        item(&element, "parent"),
                    )
                };
                Some(Command {
                    command,
                    id,
                    title,
                    parent,
                })
            }
            _ => None,
        })
        .collect()
}

/// The spans of the items `content`, a `menu.xml`, names: the id each
/// `<add>` declares, the id an `<update>` or a `<remove>` reads, and each
/// `parent`.
pub(crate) fn menu_item_spans(content: &str) -> Vec<SymbolSpan> {
    let mut spans = Vec::new();
    for command in read_menu(content) {
        push_module_name_spans(
            StringKeyKind::MagentoMenuItem,
            &command.id.id,
            command.id.start,
            command.command == MenuCommand::Add,
            &mut spans,
        );
        if let Some(parent) = command.parent {
            push_module_name_spans(
                StringKeyKind::MagentoMenuItem,
                &parent.id,
                parent.start,
                false,
                &mut spans,
            );
        }
    }
    spans
}

/// One item some module's `menu.xml` adds.
struct Item {
    title: Option<String>,
    parent: Option<String>,
    location: Location,
}

/// The items every module's `menu.xml` adds.
#[derive(Default)]
pub(crate) struct MenuItems {
    /// Each `<add>` of each id, with the title and the parent the
    /// `<update>`s of the id give it.
    by_id: HashMap<String, Vec<Item>>,
}

/// What the modules' `menu.xml` files add, kept between requests.
#[derive(Default)]
pub(crate) struct MenuState {
    items: RwLock<Option<Arc<MenuItems>>>,
    /// Held while the items are read, so that they are read once.
    building: Mutex<()>,
}

impl MenuState {
    /// Forget everything, for a change to a `menu.xml` or to the modules.
    pub(crate) fn clear(&self) {
        *self.items.write() = None;
    }
}

impl Backend {
    /// What the `menu.xml` files of the workspace's Magento projects add.
    /// Empty outside a Magento project.
    fn magento_menu_items(&self) -> Arc<MenuItems> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.menu;
        if let Some(items) = state.items.read().as_ref() {
            return Arc::clone(items);
        }
        let _building = state.building.lock();
        if let Some(items) = state.items.read().as_ref() {
            return Arc::clone(items);
        }
        let items = Arc::new(self.read_menu_items());
        *state.items.write() = Some(Arc::clone(&items));
        items
    }

    fn read_menu_items(&self) -> MenuItems {
        let components = self.magento_components();
        let mut menu = MenuItems::default();
        let mut updates: Vec<Command> = Vec::new();
        for module in components.modules() {
            let path = module.dir.join("etc").join("adminhtml").join("menu.xml");
            let Some(uri) = crate::util::path_to_url(&path) else {
                continue;
            };
            let Some(content) = self.content_at_path(&path) else {
                continue;
            };
            for command in read_menu(&content) {
                match command.command {
                    MenuCommand::Add => {
                        menu.by_id.entry(command.id.id).or_default().push(Item {
                            title: command.title,
                            parent: command.parent.map(|parent| parent.id),
                            location: Location {
                                uri: uri.clone(),
                                range: crate::text_position::byte_range_to_lsp_range(
                                    &content,
                                    command.id.start,
                                    command.id.end,
                                ),
                            },
                        });
                    }
                    MenuCommand::Update => updates.push(command),
                    MenuCommand::Remove => {}
                }
            }
        }
        for update in updates {
            for item in menu.by_id.get_mut(&update.id.id).into_iter().flatten() {
                if let Some(title) = &update.title {
                    item.title = Some(title.clone());
                }
                if let Some(parent) = &update.parent {
                    item.parent = Some(parent.id.clone());
                }
            }
        }
        menu
    }

    /// Forget what a changed `menu.xml` or `module.xml` wrote, so that the
    /// items are read again on next use.
    pub(crate) fn note_magento_menu_change(&self, uri: &str) {
        if is_menu_uri(uri) || uri.ends_with("/module.xml") {
            self.magento.menu.clear();
        }
    }

    /// Every item some `menu.xml` adds, sorted.
    pub(crate) fn magento_menu_item_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.magento_menu_items().by_id.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    /// Where the item `id` is declared: each `<add>` of it.
    pub(crate) fn magento_menu_item_locations(&self, id: &str) -> Vec<Location> {
        self.magento_menu_items()
            .by_id
            .get(id)
            .into_iter()
            .flatten()
            .map(|item| item.location.clone())
            .collect()
    }

    /// The places in the workspace that name the item `id`, and its
    /// declarations when `include_declaration` holds, which for a module in
    /// `vendor/` are in a file no workspace walk reads.
    pub(crate) fn magento_menu_item_references(
        &self,
        id: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let kind = StringKeyKind::MagentoMenuItem;
        let reference_key = crate::reference_index::string_key_reference_key(kind, id);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        let mut locations = crate::virtual_members::laravel::find_string_key_usages(
            &kind,
            id,
            self,
            &snapshot,
            include_declaration,
        );
        if include_declaration {
            for location in self.magento_menu_item_locations(id) {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The hover text of the item `id`: its title, after those of the items
    /// above it in the menu.
    pub(crate) fn magento_menu_item_detail(&self, id: &str) -> String {
        let menu = self.magento_menu_items();
        if !menu.by_id.contains_key(id) {
            return "No `menu.xml` declares it".to_string();
        }
        let mut titles = Vec::new();
        // A parent chain that comes back to an item already shown is a
        // mistake the menu builder does not survive either.
        let mut seen: HashSet<&str> = HashSet::new();
        let mut at = Some(id);
        while let Some(current) = at
            && seen.insert(current)
        {
            let item = menu.by_id.get(current).and_then(|items| items.first());
            titles.push(
                item.and_then(|item| item.title.as_deref())
                    .unwrap_or(current),
            );
            at = item.and_then(|item| item.parent.as_deref());
        }
        titles.reverse();
        format!("Title: {}", titles.join(" › "))
    }

    /// Complete an item in a `menu.xml` where one is read: a `parent`, and
    /// the id of an `<update>` or a `<remove>`.
    pub(crate) fn magento_menu_xml_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() || !is_menu_uri(uri) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let TypingSite::Attribute {
            element,
            attribute,
            start,
        } = crate::xml::typing_site(content, cursor)?
        else {
            return None;
        };
        let command = MenuCommand::of(element)?;
        let reads = match attribute {
            "parent" => command != MenuCommand::Remove,
            "id" => command != MenuCommand::Add,
            _ => false,
        };
        if !reads {
            return None;
        }
        self.symfony_names_response(
            StringKeyKind::MagentoMenuItem,
            self.magento_menu_item_names(),
            content,
            start,
            cursor,
            position,
        )
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;

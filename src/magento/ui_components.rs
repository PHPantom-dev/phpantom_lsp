//! UI component names.
//!
//! ```xml
//! <!-- view/adminhtml/layout/acme_cart_index.xml -->
//! <referenceContainer name="content">
//!     <uiComponent name="acme_cart_listing"/>
//! </referenceContainer>
//! ```
//!
//! A layout's `<uiComponent name>` places the component whose
//! configuration is the `ui_component/<name>.xml` files of that name, which
//! Magento merges across every module's `view/<area>` and `view/base`, and
//! every theme's `Vendor_Module` folder (`uiComponentAggregatedCollector`
//! in `Magento_Ui`'s `di.xml`).  The name is a
//! [`StringKeyKind::MagentoUiComponent`] key, which leads to those files,
//! and a name no module or theme has a file for is reported: Magento fails
//! to render the page that places it.  Find References on a component's
//! file lists the layouts that place it.
//!
//! The element the `<uiComponent>` declares is still a block name (see
//! [`super::layout_names`]); its placements are read from the layout index,
//! which covers the modules in `vendor/`.  The files are listed on first
//! use and kept until one is added or removed or the modules change.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::RwLock;
use tower_lsp_server::gen_lsp_types::{CompletionResponse, Location, Position};

use super::{Area, MagentoComponents};
use crate::Backend;
use crate::symbol_map::StringKeyKind;
use crate::xml::TypingSite;

/// The folder a component's files are in, below a module's `view/<area>` or
/// a theme's `Vendor_Module`.
const UI_COMPONENT_DIR: &str = "ui_component";

/// Whether `uri` names a UI component's file.
pub(crate) fn is_ui_component_uri(uri: &str) -> bool {
    super::xml_names::xml_kind(uri) == Some(super::xml_names::XmlKind::UiComponent)
}

/// The name of the component whose file `uri` names.
fn component_name(uri: &str) -> Option<&str> {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    path.rsplit_once('/')?.1.strip_suffix(".xml")
}

/// One file of a component, and the area it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiComponentFile {
    pub(crate) path: PathBuf,
    pub(crate) area: Area,
}

/// The files of every component, by name.
#[derive(Debug, Default)]
pub(crate) struct UiComponents {
    files: HashMap<String, Vec<UiComponentFile>>,
}

impl UiComponents {
    /// The files of the components of `components`: each module's
    /// `view/<area>/ui_component`, then each theme's
    /// `Vendor_Module/ui_component`.
    pub(crate) fn read(components: &MagentoComponents) -> Self {
        let mut found = Self::default();
        for module in components.modules() {
            let Ok(entries) = std::fs::read_dir(module.dir.join("view")) else {
                continue;
            };
            let mut areas: Vec<(PathBuf, Area)> = entries
                .flatten()
                .filter_map(|entry| {
                    let area = Area::from_folder(entry.file_name().to_str()?)?;
                    Some((entry.path(), area))
                })
                .collect();
            areas.sort_by(|a, b| a.0.cmp(&b.0));
            for (dir, area) in areas {
                found.add_dir(&dir.join(UI_COMPONENT_DIR), area);
            }
        }
        for theme in components.themes() {
            let Ok(entries) = std::fs::read_dir(&theme.dir) else {
                continue;
            };
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.contains('_'))
                })
                .map(|entry| entry.path())
                .collect();
            dirs.sort();
            for dir in dirs {
                found.add_dir(&dir.join(UI_COMPONENT_DIR), theme.area);
            }
        }
        found
    }

    /// Add the `.xml` files directly in `dir`, which serve `area`.
    fn add_dir(&mut self, dir: &Path, area: Area) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "xml"))
            .collect();
        paths.sort();
        for path in paths {
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            self.files
                .entry(name.to_string())
                .or_default()
                .push(UiComponentFile {
                    path: path.clone(),
                    area,
                });
        }
    }

    /// The files of the component `name`.
    pub(crate) fn files(&self, name: &str) -> &[UiComponentFile] {
        self.files.get(name).map_or(&[], Vec::as_slice)
    }

    /// The files of the component `name` a page of `area` loads: those of
    /// the area and of `view/base`, or every one when none of them is.
    pub(crate) fn files_for(&self, name: &str, area: Option<Area>) -> Vec<&UiComponentFile> {
        let all = self.files(name);
        let Some(area) = area.filter(|area| *area != Area::Base) else {
            return all.iter().collect();
        };
        let serves = |file: &&UiComponentFile| file.area == Area::Base || file.area == area;
        if !all.iter().any(|file| serves(&file)) {
            return all.iter().collect();
        }
        all.iter().filter(serves).collect()
    }

    /// Every component name, sorted.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.files.keys().cloned().collect();
        names.sort_unstable();
        names
    }
}

/// The components the files were read for, and the files.
type ReadComponents = (Arc<MagentoComponents>, Arc<UiComponents>);

/// The files of every component, as last listed for the components they
/// were listed for.
#[derive(Default)]
pub(crate) struct UiComponentsState {
    files: RwLock<Option<ReadComponents>>,
}

impl UiComponentsState {
    /// Forget the files, for one that was added or removed.
    pub(crate) fn clear(&self) {
        *self.files.write() = None;
    }
}

impl Backend {
    /// The files of every component of the workspace's Magento projects.
    fn magento_ui_components(&self) -> Arc<UiComponents> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let components = self.magento_components();
        let state = &self.magento.ui_components;
        if let Some((known, files)) = state.files.read().as_ref()
            && Arc::ptr_eq(known, &components)
        {
            return Arc::clone(files);
        }
        let files = Arc::new(UiComponents::read(&components));
        *state.files.write() = Some((components, Arc::clone(&files)));
        files
    }

    /// Forget the components' files when the file at `uri` is one, which
    /// may have been added or removed.
    pub(crate) fn note_magento_ui_component_change(&self, uri: &str) {
        if is_ui_component_uri(uri) {
            self.magento.ui_components.clear();
        }
    }

    /// Every component name, sorted.
    pub(crate) fn magento_ui_component_names(&self) -> Vec<String> {
        self.magento_ui_components().names()
    }

    /// Whether some module or theme has a file for the component `name`.
    /// `None` outside a project with modules, where nothing is known to be
    /// missing.
    pub(crate) fn magento_ui_component_exists(&self, name: &str) -> Option<bool> {
        if self.magento_components().modules().is_empty() {
            return None;
        }
        Some(!self.magento_ui_components().files(name).is_empty())
    }

    /// The start of each file of the component `name` a page of `area`
    /// loads.
    fn magento_ui_component_locations_in(&self, name: &str, area: Option<Area>) -> Vec<Location> {
        self.magento_ui_components()
            .files_for(name, area)
            .into_iter()
            .filter_map(|file| crate::util::path_to_url(&file.path))
            .map(|uri| crate::definition::point_location(uri, Position::new(0, 0)))
            .collect()
    }

    /// Where the component `name`, written in the file at `uri`, is
    /// configured: its files of the area of that file and of `view/base`.
    pub(crate) fn magento_ui_component_definitions(&self, name: &str, uri: &str) -> Vec<Location> {
        let area =
            crate::util::uri_to_path(uri).and_then(|path| self.magento_components().area_of(&path));
        self.magento_ui_component_locations_in(name, area)
    }

    /// The layouts that place the component `name`, those in `vendor/`
    /// included, and its files when `include_declaration` holds.
    pub(crate) fn magento_ui_component_references(
        &self,
        name: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let kind = StringKeyKind::MagentoUiComponent;
        let reference_key = crate::reference_index::string_key_reference_key(kind, name);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        let mut locations = crate::virtual_members::laravel::find_string_key_usages(
            &kind, name, self, &snapshot, false,
        );
        let names = self.magento_layout_names();
        for location in self.magento_byte_range_locations(names.ui_component_placements(name)) {
            if !locations.contains(&location) {
                locations.push(location);
            }
        }
        if include_declaration {
            for location in self.magento_ui_component_locations_in(name, None) {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// Find References on a component's file at `uri`, from where no symbol
    /// is: the layouts that place the component.  `None` for another file.
    pub(crate) fn magento_ui_component_file_references(
        &self,
        uri: &str,
        include_declaration: bool,
    ) -> Option<Vec<Location>> {
        if !self.is_magento_project() || !is_ui_component_uri(uri) {
            return None;
        }
        let locations =
            self.magento_ui_component_references(component_name(uri)?, include_declaration);
        (!locations.is_empty()).then_some(locations)
    }

    /// The hover text of the component `name`: its files.
    pub(crate) fn magento_ui_component_detail(&self, name: &str) -> String {
        let components = self.magento_ui_components();
        let files = components.files(name);
        if files.is_empty() {
            return "No module has a file for it".to_string();
        }
        files
            .iter()
            .map(|file| {
                let uri = crate::util::path_to_uri(&file.path);
                let shown = self
                    .workspace_relative_path(&uri)
                    .unwrap_or_else(|| file.path.to_string_lossy().into_owned());
                format!("- `{shown}`")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Complete a component name in a layout's `<uiComponent name>`.
    pub(crate) fn magento_ui_component_completion(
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
        let TypingSite::Attribute {
            element: "uiComponent",
            attribute: "name",
            start,
        } = crate::xml::typing_site(content, cursor)?
        else {
            return None;
        };
        self.symfony_names_response(
            StringKeyKind::MagentoUiComponent,
            self.magento_ui_component_names(),
            content,
            start,
            cursor,
            position,
        )
    }
}

#[cfg(test)]
#[path = "ui_components_tests.rs"]
mod tests;

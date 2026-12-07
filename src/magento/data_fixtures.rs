//! Integration test data fixtures: the files and methods a test's
//! `@magentoDataFixture` tags name.
//!
//! ```php
//! /**
//!  * @magentoDataFixture Magento/Catalog/_files/product_simple.php
//!  * @magentoDataFixture Acme_Shop::Test/Integration/_files/cart.php
//!  * @magentoDataFixture createCart
//!  */
//! ```
//!
//! `@magentoDataFixture`, `@magentoApiDataFixture`, and
//! `@magentoDataFixtureBeforeTransaction` take one fixture each, which
//! Magento's `DataFixtureFactory` reads as a callable first (a method of the
//! test class, or `Class::method`), and otherwise as a file that sets up the
//! data.  A file written after `Vendor_Module::` is below the module's
//! folder, and one without is below `dev/tests/integration/testsuite`, for
//! the API tests too (`LegacyDataFixturePathResolver`).
//!
//! A method is a member reference like a PHPUnit `@depends` tag's.  A file
//! is a [`StringKeyKind::MagentoDataFixture`] key, the name as written, and
//! one that is not there is reported when its module is the project's:
//! Magento fails the test when it cannot `require` the file.  A file below
//! the test suite belongs to the module its first two folders spell
//! (`Magento/Catalog` is `Magento_Catalog`), and is judged only where the
//! test suite is installed.
//!
//! The files are looked up on disk as they are asked for, so nothing is
//! kept.

use std::path::{Path, PathBuf};

use tower_lsp_server::gen_lsp_types::{CompletionItemKind, CompletionResponse, Location, Position};

use super::template_names::push_module_path_spans;
use super::view_files::{FileFilter, entry_items, folder_entries, path_response};
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolSpan};

/// The tags that name a data fixture.
const FIXTURE_TAGS: [&str; 3] = [
    "magentoDataFixture",
    "magentoApiDataFixture",
    "magentoDataFixtureBeforeTransaction",
];

/// The folder of the integration tests' fixtures below a store's root.
const TESTSUITE_DIR: &str = "dev/tests/integration/testsuite";

/// Whether `name` is spelled like a PHP identifier.
fn is_identifier(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether the fixture `reference` names a method, which Magento calls
/// rather than reading a file: a bare name, a method of the test class, or
/// `Class::method`.
pub(crate) fn names_method(reference: &str) -> bool {
    match reference.rsplit_once("::") {
        Some((_, method)) => is_identifier(method.strip_suffix("()").unwrap_or(method)),
        None => is_identifier(reference.strip_suffix("()").unwrap_or(reference)),
    }
}

/// Add the spans of the fixture file `reference`, written at `start`, to
/// `out`: the file's, and the module's when it is written after one.  A
/// URL, a path from the root, and a name whose module part is spelled like
/// no module are left out.
pub(crate) fn push_fixture_spans(reference: &str, start: u32, out: &mut Vec<SymbolSpan>) {
    if reference.is_empty() || reference.contains("://") || reference.starts_with('/') {
        return;
    }
    if let Some((module, path)) = reference.split_once("::")
        && (!super::module_names::is_module_name(module) || path.trim_start_matches('/').is_empty())
    {
        return;
    }
    push_module_path_spans(
        StringKeyKind::MagentoDataFixture,
        reference.to_string(),
        reference,
        start as usize,
        out,
    );
}

/// The module and the path of a fixture's key, the module `None` for a file
/// below the test suite.
fn split_fixture_key(key: &str) -> (Option<&str>, &str) {
    match key.split_once("::") {
        Some((module, path)) => (Some(module), path.trim_start_matches('/')),
        None => (None, key),
    }
}

/// The module a file below the test suite belongs to: the one its first two
/// folders spell.
fn testsuite_module(path: &str) -> Option<String> {
    let mut segments = path.split('/');
    let module = format!("{}_{}", segments.next()?, segments.next()?);
    segments.next()?;
    super::module_names::is_module_name(&module).then_some(module)
}

/// Where the fixture being typed at `cursor` starts, when the cursor is in
/// the reference of a fixture tag on its line.
fn fixture_start(content: &str, cursor: usize) -> Option<usize> {
    let before = content.get(..cursor)?;
    let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
    let at = line.rfind('@')?;
    let after = &line[at + 1..];
    let name_end = after.find(char::is_whitespace)?;
    if !FIXTURE_TAGS.contains(&&after[..name_end]) {
        return None;
    }
    let rest = &after[name_end..];
    let typed = rest.trim_start();
    if typed.contains(char::is_whitespace) || rest.len() == typed.len() {
        return None;
    }
    Some(cursor - typed.len())
}

impl Backend {
    /// The `dev/tests/integration/testsuite` folder of each of the
    /// workspace's Magento projects that has one installed.
    fn magento_testsuite_dirs(&self) -> Vec<PathBuf> {
        self.magento
            .projects
            .read()
            .iter()
            .map(|(root, ..)| root.join(TESTSUITE_DIR))
            .filter(|dir| dir.is_dir())
            .collect()
    }

    /// The folders the fixture of `module` (below the test suite for
    /// `None`) may be in.
    fn magento_fixture_dirs(&self, module: Option<&str>) -> Vec<PathBuf> {
        match module {
            Some(module) => self
                .magento_components()
                .module(module)
                .map(|module| vec![module.dir.clone()])
                .unwrap_or_default(),
            None => self.magento_testsuite_dirs(),
        }
    }

    /// The file of the fixture `key` names, in each place it may be.
    pub(crate) fn magento_data_fixture_files(&self, key: &str) -> Vec<PathBuf> {
        let (module, path) = split_fixture_key(key);
        if !crate::util::is_contained_relative_path(Path::new(path)) {
            return Vec::new();
        }
        self.magento_fixture_dirs(module)
            .into_iter()
            .map(|dir| dir.join(path))
            .filter(|file| file.is_file())
            .collect()
    }

    /// Whether the fixture `key` names is there.  `None` for one of a
    /// module the project lacks, and for one below a test suite the
    /// project does not have installed, which are not known to be missing.
    pub(crate) fn magento_data_fixture_exists(&self, key: &str) -> Option<bool> {
        let (module, path) = split_fixture_key(key);
        let components = self.magento_components();
        match module {
            Some(module) => {
                components.module(module)?;
            }
            None => {
                components.module(&testsuite_module(path)?)?;
                if self.magento_testsuite_dirs().is_empty() {
                    return None;
                }
            }
        }
        Some(!self.magento_data_fixture_files(key).is_empty())
    }

    /// The start of the file of the fixture `key` names.
    pub(crate) fn magento_data_fixture_locations(&self, key: &str) -> Vec<Location> {
        self.magento_data_fixture_files(key)
            .iter()
            .filter_map(|file| crate::util::path_to_url(file))
            .map(|uri| crate::definition::point_location(uri, Position::new(0, 0)))
            .collect()
    }

    /// The hover text of the fixture `key` names: its file.
    pub(crate) fn magento_data_fixture_detail(&self, key: &str) -> String {
        self.magento_files_detail(&self.magento_data_fixture_files(key))
    }

    /// Complete a fixture file in a `@magentoDataFixture` tag, a folder at
    /// a time: below a module's name, the module's files; without one, the
    /// test suite's files, and the modules.
    pub(crate) fn magento_data_fixture_completion(
        &self,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = fixture_start(content, cursor)?;
        let typed = content.get(start..cursor)?;
        let items = match typed.split_once("::") {
            Some((module, path)) => {
                let dirs = self.magento_fixture_dirs(Some(module));
                if dirs.is_empty() {
                    return None;
                }
                entry_items(
                    &format!("{module}::"),
                    path,
                    folder_entries(&dirs, path, FileFilter::Php),
                )
            }
            None => {
                let dirs = self.magento_testsuite_dirs();
                let mut items =
                    entry_items("", typed, folder_entries(&dirs, typed, FileFilter::Php));
                if !typed.contains('/') {
                    let typed = typed.as_bytes();
                    items.extend(
                        self.magento_components()
                            .modules()
                            .iter()
                            .filter(|module| {
                                module
                                    .name
                                    .as_bytes()
                                    .get(..typed.len())
                                    .is_some_and(|head| head.eq_ignore_ascii_case(typed))
                            })
                            .map(|module| {
                                let text = format!("{}::", module.name);
                                (text.clone(), text, CompletionItemKind::Module)
                            }),
                    );
                }
                items
            }
        };
        path_response(items, content, start, position)
    }
}

#[cfg(test)]
#[path = "data_fixtures_tests.rs"]
mod tests;

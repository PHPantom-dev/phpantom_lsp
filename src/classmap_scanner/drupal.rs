//! The Drupal web-root scan, which indexes the directories Drupal
//! projects keep out of version control and collects the files Drupal
//! reads declarations from.

use std::path::{Path, PathBuf};

use super::WorkspaceScanResult;
use super::discovery::{progress_add_total, scan_files_parallel_noting};
use super::filters::IndexFilters;
use super::walk::{is_file_entry, walk_parallel};
use crate::progress::ScanProgress;

/// Scan Drupal-specific directories for PHP symbols, bypassing `.gitignore`.
///
/// Drupal projects typically exclude their web root directories
/// (`web/core`, `web/modules/contrib`, etc.) from version control via
/// `.gitignore` because those files are managed by Composer.  The normal
/// gitignore-aware walkers would therefore silently skip the most important
/// parts of the codebase.  This function walks with gitignore **disabled**
/// so that those directories are always indexed.
///
/// In addition to `.php` files, Drupal uses several other file extensions
/// for valid PHP source: `.module`, `.install`, `.theme`, `.profile`,
/// `.inc`, and `.engine`.  All are included by this scanner.
///
/// Test directories are indexed too: module tests extend base classes
/// that live in `core/tests/` (`Drupal\Tests\UnitTestCase`,
/// `Drupal\KernelTests\KernelTestBase`, …) and reference test modules
/// under `*/tests/modules/`, so skipping them by name leaves those
/// classes unresolvable. Projects that want a smaller index can trim it
/// with `[indexing] exclude`, which is honored here like everywhere
/// else; duplicate fixture classes are handled by the classmap's
/// first-wins merge.
///
/// The same walk collects the files Drupal reads declarations from,
/// returned beside the symbols.
pub fn scan_drupal_directories(
    web_root: &Path,
    filters: &std::sync::Arc<IndexFilters>,
    progress: Option<&ScanProgress>,
) -> (WorkspaceScanResult, DrupalDeclarationFiles) {
    use ignore::WalkBuilder;

    // Whole folders, not only their `contrib` and `custom` halves: sites
    // also group modules by vendor (`modules/acme/`), keep them directly
    // under `modules/`, or ship them inside a profile.
    let roots: Vec<PathBuf> = ["core", "modules", "themes", "profiles", "sites"]
        .iter()
        .map(|rel| web_root.join(rel))
        .filter(|dir| dir.exists())
        .collect();

    let mut php_files: Vec<(PathBuf, crate::ClassCompletionOrigin)> = Vec::new();
    let mut declaration_files = DrupalDeclarationFiles::default();

    if let Some((first_root, other_roots)) = roots.split_first() {
        let filter_excludes = std::sync::Arc::clone(filters);
        let mut builder = WalkBuilder::new(first_root);
        builder
            // Gitignore is intentionally disabled — Drupal's .gitignore
            // excludes web/core and web/modules/contrib which are the
            // most critical directories to index.
            .git_ignore(false)
            .git_global(false)
            .git_exclude(false)
            .hidden(true) // still skip .git, .idea, etc.
            .parents(true)
            .ignore(false)
            .filter_entry(move |entry| {
                let is_dir = entry.file_type().is_some_and(|ft| ft.is_dir());
                !filter_excludes.is_excluded_entry(entry.path(), is_dir)
            });
        for dir in other_roots {
            builder.add(dir);
        }

        // Sorted by root and then by path, so the classmap's first-wins
        // merge sees the folders in the order listed above.
        let found = walk_parallel(builder, |entry| {
            if !is_file_entry(entry) {
                return None;
            }
            let path = entry.path();
            let kind = classify_drupal_file(path, web_root, filters)?;
            let root = path.ancestors().nth(entry.depth())?;
            let root_index = roots.iter().position(|r| r == root)?;
            Some((root_index, path.to_path_buf(), kind))
        });

        for (_, path, kind) in found {
            match kind {
                DrupalFile::Php {
                    service_provider,
                    hooks,
                } => {
                    if service_provider {
                        declaration_files.service_providers.push(path.clone());
                    }
                    if hooks {
                        declaration_files.declarations.push(path.clone());
                    }
                    php_files.push((path, crate::ClassCompletionOrigin::Project));
                }
                DrupalFile::DefaultConfig { field_storage } => {
                    if field_storage {
                        declaration_files.declarations.push(path.clone());
                    }
                    declaration_files.default_config.push(path);
                }
                DrupalFile::ConfigSchema => declaration_files.config_schemas.push(path),
                DrupalFile::Declaration => declaration_files.declarations.push(path),
                DrupalFile::Template => declaration_files.templates.push(path),
                DrupalFile::TestServices => declaration_files.service_definitions.push(path),
            }
        }
    }

    progress_add_total(progress, php_files.len());
    // Test code's containers are mocks, so what it defines is left out.
    let (result, defining) = scan_files_parallel_noting(&php_files, progress, |path, content| {
        crate::drupal::services::may_define_services(content)
            && !path
                .strip_prefix(web_root)
                .unwrap_or(path)
                .components()
                .any(|part| part.as_os_str() == "tests")
    });
    declaration_files.service_definitions.extend(defining);
    (result, declaration_files)
}

/// What the Drupal walk found a file to be.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum DrupalFile {
    /// PHP source, which may also be a service provider or hold hooks.
    Php {
        service_provider: bool,
        hooks: bool,
    },
    /// A default configuration file, which may declare a field storage.
    DefaultConfig {
        field_storage: bool,
    },
    ConfigSchema,
    Declaration,
    Template,
    TestServices,
}

/// What the file at `path` in `web_root` is to the Drupal walk, or `None`
/// when the walk has no use for it.
fn classify_drupal_file(
    path: &Path,
    web_root: &Path,
    filters: &IndexFilters,
) -> Option<DrupalFile> {
    if is_drupal_php_file(path) || filters.is_php_file(path) {
        Some(DrupalFile::Php {
            service_provider: crate::drupal::service_providers::is_service_provider_file(
                path, web_root,
            ),
            hooks: crate::drupal::is_hook_php_file(path, web_root),
        })
    } else if crate::drupal::config::is_default_config_file(path, web_root) {
        // A field storage file is read for the field it declares,
        // where the workspace walk does not reach core and contrib.
        Some(DrupalFile::DefaultConfig {
            field_storage: crate::drupal::field_storage::is_field_storage_file(path),
        })
    } else if crate::drupal::config::is_schema_file(path, web_root) {
        Some(DrupalFile::ConfigSchema)
    } else if crate::drupal::is_declaration_file(path, web_root) {
        Some(DrupalFile::Declaration)
    } else if crate::drupal::is_template_file(path, web_root) {
        Some(DrupalFile::Template)
    } else if crate::drupal::services::is_test_services_file(path, web_root) {
        Some(DrupalFile::TestServices)
    } else {
        None
    }
}

/// The files a Drupal web root declares things in.
#[derive(Default)]
pub struct DrupalDeclarationFiles {
    /// The YAML files Drupal reads declarations from (see
    /// `drupal::is_declaration_file`), the field storage files among the
    /// default configuration files, and the PHP files that document or
    /// implement hooks (see `drupal::is_hook_php_file`).
    pub declarations: Vec<PathBuf>,
    /// The service providers whose `alter()` may give a service another
    /// class (see `drupal::service_providers`).
    pub service_providers: Vec<PathBuf>,
    /// The default configuration files, which are never parsed (see
    /// `drupal::config`).
    pub default_config: Vec<PathBuf>,
    /// The configuration schema files.
    pub config_schemas: Vec<PathBuf>,
    /// The Twig templates theme hooks are drawn with (see
    /// `drupal::is_template_file`), recorded without being read.
    pub templates: Vec<PathBuf>,
    /// The PHP files that may define services, and test modules' services
    /// files (see `drupal::services`), recorded without being read.
    pub service_definitions: Vec<PathBuf>,
}

/// The extensions besides `.php` that Drupal treats as PHP source.
pub(crate) const DRUPAL_PHP_EXTENSIONS: [&str; 6] =
    ["module", "install", "theme", "profile", "inc", "engine"];

/// Return `true` for file extensions that Drupal treats as PHP source.
fn is_drupal_php_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext == "php" || DRUPAL_PHP_EXTENSIONS.contains(&ext))
}

#[cfg(test)]
#[path = "drupal_tests.rs"]
mod tests;

//! Shared, lazy translation declarations for editor features.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{Location, Range, Uri};

use crate::Backend;
use crate::text_position::LineIndex;

use super::provider_resources::ProviderResource;
use super::trans_json::collect_json_trans_declarations;
use super::trans_keys::{
    app_lang_locale_and_group, collect_trans_declarations, published_trans_dirs,
};

/// A language file shared by all the keys it declares.
pub(crate) struct TranslationFile {
    /// The URI shared by this file's declarations.
    pub uri: Uri,
    /// The locale derived from the containing directory or JSON filename.
    pub locale: String,
    /// PHP group name, with its package namespace; JSON files have no group.
    pub group: Option<String>,
    is_override: bool,
}

/// One locale's declaration of a translation key.
pub(crate) struct TranslationEntry {
    /// Index of the declaring file in [`TranslationCatalog::files`].
    pub file: usize,
    /// The key's source range in UTF-16 coordinates.
    pub range: Range,
    /// The literal translation, when its value is statically known.
    pub value: Option<String>,
    /// Whether the key describes an array of translations.
    pub is_group: bool,
}

/// Translation keys, values, and locations parsed once per resource update.
/// Files and key strings are shared across locales instead of duplicating
/// paths for every entry. The ordered maps also keep completion stable.
#[derive(Default)]
pub(crate) struct TranslationCatalog {
    /// Sorted keys shared by completion and diagnostics without copying the catalog.
    pub keys: Arc<[String]>,
    /// The definitions of each key, ordered by locale and file URI.
    pub entries: BTreeMap<String, Vec<TranslationEntry>>,
    /// All readable PHP and JSON language files, including empty groups.
    pub files: Vec<TranslationFile>,
    /// Locales declared by directories or JSON filenames.
    pub locales: BTreeSet<String>,
    roots: Vec<String>,
}

impl TranslationCatalog {
    /// Whether an edit falls below one of the catalog's translation roots.
    pub(crate) fn contains_uri(&self, uri: &str) -> bool {
        self.roots.iter().any(|root| uri.starts_with(root))
    }

    fn insert_file(
        &mut self,
        backend: &Backend,
        path: &Path,
        locale: &str,
        namespace: &str,
        group: Option<&str>,
    ) {
        let Some(uri) = crate::util::path_to_url(path) else {
            return;
        };
        let Some(content) = backend.get_file_content(uri.as_str()) else {
            return;
        };
        let group = if path.extension().is_some_and(|ext| ext == "php") {
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                return;
            };
            let stem = group.unwrap_or(stem);
            Some(if namespace.is_empty() {
                stem.to_string()
            } else {
                format!("{namespace}::{stem}")
            })
        } else {
            None
        };
        let declarations = match &group {
            Some(group) => collect_trans_declarations(&content, group),
            None => collect_json_trans_declarations(&content),
        };
        let file = self.files.len();
        let is_override = !namespace.is_empty()
            && uri
                .path()
                .split_once("/lang/vendor/")
                .is_some_and(|(_, path)| {
                    path.strip_prefix(namespace)
                        .is_some_and(|rest| rest.starts_with('/'))
                });
        self.files.push(TranslationFile {
            uri,
            locale: locale.to_string(),
            group,
            is_override,
        });
        let lines = LineIndex::new(&content);
        for declaration in declarations {
            let entry = TranslationEntry {
                file,
                range: Range::new(
                    lines.position(declaration.start),
                    lines.position(declaration.end),
                ),
                value: declaration.value,
                is_group: declaration.is_group,
            };
            let entries = self.entries.entry(declaration.key).or_default();
            // PHP arrays and JSON objects both keep the last duplicate key.
            if let Some(previous) = entries.iter_mut().find(|entry| entry.file == file) {
                *previous = entry;
            } else {
                entries.push(entry);
            }
        }
    }

    fn insert_locale(&mut self, backend: &Backend, path: &Path, namespace: &str) {
        let Some(locale) = path.file_name().and_then(|name| name.to_str()) else {
            return;
        };
        if locale == "vendor" {
            return;
        }
        self.locales.insert(locale.to_string());
        self.insert_locale_files(backend, path, locale, namespace, "");
    }

    fn insert_locale_entry(
        &mut self,
        backend: &Backend,
        path: &Path,
        locale: &str,
        namespace: &str,
        subdir: &str,
        is_directory: bool,
    ) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return;
        };
        if is_directory {
            self.insert_locale_files(
                backend,
                path,
                locale,
                namespace,
                &format!("{subdir}{name}/"),
            );
        } else if let Some(stem) = name.strip_suffix(".php") {
            self.insert_file(
                backend,
                path,
                locale,
                namespace,
                Some(&format!("{subdir}{stem}")),
            );
        }
    }

    fn insert_locale_files(
        &mut self,
        backend: &Backend,
        path: &Path,
        locale: &str,
        namespace: &str,
        subdir: &str,
    ) {
        let Ok(files) = std::fs::read_dir(path) else {
            return;
        };
        for file in files.flatten() {
            // Do not recurse through directory symlinks back into the locale tree.
            self.insert_locale_entry(
                backend,
                &file.path(),
                locale,
                namespace,
                subdir,
                file.file_type().is_ok_and(|kind| kind.is_dir()),
            );
        }
    }

    fn insert_open_group(&mut self, backend: &Backend, uri: &str, locale: &str, group: &str) {
        if self.files.iter().any(|file| file.uri.as_str() == uri) {
            return;
        }
        let Some(parsed_uri) = crate::util::parse_url(uri) else {
            return;
        };
        let Some(path) = crate::util::url_to_path(&parsed_uri) else {
            return;
        };
        self.locales.insert(locale.to_string());
        self.insert_file(backend, &path, locale, "", Some(group));
    }
}

impl Backend {
    /// Read the shared translation catalog, building it only on a cache miss.
    pub(crate) fn cached_translations(&self) -> Arc<TranslationCatalog> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.translations,
            |cache| &cache.translations,
            |cache| &mut cache.translations,
            |catalog, uri| {
                if catalog.contains_uri(uri) {
                    self.laravel.string_key_cache.write().translations.forget();
                }
            },
            || Arc::new(self.build_translation_catalog()),
        )
    }

    fn build_translation_catalog(&self) -> TranslationCatalog {
        let mut roots = self.laravel.provider_resources.read().trans_dirs.clone();
        let app_root = self.laravel_root();
        if let Some(root) = &app_root {
            let overrides: Vec<_> = roots
                .iter()
                .filter(|resource| !resource.namespace.is_empty())
                .flat_map(|resource| {
                    published_trans_dirs(root, &resource.namespace).map(|path| ProviderResource {
                        path,
                        namespace: resource.namespace.clone(),
                    })
                })
                .collect();
            roots.extend(overrides);
            roots.extend(
                ["lang", "resources/lang"].map(|directory| ProviderResource {
                    path: root.join(directory),
                    namespace: String::new(),
                }),
            );
        }
        // CLI roots may be relative; normalize before deduplication and URI creation.
        for root in &mut roots {
            if root.path.is_relative()
                && let Ok(path) = std::path::absolute(&root.path)
            {
                root.path = path;
            }
        }
        roots.sort_by(|a, b| (&a.path, &a.namespace).cmp(&(&b.path, &b.namespace)));
        roots.dedup();
        let mut catalog = TranslationCatalog::default();
        for root in roots {
            if let Some(uri) = crate::util::dir_path_to_url(&root.path) {
                catalog.roots.push(uri.to_string());
            }
            let Ok(entries) = std::fs::read_dir(&root.path) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    catalog.insert_locale(self, &path, &root.namespace);
                } else if root.namespace.is_empty()
                    && path.extension().is_some_and(|ext| ext == "json")
                    && let Some(locale) = path.file_stem().and_then(|name| name.to_str())
                {
                    catalog.locales.insert(locale.to_string());
                    catalog.insert_file(self, &path, locale, "", None);
                }
            }
        }
        // A new language file can be open before it exists on disk. Listing the
        // parsed URIs neither waits for the workspace index nor runs the type
        // engine, so it is safe under the build lock.
        if let Some(root) = app_root {
            let root_uri = crate::util::path_to_uri(&root);
            let is_group = |uri: &str| app_lang_locale_and_group(&root_uri, uri).is_some();
            for uri in self.user_file_uris_unconfirmed(is_group) {
                let Some((locale, group)) = app_lang_locale_and_group(&root_uri, &uri) else {
                    continue;
                };
                catalog.insert_open_group(self, &uri, locale, group);
            }
        }
        for entries in catalog.entries.values_mut() {
            entries.sort_by(|a, b| {
                let a = &catalog.files[a.file];
                let b = &catalog.files[b.file];
                (&a.locale, a.group.is_some(), !a.is_override, &a.uri).cmp(&(
                    &b.locale,
                    b.group.is_some(),
                    !b.is_override,
                    &b.uri,
                ))
            });
        }
        catalog.keys = catalog.entries.keys().cloned().collect();
        catalog
    }

    /// Resolve actual declarations, or the file of a whole PHP group.
    pub(crate) fn translation_definitions(&self, key: &str) -> Vec<Location> {
        let catalog = self.cached_translations();
        if let Some(entries) = catalog.entries.get(key) {
            entries
                .iter()
                .map(|entry| Location::new(catalog.files[entry.file].uri.clone(), entry.range))
                .collect()
        } else {
            catalog
                .files
                .iter()
                .filter(|file| file.group.as_deref() == Some(key))
                .map(|file| Location::new(file.uri.clone(), Range::default()))
                .collect()
        }
    }
}

#[cfg(test)]
#[path = "trans_catalog_tests.rs"]
mod tests;

//! The project configuration, the indexing filters compiled from it, and
//! the PHP version the stubs are filtered for.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::{Backend, classmap_scanner, composer, config, stubs, types};

impl Backend {
    /// Return the current project configuration.
    ///
    /// Returns a clone of the [`Config`](config::Config) loaded from
    /// `.phpantom.toml` (or the default config when the file is missing).
    pub fn config(&self) -> config::Config {
        self.workspace.config.lock().clone()
    }

    /// Whether the editor is shown any diagnostics at all; see
    /// [`DiagnosticsConfig::enabled`](config::DiagnosticsConfig::enabled).
    /// Reads the one flag without cloning the whole config.
    pub(crate) fn diagnostics_enabled(&self) -> bool {
        self.workspace.config.lock().diagnostics.enabled()
    }

    /// Whether a type mismatch that only a `null` or `false` causes is
    /// reported; see
    /// [`DiagnosticsConfig::possibly_empty_mismatches_enabled`](config::DiagnosticsConfig::possibly_empty_mismatches_enabled).
    /// Reads the one flag without cloning the whole config.
    pub(crate) fn possibly_empty_mismatches_enabled(&self) -> bool {
        self.workspace
            .config
            .lock()
            .diagnostics
            .possibly_empty_mismatches_enabled()
    }

    /// Whether a type mismatch some members of the value's union fit is
    /// reported; see
    /// [`DiagnosticsConfig::partial_union_mismatches_enabled`](config::DiagnosticsConfig::partial_union_mismatches_enabled).
    /// Reads the one flag without cloning the whole config.
    pub(crate) fn partial_union_mismatches_enabled(&self) -> bool {
        self.workspace
            .config
            .lock()
            .diagnostics
            .partial_union_mismatches_enabled()
    }

    /// Whether type mismatches are checked against docblock types, not
    /// just native ones; see
    /// [`DiagnosticsConfig::docblock_type_mismatches_enabled`](config::DiagnosticsConfig::docblock_type_mismatches_enabled).
    /// Reads the one flag without cloning the whole config.
    pub(crate) fn docblock_type_mismatches_enabled(&self) -> bool {
        self.workspace
            .config
            .lock()
            .diagnostics
            .docblock_type_mismatches_enabled()
    }

    /// The directory symlinks the workspace walks have indexed through.
    ///
    /// Walks report into it as they discover links; the watcher
    /// registration and the watched-file handler read it back.
    pub(crate) fn followed_links(&self) -> &crate::classmap_scanner::FollowedLinks {
        &self.workspace.followed_links
    }

    /// Replace the current configuration.
    ///
    /// Used when (re)loading `.phpantom.toml` and by integration tests
    /// to enable opt-in diagnostics like `unresolved-member-access`
    /// without needing a `.phpantom.toml` file. Resets the compiled
    /// `[indexing]` filters so the next scan sees the new settings.
    pub fn set_config(&self, config: config::Config) {
        *self.workspace.config.lock() = config;
        *self.workspace.index_filters.write() = None;
        *self.workspace.diagnostic_excludes.write() = None;
    }

    /// The compiled `[diagnostics] exclude` patterns, built on first use
    /// and cached until [`set_config`](Self::set_config) replaces them.
    pub(crate) fn diagnostic_excludes(&self) -> Arc<classmap_scanner::DiagnosticExcludes> {
        if let Some(excludes) = self.workspace.diagnostic_excludes.read().as_ref() {
            return Arc::clone(excludes);
        }
        let root = self.workspace.workspace_root.read().clone();
        let compiled = Arc::new(classmap_scanner::DiagnosticExcludes::compile(
            root.as_deref(),
            self.workspace.config.lock().diagnostics.exclude(),
        ));
        *self.workspace.diagnostic_excludes.write() = Some(Arc::clone(&compiled));
        compiled
    }

    /// Return the compiled `[indexing]` exclude globs and extra PHP
    /// extensions, building them on first use from the union of the
    /// `.phpantom.toml` layer and the client-supplied layer, with the
    /// include paths of both layers exempted from both.
    ///
    /// The two layers are unioned rather than one overriding the other:
    /// both name files that are not worth indexing, and a client cannot
    /// know what a project's config file already excludes. The compiled
    /// result is cached until [`set_config`](Self::set_config) or
    /// [`set_client_indexing_options`](Self::set_client_indexing_options)
    /// invalidates it, so glob compilation never runs on a per-file path.
    pub(crate) fn index_filters(&self) -> Arc<classmap_scanner::IndexFilters> {
        if let Some(filters) = self.workspace.index_filters.read().as_ref() {
            return Arc::clone(filters);
        }
        let root = self.workspace.workspace_root.read().clone();
        let indexing = self.config().indexing;
        let client = self.workspace.client_indexing.read();
        let is_drupal = self.workspace.is_drupal.load(Ordering::Acquire);
        let is_magento = self.is_magento_project();

        // The overwhelmingly common case is one layer or the other being
        // empty, so only pay for a merged allocation when both contribute.
        let compiled = if client.is_empty() && !is_drupal && !is_magento {
            classmap_scanner::IndexFilters::compile(
                root.as_deref(),
                indexing.exclude(),
                indexing.extensions(),
            )
        } else {
            // The config file's patterns go last so a `!` re-include in
            // `.phpantom.toml` can still override an exclude the editor
            // forwarded: gitignore semantics give the last match priority.
            let exclude = [client.exclude.as_slice(), indexing.exclude()].concat();
            let mut extensions = [client.extensions.as_slice(), indexing.extensions()].concat();
            if is_drupal {
                extensions.extend(
                    crate::drupal::DRUPAL_PHP_EXTENSIONS
                        .iter()
                        .map(|ext| (*ext).to_string()),
                );
            }
            if is_magento {
                extensions.push(crate::magento::TEMPLATE_EXTENSION.to_string());
            }
            classmap_scanner::IndexFilters::compile(root.as_deref(), &exclude, &extensions)
        };
        drop(client);
        let compiled = match root.as_deref() {
            Some(root) => compiled.with_included(self.include_paths(root)),
            None => compiled,
        };

        let compiled = Arc::new(compiled);
        *self.workspace.index_filters.write() = Some(Arc::clone(&compiled));
        compiled
    }

    /// The `[indexing] include` entries as written, those of
    /// `.phpantom.toml` first and then the editor's.
    pub(crate) fn include_entries(&self) -> Vec<String> {
        let mut entries = self
            .workspace
            .config
            .lock()
            .indexing
            .include
            .clone()
            .unwrap_or_default();
        for entry in &self.workspace.client_indexing.read().include {
            if !entries.contains(entry) {
                entries.push(entry.clone());
            }
        }
        entries
    }

    /// The include paths of `.phpantom.toml` and of the editor together,
    /// resolved against `workspace_root` as
    /// [`IndexingConfig::include_paths`](config::IndexingConfig::include_paths)
    /// resolves them.
    pub(crate) fn include_paths(&self, workspace_root: &Path) -> Vec<PathBuf> {
        config::resolve_include_paths(&self.include_entries(), workspace_root)
    }

    /// Whether `uri` is installed library code. It lies under a registered
    /// vendor location and is not an included project path (see
    /// [`Self::is_included_project_uri`]).
    pub(crate) fn is_library_uri(&self, uri: &str) -> bool {
        let under_library = self
            .workspace
            .vendor_uri_prefixes
            .lock()
            .iter()
            .any(|prefix| uri.starts_with(prefix.as_str()));
        under_library && !self.is_included_project_uri(uri)
    }

    /// [`Self::is_library_uri`] against a copy of `vendor_uri_prefixes`
    /// the caller took once, for a loop that asks it of many URIs.
    pub(crate) fn is_library_uri_under(&self, uri: &str, vendor_prefixes: &[String]) -> bool {
        vendor_prefixes
            .iter()
            .any(|prefix| uri.starts_with(prefix.as_str()))
            && !self.is_included_project_uri(uri)
    }

    /// Whether `uri` names, or lies below, an `[indexing] include` entry
    /// inside the workspace. Such a path is the project's own code, even
    /// when it sits under `vendor/`. A package developed from a source
    /// checkout is listed here to be searched, renamed and analysed like
    /// the rest of the project. A stub file stays library code whichever
    /// key names it.
    pub(crate) fn is_included_project_uri(&self, uri: &str) -> bool {
        let filters = self.index_filters();
        if !filters.has_included() || self.is_external_stub_uri(uri) {
            return false;
        }
        let Some(path) = crate::util::uri_to_path(uri) else {
            return false;
        };
        let root = self.workspace.workspace_root.read();
        root.as_deref()
            .is_some_and(|root| filters.is_included_project_path(&path, root))
    }

    /// Replace the client-supplied file filters.
    ///
    /// Called from the `initialize` handshake and again whenever a
    /// `workspace/didChangeConfiguration` arrives. Returns whether the
    /// filters actually changed, so the caller can skip the rescan and
    /// watcher churn a no-op settings push would otherwise cause (clients
    /// re-send their whole settings tree for edits to unrelated keys).
    pub fn set_client_indexing_options(&self, options: config::ClientIndexingOptions) -> bool {
        let mut current = self.workspace.client_indexing.write();
        if *current == options {
            return false;
        }
        *current = options;
        drop(current);
        *self.workspace.index_filters.write() = None;
        true
    }

    /// The inlay hint kinds in force, from `[inlay-hints]` and the
    /// editor's toggles together. Reads the one section without cloning
    /// the whole config.
    pub(crate) fn inlay_hint_kinds(&self) -> config::InlayHintKinds {
        let client = *self.workspace.client_inlay_hints.read();
        config::InlayHintKinds::resolve(&self.workspace.config.lock().inlay_hints, &client)
    }

    /// Replace the editor's inlay hint toggles. Returns whether the kinds
    /// in force changed, so a settings push that leaves them as they were
    /// does not make the editor re-pull every hint.
    pub fn set_client_inlay_hint_options(&self, options: config::ClientInlayHintOptions) -> bool {
        let before = self.inlay_hint_kinds();
        *self.workspace.client_inlay_hints.write() = options;
        self.inlay_hint_kinds() != before
    }

    /// The PHP version that added the built-in `name` of the given kind,
    /// when the target version does not have it yet.  `name` is the
    /// symbol's fully-qualified name.
    pub(crate) fn newer_stub_version(
        &self,
        kind: stubs::StubSymbolKind,
        name: &str,
    ) -> Option<types::PhpVersion> {
        self.newer_stubs.read().get(kind, name)
    }

    /// Whether the class `fqn`, indexed under `uri`, is the embedded stub
    /// of a built-in the target PHP version does not have yet.
    pub(crate) fn is_newer_stub_class(&self, fqn: &str, uri: &str) -> bool {
        stubs::is_embedded_stub_uri(uri)
            && self
                .newer_stub_version(stubs::StubSymbolKind::Class, fqn)
                .is_some()
    }

    /// Whether the constant `name` is a built-in the target PHP version
    /// does not have yet: one of the stub index, or a parsed one whose
    /// `uri` is the embedded stub's.
    pub(crate) fn is_newer_stub_constant(&self, name: &str, uri: Option<&str>) -> bool {
        uri.is_none_or(stubs::is_embedded_stub_uri)
            && self
                .newer_stub_version(stubs::StubSymbolKind::Constant, name)
                .is_some()
    }

    /// The PHP version the project targets: `[php] version` from
    /// `.phpantom.toml`, else the one the editor forwarded, else what
    /// `composer_version` reads from `composer.json`, else the newest
    /// version PHPantom knows. `composer_version` is only called when
    /// neither setting names a version.
    pub(crate) fn configured_php_version(
        &self,
        composer_version: impl FnOnce() -> Option<types::PhpVersion>,
    ) -> types::PhpVersion {
        let from_config = self
            .workspace
            .config
            .lock()
            .php
            .version
            .as_deref()
            .and_then(types::PhpVersion::from_composer_constraint);
        from_config
            .or_else(|| {
                self.workspace
                    .client_php
                    .read()
                    .version
                    .as_deref()
                    .and_then(types::PhpVersion::from_composer_constraint)
            })
            .or_else(composer_version)
            .unwrap_or_default()
    }

    /// Replace the PHP version the editor forwarded. Returns whether it
    /// changed; the caller re-derives the version in force with
    /// [`refresh_php_version`](Self::refresh_php_version).
    pub fn set_client_php_options(&self, options: config::ClientPhpOptions) -> bool {
        let mut current = self.workspace.client_php.write();
        if *current == options {
            return false;
        }
        *current = options;
        true
    }

    /// Re-derive the PHP version after one of its sources changed
    /// mid-session, and switch to it when it moved. Returns whether it
    /// did.
    pub(crate) fn refresh_php_version(&self) -> bool {
        let root = self.workspace.workspace_root.read().clone();
        let version = self.configured_php_version(|| {
            let package = composer::try_read_composer_package(root.as_deref()?).ok()??;
            composer::detect_php_version_from_package(&package)
        });
        self.apply_php_version(version)
    }

    /// Switch a running session to `version`: filter the stubs for it,
    /// drop what was parsed from them for the old one, and read the open
    /// files again, which also re-diagnoses them. Returns whether the
    /// version changed.
    ///
    /// Files that are not open keep what they were parsed with; what they
    /// declare does not depend on the version.
    pub(crate) fn apply_php_version(&self, version: types::PhpVersion) -> bool {
        if version == self.php_version() {
            return false;
        }
        tracing::info!("PHPantom: target PHP version is now {version}");
        self.set_php_version(version);
        self.forget_embedded_stub_parses();
        self.clear_not_found_caches();
        self.clear_resolved_class_cache();
        self.member_completion_cache.lock().clear();
        self.reparse_open_files();
        true
    }

    /// Return the configured PHP version.
    pub fn php_version(&self) -> types::PhpVersion {
        *self.workspace.php_version.lock()
    }

    /// Set the PHP version (used by integration tests and during
    /// server initialization after reading `composer.json`).
    ///
    /// Also filters `stub_function_index`, `stub_index`, and
    /// `stub_constant_index` to remove entries that do not exist in
    /// the given PHP version, and rebuilds the stub-path index, which is
    /// filtered the same way.  What an earlier call filtered out is put
    /// back first, so the version can move in either direction; what is
    /// already parsed from the stubs is not touched here (see
    /// [`apply_php_version`](Self::apply_php_version)).
    pub fn set_php_version(&self, version: types::PhpVersion) {
        let previous = std::mem::replace(&mut *self.workspace.php_version.lock(), version);
        if previous != version && self.has_external_stubs() {
            self.refresh_stub_paths();
        }
        let mut removed_entries = std::mem::take(&mut *self.removed_stubs.write());
        {
            let mut index = self.stub_function_index.write();
            for (name, source) in removed_entries.functions.drain(..) {
                if !index.contains_key(&name) {
                    index.insert(name, source);
                }
            }
        }
        {
            let mut index = self.stub_index.write();
            for (name, source) in removed_entries.classes.drain(..) {
                if !index.contains_key(&name) {
                    index.insert(name, source);
                }
            }
        }
        {
            let mut index = self.stub_constant_index.write();
            for (name, source) in removed_entries.constants.drain(..) {
                index.entry(name).or_insert(source);
            }
        }
        // Every symbol a stub file declares shares that file's `&'static str`,
        // so each file is scanned once for its removed and newer
        // declarations and the filters below are a set lookup per symbol.
        type FileScan = (
            Option<stubs::RemovedStubNames<'static>>,
            Option<stubs::NewerStubNames<'static>>,
        );
        let mut scans: HashMap<usize, FileScan> = HashMap::new();
        fn scan<'m>(
            scans: &'m mut HashMap<usize, FileScan>,
            source: &'static str,
            version: types::PhpVersion,
        ) -> &'m FileScan {
            scans.entry(source.as_ptr() as usize).or_insert_with(|| {
                (
                    stubs::removed_stub_names(source, version),
                    stubs::is_bundled_extension_stub_file(source)
                        .then(|| stubs::newer_stub_names(source, version))
                        .flatten(),
                )
            })
        }
        let mut newer = stubs::NewerStubSymbols::default();
        self.stub_function_index.write().retain(|name, source| {
            let (removed, added) = scan(&mut scans, source, version);
            if let Some(since) = added
                .as_ref()
                .and_then(|n| n.get(stubs::StubSymbolKind::Function, name))
            {
                newer.functions.insert(name, since);
            }
            let keep = !removed
                .as_ref()
                .is_some_and(|n| n.contains(stubs::StubSymbolKind::Function, name));
            if !keep {
                removed_entries.functions.push((name.to_string(), *source));
            }
            keep
        });
        self.stub_index.write().retain(|name, source| {
            let (removed, added) = scan(&mut scans, source, version);
            if let Some(since) = added
                .as_ref()
                .and_then(|n| n.get(stubs::StubSymbolKind::Class, name))
            {
                newer.classes.insert(name, since);
            }
            let keep = !removed
                .as_ref()
                .is_some_and(|n| n.contains(stubs::StubSymbolKind::Class, name));
            if !keep {
                removed_entries.classes.push((name.to_string(), *source));
            }
            keep
        });
        self.stub_constant_index.write().retain(|&name, source| {
            let (removed, added) = scan(&mut scans, source, version);
            if let Some(since) = added
                .as_ref()
                .and_then(|n| n.get(stubs::StubSymbolKind::Constant, name))
            {
                newer.constants.insert(name, since);
            }
            let keep = !removed
                .as_ref()
                .is_some_and(|n| n.contains(stubs::StubSymbolKind::Constant, name));
            if !keep {
                removed_entries.constants.push((name, *source));
            }
            keep
        });
        *self.removed_stubs.write() = removed_entries;
        newer.members = scans
            .values()
            .filter_map(|(_, added)| added.as_ref())
            .flat_map(|names| names.members.iter())
            .map(|name| name.to_ascii_lowercase())
            .collect();
        *self.newer_stubs.write() = newer;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::Backend;
    use crate::config;
    use crate::types::PhpVersion;

    const STUB: &str = concat!(
        "<?php\n",
        "/**\n",
        " * @removed 8.0\n",
        " */\n",
        "function each(&$array): array {}\n",
        "function kept(): int {}\n",
    );

    fn backend() -> Backend {
        Backend::new_test_with_all_stubs(
            HashMap::new(),
            HashMap::from([("each", STUB), ("kept", STUB)]),
            HashMap::new(),
        )
    }

    /// The stub filter used to drop what the version lacked for good, so a
    /// session could move to a newer version but never back.
    #[test]
    fn a_built_in_filtered_out_comes_back_on_an_older_version() {
        let backend = backend();
        assert!(!backend.stub_function_index.read().contains_key("each"));

        backend.set_php_version(PhpVersion::new(7, 4));
        assert!(backend.stub_function_index.read().contains_key("each"));

        backend.set_php_version(PhpVersion::new(8, 2));
        assert!(!backend.stub_function_index.read().contains_key("each"));
        assert!(backend.stub_function_index.read().contains_key("kept"));
    }

    /// What was parsed from the stubs for the old version is not served
    /// under the new one: a built-in the new version removed stops
    /// resolving even after a lookup already loaded it.
    #[test]
    fn switching_versions_drops_what_the_stubs_parsed() {
        let backend = backend();
        backend.set_php_version(PhpVersion::new(7, 4));
        assert!(backend.find_or_load_function(&["each"]).is_some());
        assert!(backend.find_or_load_function(&["kept"]).is_some());

        assert!(backend.apply_php_version(PhpVersion::new(8, 2)));
        assert!(backend.find_or_load_function(&["each"]).is_none());
        assert!(backend.find_or_load_function(&["kept"]).is_some());

        assert!(backend.apply_php_version(PhpVersion::new(7, 4)));
        assert!(backend.find_or_load_function(&["each"]).is_some());
        assert!(!backend.apply_php_version(PhpVersion::new(7, 4)));
    }

    /// `.phpantom.toml` wins over the editor, which wins over
    /// `composer.json`.
    #[test]
    fn the_version_sources_rank_config_then_editor_then_composer() {
        let backend = Backend::new_test();
        let composer = || Some(PhpVersion::new(8, 1));
        assert_eq!(
            backend.configured_php_version(composer),
            PhpVersion::new(8, 1)
        );

        backend.set_client_php_options(config::ClientPhpOptions {
            version: Some("8.3".to_string()),
        });
        assert_eq!(
            backend.configured_php_version(composer),
            PhpVersion::new(8, 3)
        );

        let mut cfg = backend.config();
        cfg.php.version = Some("7.4".to_string());
        backend.set_config(cfg);
        assert_eq!(
            backend.configured_php_version(composer),
            PhpVersion::new(7, 4)
        );
    }

    /// The include paths of both layers apply, each listed once.
    #[test]
    fn include_paths_union_the_config_and_the_editor() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["lib", "platform"] {
            std::fs::create_dir_all(dir.path().join(name)).unwrap();
        }
        let backend = Backend::new_test();
        let mut cfg = backend.config();
        cfg.indexing.include = Some(vec!["lib".to_string()]);
        backend.set_config(cfg);
        backend.set_client_indexing_options(config::ClientIndexingOptions {
            include: vec!["platform".to_string(), "lib".to_string()],
            ..Default::default()
        });

        assert_eq!(
            backend.include_paths(dir.path()),
            [dir.path().join("lib"), dir.path().join("platform")]
        );
    }

    /// A project with `vendor/acme/lib` listed under `[indexing] include`
    /// and `vendor/other/pkg` not listed.
    fn vendor_backend() -> (tempfile::TempDir, Backend) {
        let dir = tempfile::tempdir().unwrap();
        let vendor = dir.path().join("vendor");
        std::fs::create_dir_all(vendor.join("acme/lib")).unwrap();
        std::fs::create_dir_all(vendor.join("other/pkg")).unwrap();
        let backend = Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
        backend.add_vendor_dir(&vendor);
        backend
            .set_config(toml::from_str("[indexing]\ninclude = [\"vendor/acme/lib\"]\n").unwrap());
        (dir, backend)
    }

    fn php_uri(dir: &tempfile::TempDir, relative: &str) -> String {
        crate::util::path_to_uri(&dir.path().join(relative))
    }

    /// An included path below `vendor/` is the project's own code to the
    /// shared predicates, and its neighbours stay library code.
    #[test]
    fn an_included_vendor_path_is_project_code() {
        let (dir, backend) = vendor_backend();
        let included = php_uri(&dir, "vendor/acme/lib/src/A.php");
        let other = php_uri(&dir, "vendor/other/pkg/src/B.php");
        let own = php_uri(&dir, "src/C.php");
        let prefixes = backend.workspace.vendor_uri_prefixes.lock().clone();

        assert!(!backend.is_library_uri(&included));
        assert!(backend.is_library_uri(&other));
        assert!(!backend.is_library_uri(&own));

        assert!(!backend.is_installed_package_uri(&included, &prefixes));
        assert!(backend.is_installed_package_uri(&other, &prefixes));

        assert!(backend.workspace_index_path(&included).is_some());
        assert!(backend.workspace_index_path(&other).is_none());
    }

    /// Without any `include` entry every vendor file is library code.
    #[test]
    fn a_vendor_path_without_include_is_library_code() {
        let (dir, backend) = vendor_backend();
        backend.set_config(config::Config::default());

        assert!(backend.is_library_uri(&php_uri(&dir, "vendor/acme/lib/src/A.php")));
    }

    /// A workspace opened through a symlink is judged the same whether a
    /// file is spelled under the link or under its canonical path.
    #[cfg(unix)]
    #[test]
    fn an_included_vendor_path_is_project_code_through_a_symlinked_root() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir_all(project.join("vendor/acme/lib")).unwrap();
        std::fs::create_dir_all(project.join("vendor/other/pkg")).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&project, &link).unwrap();
        let canonical = dunce::canonicalize(&project).unwrap();

        let backend = Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(link.clone());
        backend.add_vendor_dir(&link.join("vendor"));
        backend
            .set_config(toml::from_str("[indexing]\ninclude = [\"vendor/acme/lib\"]\n").unwrap());

        let included = canonical.join("vendor/acme/lib/src/A.php");
        let other = canonical.join("vendor/other/pkg/B.php");
        assert!(!backend.is_library_uri(&crate::util::path_to_uri(&included)));
        assert!(backend.is_library_uri(&crate::util::path_to_uri(&other)));
        let through_link = link.join("vendor/acme/lib/src/A.php");
        assert!(!backend.is_library_uri(&crate::util::path_to_uri(&through_link)));
    }

    /// A stub path keeps being library code when an include entry covers
    /// it, whichever key names the file.
    #[test]
    fn a_stub_file_under_an_include_entry_stays_library_code() {
        let dir = tempfile::tempdir().unwrap();
        let stubs = dir.path().join("tools/stubs");
        std::fs::create_dir_all(&stubs).unwrap();
        std::fs::write(stubs.join("Foo.php"), "<?php\nclass Foo {}\n").unwrap();
        let backend = Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
        backend.set_config(
            toml::from_str(
                "[indexing]\ninclude = [\"tools\"]\n[stubs]\npaths = [\"tools/stubs\"]\n",
            )
            .unwrap(),
        );
        backend.refresh_stub_paths();

        let stub = crate::util::path_to_uri(&stubs.join("Foo.php"));
        let sibling = crate::util::path_to_uri(&dir.path().join("tools/Helper.php"));
        let prefixes = backend.workspace.vendor_uri_prefixes.lock().clone();

        assert!(backend.is_library_uri(&stub));
        assert!(backend.is_installed_package_uri(&stub, &prefixes));
        assert!(backend.is_included_project_uri(&sibling));
    }
}

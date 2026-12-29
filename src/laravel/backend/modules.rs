//! The service providers of the project's modules.
//!
//! A modular application registers these in a loop at run time, so no list
//! names them.  `[laravel.modules] paths` says where the modules are, and
//! the class index already holds the providers inside them.

use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};

use crate::Backend;
use crate::types::ClassLikeKind;

/// Whether a class or file is named the way Laravel's own generators and
/// every module package name a service provider.
pub(super) fn is_provider_name(name: &str) -> bool {
    name.ends_with("ServiceProvider")
}

/// The directories `[laravel.modules] paths` names.
struct ModuleDirectories {
    root: PathBuf,
    /// Each glob, with whether it was written as an absolute path.
    globs: Vec<(GlobMatcher, bool)>,
}

impl ModuleDirectories {
    fn new(root: PathBuf, paths: &[String]) -> Self {
        let globs = paths
            .iter()
            .filter_map(|path| {
                let pattern = path.strip_prefix("./").unwrap_or(path);
                let pattern = pattern.trim_end_matches('/');
                match GlobBuilder::new(pattern).literal_separator(true).build() {
                    Ok(glob) => Some((glob.compile_matcher(), Path::new(pattern).is_absolute())),
                    Err(error) => {
                        tracing::warn!("PHPantom: ignoring [laravel.modules] path: {error}");
                        None
                    }
                }
            })
            .collect();
        Self { root, globs }
    }

    /// Whether `file` is anywhere inside one of the module directories.
    fn contain(&self, file: &Path) -> bool {
        file.ancestors().skip(1).any(|dir| {
            let relative = dir
                .strip_prefix(&self.root)
                .ok()
                .filter(|dir| !dir.as_os_str().is_empty());
            self.globs.iter().any(|(glob, absolute)| {
                if *absolute {
                    glob.is_match(dir)
                } else {
                    relative.is_some_and(|dir| glob.is_match(dir))
                }
            })
        })
    }
}

impl Backend {
    /// The concrete service providers declared inside the project's modules,
    /// ordered by file so that every scan registers them alike.
    pub(super) fn laravel_module_providers(&self) -> Vec<String> {
        self.laravel_module_provider_files()
            .into_iter()
            .map(|(_, fqn)| fqn)
            .collect()
    }

    /// Whether a module holds a provider the last scan did not read.
    ///
    /// Asked before a rebuild, because the files no scan reads (an abstract
    /// base, a package installed below a module) are reported along with
    /// every other file when an editor regains focus.
    pub(super) fn has_unread_laravel_module_provider(&self) -> bool {
        let providers = self.laravel_module_provider_files();
        let scans = self.laravel.provider_scans.read();
        providers
            .iter()
            .any(|(uri, _)| scans.scan_for(uri).is_none())
    }

    /// The URI and name of each concrete provider inside the modules, by URI.
    fn laravel_module_provider_files(&self) -> Vec<(String, String)> {
        let Some(modules) = self.laravel_module_directories() else {
            return Vec::new();
        };
        let mut providers: Vec<(String, String)> = self
            .symbols
            .fqn_uri_index
            .read()
            .iter()
            .filter(|(fqn, uri)| {
                is_provider_name(fqn)
                    && crate::util::uri_to_path(uri).is_some_and(|path| modules.contain(&path))
            })
            .map(|(fqn, uri)| (uri.clone(), fqn.to_string()))
            .collect();
        providers.sort_unstable();
        providers.retain(|(uri, fqn)| self.is_registrable_provider(uri, fqn));
        providers
    }

    /// Whether `fqn`, declared in the file at `uri`, is a service provider
    /// of one of the project's modules.
    pub(super) fn is_laravel_module_provider(&self, uri: &str, fqn: &str) -> bool {
        is_provider_name(fqn)
            && crate::util::uri_to_path(uri).is_some_and(|path| self.is_in_laravel_module(&path))
            && self.is_registrable_provider(uri, fqn)
    }

    /// Whether the file at `path` is named like a service provider and
    /// belongs to one of the project's modules.
    pub(super) fn is_laravel_module_provider_file(&self, path: &Path) -> bool {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(is_provider_name)
            && self.is_in_laravel_module(path)
    }

    fn is_in_laravel_module(&self, path: &Path) -> bool {
        self.laravel_module_directories()
            .is_some_and(|modules| modules.contain(path))
    }

    /// Whether an application could register the provider: not the abstract
    /// base or the trait the module's others are built on, nor one of a
    /// package installed below the module, which registers itself.
    fn is_registrable_provider(&self, uri: &str, fqn: &str) -> bool {
        crate::util::uri_to_path(uri).is_some_and(|path| !self.is_in_vendor_dir(&path))
            && self
                .find_or_load_class(fqn)
                .is_some_and(|class| class.kind == ClassLikeKind::Class && !class.is_abstract)
    }

    /// The directories the project keeps its modules in, or none when the
    /// configuration names no such directory.
    fn laravel_module_directories(&self) -> Option<ModuleDirectories> {
        let paths = self.laravel_module_paths();
        if paths.is_empty() {
            return None;
        }
        let root = self.workspace.workspace_root.read().clone()?;
        Some(ModuleDirectories::new(root, &paths))
    }

    /// The `[laravel.modules] paths` setting.
    pub(crate) fn laravel_module_paths(&self) -> Vec<String> {
        self.workspace.config.lock().laravel.modules.paths.clone()
    }

    /// Read every service provider again, for a change to which ones the
    /// project has.
    pub(crate) fn rebuild_laravel_providers(&self) {
        if !self.resolved_class_cache.read().is_laravel_enabled() {
            return;
        }
        self.build_laravel_macro_index(&self.laravel_providers());
        self.build_laravel_provider_indexes();
        self.refresh_blade_injected_vars();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contains(paths: &[&str], relative: &str) -> bool {
        let root = std::env::temp_dir().join("modules").join("app");
        let paths: Vec<String> = paths.iter().map(|path| path.to_string()).collect();
        ModuleDirectories::new(root.clone(), &paths).contain(&root.join(relative))
    }

    #[test]
    fn a_glob_names_directories_and_everything_below_them() {
        let provider = "modules/Billing/Providers/BillingServiceProvider.php";
        assert!(contains(&["modules/*"], provider));
        assert!(contains(&["./modules/*/"], provider));
        assert!(contains(&["packages/*", "modules/Billing"], provider));
        assert!(!contains(&["modules/Blog"], provider));
        assert!(!contains(&["*/Billing/Http"], provider));
        assert!(!contains(&[], provider));
        assert!(!contains(
            &["modules/*"],
            "modules/ModuleServiceProvider.php"
        ));
    }

    /// The directories above the workspace are not the project's to name.
    #[test]
    fn a_relative_glob_does_not_match_above_the_workspace_root() {
        assert!(!contains(&["**/modules"], "app/AppServiceProvider.php"));
        assert!(!contains(&["*"], "AppServiceProvider.php"));
    }

    #[test]
    fn an_absolute_glob_matches_the_whole_path() {
        let shared = std::env::temp_dir().join("modules").join("*");
        let shared = shared.to_str().unwrap();
        assert!(contains(&[shared], "app/AppServiceProvider.php"));
    }
}

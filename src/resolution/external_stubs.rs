//! Loading what the stub paths declare, the step each lookup takes before
//! any other.
//!
//! A stub file is parsed like any other file, under its own `file://` URI,
//! so go-to-definition lands in it and the file watcher's re-parse covers
//! it. What makes it win is that these loaders read the declaration out
//! of the stub file itself rather than out of the shared indexes, where a
//! project or vendor declaration of the same name may be the one in front.
//! A stub class is then laid over the declaration it overrides, so it
//! corrects that declaration rather than replacing it.

use std::sync::Arc;

use super::inflight::InflightGuard;
use crate::Backend;
use crate::indexing::stub_paths::ExternalStubIndex;
use crate::types::{ClassInfo, DefineInfo, FunctionInfo};

impl Backend {
    /// The class `class_name` names in the stub paths, or `None` when no
    /// stub path declares it.
    ///
    /// Where the class is declared elsewhere too (project or vendor code,
    /// or PHP's embedded stubs), the stub is laid over that declaration
    /// (see [`super::class_overrides`]), so a stub need only declare the
    /// members it corrects.
    ///
    /// `class_name` is a fully-qualified name without the leading `\`.
    pub(crate) fn load_external_stub_class(&self, class_name: &str) -> Option<Arc<ClassInfo>> {
        if !self.has_external_stubs() {
            return None;
        }
        let stubs = self.external_stubs();
        let path = stubs.classes.get(class_name)?;
        // Parsed with its functions and constants, which a project that
        // uses a stub package's classes reaches for too. Caching only the
        // classes here would leave the first function lookup to parse the
        // whole file a second time.
        let uri = self.parse_external_stub_globals(path)?;
        let stub = self
            .shared_classes_for_uri(&uri)?
            .into_iter()
            .find(|class| class.fqn().eq_ignore_ascii_case(class_name))?;
        // A phpstorm-stubs checkout is a whole copy of what the embedded
        // stubs declare, so there is nothing beneath it worth reading.
        let beneath =
            self.load_class_beneath_stub(class_name, &stubs, stubs.is_phpstorm_stubs_uri(&uri));
        // PHPantom's own overrides correct the declaration: the code's
        // when there is any, else the stub's, which is then all there is
        // (a stub package standing in for a framework, as WordPress's does).
        Some(match beneath {
            Some(base) => {
                let base = self.with_bundled_override(base);
                self.overlay(stub, base, true)
            }
            None => self.with_bundled_override(stub),
        })
    }

    /// The declaration of `class_name` the class lookup would find if no
    /// stub path declared it: a parsed or indexed file outside the stub
    /// paths, then the PSR-4 candidates, then the embedded stubs unless
    /// `skip_embedded`.
    fn load_class_beneath_stub(
        &self,
        class_name: &str,
        stubs: &ExternalStubIndex,
        skip_embedded: bool,
    ) -> Option<Arc<ClassInfo>> {
        let scope = super::project_scope::active();
        let sees = |uri: &str| {
            !stubs.contains_uri(uri) && scope.as_ref().is_none_or(|scope| scope.sees(uri))
        };
        let declares = |classes: Vec<Arc<ClassInfo>>| {
            classes
                .into_iter()
                .find(|class| class.fqn().eq_ignore_ascii_case(class_name))
        };

        let mut uris: Vec<String> = Vec::new();
        let indexed = self.symbols.fqn_uri_index.read().get(class_name).cloned();
        for uri in indexed
            .into_iter()
            .chain(self.symbols.alternate_class_uris(class_name))
        {
            if sees(&uri) && !uris.contains(&uri) {
                uris.push(uri);
            }
        }
        // A declaration that yields to the autoloader only stands in for
        // the name when nothing else declares it.
        let mut guarded = None;
        for uri in &uris {
            let classes = self
                .shared_classes_for_uri(uri)
                .or_else(|| self.parse_and_cache_uri(uri));
            if let Some(class) = classes.and_then(declares) {
                if !class.yields_to_autoloader {
                    return Some(class);
                }
                guarded.get_or_insert(class);
            }
        }
        if guarded.is_some() {
            return guarded;
        }

        if let Some(workspace_root) = self.workspace.workspace_root.read().clone() {
            let paths: Vec<_> = {
                let mappings = self.workspace.psr4_mappings.read();
                crate::composer::psr4_class_files(&mappings, &workspace_root, class_name).collect()
            };
            for path in paths {
                let uri = crate::util::path_to_uri(&path);
                if !sees(&uri) {
                    continue;
                }
                let classes = self
                    .shared_classes_for_uri(&uri)
                    .or_else(|| self.parse_and_cache_file(&path));
                if let Some(class) = classes.and_then(declares) {
                    return Some(class);
                }
            }
        }

        if skip_embedded {
            return None;
        }
        self.load_embedded_stub_class(class_name)
    }

    /// The function the first of `candidates` a stub path declares names
    /// there, or `None` when no stub path declares any of them.
    pub(super) fn load_external_stub_function(&self, candidates: &[&str]) -> Option<FunctionInfo> {
        if !self.has_external_stubs() {
            return None;
        }
        let stubs = self.external_stubs();
        let (name, path) = candidates
            .iter()
            .find_map(|&name| stubs.functions.get_key_value(name))?;
        let uri = self.parse_external_stub_globals(path)?;
        let mut function = self.function_declared_by(name, &uri)?;
        if let Some(wordpress) = &stubs.wordpress {
            wordpress.apply(path, &mut function);
        }
        Some(function)
    }

    /// What `read` takes from the constant the first of `candidates` a
    /// stub path declares, or `None` when no stub path declares any of
    /// them.
    pub(super) fn load_external_stub_define<T>(
        &self,
        candidates: &[&str],
        read: impl Fn(&DefineInfo) -> T,
    ) -> Option<T> {
        if !self.has_external_stubs() {
            return None;
        }
        let (name, path) = {
            let stubs = self.external_stubs.read();
            candidates.iter().find_map(|&name| {
                stubs
                    .constants
                    .get_key_value(name)
                    .map(|(name, path)| (name.clone(), path.clone()))
            })?
        };
        let uri = self.parse_external_stub_globals(&path)?;
        self.symbols
            .global_defines
            .read()
            .get(&name)
            .filter(|define| define.file_uri == uri)
            .map(read)
    }

    /// Parse the stub file at `path` for its classes, functions and
    /// constants, unless it already was, and return its URI.
    ///
    /// The parse leaves the file's state behind to say it happened.
    /// Claimed like any other lazy parse, so the workers of a diagnostic
    /// pass that all reach for built-ins at once parse each large stub
    /// file once rather than once per worker.
    fn parse_external_stub_globals(&self, path: &std::path::Path) -> Option<String> {
        let uri = crate::util::path_to_uri(path);
        let parsed = || self.files.read().contains_key(&uri);
        if parsed() {
            return Some(uri);
        }
        let _guard = if self.parse_inflight.try_claim(&uri) {
            Some(InflightGuard {
                inflight: &self.parse_inflight,
                uri: uri.clone(),
            })
        } else {
            // The claim may be a class lookup's, which leaves the globals
            // to this parse.
            self.parse_inflight.wait_until_released(&uri);
            None
        };
        if !parsed() {
            let content = crate::util::read_php_source(path)?;
            self.update_ast(&uri, &content);
        }
        Some(uri)
    }
}

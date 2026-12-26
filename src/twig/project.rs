//! The project's Twig template files, the roots discovered from them, and
//! the `Backend` methods that keep both current.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use parking_lot::RwLock;

use super::roots::{self, TwigRoots};
use super::{callables, templates};
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};

/// The project's template files and the roots discovered from them.
#[derive(Default)]
pub(crate) struct TwigState {
    /// Every file in the workspace that can be a template (see
    /// [`roots::is_candidate_path`]), with the plain names it references.
    files: RwLock<HashMap<PathBuf, Vec<String>>>,
    roots: RwLock<Arc<TwigRoots>>,
    /// The filters and functions installed packages declare, once read.
    pub(super) vendor_callables: RwLock<Option<Arc<callables::VendorCallables>>>,
}

impl Backend {
    /// Whether the project uses Twig; see
    /// [`Backend::is_twig`](crate::Backend::is_twig).
    pub(crate) fn is_twig_project(&self) -> bool {
        self.is_twig.load(Ordering::Relaxed)
    }

    /// Record whether the project uses Twig, once the workspace's
    /// `composer.json` files have been read.
    pub(crate) fn set_is_twig(&self, is_twig: bool) {
        self.is_twig.store(is_twig, Ordering::Relaxed);
    }

    /// The roots the project's templates are loaded from.
    pub(crate) fn twig_roots(&self) -> Arc<TwigRoots> {
        Arc::clone(&self.twig.roots.read())
    }

    /// Whether `name` can name one of the project's own templates: some
    /// root is known, and it ends in an extension the templates use.
    pub(crate) fn is_twig_template_name(&self, name: &str) -> bool {
        let roots = self.twig_roots();
        !roots.is_empty() && roots.is_template_name(name)
    }

    /// Whether the file at `uri` is a Twig template: a `.twig` file, or a
    /// file of another extension the project's templates use under one of
    /// their roots.
    pub(crate) fn is_twig_template_uri(&self, uri: &str) -> bool {
        if roots::is_twig_uri(uri) {
            return true;
        }
        if !roots::is_candidate_uri(uri) || !self.is_twig_project() {
            return false;
        }
        let roots = self.twig_roots();
        !roots.is_empty() && crate::util::uri_to_path(uri).is_some_and(|path| roots.holds(&path))
    }

    /// Where the Twig template named `name` is created, when it is a name
    /// of the project's own templates.  A Symfony project keeps them under
    /// `templates/` even before it has any.
    pub(crate) fn twig_template_file(&self, name: &str) -> Option<PathBuf> {
        let default_dir = self
            .is_symfony_project()
            .then(|| self.symfony_root())
            .flatten()
            .map(|root| root.join("templates"));
        self.twig_roots()
            .template_file(name, default_dir.as_deref())
    }

    /// The bundle template names (`@Acme/…`) the project's
    /// `templates/bundles/` overrides, sorted.
    #[cfg(feature = "symfony")]
    pub(crate) fn twig_bundle_overrides(&self) -> Vec<String> {
        let roots = self.twig_roots();
        let Some(dir) = roots.bundle_override_dir() else {
            return Vec::new();
        };
        let mut names: Vec<String> = self
            .twig
            .files
            .read()
            .keys()
            .filter(|path| path.starts_with(&dir))
            .flat_map(|path| roots.template_names(path))
            .filter(|name| name.starts_with('@'))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The path of `uri`, when it is a workspace file that can be a
    /// template and the project uses Twig.  Dependencies are not the
    /// project's templates.
    fn twig_candidate_path(&self, uri: &str) -> Option<PathBuf> {
        if !self.is_twig_project() || !roots::is_candidate_uri(uri) {
            return None;
        }
        let is_vendor = self
            .workspace
            .vendor_uri_prefixes
            .lock()
            .iter()
            .any(|prefix| uri.starts_with(prefix.as_str()));
        if is_vendor {
            return None;
        }
        crate::util::uri_to_path(uri)
    }

    /// Whether root discovery has seen the file at `path`, or never will:
    /// it cannot be a template, or the project does not use Twig.
    pub(crate) fn twig_has_seen(&self, path: &Path) -> bool {
        !self.is_twig_project()
            || !roots::is_candidate_path(path)
            || self.twig.files.read().contains_key(path)
    }

    /// Record what the file at `uri`, which may be a template, references.
    /// Returns whether that moved the roots, which calls for
    /// [`Self::refresh_other_twig_templates`].
    pub(crate) fn record_twig_source(&self, uri: &str, content: &str) -> bool {
        let Some(path) = self.twig_candidate_path(uri) else {
            return false;
        };
        let references = templates::template_references(content);
        {
            let files = self.twig.files.read();
            if files.get(&path) == Some(&references) {
                return false;
            }
        }
        let mut files = self.twig.files.write();
        files.insert(path, references);
        self.rediscover_twig_roots(&files)
    }

    /// Re-index every template but `uri` after recording it moved the
    /// roots, since what they are named and which files are templates moved
    /// with them.  Takes each file's lock in turn, so the caller holds none.
    pub(crate) fn refresh_other_twig_templates(&self, uri: &str) {
        let path = crate::util::uri_to_path(uri);
        self.refresh_twig_templates(|other| path.as_deref() == Some(other));
    }

    /// [`Self::record_twig_source`] for a batch of files read by the
    /// workspace walk, which are indexed after this returns.  The files
    /// indexed before (the open ones) are re-indexed when the roots moved.
    pub(crate) fn note_twig_sources<'a>(&self, sources: impl Iterator<Item = (&'a str, &'a str)>) {
        let mut batch: Vec<PathBuf> = Vec::new();
        let moved = {
            let mut files = self.twig.files.write();
            for (uri, content) in sources {
                if let Some(path) = self.twig_candidate_path(uri) {
                    files.insert(path.clone(), templates::template_references(content));
                    batch.push(path);
                }
            }
            !batch.is_empty() && self.rediscover_twig_roots(&files)
        };
        if moved {
            batch.sort_unstable();
            self.refresh_twig_templates(|path| {
                batch.binary_search_by(|p| p.as_path().cmp(path)).is_ok()
            });
        }
    }

    /// Forget a file that no longer exists.  Returns whether that moved the
    /// roots, as [`Self::record_twig_source`] does.
    pub(crate) fn remove_twig_source(&self, uri: &str) -> bool {
        let Some(path) = crate::util::uri_to_path(uri) else {
            return false;
        };
        if !self.twig.files.read().contains_key(&path) {
            return false;
        }
        let mut files = self.twig.files.write();
        files.remove(&path);
        self.rediscover_twig_roots(&files)
    }

    /// The template names the project declares, sorted, to hand to
    /// [`Self::rediagnose_template_namers`] once a template may have been
    /// created or deleted.  `None` in a project without Twig.
    pub(crate) fn twig_template_names(&self) -> Option<Vec<String>> {
        self.is_twig_project()
            .then(|| self.declared_names(StringKeyKind::TwigTemplate))
    }

    /// Re-diagnose the files that name a template the project
    /// declared in `before` and no longer does, or one it declares now and
    /// did not: whether such a name is reported has changed.
    pub(crate) fn rediagnose_template_namers(&self, before: Option<Vec<String>>) {
        let Some(before) = before else {
            return;
        };
        let after = self.declared_names(StringKeyKind::TwigTemplate);
        if before == after {
            return;
        }
        let changed = |name: &str| {
            before.binary_search_by(|n| n.as_str().cmp(name)).is_ok()
                != after.binary_search_by(|n| n.as_str().cmp(name)).is_ok()
        };
        let namers = |mut uris: Vec<String>| {
            uris.retain(|uri| {
                let Some(map) = self.symbol_map_for(uri) else {
                    return false;
                };
                let typed = self.typed_receiver_spans_for(uri, &map);
                map.spans.iter().chain(typed.iter()).any(|span| {
                    matches!(
                        &span.kind,
                        SymbolKind::StringKey {
                            kind: StringKeyKind::TwigTemplate,
                            key,
                            is_write: false,
                            ..
                        } if changed(key)
                    )
                })
            });
            uris
        };
        let open: Vec<String> = self.open_files.read().keys().cloned().collect();
        self.rediagnose_open_files(namers(open));
        if self.keeps_closed_files_diagnosed() {
            self.queue_closed_files(namers(self.workspace_diagnostic_target_uris()));
        }
    }

    /// Rediscover the roots from `files`, and say whether they moved.
    fn rediscover_twig_roots(&self, files: &HashMap<PathBuf, Vec<String>>) -> bool {
        let Some(workspace_root) = self.workspace.workspace_root.read().clone() else {
            return false;
        };
        let project_dir = self
            .symfony_root()
            .unwrap_or_else(|| workspace_root.clone());
        let discovered = TwigRoots::discover(&workspace_root, &project_dir, files);
        let mut roots = self.twig.roots.write();
        if **roots == discovered {
            return false;
        }
        *roots = Arc::new(discovered);
        true
    }

    /// Re-index every template file but the ones `skip` names, after the
    /// roots moved: a template's names may have changed, and a file may
    /// have become a template or stopped being one.
    fn refresh_twig_templates(&self, skip: impl Fn(&Path) -> bool) {
        let paths: Vec<PathBuf> = self
            .twig
            .files
            .read()
            .keys()
            .filter(|path| !skip(path))
            .cloned()
            .collect();
        for path in paths {
            let uri = crate::util::path_to_uri(&path);
            self.with_resource_lock(&uri, || self.reindex_twig_candidate(&uri, &path));
        }
    }

    /// Index the file at `path`, which can be a template, again as what the
    /// roots now make it.  The caller holds its lock.
    fn reindex_twig_candidate(&self, uri: &str, path: &Path) {
        let open = self.open_buffer_at_path(path);
        if self.is_resource_uri(uri) {
            let content = match open {
                Some(content) => content,
                None => match crate::util::read_file_to_string(path) {
                    Ok(content) => Arc::new(content),
                    Err(_) => return,
                },
            };
            self.publish_resource_symbol_index(uri, &content);
        } else if self.published_symbol_map(uri).is_some() {
            match open {
                // An open file that stopped being a template is read the
                // way any other open file is.
                Some(content) => {
                    self.update_ast(uri, &content);
                }
                None => self.clear_file_maps(uri),
            }
        }
    }
}

impl Backend {
    /// The spans of a Twig template: the names it is loaded by, the
    /// templates, blocks, filters, functions, and variables it names, the
    /// route names it reads, Drupal's inside a Drupal web root and
    /// Symfony's elsewhere in a Symfony project, and in a Symfony project
    /// its translation keys.
    pub(crate) fn twig_template_spans(
        &self,
        uri: &str,
        content: &str,
        is_symfony: bool,
    ) -> Vec<SymbolSpan> {
        let roots = self.twig_roots();
        let names = crate::util::uri_to_path(uri)
            .map(|path| roots.template_names(&path))
            .unwrap_or_default();
        let mut spans = templates::template_declaration_spans(names);
        // A Drupal site that requires Symfony's container is a Symfony
        // project too, but the templates in its web root name Drupal's
        // routes.  A Symfony application beside it keeps its own.
        let route_kind = if self.is_in_drupal_web_root(uri) {
            Some(StringKeyKind::DrupalRoute)
        } else if is_symfony {
            Some(StringKeyKind::SymfonyRoute)
        } else if self.is_drupal_project() {
            Some(StringKeyKind::DrupalRoute)
        } else {
            None
        };
        if let Some(kind) = route_kind {
            let routes = crate::symfony::twig_route_spans(content, kind);
            spans.extend(crate::drupal::routing::twig_parameter_spans(
                content, &routes,
            ));
            spans.extend(routes);
        }
        if self.is_drupal_project() {
            spans.extend(crate::drupal::libraries::twig_library_spans(content));
        }
        if is_symfony {
            spans.extend(crate::symfony::twig_translation_spans(content));
        }
        spans.extend(templates::twig_template_spans(content, |name| {
            roots.is_template_name(name)
        }));
        spans.extend(super::blocks::twig_block_spans(content));
        // The `parent` of a `parent()` is the block it renders, rather than
        // the function Twig declares it as.
        let callables: Vec<SymbolSpan> = callables::twig_callable_spans(content)
            .into_iter()
            .filter(|callable| {
                !spans
                    .iter()
                    .any(|span| span.start < callable.end && callable.start < span.end)
            })
            .collect();
        spans.extend(callables);
        let variables: Vec<SymbolSpan> = super::variables::twig_variable_spans(content)
            .into_iter()
            .filter(|variable| {
                !spans
                    .iter()
                    .any(|span| span.start < variable.end && variable.start < span.end)
            })
            .collect();
        spans.extend(variables);
        spans.sort_by_key(|span| span.start);
        spans
    }
}

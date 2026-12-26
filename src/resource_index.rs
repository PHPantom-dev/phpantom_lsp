//! The symbol maps of resource documents, and what they declare to the
//! framework indexes.
//!
//! A YAML or XML file, a Twig template, or an XLIFF catalogue has no PHP
//! parse; its symbol map is built here from the names it holds (see
//! [`crate::resource_navigation`]) and published like a PHP file's, so go
//! to definition, Find References and rename read it the same way.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use crate::Backend;
use crate::atom::atom;
use crate::framework::FrameworkScan;
use crate::resource_navigation::scan_symbols;
use crate::symbol_map::{ClassRefContext, SubjectText, SymbolKind, SymbolMap, SymbolSpan};

/// How many resource files a worker claims at a time: enough that the
/// shared counter stays off the hot path for the many small YAML files,
/// few enough that the workers share out a tail of large templates.
const RESOURCE_BLOCK: usize = 16;

/// Whether the workspace index reads the resource file `uri` at all. An
/// XLIFF catalogue holds nothing but Symfony names, and a file that can be
/// a template nothing but Twig's, so neither is even read in another
/// project.
pub(crate) fn reads_resource_file(uri: &str, is_symfony: bool, is_twig: bool) -> bool {
    (is_symfony || !crate::symfony::is_xliff_uri(uri))
        && (is_twig || !crate::twig::is_template_candidate_uri(uri))
}

/// Where a resource file's content comes from.
enum ResourceSource<'a> {
    /// Read already, for Twig root discovery.
    Read(&'a Arc<String>),
    /// Still on disk.
    Path(&'a std::path::Path),
}

/// See [`BackendState::resource_scan_hook`](crate::BackendState).
#[cfg(test)]
pub(crate) type ResourceScanHook = Box<dyn Fn(&str, &str) + Send + Sync>;

/// Which resource documents were updated on their own while a workspace
/// walk was reading and publishing a batch of them.
#[derive(Default)]
pub(crate) struct ResourceWalk {
    /// How many walks are under way.
    walks: usize,
    /// The documents updated since the first of them began.
    updated: HashSet<String>,
}

impl ResourceWalk {
    fn begin(&mut self) {
        self.walks += 1;
    }

    fn note_update(&mut self, uri: &str) {
        if self.walks > 0 {
            self.updated.insert(uri.to_owned());
        }
    }

    /// End one walk, and return the documents updated during it.
    fn end(&mut self) -> HashSet<String> {
        self.walks -= 1;
        if self.walks == 0 {
            std::mem::take(&mut self.updated)
        } else {
            self.updated.clone()
        }
    }
}

impl Backend {
    /// Bring what is indexed of the resource document `uri` up to its
    /// current text: its buffer while it is open, else the file on disk,
    /// and nothing once there is neither.
    ///
    /// The text is read under the file's parse lock, so of two updates
    /// racing each other the later one publishes the newer text, however
    /// long the earlier one takes to scan.
    pub(crate) fn refresh_resource_symbol_index(&self, uri: &str) {
        let roots_moved = self.with_resource_lock(uri, || {
            let content = self.current_resource_content(uri);
            self.index_resource(uri, content.as_ref().map(|content| content.as_str()))
        });
        if roots_moved {
            self.refresh_other_twig_templates(uri);
        }
    }

    /// [`Self::refresh_resource_symbol_index`] for the edit that made `text`
    /// the buffer of `uri`.  Returns `false`, having done nothing, when the
    /// buffer has moved on: the update that moved it indexes it.
    ///
    /// An edit is scanned once, whether its background task or a request
    /// that could not wait for that task gets to it first (see
    /// [`Self::parse_pending_edits`]).
    pub(crate) fn index_resource_edit(&self, uri: &str, text: &Arc<String>) -> bool {
        let roots_moved = self.with_resource_lock(uri, || {
            let is_latest_text = self
                .open_files
                .read()
                .get(uri)
                .is_some_and(|current| Arc::ptr_eq(current, text));
            is_latest_text.then(|| {
                if self.parsed_from_buffer(uri, text) {
                    return false;
                }
                let roots_moved = self.index_resource(uri, Some(text));
                if let Some(state) = self.files.write().get_mut(uri) {
                    Arc::make_mut(state).parsed_buffer = Some(Arc::downgrade(text));
                }
                roots_moved
            })
        });
        if roots_moved == Some(true) {
            self.refresh_other_twig_templates(uri);
        }
        roots_moved.is_some()
    }

    /// Index `content` as the text of `uri`, whatever its buffer or the
    /// disk holds.
    #[cfg(all(test, any(feature = "drupal", feature = "symfony")))]
    pub(crate) fn update_resource_symbol_index(&self, uri: &str, content: &str) {
        if self.with_resource_lock(uri, || self.index_resource(uri, Some(content))) {
            self.refresh_other_twig_templates(uri);
        }
    }

    /// Record what the opened file `uri` references, if it can be a Twig
    /// template, which is what decides whether it is one.
    pub(crate) fn note_opened_twig_source(&self, uri: &str) {
        if !crate::twig::is_template_candidate_uri(uri) {
            return;
        }
        let roots_moved = self.with_resource_lock(uri, || {
            let content = self.open_files.read().get(uri).cloned();
            content.is_some_and(|content| self.record_twig_source(uri, &content))
        });
        if roots_moved {
            self.refresh_other_twig_templates(uri);
        }
    }

    /// Run `f`, which reads the current text of the resource document `uri`
    /// and publishes what it holds, as the only update of that document.
    /// See [`Backend::with_parse_lock`] for what `f` must not do.
    pub(crate) fn with_resource_lock<T>(&self, uri: &str, f: impl FnOnce() -> T) -> T {
        self.with_parse_lock(uri, || {
            self.resource_walk.lock().note_update(uri);
            f()
        })
    }

    /// The text of `uri`: its buffer, else what is on disk.
    fn current_resource_content(&self, uri: &str) -> Option<Arc<String>> {
        if let Some(content) = self.open_files.read().get(uri) {
            return Some(Arc::clone(content));
        }
        let path = crate::util::uri_to_path(uri)?;
        // Checked first, since a deleted file is no read failure to log.
        path.is_file()
            .then(|| crate::util::read_php_source(&path))
            .flatten()
            .map(Arc::new)
    }

    /// Replace everything recorded of `uri` with what `content` holds, or
    /// forget it when the file is gone.  A file that can be a Twig template
    /// is remembered for root discovery first, which may make it a template
    /// or stop it being one.
    ///
    /// Returns whether that moved the Twig roots, for the caller to
    /// re-index the other templates once it has released this file's lock.
    fn index_resource(&self, uri: &str, content: Option<&str>) -> bool {
        self.note_drupal_config_document(uri, content);
        self.note_magento_file_change(uri);
        let Some(content) = content else {
            self.clear_file_maps(uri);
            return self.remove_twig_source(uri);
        };
        let roots_moved = self.record_twig_source(uri, content);
        if self.is_resource_uri(uri) {
            self.publish_resource_symbol_index(uri, content);
        } else if self.published_symbol_map(uri).is_some() {
            // It stopped being a template.
            if self.open_files.read().contains_key(uri) {
                self.update_ast(uri, content);
            } else {
                self.clear_file_maps(uri);
            }
        }
        roots_moved
    }

    /// Replace one resource document's synthetic symbol map and reference
    /// contributions, leaving root discovery alone.  The caller holds the
    /// document's lock ([`Self::with_resource_lock`]) and read `content`
    /// under it.
    pub(crate) fn publish_resource_symbol_index(&self, uri: &str, content: &str) {
        let (symbol_map, scan) = self.resource_symbol_map(uri, content);
        self.record_framework_scans(scan);
        let symbol_map = Arc::new(symbol_map);
        self.publish_symbol_maps([(uri.to_string(), Arc::clone(&symbol_map))]);
        self.reindex_references_for_symbol_maps_batch(vec![(uri.to_string(), symbol_map)]);
    }

    /// Index resource files discovered during the workspace walk, reading
    /// and scanning them on parallel workers and publishing them in one
    /// merge.
    ///
    /// The files that can be Twig templates are read first, all of them, so
    /// that the roots are discovered before any template is named.
    ///
    /// The batch is published in one go rather than under each file's lock,
    /// so a file opened, edited or closed while the batch was read is
    /// indexed again at the end, over what the batch read of it.
    pub(crate) fn index_resource_paths_batch(&self, files: &[(String, PathBuf)]) {
        self.resource_walk.lock().begin();
        self.publish_resource_paths_batch(files);
        let updated = self.resource_walk.lock().end();
        if updated.is_empty() {
            return;
        }
        for (uri, _) in files.iter().filter(|(uri, _)| updated.contains(uri)) {
            self.refresh_resource_symbol_index(uri);
        }
    }

    /// Read, scan and publish the files of a batch.
    fn publish_resource_paths_batch(&self, files: &[(String, PathBuf)]) {
        let is_symfony = self.is_symfony_project();
        let is_twig = self.is_twig_project();
        let (candidates, others): (Vec<_>, Vec<_>) = files
            .iter()
            .filter(|(uri, _)| reads_resource_file(uri, is_symfony, is_twig))
            .partition(|(uri, _)| crate::twig::is_template_candidate_uri(uri));
        // An open file is read from its buffer.
        let read = |uri: &str, path: &std::path::Path| {
            let open = self.open_files.read().get(uri).cloned();
            match open {
                Some(content) => Some(content),
                None => Some(Arc::new(crate::util::read_file_to_string(path).ok()?)),
            }
        };
        let candidates: Vec<(&String, Arc<String>)> = crate::parallel::map_in_blocks(
            "resource-read",
            &candidates,
            RESOURCE_BLOCK,
            |(uri, path)| Some((uri, read(uri, path)?)),
        );
        self.note_twig_sources(
            candidates
                .iter()
                .map(|(uri, content)| (uri.as_str(), content.as_str())),
        );

        // The candidates' contents are read already; the other files are
        // read on the workers that scan them.
        let work: Vec<(&String, ResourceSource<'_>)> = candidates
            .iter()
            .filter(|(uri, _)| self.is_resource_uri(uri))
            .map(|(uri, content)| (*uri, ResourceSource::Read(content)))
            .chain(
                others
                    .into_iter()
                    .map(|(uri, path)| (uri, ResourceSource::Path(path))),
            )
            .collect();
        let scanned = crate::parallel::map_in_blocks(
            "resource-index",
            &work,
            RESOURCE_BLOCK,
            |(uri, source)| {
                let content = match source {
                    ResourceSource::Read(content) => Arc::clone(content),
                    ResourceSource::Path(path) => read(uri, path)?,
                };
                Some(((*uri).clone(), self.resource_symbol_map(uri, &content)))
            },
        );
        let mut scans = Vec::new();
        let maps: Vec<(String, Arc<SymbolMap>)> = scanned
            .into_iter()
            .map(|(uri, (map, scan))| {
                scans.extend(scan);
                (uri, Arc::new(map))
            })
            .collect();
        self.record_framework_scans(scans);
        if maps.is_empty() {
            return;
        }

        self.publish_symbol_maps(maps.iter().cloned());
        self.reindex_references_for_symbol_maps_batch(maps);
    }

    /// The synthetic symbol map of the resource document `uri`, beside
    /// what it declares to the framework indexes, which the caller records.
    pub(crate) fn resource_symbol_map(
        &self,
        uri: &str,
        content: &str,
    ) -> (SymbolMap, Option<FrameworkScan>) {
        #[cfg(test)]
        if let Some(hook) = &self.resource_scan_hook {
            hook(uri, content);
        }
        let mut mapping_spans = Vec::new();
        let scan = self.scan_framework_document(uri, content, Some(&mut mapping_spans));
        let is_symfony = self.is_symfony_project();
        let is_template = self.is_twig_template_uri(uri);
        if is_template || crate::symfony::is_xliff_uri(uri) {
            let spans = if is_template {
                if self.is_twig_project() {
                    self.twig_template_spans(uri, content, is_symfony)
                } else if self.is_drupal_project() {
                    crate::drupal::template_spans(content)
                } else {
                    Vec::new()
                }
            } else if is_symfony {
                crate::symfony::catalogue_spans(uri, content)
            } else {
                Vec::new()
            };
            let map = SymbolMap {
                spans,
                source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
                ..SymbolMap::default()
            };
            return (map, scan);
        }

        let mut spans = Vec::new();
        let mut symfony = crate::symfony::FileFacts::default();
        let mut drupal_declared = None;
        let mut declares_twig_loader = false;
        // A file under a configuration directory the kernel moved is read
        // as the same file under `config/`.
        let config_uri = if is_symfony {
            self.symfony_config_uri(uri)
        } else {
            std::borrow::Cow::Borrowed(uri)
        };
        let config = config_uri.as_ref();
        // A Drupal declaration file is Drupal's, also in a Drupal site that
        // requires Symfony's container and has a `config` directory on the
        // way to it, as core's `config` module does.
        if let Some(declared) = self.drupal_declarations(uri, content) {
            spans = declared.spans;
            symfony = declared.symfony;
            drupal_declared = Some(declared.facts);
        } else if let Some(declared) = self.magento_declaration_spans(uri, content) {
            spans = declared;
        } else if is_symfony
            && let Some(declared) = crate::symfony::container_config_declarations(config, content)
        {
            spans = declared.spans;
            symfony = declared.facts;
            declares_twig_loader = declared.declares_twig_loader;
        }
        self.extend_magento_resource_spans(uri, content, &mut spans);
        if is_symfony {
            crate::symfony::extend_resource_spans(uri, config, content, &mut spans);
        }
        spans.extend(mapping_spans);
        for symbol in scan_symbols(content) {
            spans.push(SymbolSpan {
                start: symbol.class_start as u32,
                end: symbol.class_end as u32,
                kind: SymbolKind::ClassReference {
                    name: atom(&symbol.class_fqn),
                    is_fqn: true,
                    context: ClassRefContext::Other,
                },
            });

            if let Some((member_name, member_start, member_end)) = symbol.member {
                spans.push(SymbolSpan {
                    start: member_start as u32,
                    end: member_end as u32,
                    kind: SymbolKind::MemberAccess {
                        subject_text: SubjectText::owned(symbol.class_fqn),
                        member_name: atom(&member_name),
                        is_static: false,
                        is_method_call: true,
                        docblock_ref: crate::symbol_map::DocblockMemberRef::No,
                        is_array_callable: false,
                        is_nullsafe: false,
                        usage: crate::symbol_map::PropertyUse::Read,
                    },
                });
            }
        }
        spans.sort_by_key(|span| span.start);
        spans.dedup_by(|b, a| a.start == b.start && a.end == b.end);

        let mut drupal: crate::drupal::FileFacts = drupal_declared.unwrap_or_default();
        self.note_drupal_field_storage(uri, content, &mut drupal);

        let mut map = SymbolMap {
            spans,
            drupal,
            symfony,
            declares_twig_loader,
            source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
            ..SymbolMap::default()
        };
        map.rebuild_span_indices();
        (map, scan)
    }
}

#[cfg(test)]
#[path = "resource_index_tests.rs"]
mod tests;

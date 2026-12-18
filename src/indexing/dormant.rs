//! Parse data the workspace index can release while retaining declarations and reference candidates.
//!
//! A package Composer installed outside the vendor directory (Drupal core
//! and contributed extensions under the web root, say) is project code to
//! every feature: its references are found, its hooks reached, its classes
//! resolved.  Keeping its whole parse resident is what made a Drupal site
//! cost over a gigabyte, so the workspace index parses such a file for its
//! declarations and reference-index entries and then drops the rest, which
//! leaves it costing little more than a vendor file.  A search that selects it
//! parses it again ([`Backend::wake_dormant_files`]), and so does opening
//! it in the editor.

use crate::Backend;

impl Backend {
    pub(super) fn dormancy_candidates(&self) -> impl Fn(&str) -> bool + '_ {
        let installed = self.workspace.installed_package_uri_prefixes.lock().clone();
        let enabled = !self.skip_reference_index
            && self.workspace.config.lock().indexing.sleep_workspace_files;
        let project = if enabled {
            self.workspace.workspace_root.read().as_deref().map(|root| {
                (
                    crate::util::dir_uri_prefix(root),
                    self.workspace.vendor_uri_prefixes.lock().clone(),
                )
            })
        } else {
            None
        };
        move |uri| {
            installed.iter().any(|prefix| uri.starts_with(prefix))
                || project.as_ref().is_some_and(|(root, vendors)| {
                    uri.starts_with(root)
                        && !self.is_library_uri_under(uri, vendors)
                        && !self.is_external_stub_uri(uri)
                        && !self.is_php_template(uri)
                })
        }
    }

    /// Recheck eligibility after publication or a document close. A buffer
    /// opened in the meantime takes precedence over the on-disk parse.
    pub(crate) fn put_to_sleep<'a>(&self, uris: impl IntoIterator<Item = &'a str>) {
        let eligible = self.dormancy_candidates();
        let candidates: Vec<_> = uris.into_iter().filter(|uri| eligible(uri)).collect();
        if candidates.is_empty() {
            return;
        }
        let open = self.open_files.read();
        let mut files = self.files.write();
        let mut dormant = self.dormant_files.write();
        for uri in candidates {
            if open.contains_key(uri)
                || self.is_declaring_uri(uri)
                || self.holds_wordpress_hooks(uri)
                || files.get(uri).is_some_and(|state| {
                    state.template.is_some()
                        || state
                            .symbol_map
                            .as_ref()
                            .is_some_and(|map| map.renders_named_view())
                })
            {
                continue;
            }
            if let Some((uri, _)) = files.remove_entry(uri) {
                dormant.insert(uri);
            }
        }
    }

    /// Parse each dormant file of `uris` again, so that it has a symbol
    /// map and the rest of its parse for whoever reads it next.
    ///
    /// A woken file stays resident until the index reads it from disk
    /// again.
    pub(crate) fn wake_dormant_files<'a>(&self, uris: impl IntoIterator<Item = &'a str>) {
        let asleep: Vec<(String, std::path::PathBuf)> = {
            let dormant = self.dormant_files.read();
            if dormant.is_empty() {
                return;
            }
            uris.into_iter()
                .filter(|uri| dormant.contains(*uri))
                .filter_map(|uri| Some((uri.to_string(), crate::util::uri_to_path(uri)?)))
                .collect()
        };
        if asleep.is_empty() {
            return;
        }
        // Publishing a file's state takes it out of `dormant_files`.
        self.parse_paths_parallel_awake(&asleep);
    }
}

#[cfg(test)]
#[path = "dormant_tests.rs"]
mod tests;

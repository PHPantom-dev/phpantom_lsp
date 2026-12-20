//! Find References into the installed packages that can use the target.
//!
//! A search reads the project's own files only, which is right for a symbol
//! the project declares.  A symbol a Composer package declares is used
//! mostly inside that package and the packages built on it (a Magento
//! module's blocks are extended from dozens of other modules), so a search
//! for one reads the declaring package's files as well, and those of every
//! installed package that requires it, directly or through another.
//!
//! Package files are not kept parsed, so each one is read first and only
//! the files that spell one of the target's names are parsed.  A PHP file
//! parsed for the search is published for its duration, since the receiver
//! walk of a member search reads the file's state through the backend, and
//! is let go of afterwards.  A YAML or XML document (a module's `di.xml`, a
//! bundle's service definitions) gets a symbol map of its own that is never
//! published, so the framework indexes the vendor scan built stay as they
//! are.

use std::path::{Path, PathBuf};

use super::*;
use crate::atom::{Atom, atom};

/// The installed packages a search reads besides the project, and the names
/// a file has to spell to be worth parsing.
pub(crate) struct PackageScope {
    roots: Vec<PathBuf>,
    names: Vec<String>,
}

impl PackageScope {
    /// The same packages, searched for files that spell one of `names`
    /// instead.  A property's `$` is not part of what an access spells.
    pub(super) fn with_names<'a>(mut self, names: impl IntoIterator<Item = &'a str>) -> Self {
        self.names = names
            .into_iter()
            .map(|name| name.strip_prefix('$').unwrap_or(name).to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        self.names.sort_unstable();
        self.names.dedup();
        self
    }
}

/// What [`Backend::package_symbol_maps`] found: the symbol maps to scan,
/// and the files it parsed for them, which the search lets go of once it
/// is done.
pub(super) struct PackageSnapshot {
    pub(super) maps: Vec<(String, Arc<SymbolMap>)>,
    pub(super) parsed: Vec<String>,
}

impl Backend {
    /// The packages that ship any of `declaring_uris` and the packages that
    /// depend on them, to be searched for files that spell one of `names`.
    /// `None` when every declaration is the project's own code or an
    /// embedded stub.
    pub(super) fn package_scope<I, S>(
        &self,
        declaring_uris: I,
        names: &[&str],
    ) -> Option<PackageScope>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut roots: Vec<PathBuf> = Vec::new();
        let mut declaring: Vec<(Atom, PathBuf)> = Vec::new();
        for uri in declaring_uris {
            let uri = uri.as_ref();
            let Some((root, vendor)) = self.installed_package_root(uri) else {
                continue;
            };
            if let Some(name) = self.installed_package_name(uri)
                && !declaring.iter().any(|(known, _)| *known == name)
            {
                declaring.push((name, vendor));
            }
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        if roots.is_empty() {
            return None;
        }
        for (name, vendor) in &declaring {
            for root in self.dependent_package_roots(*name, vendor) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        // A package installed inside another's directory is read with it.
        roots.sort_unstable_by_key(|root| root.components().count());
        let mut outermost: Vec<PathBuf> = Vec::with_capacity(roots.len());
        for root in roots {
            if !outermost.iter().any(|outer| root.starts_with(outer)) {
                outermost.push(root);
            }
        }
        let roots = outermost;
        Some(
            PackageScope {
                roots,
                names: Vec::new(),
            }
            .with_names(names.iter().copied()),
        )
    }

    /// [`Self::package_scope`] for classes: the packages that declare any of
    /// `fqns`, searched for files that spell one of their short names.
    pub(super) fn class_package_scope<'a>(
        &self,
        fqns: impl IntoIterator<Item = &'a str>,
    ) -> Option<PackageScope> {
        let fqns: Vec<&str> = fqns.into_iter().map(strip_fqn_prefix).collect();
        let uris: Vec<String> = {
            let index = self.symbols.fqn_uri_index.read();
            fqns.iter()
                .filter_map(|fqn| index.get(fqn).cloned())
                .collect()
        };
        let names: Vec<&str> = fqns
            .iter()
            .map(|fqn| crate::util::short_name(fqn))
            .collect();
        self.package_scope(uris, &names)
    }

    /// [`Self::package_scope`] for a function, found through the function
    /// index or, when nothing has parsed its file yet, the autoload index.
    pub(super) fn function_package_scope(&self, fqn: &str, short: &str) -> Option<PackageScope> {
        let uri = self
            .symbols
            .global_functions
            .read()
            .get(fqn)
            .map(|(uri, _)| uri.clone())
            .or_else(|| {
                let index = self.symbols.autoload_function_index.read();
                index.get(fqn).map(|path| crate::util::path_to_uri(path))
            })?;
        self.package_scope([uri], &[short])
    }

    /// [`Self::package_scope`] for a global constant, found through the
    /// constant index or, when nothing has parsed its file yet, the
    /// autoload index.
    pub(super) fn constant_package_scope(&self, fqn: &str, short: &str) -> Option<PackageScope> {
        let uri = self
            .symbols
            .global_defines
            .read()
            .get(fqn)
            .map(|define| define.file_uri.clone())
            .or_else(|| {
                let index = self.symbols.autoload_constant_index.read();
                index.get(fqn).map(|path| crate::util::path_to_uri(path))
            })?;
        self.package_scope([uri], &[short])
    }

    /// The root of the installed package that holds `uri`, spelled the way
    /// `uri` spells its path, so the files found under it have the URIs the
    /// rest of the index knows them by.
    ///
    /// The vendor directory it lies in comes with it, spelled the same way.
    ///
    /// `None` for project code, an `[indexing] include` path, an embedded
    /// stub, and a library file outside every vendor directory.
    fn installed_package_root(&self, uri: &str) -> Option<(PathBuf, PathBuf)> {
        if crate::stubs::is_stub_uri(uri) || !self.is_library_uri(uri) {
            return None;
        }
        let path = crate::util::uri_to_path(uri)?;
        let vendor_paths = self.workspace.vendor_dir_paths.lock().clone();
        let (vendor, relative) = vendor_paths
            .iter()
            .find_map(|vendor| Some((vendor, path.strip_prefix(vendor).ok()?)))?;
        let found = {
            let roots = self.workspace.vendor_package_origin_roots.read();
            crate::indexing::vendor_package_root_for_path(&path, &vendor_paths, &roots)
                .map(|(root, ..)| root.clone())
        };
        let root = match found {
            Some(root) if path.starts_with(&root) => root,
            Some(root) => {
                let below = vendor_paths
                    .iter()
                    .find_map(|vendor| root.strip_prefix(vendor).ok())?;
                vendor.join(below)
            }
            // No `installed.json` names it: Composer's own layout,
            // `vendor/<vendor>/<package>`.
            None => {
                let mut components = relative.components();
                vendor.join(components.next()?).join(components.next()?)
            }
        };
        (root != *vendor && root != path && path.starts_with(&root)).then(|| (root, vendor.clone()))
    }

    /// The roots of the other installed packages whose code can use
    /// `package`'s: the ones that require it, and the ones that require
    /// those (see [`Self::packages_reaching`]).  A root in the declaring
    /// package's vendor directory is spelled under `vendor`, the spelling
    /// the declaring package was found in, and one in another project's
    /// vendor directory as recorded.  One outside every vendor directory (a
    /// package a path repository links in) is read only when it is library
    /// code.
    fn dependent_package_roots(&self, package: Atom, vendor: &Path) -> Vec<PathBuf> {
        let mut reaching = self.packages_reaching(package);
        reaching.remove(&package);
        if reaching.is_empty() {
            return Vec::new();
        }
        let vendor_paths = self.workspace.vendor_dir_paths.lock().clone();
        let canonical_vendor = dunce::canonicalize(vendor).ok();
        let same_vendor = |spelling: &Path| {
            spelling == vendor
                || canonical_vendor.is_some()
                    && dunce::canonicalize(spelling).ok() == canonical_vendor
        };
        let found: Vec<PathBuf> = {
            let roots = self.workspace.vendor_package_origin_roots.read();
            roots
                .iter()
                .filter(|(_, _, name)| reaching.contains(&atom(name)))
                .map(|(root, ..)| root.clone())
                .collect()
        };
        found
            .into_iter()
            .filter_map(|root| {
                match vendor_paths
                    .iter()
                    .find_map(|spelling| Some((spelling, root.strip_prefix(spelling).ok()?)))
                {
                    Some((_, below)) if below.as_os_str().is_empty() => None,
                    Some((spelling, below)) if same_vendor(spelling) => Some(vendor.join(below)),
                    Some(_) => Some(root),
                    None => self
                        .is_library_uri(&crate::util::path_to_uri(&root.join("composer.json")))
                        .then_some(root),
                }
            })
            .collect()
    }

    /// The symbol maps of the files in `scope` that spell one of its names,
    /// leaving out the ones `known` already holds.
    ///
    /// A file the editor has open, or that some earlier parse kept, is read
    /// from its published state.  Any other PHP file is parsed and
    /// published here, and named in [`PackageSnapshot::parsed`] for
    /// [`Self::release_package_files`].
    pub(super) fn package_symbol_maps(
        &self,
        scope: &PackageScope,
        known: &HashSet<&str>,
    ) -> PackageSnapshot {
        let filters = self.index_filters();
        let vendor_paths = self.workspace.vendor_dir_paths.lock().clone();
        let mut files: Vec<(String, PathBuf, bool)> = Vec::new();
        for root in &scope.roots {
            let (php, resources) = crate::classmap_scanner::collect_workspace_index_files_gitignore(
                root,
                &vendor_paths,
                &filters,
                None,
                crate::parallel::available_cores(),
            );
            let resources = resources
                .into_iter()
                .filter(|path| crate::resource_navigation::is_resource_path(path));
            for (path, is_php) in php
                .into_iter()
                .map(|path| (path, true))
                .chain(resources.map(|path| (path, false)))
            {
                let uri = crate::util::path_to_uri(&path);
                if !known.contains(uri.as_str()) {
                    files.push((uri, path, is_php));
                }
            }
        }

        enum Found {
            Published(Arc<SymbolMap>),
            Unparsed,
            Resource(Arc<SymbolMap>),
        }
        let published = |uri: &str| {
            self.files
                .read()
                .get(uri)
                .and_then(|state| state.symbol_map.clone())
        };
        let found =
            crate::parallel::map_indexed("package-reference-filter", files.len(), |_, i| {
                let (uri, path, is_php) = &files[i];
                if let Some(map) = published(uri) {
                    return Some(Found::Published(map));
                }
                let content = std::fs::read(path).ok()?;
                if !scope
                    .names
                    .iter()
                    .any(|name| spells_name(&content, name.as_bytes()))
                {
                    return None;
                }
                if *is_php {
                    return Some(Found::Unparsed);
                }
                let content = String::from_utf8_lossy(&content);
                let (map, _) = self.resource_symbol_map(uri, &content);
                Some(Found::Resource(Arc::new(map)))
            });

        let mut maps = Vec::new();
        let mut unparsed = Vec::new();
        for (i, found) in found {
            let (uri, path, _) = &files[i];
            match found {
                Found::Published(map) | Found::Resource(map) => maps.push((uri.clone(), map)),
                Found::Unparsed => unparsed.push((uri.clone(), path.clone())),
            }
        }
        if unparsed.is_empty() {
            return PackageSnapshot {
                maps,
                parsed: Vec::new(),
            };
        }

        self.parse_paths_parallel_awake(&unparsed);
        let mut parsed = Vec::with_capacity(unparsed.len());
        for (uri, _) in unparsed {
            if let Some(map) = published(&uri) {
                maps.push((uri.clone(), map));
                parsed.push(uri);
            }
        }
        PackageSnapshot { maps, parsed }
    }

    /// Let go of the package files a search parsed, the way the workspace
    /// index lets go of an installed package's files (see
    /// [`Self::put_to_sleep`]): one the editor has opened since, or that
    /// declares a name a framework index reads its symbol map for, stays.
    pub(super) fn release_package_files(&self, uris: &[String]) {
        for uri in uris {
            self.with_parse_lock(uri, || {
                if self.open_files.read().contains_key(uri.as_str())
                    || self.is_declaring_uri(uri)
                    || self.holds_wordpress_hooks(uri)
                {
                    return;
                }
                self.files.write().remove(uri.as_str());
                self.evict_typed_receiver_spans(uri);
                self.evict_reference_index_uri(uri);
            });
        }
    }
}

/// Whether `content` spells `name` anywhere, in any ASCII casing: PHP's
/// class, function and method names are case-insensitive.  A cheap filter
/// on which files are worth parsing, not a match.
fn spells_name(content: &[u8], name: &[u8]) -> bool {
    let Some((&first, rest)) = name.split_first() else {
        return true;
    };
    memchr::memchr2_iter(
        first.to_ascii_lowercase(),
        first.to_ascii_uppercase(),
        content,
    )
    .any(|at| {
        content
            .get(at + 1..at + name.len())
            .is_some_and(|tail| tail.eq_ignore_ascii_case(rest))
    })
}

#[cfg(test)]
mod tests {
    use super::spells_name;

    #[test]
    fn spells_name_ignores_ascii_case() {
        assert!(spells_name(b"new acme\\FOOBAR();", b"FooBar"));
        assert!(spells_name(b"FooBar", b"FooBar"));
        assert!(!spells_name(b"FooBa", b"FooBar"));
        assert!(!spells_name(b"Foo Bar", b"FooBar"));
    }
}

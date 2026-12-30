//! Find References into the installed packages that can use the target.
//!
//! A search reads the project's own files only, which is right for a symbol
//! the project declares.  A symbol a Composer package declares is used
//! mostly inside that package and the packages built on it (a Magento
//! module's blocks are extended from dozens of other modules), so a search
//! for one reads the declaring package's files as well, and those of every
//! installed package that requires it, directly or through another.
//!
//! Package files are not kept parsed, so only the files that spell one of
//! the target's names are parsed.  A PHP file parsed for the search is
//! published for its duration, since the receiver walk of a member search
//! reads the file's state through the backend, and is let go of afterwards.
//! A YAML or XML document (a module's `di.xml`, a bundle's service
//! definitions) gets a symbol map of its own that is never published, so
//! the framework indexes the vendor scan built stay as they are.
//!
//! What the files spell is learned once per package: the first search that
//! reads a package lists its files and keeps a small filter of the words
//! each one contains ([`PackageFileCache`]), so later searches read only the
//! files whose filter has one of the names.  Parsing what they find is
//! cheap next to that, so the parses are still let go of.

use std::path::{Path, PathBuf};

use super::*;
use crate::HashMap;
use crate::atom::{Atom, atom};
use crate::classmap_scanner::IndexFilters;
use parking_lot::{Mutex, MutexGuard};

/// The files of each package root a search has read, with a filter of the
/// words each file contains.
///
/// Dropped when a project's packages are read again (a `composer` change),
/// and per package when a watched file inside it changes.  The lists also
/// depend on the indexing filters and the vendor directories they were
/// walked with, so a change to either drops them all.
#[derive(Default)]
pub(crate) struct PackageFileCache {
    inner: Mutex<PackageFileCacheInner>,
}

#[derive(Default)]
struct PackageFileCacheInner {
    /// Counts the times anything was dropped, so a list walked before a
    /// drop is not stored after it.
    generation: u64,
    walked_with: Option<(Arc<IndexFilters>, Vec<PathBuf>)>,
    roots: HashMap<PathBuf, Arc<[PackageFile]>>,
}

/// One file of a package root.
struct PackageFile {
    uri: Box<str>,
    is_php: bool,
    words: WordFilter,
}

/// The words a file contains, as a Bloom filter: a word the file has always
/// passes, and one it lacks passes about once in two hundred files.
///
/// A word is a run of identifier bytes (ASCII letters, digits, `_`, and any
/// byte of a multi-byte character), folded to ASCII lower case, since PHP's
/// class, function and method names are case-insensitive.  Empty when the
/// file could not be read, which lets every name through.
pub(super) struct WordFilter(Box<[u64]>);

/// Bits of filter per distinct word, and bits set per word.  Twelve and
/// five give a false-positive rate near 0.5%.
const FILTER_BITS_PER_WORD: usize = 12;
const FILTER_PROBES: u64 = 5;

pub(super) fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// A hash of `word` folded to ASCII lower case: FNV-1a, with a final mix so
/// the probes spread over the whole filter.
fn word_hash(word: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in word {
        hash ^= u64::from(byte.to_ascii_lowercase());
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    hash ^ (hash >> 33)
}

/// The hash a [`WordFilter`] is asked about for `name`, or `None` when
/// `name` is not a single word and so has to be looked for in every file.
pub(super) fn name_word_hash(name: &str) -> Option<u64> {
    (!name.is_empty() && name.bytes().all(is_word_byte)).then(|| word_hash(name.as_bytes()))
}

impl WordFilter {
    pub(super) fn build(content: &[u8]) -> Self {
        let mut hashes: Vec<u64> = content
            .split(|&byte| !is_word_byte(byte))
            .filter(|word| !word.is_empty())
            .map(word_hash)
            .collect();
        hashes.sort_unstable();
        hashes.dedup();
        let blocks = (hashes.len() * FILTER_BITS_PER_WORD).div_ceil(64).max(1);
        let mut bits = vec![0u64; blocks].into_boxed_slice();
        let len = (blocks * 64) as u64;
        for hash in hashes {
            for bit in Self::probes(hash, len) {
                bits[(bit / 64) as usize] |= 1 << (bit % 64);
            }
        }
        Self(bits)
    }

    pub(super) fn may_contain(&self, hash: u64) -> bool {
        if self.0.is_empty() {
            return true;
        }
        let len = (self.0.len() * 64) as u64;
        Self::probes(hash, len).all(|bit| self.0[(bit / 64) as usize] & (1 << (bit % 64)) != 0)
    }

    fn probes(hash: u64, len: u64) -> impl Iterator<Item = u64> {
        let step = hash.rotate_left(32) | 1;
        (0..FILTER_PROBES).map(move |i| hash.wrapping_add(i.wrapping_mul(step)) % len)
    }
}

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

/// The package files the running searches parsed.
///
/// They are published for as long as any search runs, not only the one
/// that parsed them: another one finds them published, reads their state
/// too, and would lose the matches in the files that went under it.  A
/// package file the editor closes meanwhile stays for the same reason.
#[derive(Default)]
pub(crate) struct PackageParses {
    inner: Mutex<PackageParsesInner>,
}

#[derive(Default)]
struct PackageParsesInner {
    searches: usize,
    uris: Vec<String>,
    /// The files the editor closed while a search ran, see
    /// [`Backend::let_go_of_closed_file`].
    closed: Vec<String>,
}

/// Keeps the package files searches parsed until it is dropped; see
/// [`Backend::keep_package_parses`].
pub(super) struct PackageParsesGuard<'a>(&'a Backend);

impl Drop for PackageParsesGuard<'_> {
    fn drop(&mut self) {
        let mut parses = self.0.package_parses.inner.lock();
        parses.searches -= 1;
        // Each file goes with the count locked, so no search can start
        // while its state is half gone.  One that wants to start gets its
        // turn between two files, and the rest stay for it to read and let
        // go of.
        while parses.searches == 0 {
            if let Some(uri) = parses.uris.pop() {
                self.0.release_package_file(&uri);
            } else if let Some(uri) = parses.closed.pop() {
                self.0.forget_file_unless_open(&uri);
            } else {
                break;
            }
            MutexGuard::bump(&mut parses);
        }
    }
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

    /// The files of each of `roots`, from [`PackageFileCache`], listing and
    /// reading the ones no earlier search has.
    fn package_file_lists(&self, roots: &[PathBuf]) -> Vec<Arc<[PackageFile]>> {
        let filters = self.index_filters();
        let vendor_paths = self.workspace.vendor_dir_paths.lock().clone();
        let mut lists: Vec<Option<Arc<[PackageFile]>>> = Vec::with_capacity(roots.len());
        let generation = {
            let mut cache = self.package_files.inner.lock();
            let current = cache.walked_with.as_ref().is_some_and(|(walked, vendors)| {
                Arc::ptr_eq(walked, &filters) && *vendors == vendor_paths
            });
            if !current {
                cache.roots.clear();
                cache.generation += 1;
                cache.walked_with = Some((Arc::clone(&filters), vendor_paths.clone()));
            }
            lists.extend(roots.iter().map(|root| cache.roots.get(root).cloned()));
            cache.generation
        };
        let missing: Vec<usize> = (0..roots.len()).filter(|&i| lists[i].is_none()).collect();
        if missing.is_empty() {
            return lists.into_iter().flatten().collect();
        }

        // One walker per package rather than one pool per package: most
        // packages are a few dozen files, so a pool spends longer starting
        // than walking.
        let walked =
            crate::parallel::map_indexed("package-reference-walk", missing.len(), |_, i| {
                let root = &roots[missing[i]];
                let (php, resources) =
                    crate::classmap_scanner::collect_workspace_index_files_gitignore(
                        root,
                        &vendor_paths,
                        &filters,
                        None,
                        1,
                    );
                let resources = resources
                    .into_iter()
                    .filter(|path| crate::resource_navigation::is_resource_path(path));
                let files: Vec<(PathBuf, bool)> = php
                    .into_iter()
                    .map(|path| (path, true))
                    .chain(resources.map(|path| (path, false)))
                    .collect();
                Some(files)
            });
        let mut paths: Vec<(usize, PathBuf, bool)> = Vec::new();
        for (i, files) in walked {
            paths.extend(
                files
                    .into_iter()
                    .map(|(path, is_php)| (missing[i], path, is_php)),
            );
        }
        let read = crate::parallel::map_indexed("package-reference-read", paths.len(), |_, i| {
            let (_, path, is_php) = &paths[i];
            let words = match crate::classmap_scanner::read_for_scan(path) {
                Ok(content) => WordFilter::build(&content),
                Err(_) => WordFilter(Box::default()),
            };
            Some(PackageFile {
                uri: crate::util::path_to_uri(path).into_boxed_str(),
                is_php: *is_php,
                words,
            })
        });
        let mut built: HashMap<usize, Vec<PackageFile>> =
            missing.iter().map(|&i| (i, Vec::new())).collect();
        for (i, file) in read {
            if let Some(files) = built.get_mut(&paths[i].0) {
                files.push(file);
            }
        }

        let mut cache = self.package_files.inner.lock();
        let store = cache.generation == generation;
        for (i, files) in built {
            let files: Arc<[PackageFile]> = files.into();
            if store {
                cache.roots.insert(roots[i].clone(), Arc::clone(&files));
            }
            lists[i] = Some(files);
        }
        lists.into_iter().flatten().collect()
    }

    /// Drop every package's file list, to be read again by the next search.
    pub(crate) fn forget_package_files(&self) {
        let mut cache = self.package_files.inner.lock();
        cache.roots.clear();
        cache.generation += 1;
    }

    /// Drop the file lists of the packages that hold any of `paths`.
    pub(crate) fn forget_package_files_under(&self, paths: impl Iterator<Item = PathBuf>) {
        let mut cache = self.package_files.inner.lock();
        if cache.roots.is_empty() {
            return;
        }
        let mut dropped = false;
        for path in paths {
            for dir in path.ancestors() {
                dropped |= cache.roots.remove(dir).is_some();
            }
        }
        if dropped {
            cache.generation += 1;
        }
    }

    /// The symbol maps of the files in `scope` that spell one of its names,
    /// leaving out the ones `known` already holds.
    ///
    /// A file the editor has open, or that some earlier parse kept, is read
    /// from its published state.  Any other PHP file is parsed and
    /// published here, until the last search is done with it.  The caller
    /// [keeps](Self::keep_package_parses) them for as long as it reads them.
    pub(super) fn package_symbol_maps(
        &self,
        scope: &PackageScope,
        known: &HashSet<&str>,
    ) -> Vec<(String, Arc<SymbolMap>)> {
        let lists = self.package_file_lists(&scope.roots);
        let files: Vec<&PackageFile> = lists
            .iter()
            .flat_map(|list| list.iter())
            .filter(|file| !known.contains(&*file.uri))
            .collect();
        let hashes: Option<Vec<u64>> = scope
            .names
            .iter()
            .map(|name| name_word_hash(name))
            .collect();

        enum Found {
            Published(Arc<SymbolMap>),
            Unparsed(PathBuf),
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
                let file = files[i];
                let uri = &*file.uri;
                if let Some(map) = published(uri) {
                    return Some(Found::Published(map));
                }
                if let Some(hashes) = &hashes
                    && !hashes.iter().any(|&hash| file.words.may_contain(hash))
                {
                    return None;
                }
                let path = crate::util::uri_to_path(uri)?;
                let content = std::fs::read(&path).ok()?;
                if !scope
                    .names
                    .iter()
                    .any(|name| spells_name(&content, name.as_bytes()))
                {
                    return None;
                }
                if file.is_php {
                    return Some(Found::Unparsed(path));
                }
                let content = String::from_utf8_lossy(&content);
                let (map, _) = self.resource_symbol_map(uri, &content);
                Some(Found::Resource(Arc::new(map)))
            });

        let mut maps = Vec::new();
        let mut unparsed = Vec::new();
        for (i, found) in found {
            let uri = files[i].uri.to_string();
            match found {
                Found::Published(map) | Found::Resource(map) => maps.push((uri, map)),
                Found::Unparsed(path) => unparsed.push((uri, path)),
            }
        }
        if unparsed.is_empty() {
            return maps;
        }

        // Recorded before they are parsed, so that a panic on the way leaves
        // none of them published for good.
        self.package_parses
            .inner
            .lock()
            .uris
            .extend(unparsed.iter().map(|(uri, _)| uri.clone()));
        self.parse_paths_parallel_awake(&unparsed);
        for (uri, _) in unparsed {
            if let Some(map) = published(&uri) {
                maps.push((uri, map));
            }
        }
        maps
    }

    /// Hold off letting go of the package files searches parse for as long
    /// as the guard lives.
    pub(super) fn keep_package_parses(&self) -> PackageParsesGuard<'_> {
        self.package_parses.inner.lock().searches += 1;
        PackageParsesGuard(self)
    }

    /// Let go of a package file a search parsed, the way the workspace
    /// index lets go of an installed package's files (see
    /// [`Self::put_to_sleep`]): one the editor has opened since, or that
    /// declares a name a framework index reads its symbol map for, stays.
    ///
    /// Runs with [`PackageParses`] locked and takes the file's parse lock,
    /// so nothing may start a search while it holds a parse lock.
    fn release_package_file(&self, uri: &str) {
        self.with_parse_lock(uri, || {
            if self.open_files.read().contains_key(uri) || self.is_declaring_uri(uri) {
                return;
            }
            self.files.write().remove(uri);
            self.evict_typed_receiver_spans(uri);
            self.evict_reference_index_uri(uri);
        });
    }

    /// Forget a file the workspace index does not cover, which the editor
    /// has closed.  A running package search may still be reading it, so
    /// then it is published as it is on disk and goes with the last search.
    ///
    /// Takes the lock of [`PackageParses`] and then the file's parse lock,
    /// so the caller must hold no parse lock.
    pub(crate) fn let_go_of_closed_file(&self, uri: &str) {
        let mut parses = self.package_parses.inner.lock();
        if parses.searches == 0 {
            // With the count locked, so no search starts while the file's
            // state is half gone.
            self.forget_file_unless_open(uri);
            return;
        }
        // Counts as a search until the file is parsed, so that the last one
        // cannot let go of it before that and leave the parse behind.
        parses.searches += 1;
        parses.closed.push(uri.to_owned());
        drop(parses);
        let _parses = PackageParsesGuard(self);
        self.with_parse_lock(uri, || {
            if self.open_files.read().contains_key(uri) {
                return;
            }
            let content =
                crate::util::uri_to_path(uri).and_then(|path| crate::util::read_php_source(&path));
            match content {
                Some(content) => {
                    self.update_ast(uri, &content);
                }
                None => self.forget_closed_file(uri),
            }
        });
    }

    /// [`Self::forget_closed_file`], unless the editor has the file open
    /// again.
    fn forget_file_unless_open(&self, uri: &str) {
        self.with_parse_lock(uri, || {
            if !self.open_files.read().contains_key(uri) {
                self.forget_closed_file(uri);
            }
        });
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
    use std::sync::Arc;

    use tower_lsp_server::gen_lsp_types::{
        DidCloseTextDocumentParams, Position, TextDocumentIdentifier,
    };

    use super::{WordFilter, name_word_hash, spells_name};
    use crate::Backend;
    use crate::test_fixtures::write_file;

    const MAILER: &str =
        "<?php\nnamespace Acme;\nclass Mailer {\n    public function send(): void {}\n}\n";
    const QUEUE: &str = "<?php\nnamespace Acme;\nclass Queue extends Mailer {\n    public function flush(): void { $this->send(); }\n}\n";
    /// On `send` in [`MAILER`].
    const SEND: Position = Position::new(3, 21);

    /// A project that installs a package with [`MAILER`], which is open, and
    /// [`QUEUE`].
    async fn mail_project() -> (tempfile::TempDir, Backend) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (path, content) in [
            ("composer.json", r#"{"require": {"acme/mail": "^1.0"}}"#),
            (
                "vendor/composer/installed.json",
                r#"{"packages": [{"name": "acme/mail", "install-path": "../acme/mail", "autoload": {"psr-4": {"Acme\\": "src/"}}}]}"#,
            ),
            ("vendor/acme/mail/src/Mailer.php", MAILER),
            ("vendor/acme/mail/src/Queue.php", QUEUE),
        ] {
            write_file(&root.join(path), content);
        }
        let backend = Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
        let package = crate::composer::read_composer_package(root);
        backend
            .discover_workspace_symbols(root, Default::default(), package, None)
            .await;
        backend.ensure_workspace_indexed();
        let mailer = mail_uri(&dir, "Mailer.php");
        let buffer = Arc::new(MAILER.to_string());
        (backend.open_files.write()).insert(mailer.clone(), buffer);
        backend.update_ast(&mailer, MAILER);
        (dir, backend)
    }

    fn mail_uri(dir: &tempfile::TempDir, name: &str) -> String {
        crate::util::path_to_uri(&dir.path().join("vendor/acme/mail/src").join(name))
    }

    /// A search that finds a file another one published reads its state too,
    /// so the file goes with the last of them.
    #[tokio::test]
    async fn a_package_file_stays_parsed_until_the_last_search_ends() {
        let (dir, backend) = mail_project().await;
        let mailer = mail_uri(&dir, "Mailer.php");
        let queue = mail_uri(&dir, "Queue.php");
        let search = || {
            let found = backend.find_references(&mailer, MAILER, SEND, false);
            assert_eq!(found.map(|found| found.len()), Some(1));
        };
        let queue_is_parsed = || backend.published_symbol_map(&queue).is_some();

        let running = backend.keep_package_parses();
        search();
        assert!(queue_is_parsed(), "the running search may be reading it");
        drop(running);
        assert!(!queue_is_parsed());

        search();
        assert!(!queue_is_parsed());

        let running = backend.keep_package_parses();
        search();
        let buffer = Arc::new(QUEUE.to_string());
        backend.open_files.write().insert(queue.clone(), buffer);
        drop(running);
        assert!(queue_is_parsed(), "the editor has opened it since");
    }

    /// A search that found an open package file still reads its state after
    /// the editor closes it, so the file stays, as it is on disk, until the
    /// last search ends.
    #[tokio::test]
    async fn a_package_file_closed_during_a_search_stays_until_it_ends() {
        let (dir, backend) = mail_project().await;
        let queue = mail_uri(&dir, "Queue.php");
        let edited = QUEUE.replace("class Queue", "// unsaved\nclass Queue");
        let open = || {
            let buffer = Arc::new(edited.clone());
            backend.open_files.write().insert(queue.clone(), buffer);
            backend.update_ast(&queue, &edited);
        };
        let close = || {
            backend.on_did_close(DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier {
                    uri: queue.parse().unwrap(),
                },
            })
        };
        let is_parsed = || backend.published_symbol_map(&queue).is_some();

        open();
        close().await;
        assert!(!is_parsed(), "no search is running");

        open();
        let running = backend.keep_package_parses();
        close().await;
        assert!(
            backend.symbol_map_source(&queue, QUEUE).is_some(),
            "the file is published as it is on disk"
        );
        assert_eq!(
            backend.first_file_namespace(&queue).as_deref(),
            Some("Acme")
        );
        drop(running);
        assert!(!is_parsed());
        assert!(!backend.parsed_uris.read().contains(&queue));

        open();
        let running = backend.keep_package_parses();
        close().await;
        open();
        drop(running);
        assert!(is_parsed(), "the editor has opened it again");
    }

    /// Searches that start while another one lets go of its files, over and
    /// over, each find everything and leave nothing parsed behind.
    #[tokio::test]
    async fn overlapping_package_searches_each_find_every_reference() {
        const SEARCHES: usize = 200;
        let (dir, backend) = mail_project().await;
        let mailer = mail_uri(&dir, "Mailer.php");
        let found =
            crate::parallel::map_indexed_with_threads("test-search", SEARCHES, Some(4), |_, _| {
                let found = backend.find_references(&mailer, MAILER, SEND, false);
                Some(found.map_or(0, |found| found.len()))
            });
        assert_eq!(found.len(), SEARCHES);
        assert!(found.iter().all(|&(_, count)| count == 1), "{found:?}");
        let queue = mail_uri(&dir, "Queue.php");
        assert!(backend.published_symbol_map(&queue).is_none());
    }

    #[test]
    fn word_filter_holds_every_word_in_any_ascii_case() {
        let filter =
            WordFilter::build(b"<?php $mailer->sendMail(\\Acme\\Mailer::class); // caf\xc3\xa9");
        for word in ["php", "MAILER", "sendmail", "Acme", "class", "caf\u{e9}"] {
            assert!(filter.may_contain(name_word_hash(word).unwrap()), "{word}");
        }
    }

    #[test]
    fn word_filter_rejects_words_the_file_lacks() {
        let content: String = (0..200).map(|i| format!("word{i} ")).collect();
        let filter = WordFilter::build(content.as_bytes());
        let passed = (200..2200)
            .filter(|i| filter.may_contain(name_word_hash(&format!("word{i}")).unwrap()))
            .count();
        assert!(passed < 40, "{passed} of 2000 absent words passed");
        // Part of a word is not a word.
        assert!(!filter.may_contain(name_word_hash("wor").unwrap()));
    }

    #[test]
    fn an_unread_file_lets_every_name_through() {
        let filter = WordFilter(Box::default());
        assert!(filter.may_contain(name_word_hash("anything").unwrap()));
    }

    #[test]
    fn a_name_that_is_not_one_word_has_no_hash() {
        assert!(name_word_hash("Foo\\Bar").is_none());
        assert!(name_word_hash("").is_none());
    }

    #[test]
    fn spells_name_ignores_ascii_case() {
        assert!(spells_name(b"new acme\\FOOBAR();", b"FooBar"));
        assert!(spells_name(b"FooBar", b"FooBar"));
        assert!(!spells_name(b"FooBa", b"FooBar"));
        assert!(!spells_name(b"Foo Bar", b"FooBar"));
    }
}

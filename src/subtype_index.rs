//! Every subtype of a class, across the project, its dependencies, and the
//! stubs, whether or not anything has parsed them.
//!
//! The reverse inheritance index (`gti_index`) only holds classes something
//! has parsed, so the subtypes it lists depend on what the session has
//! looked at.  A question whose answer has to be the same however far
//! indexing got ("does any subtype of this interface declare the member?")
//! needs the rest as well.  [`HeaderSubtypes`] supplies it: the `extends`
//! and `implements` clauses of every file the class index names and of
//! every embedded stub, read by the byte-level header scan without parsing.
//!
//! The two are combined per class.  A class something has parsed is
//! described by `gti_index`, which follows its edits; one nothing has
//! parsed is described by its header as the file stood when the headers
//! were read.  The discovery scans read the headers of the class files they
//! read while they have the content at hand, and gather the edges as those
//! classes join the class index.  The edges are completed in the background
//! as soon as the class index is complete (or by the first question that
//! needs them, if that comes first) from the files no scan read and the
//! stubs.  They are dropped when a later scan adds classes to the class
//! index or the index is rebuilt, and what that scan did not read comes
//! from the files again.  The headers also list every method name the files
//! declare, which rules out a method no class has without loading any
//! subtype.
//!
//! The answers are cached in [`SubtypeCache`] until the inheritance graph
//! or a class signature changes.  Parsing a file the headers already
//! described changes neither, which is what lets the cache outlive the
//! lazy loading of a vendor tree.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use std::sync::atomic::Ordering;

use crate::Backend;
use crate::ci_map::fold;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::classmap_scanner::FileHeaders;
use crate::symbol_index::SymbolIndex;
use crate::types::ClassInfo;

/// How many files a header-scan worker claims at a time.
const HEADER_SCAN_BLOCK_FILES: usize = 64;

/// The inheritance edges declared by the headers of every class the class
/// index and the stubs know, and the methods those files declare.
///
/// Built once and never changed, so it is held as three flat tables
/// rather than as maps of owned strings: a vendor tree has thousands of
/// edges and tens of thousands of method names.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct HeaderSubtypes {
    /// The names the edges point into.
    names: Box<str>,
    /// Sorted by parent, then by child, without duplicates.
    edges: Box<[HeaderEdge]>,
    /// The [`method_name_hash`] of every method name the files declare,
    /// sorted.
    methods: Box<[u64]>,
}

/// A name inside the string its table keeps all of them in.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NameSpan {
    start: u32,
    len: u32,
}

impl NameSpan {
    fn push(names: &mut String, name: &str) -> Self {
        let start = names.len() as u32;
        names.push_str(name);
        Self {
            start,
            len: name.len() as u32,
        }
    }

    /// The span once its string is appended to one `offset` bytes long.
    fn shifted(self, offset: u32) -> Self {
        Self {
            start: self.start + offset,
            ..self
        }
    }

    fn of(self, names: &str) -> &str {
        let start = self.start as usize;
        &names[start..start + self.len as usize]
    }
}

/// A class or interface naming another in its `extends` or `implements`
/// clause.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HeaderEdge {
    /// The folded FQN of the class named.
    parent: NameSpan,
    /// The FQN of the class naming it, as declared.
    child: NameSpan,
}

/// What a run of files adds to [`HeaderSubtypes`].
///
/// A scan worker hands one of these back per block of files.  The worker
/// has exited by the time they are merged, and what an exited thread
/// allocated is slow to go back to the OS, so a block is three buffers
/// rather than a string per name.
#[derive(Debug, Clone, Default)]
struct HeaderBlock {
    names: String,
    edges: Vec<HeaderEdge>,
    methods: Vec<u64>,
}

/// What one file adds to [`HeaderSubtypes`], read by a discovery scan while
/// it has the file's content at hand.
///
/// A scan holds one for every class file until it merges, so it is the
/// three buffers of a [`HeaderBlock`], cut to size.
#[derive(Debug, Clone)]
pub(crate) struct HeaderRecord(HeaderBlock);

impl HeaderRecord {
    pub(crate) fn new(file: &FileHeaders) -> Self {
        let mut block = HeaderBlock::default();
        block.record_file(file);
        let mut block = block.finish();
        block.names.shrink_to_fit();
        block.edges.shrink_to_fit();
        block.methods.shrink_to_fit();
        Self(block)
    }
}

/// What the discovery scans read for the next build of the header edges,
/// gathered as their classes join the class index.
///
/// Filled on one thread and freed on another, which leaves small blocks
/// for the first to give back whenever it allocates again, so everything
/// is kept in a few large buffers.  The first request waits for the scans,
/// so nothing is sorted or hashed until the build.
#[derive(Debug, Default)]
pub(crate) struct DiscoveredHeaders {
    names: String,
    edges: Vec<HeaderEdge>,
    methods: Vec<u64>,
    /// The paths of `files`, end to end.
    paths: String,
    /// The files gathered.  The last entry of a file gathered twice is the
    /// one that counts.
    files: Vec<GatheredFile>,
}

/// Where [`DiscoveredHeaders`] holds the path and the edges of a file.
#[derive(Debug)]
struct GatheredFile {
    path: Range<usize>,
    edges: Range<usize>,
}

impl DiscoveredHeaders {
    /// Add what a scan read from `path`, in place of what an earlier one
    /// did.  A path that is not UTF-8 is left for the build to read.
    fn add(&mut self, path: &Path, HeaderRecord(file): &HeaderRecord) {
        let Some(path) = path.to_str() else {
            return;
        };
        let offset = self.names.len() as u32;
        self.names.push_str(&file.names);
        let edges_start = self.edges.len();
        self.edges.extend(file.edges.iter().map(|edge| HeaderEdge {
            parent: edge.parent.shifted(offset),
            child: edge.child.shifted(offset),
        }));
        self.methods.extend_from_slice(&file.methods);
        let path_start = self.paths.len();
        self.paths.push_str(path);
        self.files.push(GatheredFile {
            path: path_start..self.paths.len(),
            edges: edges_start..self.edges.len(),
        });
    }

    /// The headers of those of `paths` that were gathered, and the rest of
    /// `paths`, which the build has to read.  A gathered file the class
    /// index no longer names is not among `paths` and leaves no edge.
    ///
    /// The two are matched as paths, not as text: a scan spells a file
    /// after the mapping that led to it, `./` and, on Windows, `/` included.
    fn split(self, paths: Vec<PathBuf>) -> (HeaderBlock, Vec<PathBuf>) {
        let gathered: HashMap<&Path, &Range<usize>> = self
            .files
            .iter()
            .map(|file| (Path::new(&self.paths[file.path.clone()]), &file.edges))
            .collect();
        let mut edges = Vec::with_capacity(self.edges.len());
        let unread = paths
            .into_iter()
            .filter(|path| match gathered.get(path.as_path()) {
                Some(range) => {
                    edges.extend_from_slice(&self.edges[(*range).clone()]);
                    false
                }
                None => true,
            })
            .collect();
        let block = HeaderBlock {
            names: self.names,
            edges,
            methods: self.methods,
        };
        (block.finish(), unread)
    }

    fn forget(&mut self, paths: &HashSet<PathBuf>) {
        let all = &self.paths;
        self.files
            .retain(|file| !paths.contains(Path::new(&all[file.path.clone()])));
    }
}

/// Those of `headers` whose file `classmap` names for a class `joins`
/// accepts.  A file all of whose classes lose to another file's is left
/// out, as it is when the headers are read from disk.
pub(crate) fn joining_headers(
    classmap: &HashMap<String, PathBuf>,
    mut headers: Vec<(PathBuf, HeaderRecord)>,
    joins: impl Fn(&str) -> bool,
) -> Vec<(PathBuf, HeaderRecord)> {
    if headers.is_empty() {
        return headers;
    }
    let joining: HashSet<&OsStr> = classmap
        .iter()
        .filter(|(fqn, _)| joins(fqn))
        .map(|(_, path)| path.as_os_str())
        .collect();
    headers.retain(|(path, _)| joining.contains(path.as_os_str()));
    headers
}

/// A hash of a method name, folded the way PHP compares method names.
/// The method name sets hold these rather than the names: a collision
/// only sends a lookup down the slow path.
fn method_name_hash(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    fold(name).hash(&mut hasher);
    hasher.finish()
}

impl HeaderBlock {
    fn record_file(&mut self, file: &FileHeaders) {
        for header in &file.classes {
            self.record(&header.fqn, header.parents.iter().map(String::as_str));
        }
        self.methods
            .extend(file.methods.iter().map(|name| method_name_hash(name)));
    }

    /// Record the headers `build.rs` read from an embedded stub file.
    fn record_stub_file(&mut self, file: &crate::stubs::StubFileHeaders) {
        for &(fqn, parents) in file.classes {
            self.record(fqn, parents.iter().copied());
        }
        self.methods
            .extend(file.methods.iter().map(|name| method_name_hash(name)));
    }

    fn record<'a>(&mut self, fqn: &str, parents: impl Iterator<Item = &'a str>) {
        let mut child = None;
        for parent in parents {
            let child = *child.get_or_insert_with(|| NameSpan::push(&mut self.names, fqn));
            let parent = NameSpan::push(&mut self.names, &fold(parent));
            self.edges.push(HeaderEdge { parent, child });
        }
    }

    /// Drop the repeats among the method names, most of which are: every
    /// other class has a `__construct()`.
    fn finish(mut self) -> Self {
        self.methods.sort_unstable();
        self.methods.dedup();
        self
    }
}

impl HeaderSubtypes {
    fn from_blocks(blocks: &[HeaderBlock]) -> Self {
        let mut pairs: Vec<(&str, &str)> = blocks
            .iter()
            .flat_map(|block| {
                block
                    .edges
                    .iter()
                    .map(|edge| (edge.parent.of(&block.names), edge.child.of(&block.names)))
            })
            .collect();
        pairs.sort_unstable();
        pairs.dedup();

        let mut names = String::new();
        let mut edges: Vec<HeaderEdge> = Vec::with_capacity(pairs.len());
        for siblings in pairs.chunk_by(|a, b| a.0 == b.0) {
            let parent = NameSpan::push(&mut names, siblings[0].0);
            for (_, child) in siblings {
                let child = NameSpan::push(&mut names, child);
                edges.push(HeaderEdge { parent, child });
            }
        }

        let mut methods: Vec<u64> = blocks
            .iter()
            .flat_map(|block| block.methods.iter().copied())
            .collect();
        methods.sort_unstable();
        methods.dedup();

        Self {
            names: names.into_boxed_str(),
            edges: edges.into_boxed_slice(),
            methods: methods.into_boxed_slice(),
        }
    }

    fn children(&self, parent: &str) -> impl Iterator<Item = &str> {
        let parent = fold(parent);
        let parent = parent.as_ref();
        let start = self
            .edges
            .partition_point(|edge| edge.parent.of(&self.names) < parent);
        let count =
            self.edges[start..].partition_point(|edge| edge.parent.of(&self.names) == parent);
        self.edges[start..start + count]
            .iter()
            .map(|edge| edge.child.of(&self.names))
    }

    /// Whether any class names `parent` in its header.
    pub(crate) fn has_children(&self, parent: &str) -> bool {
        self.children(parent).next().is_some()
    }

    fn has_edge(&self, parent: &str, child: &str) -> bool {
        self.children(parent).any(|c| c.eq_ignore_ascii_case(child))
    }

    /// Whether the files declare a method whose name hashes to `hash`.
    fn has_method(&self, hash: u64) -> bool {
        self.methods.binary_search(&hash).is_ok()
    }
}

/// The members the subtypes of one class have, each with the nearest
/// subtype that has it: the index into the subtype list of the first
/// subtype, nearest first, that declares or inherits it.
///
/// Filled a subtype at a time, nearest first, only as far as a lookup
/// needs: a member a near subtype has is answered without loading the
/// rest of a large hierarchy.
#[derive(Debug, Default)]
pub(crate) struct SubtypeMembers {
    subtypes: Arc<[String]>,
    /// How many of `subtypes` the maps cover.
    loaded: usize,
    /// By folded name: PHP compares method names case-insensitively.
    methods: HashMap<String, usize>,
    /// Every property, static or not, by its name without the `$`.
    properties: HashMap<String, usize>,
    /// The static properties, by their name without the `$`.
    static_properties: HashMap<String, usize>,
    constants: HashMap<String, usize>,
    /// The Eloquent relation methods, by folded name, which an instance
    /// property access of the same name reaches through `__get()`.
    relations: HashMap<String, usize>,
}

impl SubtypeMembers {
    fn add(&mut self, index: usize, class: &ClassInfo) {
        for method in class.methods.iter() {
            self.methods
                .entry(fold(&method.name).into_owned())
                .or_insert(index);
            if method
                .return_type
                .as_ref()
                .is_some_and(|rt| crate::laravel::classify_relationship_typed(rt).is_some())
            {
                self.relations
                    .entry(fold(&method.name).into_owned())
                    .or_insert(index);
            }
        }
        for property in class.properties.iter() {
            let name = property.name.trim_start_matches('$');
            self.properties.entry(name.to_string()).or_insert(index);
            if property.is_static {
                self.static_properties
                    .entry(name.to_string())
                    .or_insert(index);
            }
        }
        for constant in class.constants.iter() {
            self.constants
                .entry(constant.name.to_string())
                .or_insert(index);
        }
    }

    /// The nearest subtype loaded so far with the member an access asks
    /// for, looked up the way the access looks it up on a class: a call
    /// among the methods, a static access among the constants and the
    /// static properties, and an instance access among the properties and
    /// the relations.
    fn find(&self, member: &str, is_static: bool, is_method_call: bool) -> Option<&str> {
        let bare = member.trim_start_matches('$');
        let index = if is_method_call {
            self.methods.get(fold(member).as_ref())
        } else if is_static {
            self.constants
                .get(member)
                .or_else(|| self.static_properties.get(bare))
        } else {
            self.properties
                .get(bare)
                .or_else(|| self.relations.get(fold(member).as_ref()))
        }?;
        self.subtypes.get(*index).map(String::as_str)
    }
}

/// What [`Backend::subtype_with_member`] and [`Backend::all_subtypes`]
/// worked out, valid while the subtype generation it was computed at
/// stands.  Lookups of the same class from several threads share one
/// computation.
#[derive(Debug, Default)]
pub(crate) struct SubtypeCache {
    generation: u64,
    subtypes: HashMap<String, Arc<OnceLock<Arc<[String]>>>>,
    members: HashMap<String, Arc<SubtypeEntry>>,
    /// Whether the aliases classes extend have been read
    /// ([`Backend::read_extended_aliases`]).
    aliases_read: bool,
}

/// The members loaded so far for the subtypes of one class, and the lock
/// held while loading more.
#[derive(Debug, Default)]
pub(crate) struct SubtypeEntry {
    members: Mutex<SubtypeMembers>,
    loading: Mutex<()>,
}

impl SymbolIndex {
    /// Record that the subtypes of some class, or the members one of them
    /// has, may have changed, retiring every cached answer.
    pub(crate) fn note_subtype_change(&self) {
        self.subtype_generation.fetch_add(1, Ordering::Release);
    }

    /// Gather, for the next build of the header edges, what a discovery
    /// scan read from the files whose classes just joined the class index.
    /// Edges built before they joined lack them, so those are dropped.
    ///
    /// Call it without the class index locked: only the copying is left to
    /// do here, and a build that runs in between reads the files instead.
    pub(crate) fn gather_headers(&self, headers: Vec<(PathBuf, HeaderRecord)>) {
        if headers.is_empty() {
            return;
        }
        {
            let mut discovered = self.discovered_headers.lock();
            for (path, file) in &headers {
                discovered.add(path, file);
            }
        }
        self.clear_header_subtypes();
    }

    /// Forget what the discovery scans read from `paths`, which changed
    /// since: the next build reads them again.
    pub(crate) fn forget_gathered_headers(&self, paths: &HashSet<PathBuf>) {
        self.discovered_headers.lock().forget(paths);
    }

    /// Forget everything the discovery scans read, for a rescan.
    pub(crate) fn forget_all_gathered_headers(&self) {
        *self.discovered_headers.lock() = DiscoveredHeaders::default();
    }

    /// Drop the header edges, to be built again from the class index as it
    /// now is.
    pub(crate) fn clear_header_subtypes(&self) {
        self.header_subtypes.clear();
        self.note_subtype_change();
    }

    /// Note what parsing `classes` says about subtypes.  An inheritance
    /// edge the headers did not describe (a new file, an edited `extends`)
    /// changes the subtypes of its parent, and a method name they did not
    /// list (one typed in the editor) is now declared.
    pub(crate) fn note_parsed_classes(&self, classes: &[Arc<ClassInfo>]) {
        let headers = self.header_subtypes.get();
        let mut new_names: Vec<u64> = Vec::new();
        let mut new_edge = false;
        for class in classes {
            let tagged = class.doc_members.iter().flat_map(|m| m.methods.iter());
            for method in class.methods.iter().chain(tagged) {
                let name: &str = &method.name;
                let scope = name
                    .get(..5)
                    .filter(|prefix| prefix.eq_ignore_ascii_case("scope"))
                    .and_then(|_| name.get(5..))
                    .filter(|rest| !rest.is_empty());
                for name in std::iter::once(name).chain(scope) {
                    let hash = method_name_hash(name);
                    if headers.as_ref().is_none_or(|h| !h.has_method(hash)) {
                        new_names.push(hash);
                    }
                }
            }
            if new_edge || class.name.starts_with("__anonymous@") {
                continue;
            }
            let child = class.fqn();
            // Before the headers are read nothing is cached for the bump
            // to retire, but a walk may be under way that has not seen the
            // edge.  PHP adds `Stringable` to every class with a
            // `__toString()` without the header saying so, and nothing asks
            // for its subtypes' members, so the implicit edge does not
            // count.
            new_edge = class
                .parent_class
                .iter()
                .chain(class.interfaces.iter())
                .any(|parent| {
                    !parent.eq_ignore_ascii_case("Stringable")
                        && headers.as_ref().is_none_or(|h| !h.has_edge(parent, &child))
                });
        }
        if !new_names.is_empty() {
            self.parsed_method_names.write().extend(new_names);
        }
        if new_edge {
            self.note_subtype_change();
        }
    }

    /// The cache, emptied first if the subtype generation moved on since
    /// it was filled.
    fn subtype_cache(&self) -> parking_lot::MutexGuard<'_, SubtypeCache> {
        let generation = self.subtype_generation.load(Ordering::Acquire);
        let mut cache = self.subtype_cache.lock();
        if cache.generation != generation {
            *cache = SubtypeCache {
                generation,
                ..SubtypeCache::default()
            };
        }
        cache
    }
}

impl Backend {
    /// Whether some class may declare a method named `name`: in code, by
    /// an `@method` tag, or as an Eloquent scope.  `false` means no class
    /// the class index or the stubs know does, so none of a class's
    /// subtypes can.
    pub(crate) fn may_declare_method(&self, name: &str) -> bool {
        let hash = method_name_hash(name);
        self.header_subtypes().has_method(hash)
            || self.symbols.parsed_method_names.read().contains(&hash)
    }

    /// The nearest subtype of `owner_fqn` with the member `query` asks
    /// for (its name, and whether the access is static and a call), the
    /// first in FQN order among those equally near.  Each subtype is
    /// loaded with `class_loader` and fully resolved by `resolve`.
    pub(crate) fn subtype_with_member(
        &self,
        owner_fqn: &str,
        query: (&str, bool, bool),
        class_loader: &ResolvedClassLoader<'_>,
        resolve: impl Fn(&Arc<ClassInfo>) -> Arc<ClassInfo>,
    ) -> Option<String> {
        let (member, is_static, is_method_call) = query;
        let entry = Arc::clone(
            self.symbols
                .subtype_cache()
                .members
                .entry(fold(owner_fqn).into_owned())
                .or_default(),
        );
        // A change while this runs retires the entry along with the rest
        // of the cache, so what it loaded is never served after it.
        let settled = |members: &SubtypeMembers| {
            let found = members.find(member, is_static, is_method_call);
            (found.is_some() || members.loaded == members.subtypes.len())
                .then(|| found.map(str::to_string))
        };
        {
            let mut members = entry.members.lock();
            if members.loaded == 0 && members.subtypes.is_empty() {
                members.subtypes = self.all_subtypes(owner_fqn);
            }
            if let Some(answer) = settled(&members) {
                return answer;
            }
        }
        // One thread extends the list at a time.  A lookup the subtypes
        // loaded so far answer never waits for it.
        let _loading = entry.loading.lock();
        loop {
            let (index, fqn) = {
                let members = entry.members.lock();
                if let Some(answer) = settled(&members) {
                    return answer;
                }
                (members.loaded, members.subtypes[members.loaded].clone())
            };
            let class = class_loader(Fqn::new(&fqn)).map(|class| resolve(&class));
            let mut members = entry.members.lock();
            if let Some(class) = class {
                members.add(index, &class);
            }
            members.loaded += 1;
        }
    }

    /// Every class and interface below `target_fqn`, nearest first.
    /// Classes at the same distance are in FQN order, so the list does not
    /// depend on the order anything was parsed in.
    pub(crate) fn all_subtypes(&self, target_fqn: &str) -> Arc<[String]> {
        self.read_aliases_for_subtypes();
        let cell = Arc::clone(
            self.symbols
                .subtype_cache()
                .subtypes
                .entry(fold(target_fqn).into_owned())
                .or_default(),
        );
        Arc::clone(cell.get_or_init(|| self.walk_subtypes(target_fqn).into()))
    }

    /// Read the aliases a walk has to follow, once per state of the
    /// inheritance graph.
    fn read_aliases_for_subtypes(&self) {
        if self.symbols.subtype_cache().aliases_read {
            return;
        }
        // The headers name the parents of the classes nothing has parsed.
        self.header_subtypes();
        let generation = self.symbols.subtype_generation.load(Ordering::Acquire);
        self.read_extended_aliases();
        let mut cache = self.symbols.subtype_cache();
        // Reading an alias moves the generation on, and the next walk finds
        // nothing left to read.
        if cache.generation == generation {
            cache.aliases_read = true;
        }
    }

    /// The classes and interfaces whose `extends` or `implements` clause
    /// names `target_fqn`, in FQN order.
    pub(crate) fn direct_subtypes(&self, target_fqn: &str) -> Vec<String> {
        self.read_aliases_for_subtypes();
        let headers = self.header_subtypes();
        let mut seen: HashSet<String> = HashSet::new();
        seen.insert(fold(target_fqn).into_owned());
        self.next_subtype_level(&headers, &[target_fqn.to_string()], &mut seen)
    }

    fn walk_subtypes(&self, target_fqn: &str) -> Vec<String> {
        let headers = self.header_subtypes();
        let mut seen: HashSet<String> = HashSet::new();
        seen.insert(fold(target_fqn).into_owned());
        let mut result: Vec<String> = Vec::new();
        let mut level: Vec<String> = vec![target_fqn.to_string()];
        while !level.is_empty() {
            let next = self.next_subtype_level(&headers, &level, &mut seen);
            result.extend(next.iter().cloned());
            level = next;
        }
        result
    }

    /// The children of the classes in `level` not in `seen` yet, in FQN
    /// order, each added to `seen`.
    fn next_subtype_level(
        &self,
        headers: &HeaderSubtypes,
        level: &[String],
        seen: &mut HashSet<String>,
    ) -> Vec<String> {
        // Every name a class can extend one of `level` by.
        let parents: Vec<String> = level
            .iter()
            .flat_map(|parent| std::iter::once(parent.clone()).chain(self.known_aliases_of(parent)))
            .collect();
        let mut found: Vec<String> = Vec::new();
        {
            let gti = self.symbols.gti_index.read();
            for parent in &parents {
                found.extend(gti.get(parent.as_str()).into_iter().flatten().cloned());
            }
        }
        {
            // A parsed class's edges are the ones `gti_index` holds: its
            // header may predate an edit.
            let parsed = self.symbols.fqn_class_index.read();
            for parent in &parents {
                found.extend(
                    headers
                        .children(parent)
                        .filter(|child| parsed.get(child).is_none())
                        .map(str::to_string),
                );
            }
        }
        let mut next: Vec<String> = Vec::new();
        for child in found {
            if seen.insert(fold(&child).into_owned()) {
                next.push(child);
            }
        }
        next.sort_unstable();
        next
    }

    /// Build the header edges now, so the first diagnostic that needs them
    /// does not wait for them.
    pub(crate) fn warm_header_subtypes(&self) {
        self.header_subtypes();
    }

    /// The header edges, read on first use.
    fn header_subtypes(&self) -> Arc<HeaderSubtypes> {
        self.symbols
            .header_subtypes
            .get_or_build(|| self.scan_header_subtypes())
    }

    /// The headers of every file the class index names and of every
    /// embedded stub.  Takes what the discovery scans gathered since the
    /// last build, and reads only the files they did not.
    fn scan_header_subtypes(&self) -> HeaderSubtypes {
        // Taken before the class index is read: a file is gathered after its
        // classes join the index, so each one taken here is named below.
        let discovered = std::mem::take(&mut *self.symbols.discovered_headers.lock());
        let paths: Vec<PathBuf> = {
            let uris = self.symbols.fqn_uri_index.read();
            let mut paths: Vec<PathBuf> = uris
                .values()
                .filter_map(|uri| crate::util::uri_to_path(uri))
                .collect();
            // Only to drop the repeats, so the paths are compared as text and
            // not component by component.
            paths.sort_unstable_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
            paths.dedup_by(|a, b| a.as_os_str() == b.as_os_str());
            paths
        };
        let (gathered, to_read) = discovered.split(paths);
        let file_blocks: Vec<&[PathBuf]> = to_read.chunks(HEADER_SCAN_BLOCK_FILES).collect();
        let mut blocks: Vec<HeaderBlock> =
            crate::parallel::map_in_blocks("header_subtypes", &file_blocks, 1, |files| {
                let mut block = HeaderBlock::default();
                for path in *files {
                    if let Ok(content) = crate::classmap_scanner::read_for_scan(path) {
                        block.record_file(&crate::classmap_scanner::find_class_headers(&content));
                    }
                }
                Some(block.finish())
            });
        blocks.push(gathered);

        // `stub_index` maps every stub class to the whole stub file that
        // declares it, so each file is read once.  An embedded file's
        // headers were read at build time, which keeps its source from
        // being paged in.
        let sources: Vec<&'static str> = {
            let stubs = self.stub_index.read();
            let mut seen: HashSet<*const u8> = HashSet::new();
            stubs
                .iter()
                .map(|(_, source)| *source)
                .filter(|source| seen.insert(source.as_ptr()))
                .collect()
        };
        let mut stub_block = HeaderBlock::default();
        for source in sources {
            match crate::stubs::embedded_stub_headers(source) {
                Some(file) => stub_block.record_stub_file(file),
                None => stub_block.record_file(&crate::classmap_scanner::find_class_headers(
                    source.as_bytes(),
                )),
            }
        }
        blocks.push(stub_block);
        HeaderSubtypes::from_blocks(&blocks)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::test_fixtures::write_file;

    fn block(source: &str) -> HeaderBlock {
        let mut block = HeaderBlock::default();
        block.record_file(&crate::classmap_scanner::find_class_headers(
            source.as_bytes(),
        ));
        block.finish()
    }

    #[test]
    fn blocks_merge_into_one_table() {
        let headers = HeaderSubtypes::from_blocks(&[
            block(
                "<?php namespace App; class Zebra extends Animal implements Named { function run() {} }",
            ),
            HeaderBlock::default(),
            block(
                "<?php namespace App; class Ant extends ANIMAL { function Run() {} function dig() {} }
                 class Animals extends AnimalsBase {}",
            ),
            // The same declaration again, as a second copy of a file has.
            block("<?php namespace App; class Ant extends Animal {}"),
        ]);

        let children = |parent: &str| headers.children(parent).collect::<Vec<_>>();
        assert_eq!(children("App\\Animal"), ["App\\Ant", "App\\Zebra"]);
        assert_eq!(children("app\\animal"), ["App\\Ant", "App\\Zebra"]);
        assert_eq!(children("App\\Named"), ["App\\Zebra"]);
        assert_eq!(children("App\\AnimalsBase"), ["App\\Animals"]);
        assert!(children("App\\Anima").is_empty());
        assert!(children("Zoo").is_empty());

        assert!(headers.has_edge("App\\Animal", "app\\ant"));
        assert!(!headers.has_edge("App\\Named", "App\\Ant"));
        assert!(headers.has_method(method_name_hash("RUN")));
        assert!(headers.has_method(method_name_hash("dig")));
        assert!(!headers.has_method(method_name_hash("fly")));
        assert_eq!(headers.methods.len(), 2);
    }

    /// Each class's parents, as the files below declare them.
    const EDGES: [(&str, &str); 6] = [
        ("Acme\\Shapes\\Shape", "App\\Circle"),
        ("App\\Round", "App\\Circle"),
        ("Acme\\Shapes\\Shape", "App\\Legacy\\Square"),
        ("Acme\\Shapes\\Shape", "Polygon"),
        ("Acme\\Shapes\\Shape", "Triangle"),
        ("Acme\\Shapes\\Shape", "Acme\\Shapes\\Oval"),
    ];

    /// A Composer project with a class reaching the class index through
    /// each source discovery reads: an installed package, the project's
    /// PSR-4 and classmap directories, Composer's classmap and an autoload
    /// file.  The package also declares a copy of `App\Circle` with another
    /// parent, which the project's own declaration wins.  Returns the class
    /// files.
    fn write_project(root: &Path) -> Vec<PathBuf> {
        write_file(
            &root.join("composer.json"),
            r#"{
                "require": { "acme/shapes": "*" },
                "autoload": { "psr-4": { "App\\": "src/" }, "classmap": ["./shapes/"] }
            }"#,
        );
        write_file(
            &root.join("vendor/composer/installed.json"),
            r#"{ "packages": [ {
                "name": "acme/shapes",
                "install-path": "../acme/shapes",
                "autoload": { "psr-4": { "Acme\\Shapes\\": "src/" } }
            } ] }"#,
        );
        let composer_map = |entry: &str| {
            format!(
                "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    {entry},\n);\n"
            )
        };
        write_file(
            &root.join("vendor/composer/autoload_classmap.php"),
            &composer_map("'App\\\\Legacy\\\\Square' => $baseDir . '/lib/Square.php'"),
        );
        write_file(
            &root.join("vendor/composer/autoload_files.php"),
            &composer_map("'0a1b2c' => $baseDir . '/helpers.php'"),
        );
        [
            (
                "vendor/acme/shapes/src/Shape.php",
                "<?php\nnamespace Acme\\Shapes;\nabstract class Shape {\n    abstract public function area(): float;\n}\n",
            ),
            (
                "vendor/acme/shapes/src/Circle.php",
                "<?php\nnamespace App;\nclass Circle extends \\Acme\\Shapes\\Oval {\n    public function ovalOnly(): void {}\n}\n",
            ),
            (
                "vendor/acme/shapes/src/Oval.php",
                "<?php\nnamespace Acme\\Shapes;\nabstract class Oval extends Shape {}\n",
            ),
            (
                "shapes/Triangle.php",
                "<?php\nclass Triangle extends Acme\\Shapes\\Shape {\n    public function area(): float { return 0.5; }\n}\n",
            ),
            (
                "src/Round.php",
                "<?php\nnamespace App;\ninterface Round {\n    public function radius(): float;\n}\n",
            ),
            (
                "src/Circle.php",
                "<?php\nnamespace App;\nuse Acme\\Shapes\\Shape;\nclass Circle extends Shape implements Round {\n    public function area(): float { return 3.14; }\n    public function radius(): float { return 1.0; }\n}\n",
            ),
            (
                "lib/Square.php",
                "<?php\nnamespace App\\Legacy;\nclass Square extends \\Acme\\Shapes\\Shape {\n    public function area(): float { return 1.0; }\n}\nclass_alias(Square::class, 'LegacySquare');\n",
            ),
            (
                "helpers.php",
                "<?php\nfunction polygon(): Polygon { return new Polygon(); }\nclass Polygon extends Acme\\Shapes\\Shape {\n    public function area(): float { return 2.0; }\n    public function polygonCorners(): int { return 3; }\n}\n",
            ),
        ]
        .into_iter()
        .map(|(relative, source)| {
            let path = root.join(relative);
            write_file(&path, source);
            path
        })
        .collect()
    }

    /// A backend that discovered the project at `root` with the indexing
    /// `strategy` given.
    async fn discover(root: &Path, strategy: &str) -> Backend {
        let backend = Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
        let config = format!("[indexing]\nstrategy = \"{strategy}\"\n");
        backend.set_config(toml::from_str(&config).unwrap());
        let package = crate::composer::read_composer_package(root);
        backend
            .discover_workspace_symbols(root, Default::default(), package, None)
            .await;
        backend
    }

    /// Whichever pipeline discovered the classes, the edges built from what
    /// it read are the ones the files give when read again, and a build
    /// after the edges are cleared reads the files.
    #[tokio::test]
    async fn the_edges_discovery_read_are_the_edges_the_files_give() {
        for strategy in ["full", "self", "composer"] {
            let dir = tempfile::tempdir().unwrap();
            // The index stores canonical paths, and on Windows the temp dir
            // can come back as an 8.3 short name that spells them differently.
            let root = dunce::canonicalize(dir.path()).unwrap();
            write_project(&root);
            let backend = discover(&root, strategy).await;

            backend.warm_header_subtypes();
            let built = backend.symbols.header_subtypes.get().unwrap();
            let from_disk = backend.scan_header_subtypes();
            assert!(*built == from_disk, "{strategy}: not the edges on disk");
            for (parent, child) in EDGES {
                assert!(built.has_edge(parent, child), "{strategy}: {child}");
            }
            assert!(!built.has_edge("Acme\\Shapes\\Oval", "App\\Circle"));
            assert!(!built.has_method(method_name_hash("ovalOnly")));

            backend.symbols.clear_header_subtypes();
            assert!(backend.symbols.header_subtypes.get().is_none());
            assert!(
                *backend.header_subtypes() == from_disk,
                "{strategy}: rebuilt"
            );
        }
    }

    /// The first build takes the headers discovery read instead of opening
    /// the class files again: emptied once discovery is done, they still
    /// give their edges, until the edges are cleared and the files read.
    #[tokio::test]
    async fn the_first_build_does_not_read_the_class_files_again() {
        for strategy in ["full", "self", "composer"] {
            let dir = tempfile::tempdir().unwrap();
            let root = dunce::canonicalize(dir.path()).unwrap();
            let files = write_project(&root);
            let backend = discover(&root, strategy).await;
            for file in &files {
                std::fs::write(file, "<?php\n").unwrap();
            }

            backend.warm_header_subtypes();
            let built = backend.symbols.header_subtypes.get().unwrap();
            for (parent, child) in EDGES {
                assert!(built.has_edge(parent, child), "{strategy}: {child}");
            }
            assert!(built.has_method(method_name_hash("polygonCorners")));

            backend.symbols.clear_header_subtypes();
            let read_again = backend.header_subtypes();
            for (parent, child) in EDGES {
                assert!(!read_again.has_edge(parent, child), "{strategy}: {child}");
            }
            assert!(!read_again.has_method(method_name_hash("polygonCorners")));
        }
    }

    /// Nor does the first build open the class files outside the project:
    /// those of another workspace folder, which `full` walks with the
    /// project and `composer` on its own, and those under a stub path.
    #[tokio::test]
    async fn the_first_build_does_not_read_files_outside_the_project_again() {
        for strategy in ["full", "composer"] {
            let dir = tempfile::tempdir().unwrap();
            let base = dunce::canonicalize(dir.path()).unwrap();
            let (folder, stubs) = (base.join("folder"), base.join("stubs"));
            let files = [folder.join("Cone.php"), stubs.join("Disc.php")];
            write_file(&files[0], "<?php\nclass Cone extends Solid {}\n");
            write_file(&files[1], "<?php\nclass Disc extends Solid {}\n");
            let root = base.join("app");
            write_file(&root.join("composer.json"), "{}");

            let backend = discover(&root, strategy).await;
            *backend.workspace.workspace_folders.write() = vec![folder];
            backend.workspace.client_stubs.write().path = Some(stubs);
            backend.rediscover_workspace().await;
            for file in &files {
                std::fs::write(file, "<?php\n").unwrap();
            }

            let built = backend.header_subtypes();
            let solids: Vec<&str> = built.children("Solid").collect();
            assert_eq!(solids, ["Cone", "Disc"], "{strategy}");
        }
    }

    /// A class file no discovery scan read, such as one the `none` strategy
    /// takes from Composer's classmap, is read for its edges.
    #[tokio::test]
    async fn a_class_file_no_scan_read_is_read_for_its_edges() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write_project(&root);
        let backend = discover(&root, "none").await;
        let square = root.join("lib/Square.php");
        let gathered = std::mem::take(&mut *backend.symbols.discovered_headers.lock());
        let (_, unread) = gathered.split(vec![square.clone()]);
        assert_eq!(unread, [square]);

        let built = backend.header_subtypes();
        assert!(built.has_edge("Acme\\Shapes\\Shape", "App\\Legacy\\Square"));
        assert!(*built == backend.scan_header_subtypes());
    }

    /// Classes a scan adds after the edges were built, as when a settings
    /// change admits another directory, are in the edges built next.
    #[tokio::test]
    async fn a_later_scan_adds_its_edges() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write_project(&root);
        let backend = discover(&root, "composer").await;
        assert!(
            !backend
                .header_subtypes()
                .has_edge("Acme\\Shapes\\Shape", "Extra\\Star")
        );

        write_file(
            &root.join("extra/Star.php"),
            "<?php\nnamespace Extra;\nclass Star extends \\Acme\\Shapes\\Shape {}\n",
        );
        backend.set_config(
            toml::from_str("[indexing]\nstrategy = \"composer\"\ninclude = [\"extra\"]\n").unwrap(),
        );
        backend.rediscover_workspace().await;

        let built = backend.header_subtypes();
        assert!(built.has_edge("Acme\\Shapes\\Shape", "Extra\\Star"));
        for (parent, child) in EDGES {
            assert!(built.has_edge(parent, child), "{child}");
        }
    }

    /// So are the classes of the project's own classmap directory, once a
    /// settings change stops excluding it.
    #[tokio::test]
    async fn a_classmap_directory_no_longer_excluded_adds_its_edges() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write_project(&root);
        let backend = discover(&root, "composer").await;
        let exclude = |patterns: &str| {
            let previous = backend.discovery_inputs();
            let config = format!("[indexing]\nstrategy = \"composer\"\nexclude = [{patterns}]\n");
            backend.set_config(toml::from_str(&config).unwrap());
            backend.reconcile_index_for_input_change(&previous);
        };
        let lists_triangle = || {
            let subtypes = backend.all_subtypes("Acme\\Shapes\\Shape");
            subtypes.iter().any(|fqn| fqn == "Triangle")
        };

        exclude("\"/shapes\"");
        assert!(!lists_triangle());
        exclude("");
        backend.rediscover_workspace().await;
        assert!(lists_triangle());
    }

    /// A class both a PSR-4 and a classmap directory declare resolves to the
    /// PSR-4 file, and to the other one once that is deleted.
    #[tokio::test]
    async fn a_classmap_directory_copy_takes_over_from_a_deleted_file() {
        use tower_lsp_server::gen_lsp_types::FileChangeType;

        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write_project(&root);
        let copy = root.join("shapes/Round.php");
        write_file(&copy, "<?php\nnamespace App;\ninterface Round {}\n");
        let backend = discover(&root, "composer").await;
        let declared_in = || {
            let uris = backend.symbols.fqn_uri_index.read();
            uris.get("App\\Round")
                .and_then(|uri| crate::util::uri_to_path(uri))
        };
        let winner = root.join("src/Round.php");
        assert_eq!(declared_in().as_ref(), Some(&winner));

        std::fs::remove_file(&winner).unwrap();
        let uri = crate::util::path_to_uri(&winner);
        backend.reindex_files_batch(&[(uri, winner, FileChangeType::Deleted)]);
        assert_eq!(declared_in(), Some(copy));
    }

    /// A file that changes between discovery and the first build is read
    /// again, and one that is deleted leaves no edge.
    #[tokio::test]
    async fn a_file_changed_before_the_first_build_is_read_again() {
        use tower_lsp_server::gen_lsp_types::FileChangeType;

        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write_project(&root);
        let backend = discover(&root, "full").await;

        let circle = root.join("src/Circle.php");
        write_file(
            &circle,
            "<?php\nnamespace App;\nclass Circle extends \\Acme\\Shapes\\Ring {}\n",
        );
        let square = root.join("lib/Square.php");
        std::fs::remove_file(&square).unwrap();
        let change = |path: &Path, kind| (crate::util::path_to_uri(path), path.to_path_buf(), kind);
        backend.reindex_files_batch(&[
            change(&circle, FileChangeType::Changed),
            change(&square, FileChangeType::Deleted),
        ]);

        let built = backend.header_subtypes();
        assert!(built.has_edge("Acme\\Shapes\\Shape", "Polygon"));
        assert!(!built.has_edge("Acme\\Shapes\\Shape", "App\\Legacy\\Square"));
    }

    /// What a rescan replaces is gathered from the rescan, and the edges a
    /// purged file gave go with it.
    #[test]
    fn a_replaced_tree_leaves_none_of_its_old_edges() {
        let backend = Backend::new_test();
        let tree = std::env::temp_dir().join("phpantom-replaced-tree");
        let scan = |file: &str, source: &str| {
            let path = tree.join(file);
            let (scan, headers) =
                crate::classmap_scanner::find_symbols_and_headers(source.as_bytes());
            let mut found = crate::classmap_scanner::WorkspaceScanResult::from_file(scan, &path);
            found.headers.extend(headers.map(|headers| (path, headers)));
            found
        };
        backend
            .symbols
            .merge_scan(scan("Kept.php", "<?php class Kept extends OldBase {}"));
        backend
            .symbols
            .merge_scan(scan("Gone.php", "<?php class Gone extends OldBase {}"));
        backend.symbols.replace_tree(
            std::slice::from_ref(&tree),
            scan("Kept.php", "<?php class Kept extends NewBase {}"),
        );

        let built = backend.header_subtypes();
        assert_eq!(built.children("NewBase").collect::<Vec<_>>(), ["Kept"]);
        assert_eq!(built.children("OldBase").count(), 0);
    }
}

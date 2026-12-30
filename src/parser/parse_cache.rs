//! The thread-local parse cache.
//!
//! During a single pass (an LSP request, or diagnostics over one file) the
//! file content is immutable and `with_parsed_program` may be called dozens
//! of times for the same content string (once per unique variable subject,
//! plus secondary helpers).  Each call would otherwise allocate a fresh
//! `LocalArena` and re-parse the entire file from scratch.
//!
//! The cache below eliminates that redundancy.  [`with_parse_cache`] stores
//! only the content (no parsing).  The first [`with_parsed_program`] call
//! whose content matches then lazily parses the file and keeps the arena
//! and the resulting `Program`.  Subsequent calls reuse the cached AST.
//!
//! A pass also reads other files: inferring the return type of a method
//! declared elsewhere walks that method's body, and every resolution inside
//! the walk parses the declaring file.  A nested [`with_parse_cache`] for a
//! different file therefore registers it alongside the pass's own file, so
//! all of those parses share one AST until the pass ends.  Only the few
//! most recently used are kept, which bounds what a pass that reaches into
//! many files holds at once.
//!
//! The cache is activated by the outermost [`with_parse_cache`], which sets
//! it up at the start of a block and tears it down (via `Drop`) when the
//! block finishes.  Outside that scope `with_parsed_program` parses every
//! time.
//!
//! ## Safety
//!
//! The `Program<'arena>` borrows from the `LocalArena` and the content
//! string, both owned by the same [`CachedFile`].  The raw pointer is
//! reconstituted to a reference only through a `&CachedFile`, and a caller
//! holds an `Rc` to the file for as long as it uses the program, so neither
//! eviction nor the guard clearing the cache can free them underneath it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use mago_syntax::cst::Program;

use super::method_bodies::MethodBodies;
use crate::diagnostics::existence_guards::{ExistenceGuards, collect_existence_guards};
use crate::diagnostics::use_statements::{UseStatementScan, scan_use_statements};

/// How many files besides the pass's own one the cache keeps parsed.
const MAX_CACHED_OTHER_FILES: usize = 4;

/// A parse that owns everything its `Program` borrows: the text and the
/// arena the nodes live in.
///
/// Shared between passes and threads: `didChange` parses the buffer to
/// rebuild the index on one thread, and the diagnostic pass and every
/// request against that text read the same parse on others, until the next
/// edit replaces it.  A file whose last statement is still unfinished is
/// parsed more than once (see
/// [`parse_program`](super::recovery::parse_program)), so a parse of it is
/// worth keeping.
pub(crate) struct ParsedFile {
    content: Arc<String>,
    /// Owns the nodes `program` points at; never read directly.
    _arena: mago_allocator::LocalArena,
    /// The `Program` allocated in `_arena`, borrowing it and `content`.
    program: *const (),
}

// SAFETY: the raw pointer is the only thing keeping the auto traits from
// applying.  It points into `_arena`, which is `Send` and moves with it,
// and the `Program` it names is `Send` and `Sync` and borrows only that
// arena and `content`, which moves along too.  A shared `ParsedFile` only
// reads the program; the arena is reached through nothing but its drop,
// which takes the file by value.
unsafe impl Send for ParsedFile {}
unsafe impl Sync for ParsedFile {}

impl ParsedFile {
    /// Parse `content` with `parse`, which receives a fresh arena and the
    /// text to read.
    pub(crate) fn new(
        content: Arc<String>,
        parse: impl for<'a> FnOnce(&'a mago_allocator::LocalArena, &'a str) -> &'a Program<'a>,
    ) -> Self {
        let arena = mago_allocator::LocalArena::new();
        let program: *const () = (parse(&arena, &content) as *const Program<'_>).cast();
        // The arena's chunks and the `String`'s buffer are heap-allocated
        // and do not move when the arena and the `Arc` do, so the pointer
        // outlives these moves.
        Self {
            content,
            _arena: arena,
            program,
        }
    }

    pub(crate) fn content(&self) -> &Arc<String> {
        &self.content
    }

    pub(crate) fn program(&self) -> &Program<'_> {
        // SAFETY: the pointer came from a `&Program` that borrows only the
        // arena and the text, both owned by `self`.
        unsafe { &*self.program.cast::<Program<'_>>() }
    }
}

/// One file's content and, once something has asked for it, its AST.
struct CachedFile {
    content: Arc<String>,
    /// The parse of `content`.  Unset until the first parse of this file.
    parsed: std::cell::OnceCell<Arc<ParsedFile>>,
    /// The file's `namespace` declarations, scanned on first use.
    namespaces: std::cell::OnceCell<crate::text_scan::NamespaceDecls>,
    /// The file's first-class callable assignments, collected on first use.
    fcc_assignments: std::cell::OnceCell<crate::signature_help::FccAssignments>,
    /// The template parameters and type aliases the file's docblocks
    /// declare, with their scopes, collected on first use.
    docblock_type_names: std::cell::OnceCell<crate::names::DocblockTypeNames>,
    /// The file's comments, collected from its trivia on first use.
    comments: std::cell::OnceCell<Vec<CommentSpan>>,
    /// The file's `use` statements, scanned on first use.
    use_statements: std::cell::OnceCell<Rc<[UseStatementScan]>>,
    /// The existence checks the file makes, collected on first use.
    existence_guards: std::cell::OnceCell<Rc<ExistenceGuards>>,
    /// Whether the file may hold a `global` statement, scanned on first use.
    global_statement: std::cell::OnceCell<bool>,
    /// Where each line of the file starts, found on first use.
    line_starts: std::cell::OnceCell<Vec<usize>>,
    /// The bodies of the file's methods, collected on first use.
    method_bodies: std::cell::OnceCell<MethodBodies>,
    /// Address and length of each borrowed copy of `content` a live
    /// [`ParseCacheGuard`] registered this file from.
    ///
    /// [`with_parse_cache`] copies borrowed text into the cache, so the
    /// caller's own `&str`, which is what every later lookup passes, never
    /// shares an address with `content`.  Without these, each lookup would
    /// compare the whole file byte by byte.  An entry lives only as long as
    /// the guard that added it, whose lifetime keeps the borrowed text
    /// alive and unchanged, so an address match here is a content match.
    aliases: RefCell<Vec<(usize, usize)>>,
    /// How many live [`ParseCacheGuard`]s registered this file.  A pinned
    /// file is not evicted: its guard's caller is still reading it, and
    /// every lookup it makes would otherwise parse the file again.
    pins: std::cell::Cell<u32>,
}

impl CachedFile {
    fn new(content: Arc<String>) -> Rc<Self> {
        Rc::new(Self {
            content,
            parsed: std::cell::OnceCell::new(),
            namespaces: std::cell::OnceCell::new(),
            fcc_assignments: std::cell::OnceCell::new(),
            docblock_type_names: std::cell::OnceCell::new(),
            comments: std::cell::OnceCell::new(),
            use_statements: std::cell::OnceCell::new(),
            existence_guards: std::cell::OnceCell::new(),
            global_statement: std::cell::OnceCell::new(),
            line_starts: std::cell::OnceCell::new(),
            method_bodies: std::cell::OnceCell::new(),
            aliases: RefCell::new(Vec::new()),
            pins: std::cell::Cell::new(0),
        })
    }

    fn holds(&self, content: &str) -> bool {
        // The pointer comparison includes the length, so a prefix of the
        // cached text, which starts at the same address, is not mistaken
        // for the whole of it.
        std::ptr::eq(self.content.as_str(), content)
            || self.aliases.borrow().contains(&text_address(content))
            || self.content.as_str() == content
    }

    fn program(&self) -> &Program<'_> {
        self.parsed
            .get_or_init(|| {
                Arc::new(ParsedFile::new(
                    Arc::clone(&self.content),
                    super::recovery::parse_program,
                ))
            })
            .program()
    }
}

/// The files of the active pass: its own file first, then the other files
/// it registered, least recently used first.
struct ParseCache {
    files: Vec<Rc<CachedFile>>,
}

impl ParseCache {
    /// The cached file holding `content`.  A hit on another file also marks
    /// it as the most recently used, so eviction drops the file the pass has
    /// gone longest without reading rather than the one registered first.
    fn find(&mut self, content: &str) -> Option<Rc<CachedFile>> {
        let index = self.files.iter().position(|file| file.holds(content))?;
        if index == 0 {
            return Some(Rc::clone(&self.files[0]));
        }
        let file = self.files.remove(index);
        self.files.push(Rc::clone(&file));
        Some(file)
    }

    /// Make `content` available to the pass, evicting the oldest other
    /// file no guard pins when that leaves too many.
    fn register(&mut self, content: &str, to_arc: impl FnOnce() -> Arc<String>) -> Rc<CachedFile> {
        let file = match self.files.iter().position(|file| file.holds(content)) {
            Some(0) => return Rc::clone(&self.files[0]),
            Some(index) => self.files.remove(index),
            None => {
                if self.files.len() > MAX_CACHED_OTHER_FILES
                    && let Some(index) = self.files[1..].iter().position(|f| f.pins.get() == 0)
                {
                    self.files.remove(index + 1);
                }
                CachedFile::new(to_arc())
            }
        };
        self.files.push(Rc::clone(&file));
        file
    }

    fn evict(&mut self, file: &Rc<CachedFile>) {
        self.files.retain(|cached| !Rc::ptr_eq(cached, file));
    }
}

thread_local! {
    static PARSE_CACHE: RefCell<Option<ParseCache>> = const { RefCell::new(None) };
}

/// The active cache's file holding `content`, if any.
fn cached_file(content: &str) -> Option<Rc<CachedFile>> {
    PARSE_CACHE.with(|cell| cell.borrow_mut().as_mut()?.find(content))
}

/// RAII guard that clears the thread-local parse cache on drop.
///
/// Created by [`with_parse_cache`].  Must not be leaked (e.g. via
/// `std::mem::forget`) — doing so would leave the cache active past the
/// pass it belongs to.
pub(crate) struct ParseCacheGuard<'a> {
    /// `true` when this guard owns the cache and must clear it on drop.
    /// Nested guards have `owns_cache = false` and leave it untouched.
    owns_cache: bool,
    /// The file and the address of the borrowed text this guard added to
    /// its [`CachedFile::aliases`], withdrawn on drop.
    alias: Option<(std::rc::Weak<CachedFile>, (usize, usize))>,
    /// The text `alias` names, when the guard has to keep it alive itself.
    /// Dropped after the alias is withdrawn.
    _aliased_text: Option<Arc<String>>,
    /// The file a nested guard registered, pinned against eviction until
    /// the guard drops.
    pinned: Option<Rc<CachedFile>>,
    _content: std::marker::PhantomData<&'a str>,
}

impl ParseCacheGuard<'_> {
    /// Have lookups by `text`, the caller's own copy of what `file` holds,
    /// compare addresses rather than the whole text.
    fn alias_text(&mut self, file: &Rc<CachedFile>, text: Arc<String>) {
        if Arc::ptr_eq(&file.content, &text) {
            return;
        }
        let address = text_address(&text);
        file.aliases.borrow_mut().push(address);
        self.alias = Some((Rc::downgrade(file), address));
        self._aliased_text = Some(text);
    }
}

impl Drop for ParseCacheGuard<'_> {
    fn drop(&mut self) {
        if let Some(file) = self.pinned.take() {
            file.pins.set(file.pins.get() - 1);
        }
        if let Some((file, address)) = self.alias.take()
            && let Some(file) = file.upgrade()
        {
            let mut aliases = file.aliases.borrow_mut();
            if let Some(index) = aliases.iter().position(|a| *a == address) {
                aliases.swap_remove(index);
            }
        }
        if self.owns_cache {
            PARSE_CACHE.with(|cell| {
                *cell.borrow_mut() = None;
            });
        }
    }
}

/// Activate the thread-local parse cache for `content`.
///
/// While the returned [`ParseCacheGuard`] is alive, every call to
/// [`with_parsed_program`] whose `content` argument is byte-equal to
/// the cached content will reuse the already-parsed `Program` instead
/// of re-parsing.
///
/// Typical usage:
///
/// ```ignore
/// let _guard = with_parse_cache(content);
/// // … many calls to resolve_variable_types / resolve_variable_type / etc.
/// // All of them hit the cache instead of re-parsing.
/// // Guard is dropped here, clearing the cache.
/// ```
///
/// Called while a cache is already active, this adds `content` to it for
/// the rest of the outer pass and returns a guard that does nothing.
pub(crate) fn with_parse_cache(content: &str) -> ParseCacheGuard<'_> {
    let (mut guard, file) = install_parse_cache(content, || Arc::new(content.to_string()));
    let address = text_address(content);
    file.aliases.borrow_mut().push(address);
    guard.alias = Some((Rc::downgrade(&file), address));
    guard
}

/// [`with_parse_cache`] for a caller that already holds the content
/// behind an `Arc`, which the cache then shares instead of copying.
///
/// Every LSP request passes through here, so the copy would otherwise be
/// paid once per request whether or not anything goes on to parse.
pub(crate) fn with_parse_cache_arc(content: Arc<String>) -> ParseCacheGuard<'static> {
    let (mut guard, file) = install_parse_cache(&content, || Arc::clone(&content));
    guard.alias_text(&file, content);
    guard
}

/// [`with_parse_cache_arc`] for `text` already parsed as `parsed`, which
/// the pass then reads instead of parsing it again.
///
/// `text` is the caller's copy of the text `parsed` read, which the pass
/// looks it up by.  A pass already active that holds the same text keeps
/// its own copy and parse of it.
pub(crate) fn with_parsed_file_cache(
    parsed: Arc<ParsedFile>,
    text: Arc<String>,
) -> ParseCacheGuard<'static> {
    let content = Arc::clone(parsed.content());
    let (mut guard, file) = install_parse_cache(&content, || Arc::clone(&content));
    // The parse borrows its own copy of the text, so it can only live
    // beside that very allocation, not beside an equal copy the pass
    // registered earlier.
    if Arc::ptr_eq(&file.content, &content) {
        // An `Err` means the file was parsed already; this copy goes.
        let _ = file.parsed.set(parsed);
    }
    guard.alias_text(&file, text);
    guard
}

/// Where the text of the active pass's own file lies, which is what a walk
/// of that file reads whoever starts it.  It stays there until the pass
/// ends, unlike that of the other files the pass reads.
pub(crate) fn own_file_address() -> Option<(usize, usize)> {
    PARSE_CACHE.with(|cell| {
        let cache = cell.borrow();
        Some(text_address(&cache.as_ref()?.files.first()?.content))
    })
}

fn text_address(content: &str) -> (usize, usize) {
    (content.as_ptr() as usize, content.len())
}

fn install_parse_cache<'a>(
    content: &str,
    to_arc: impl FnOnce() -> Arc<String>,
) -> (ParseCacheGuard<'a>, Rc<CachedFile>) {
    PARSE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let (file, owns_cache) = match cache.as_mut() {
            Some(cache) => {
                let file = cache.register(content, to_arc);
                file.pins.set(file.pins.get() + 1);
                (file, false)
            }
            None => {
                // Store only the content.  The parse is deferred until the
                // first `with_parsed_program` call that asks for it.
                let file = CachedFile::new(to_arc());
                *cache = Some(ParseCache {
                    files: vec![Rc::clone(&file)],
                });
                (file, true)
            }
        };
        let guard = ParseCacheGuard {
            owns_cache,
            alias: None,
            _aliased_text: None,
            pinned: (!owns_cache).then(|| Rc::clone(&file)),
            _content: std::marker::PhantomData,
        };
        (guard, file)
    })
}

/// Parse `content` with the mago-syntax parser and pass the resulting
/// `Program` (plus the content string) to `f`.
///
/// A braced `namespace` block the parser would drop whole is kept (see
/// [`parse_program`](super::recovery::parse_program)).
///
/// Handles the boilerplate that every parse entry-point needs:
/// allocating a `LocalArena` arena, creating a `FileId`, calling
/// `parse_file_content`, and wrapping the whole thing in
/// `catch_unwind` so that a parser panic doesn't crash the LSP
/// server.  On panic the error is logged (using `method_name` for
/// context) and `T::default()` is returned.
///
/// When the thread-local parse cache is active (see
/// [`with_parse_cache`]) and holds `content`, the previously parsed
/// `Program` is reused — no allocation or parsing occurs.
pub(crate) fn with_parsed_program<T: Default>(
    content: &str,
    method_name: &str,
    f: impl FnOnce(&Program<'_>, &str) -> T,
) -> T {
    // ── Fast path: check the thread-local cache ─────────────────
    // The borrow ends before `f` runs, so `f` is free to register more
    // files or parse others through the cache.
    let cached = cached_file(content);

    if let Some(file) = cached {
        return with_cached_file(file, method_name, |file| {
            f(file.program(), file.content.as_str())
        });
    }

    // ── Slow path: parse from scratch ───────────────────────────
    let content_owned = content.to_string();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let arena = mago_allocator::LocalArena::new();
        let program = super::recovery::parse_program(&arena, &content_owned);
        f(program, &content_owned)
    }));

    match result {
        Ok(value) => value,
        Err(_) => {
            tracing::error!("PHPantom: parser panicked in {}", method_name);
            T::default()
        }
    }
}

/// Parse `content` into a [`ParsedFile`] the caller keeps, for text it
/// reads more than once outside the active cache.
///
/// A parser panic is logged (with `method_name`) and answered with `None`,
/// as [`with_parsed_program`] answers it with `T::default()`.
pub(crate) fn parse_to_owned(content: Arc<String>, method_name: &str) -> Option<ParsedFile> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ParsedFile::new(content, super::recovery::parse_program)
    }))
    .inspect_err(|_| tracing::error!("PHPantom: parser panicked in {}", method_name))
    .ok()
}

/// Run `f` on a file of the active cache.
///
/// `f` may parse the file lazily and then read the program, and either can
/// panic. Like a fresh parse, a panic is logged (with `method_name`) and
/// answered with `T::default()` instead of taking the LSP server down, and
/// the file is evicted so the next call re-parses it rather than reading a
/// half-built entry.
fn with_cached_file<T: Default>(
    file: Rc<CachedFile>,
    method_name: &str,
    f: impl FnOnce(&CachedFile) -> T,
) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&file))) {
        Ok(value) => value,
        Err(_) => {
            PARSE_CACHE.with(|cell| {
                if let Some(cache) = cell.borrow_mut().as_mut() {
                    cache.evict(&file);
                }
            });
            tracing::error!("PHPantom: parser panicked in {}", method_name);
            T::default()
        }
    }
}

/// The namespace in force at `offset` in `content`, or `None` for the
/// global namespace.
///
/// A file in the active parse cache answers from declarations scanned
/// once per pass, so a pass that asks at every access in a long file does
/// not rescan the text up to each one.  Other text falls back to
/// [`text_scan::namespace_at_offset`](crate::text_scan::namespace_at_offset).
pub(crate) fn namespace_at_offset(content: &str, offset: usize) -> Option<&str> {
    let cached = cached_file(content);
    match cached {
        Some(file) => file
            .namespaces
            .get_or_init(|| crate::text_scan::NamespaceDecls::scan(&file.content))
            .at(content, offset),
        None => crate::text_scan::namespace_at_offset(content, offset),
    }
}

/// The offset of the `namespace` keyword whose declaration is in force at
/// `offset` in `content`, which tells the file's blocks apart, or `None`
/// before the first one.  Answered the way [`namespace_at_offset`] is.
pub(crate) fn namespace_decl_at(content: &str, offset: usize) -> Option<usize> {
    let cached = cached_file(content);
    match cached {
        Some(file) => file
            .namespaces
            .get_or_init(|| crate::text_scan::NamespaceDecls::scan(&file.content))
            .decl_at(offset),
        None => crate::text_scan::namespace_decl_at(content, offset),
    }
}

/// Whether a docblock in `content` declares `name` as a template
/// parameter or a type alias on a declaration overlapping `region`.
///
/// A file in the active parse cache collects its declared names once per
/// pass, so a pass that checks every docblock name it cannot resolve does
/// not rescan the file for each.  Other text is searched for `name` first
/// and parsed for scopes only when some docblock declares it.
pub(crate) fn declares_docblock_type_name(content: &str, name: &str, region: (u32, u32)) -> bool {
    let cached = cached_file(content);
    match cached {
        Some(file) => file
            .docblock_type_names
            .get_or_init(|| crate::names::DocblockTypeNames::collect(&file.content))
            .declares(name, region),
        None => {
            crate::names::scan_declares_docblock_type_name(content, name)
                && crate::names::DocblockTypeNames::collect(content).declares(name, region)
        }
    }
}

/// Pass `content`'s first-class callable assignments (`$fn = target(...)`)
/// to `f`.
///
/// A file in the active parse cache collects them once per pass, so a pass
/// that asks at every call through a variable in a long file does not walk
/// the whole file at each one.  Other text is parsed and walked per call.
pub(crate) fn with_fcc_assignments<T: Default>(
    content: &str,
    f: impl FnOnce(&crate::signature_help::FccAssignments) -> T,
) -> T {
    let cached = cached_file(content);
    match cached {
        Some(file) => with_cached_file(file, "with_fcc_assignments", |file| {
            let assignments = file.fcc_assignments.get_or_init(|| {
                crate::signature_help::collect_fcc_assignments(
                    file.program().statements.as_slice(),
                    &file.content,
                )
            });
            f(assignments)
        }),
        None => with_parsed_program(content, "with_fcc_assignments", |program, content| {
            f(&crate::signature_help::collect_fcc_assignments(
                program.statements.as_slice(),
                content,
            ))
        }),
    }
}

/// The `use` statements of `content` (see [`scan_use_statements`]).
///
/// A file in the active parse cache is scanned once per pass, for every
/// collector that leaves its import lines alone.
pub(crate) fn use_statements(content: &str) -> Rc<[UseStatementScan]> {
    match cached_file(content) {
        Some(file) => Rc::clone(
            file.use_statements
                .get_or_init(|| scan_use_statements(&file.content).into()),
        ),
        None => scan_use_statements(content).into(),
    }
}

/// The existence checks `content` makes (see [`collect_existence_guards`]),
/// collected once per pass for a file in the active parse cache.
pub(crate) fn existence_guards(content: &str) -> Rc<ExistenceGuards> {
    match cached_file(content) {
        Some(file) => Rc::clone(
            file.existence_guards
                .get_or_init(|| Rc::new(collect_existence_guards(&file.content))),
        ),
        None => Rc::new(collect_existence_guards(content)),
    }
}

/// Whether `content` may hold a `global` statement, judged by its spelling:
/// the word, then a variable.  Prose in a comment can still pass for one,
/// but a mention of "the global size" does not.
///
/// Scanned once per pass for a file in the active parse cache.
pub(crate) fn may_import_globals(content: &str) -> bool {
    match cached_file(content) {
        Some(file) => *file
            .global_statement
            .get_or_init(|| scan_global_statement(&file.content)),
        None => scan_global_statement(content),
    }
}

fn scan_global_statement(content: &str) -> bool {
    const KEYWORD: &[u8] = b"global";
    let bytes = content.as_bytes();
    memchr::memmem::find_iter(bytes, KEYWORD).any(|at| {
        let rest = &bytes[at + KEYWORD.len()..];
        let next = rest.iter().position(|byte| !byte.is_ascii_whitespace());
        // A comment may sit between the keyword and the variable.
        next.is_some_and(|next| match rest[next] {
            b'$' => next > 0,
            b'/' | b'#' => true,
            _ => false,
        })
    })
}

/// The zero-based line `offset` is on in `content`.
///
/// A file in the active parse cache answers from line starts found once
/// per pass rather than counting the lines before `offset` every time.
pub(crate) fn line_at_offset(content: &str, offset: usize) -> usize {
    match cached_file(content) {
        Some(file) => {
            file.line_starts
                .get_or_init(|| crate::text_position::line_starts(&file.content))
                .partition_point(|&start| start <= offset)
                - 1
        }
        None => crate::text_position::offset_to_position(content, offset).line as usize,
    }
}

/// Whether `offset` is in the body of an instance method of `content` and
/// outside every closure written there, where `$this` can only be the
/// object the method was called on.
///
/// Only answered for a file in the active parse cache, where one walk of
/// a body serves every offset in it.  `false` otherwise.
pub(crate) fn in_method_outside_closures(content: &str, offset: u32) -> bool {
    cached_file(content).is_some_and(|file| {
        with_cached_file(file, "in_method_outside_closures", |file| {
            let program = file.program();
            file.method_bodies
                .get_or_init(|| MethodBodies::collect(program))
                .outside_closures(program, offset)
        })
    })
}

/// What kind of comment a [`CommentSpan`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommentKind {
    /// `// …` or `# …`.
    Line,
    /// `/* … */`.
    Block,
    /// `/** … */`.
    Doc,
}

/// One comment in a file, by byte range.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CommentSpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) kind: CommentKind,
}

fn collect_comments(program: &Program<'_>) -> Vec<CommentSpan> {
    use mago_syntax::cst::TriviaKind;
    program
        .trivia
        .iter()
        .filter_map(|trivia| {
            let kind = match trivia.kind {
                TriviaKind::WhiteSpace => return None,
                TriviaKind::SingleLineComment | TriviaKind::HashComment => CommentKind::Line,
                TriviaKind::MultiLineComment => CommentKind::Block,
                TriviaKind::DocBlockComment => CommentKind::Doc,
            };
            Some(CommentSpan {
                start: trivia.span.start.offset,
                end: trivia.span.end.offset,
                kind,
            })
        })
        .collect()
}

/// Pass `content`'s comments, in source order, to `f`.
///
/// A file in the active parse cache collects them once per pass, so the
/// forward walker can look up the docblock above every statement it visits
/// without scanning the text before it.  Other text is parsed per call.
pub(crate) fn with_comments<T: Default>(content: &str, f: impl FnOnce(&[CommentSpan]) -> T) -> T {
    let cached = cached_file(content);
    match cached {
        Some(file) => with_cached_file(file, "with_comments", |file| {
            f(file
                .comments
                .get_or_init(|| collect_comments(file.program()))
                .as_slice())
        }),
        None => with_parsed_program(content, "with_comments", |program, _| {
            f(&collect_comments(program))
        }),
    }
}

/// The docblock above the declaration starting at `node_start`, which may
/// be separated from it by anything but a statement or a block boundary
/// (modifiers, attributes, other comments).
///
/// Comments are lexed whether or not the code around them parses, so this
/// also answers in a file that is mid-edit.
pub(crate) fn preceding_docblock_text(content: &str, node_start: usize) -> Option<&str> {
    with_comments(content, |comments| {
        docblock_preceding(content, comments, node_start)
    })
}

/// [`preceding_docblock_text`] for each offset of `node_starts`, reading
/// the comments once.
#[cfg(feature = "magento")]
pub(crate) fn preceding_docblock_texts<'a>(
    content: &'a str,
    node_starts: &[usize],
) -> Vec<Option<&'a str>> {
    with_comments(content, |comments| {
        node_starts
            .iter()
            .map(|&start| docblock_preceding(content, comments, start))
            .collect()
    })
}

fn docblock_preceding<'a>(
    content: &'a str,
    comments: &[CommentSpan],
    node_start: usize,
) -> Option<&'a str> {
    let mut covered_from = node_start.min(content.len());
    let above = comments.partition_point(|c| c.end as usize <= covered_from);
    for comment in comments[..above].iter().rev() {
        let gap = content
            .get(comment.end as usize..covered_from)
            .unwrap_or("");
        if gap.contains([';', '{', '}']) {
            return None;
        }
        if comment.kind == CommentKind::Doc {
            return content.get(comment.start as usize..comment.end as usize);
        }
        covered_from = comment.start as usize;
    }
    None
}

#[cfg(test)]
mod with_parsed_program_tests {
    //! A panic in the parser or extraction closure must be caught on the
    //! thread-local-cache fast path too (not just the slow path), and the
    //! poisoned cache entry must be evicted so the next call re-parses.

    use super::{with_parse_cache, with_parsed_program};

    #[test]
    fn fast_path_lazy_parse_recovers_from_panic() {
        let content = "<?php class Foo {}";
        let _guard = with_parse_cache(content);

        // First matching call lazily parses, then the closure panics.
        // The fast path must catch it and return the default.
        let caught: bool =
            with_parsed_program(content, "test", |_program, _content| panic!("boom"));
        assert!(
            !caught,
            "fast-path panic should be caught and default returned"
        );

        // The poisoned entry was evicted, so a later call re-parses and
        // runs the closure normally.
        let ok: bool = with_parsed_program(content, "test", |_program, _content| true);
        assert!(ok, "after eviction the next call must re-parse and succeed");
    }

    #[test]
    fn fast_path_ready_cache_recovers_from_panic() {
        let content = "<?php class Bar {}";
        let _guard = with_parse_cache(content);

        // Prime the cache so the program is already parsed (ready state).
        let primed: bool = with_parsed_program(content, "test", |_program, _content| true);
        assert!(primed);

        // A panic on the ready fast path is also caught.
        let caught: bool =
            with_parsed_program(content, "test", |_program, _content| panic!("boom"));
        assert!(
            !caught,
            "ready-cache panic should be caught and default returned"
        );

        // And the entry is evicted so subsequent calls still work.
        let ok: bool = with_parsed_program(content, "test", |_program, _content| true);
        assert!(ok, "after eviction the next call must re-parse and succeed");
    }

    fn program_address(content: &str) -> usize {
        with_parsed_program(content, "test", |program, _| {
            std::ptr::from_ref(program) as usize
        })
    }

    /// A prefix of the pass's file starts at the same address as the file
    /// itself, but it is different text and has to be parsed as itself.
    #[test]
    fn a_prefix_of_the_cached_file_is_not_handed_the_whole_files_program() {
        let content = "<?php class Foo {}\nclass Bar {}\n";
        let _guard = with_parse_cache(content);
        let prefix = &content[.."<?php class Foo {}".len()];

        let whole = with_parsed_program(content, "test", |program, _| program.statements.len());
        let (statements, text) = with_parsed_program(prefix, "test", |program, text| {
            (program.statements.len(), text.len())
        });
        assert_eq!(text, prefix.len());
        assert!(statements < whole, "{statements} statements of {whole}");
    }

    #[test]
    fn a_handed_over_parse_is_read_instead_of_parsing_again() {
        let content = std::sync::Arc::new("<?php class Foo {}".to_string());
        let parsed = std::sync::Arc::new(super::ParsedFile::new(
            std::sync::Arc::clone(&content),
            crate::parser::recovery::parse_program,
        ));
        let handed_over = std::ptr::from_ref(parsed.program()) as usize;
        let _guard = super::with_parsed_file_cache(parsed, std::sync::Arc::clone(&content));
        assert_eq!(program_address(&content), handed_over);
    }

    /// A parse kept from an earlier pass read its own copy of the text.  A
    /// pass looking it up by another copy reads it too.
    #[test]
    fn a_handed_over_parse_is_read_through_another_copy_of_its_text() {
        let text = "<?php class Foo {}";
        let parsed = std::sync::Arc::new(super::ParsedFile::new(
            std::sync::Arc::new(text.to_string()),
            crate::parser::recovery::parse_program,
        ));
        let handed_over = std::ptr::from_ref(parsed.program()) as usize;
        let copy = std::sync::Arc::new(text.to_string());
        let _guard = super::with_parsed_file_cache(parsed, std::sync::Arc::clone(&copy));
        assert_eq!(program_address(&copy), handed_over);
    }

    /// A pass that already holds the text keeps its own parse: the handed
    /// over one borrows a different copy of the text.
    #[test]
    fn a_handed_over_parse_of_a_copy_is_dropped_for_the_passs_own() {
        let own = "<?php class Foo {}";
        let _guard = with_parse_cache(own);
        let own_program = program_address(own);
        let copy = std::sync::Arc::new(own.to_string());
        let parsed = std::sync::Arc::new(super::ParsedFile::new(
            std::sync::Arc::clone(&copy),
            crate::parser::recovery::parse_program,
        ));
        let _nested = super::with_parsed_file_cache(parsed, copy);
        assert_eq!(program_address(own), own_program);
    }

    #[test]
    fn nested_scope_shares_one_parse_of_another_file_for_the_pass() {
        let own = "<?php class Own {}";
        let other = "<?php class Other {}";
        let _guard = with_parse_cache(own);

        // Registered from inside a parse of the pass's own file, the way a
        // body inference reaches into a declaring file mid-walk.
        let first = with_parsed_program(own, "test", |_, _| {
            let _nested = super::with_parse_cache(other);
            program_address(other)
        });
        assert_ne!(first, 0);
        assert_eq!(
            program_address(other),
            first,
            "the other file stays parsed after the nested scope ends"
        );
    }

    #[test]
    fn other_files_are_evicted_oldest_first_but_never_the_own_file() {
        let own = "<?php class Own {}";
        let _guard = with_parse_cache(own);
        let own_program = program_address(own);

        let others: Vec<String> = (0..=super::MAX_CACHED_OTHER_FILES)
            .map(|i| format!("<?php class Other{i} {{}}"))
            .collect();
        for other in &others {
            let _nested = super::with_parse_cache(other);
        }

        assert_eq!(program_address(own), own_program);
        let cached = |content: &str| {
            super::PARSE_CACHE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .is_some_and(|cache| cache.files.iter().any(|file| file.holds(content)))
            })
        };
        assert!(!cached(&others[0]), "the oldest other file was evicted");
        assert!(others[1..].iter().all(|other| cached(other)));
    }

    #[test]
    fn reading_an_other_file_keeps_it_from_eviction() {
        let own = "<?php class Own {}";
        let _guard = with_parse_cache(own);

        let others: Vec<String> = (0..=super::MAX_CACHED_OTHER_FILES)
            .map(|i| format!("<?php class Other{i} {{}}"))
            .collect();
        let (last, first) = others.split_last().unwrap();
        for other in first {
            let _nested = super::with_parse_cache(other);
        }
        let first_program = program_address(&first[0]);
        let _nested = super::with_parse_cache(last);

        assert_eq!(
            program_address(&first[0]),
            first_program,
            "the file read most recently survives"
        );
        let evicted = super::PARSE_CACHE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|cache| !cache.files.iter().any(|file| file.holds(&first[1])))
        });
        assert!(evicted, "the least recently used file went instead");
    }

    #[test]
    fn a_file_whose_guard_is_live_is_not_evicted() {
        let own = "<?php class Own {}";
        let _guard = with_parse_cache(own);

        let reading = "<?php $f = strlen(...); $f('a');";
        let _reading = super::with_parse_cache(reading);
        let reading_program = program_address(reading);
        // Reading it loads more files than the cache keeps besides it.
        let others: Vec<String> = (0..=super::MAX_CACHED_OTHER_FILES + 1)
            .map(|i| format!("<?php class Other{i} {{}}"))
            .collect();
        for other in &others {
            let _nested = super::with_parse_cache(other);
        }

        assert_eq!(
            program_address(reading),
            reading_program,
            "the file being read keeps its parse"
        );
    }
}

#[cfg(test)]
mod global_statement_tests {
    use super::may_import_globals;

    #[test]
    fn only_a_global_statement_imports_globals() {
        for text in [
            "global $x;",
            "{global $x, $y;}",
            "global\n    $x;",
            "global /* db */ $x;",
        ] {
            assert!(may_import_globals(text), "{text}");
        }
        for text in [
            "// the global size",
            "$global = 1;",
            "$globals[$x]",
            "globals($x)",
            "global",
        ] {
            assert!(!may_import_globals(text), "{text}");
        }
    }
}

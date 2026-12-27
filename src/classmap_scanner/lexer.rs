//! The SIMD byte-lexer fast path shared by both scanners.
//!
//! [`find_classes`] (the PSR-4 scanner) and [`find_symbols`] (the
//! full-scan) are single-pass state machines that walk raw PHP source
//! bytes without building an AST.  This file is intentionally kept as
//! an isolated, self-contained unit: it owns the state machine (string
//! / comment / heredoc skipping, keyword-boundary detection, name
//! reading) and the `memchr`/`memmem`-backed helpers that give it its
//! performance. Do not fold this logic back into a general parser —
//! see the module-level docs on [`super`] for why these scanners
//! exist alongside the full AST parser.
//!
//! `build.rs` reads the class headers of the embedded stubs with it
//! (`#[path = …] mod lexer;`), so it must depend on nothing but `std` and
//! `memchr`.

use std::borrow::Cow;
use std::collections::HashSet;

use memchr::{memchr, memmem};

/// All symbols discovered in a single PHP file by [`find_symbols`].
///
/// Contains fully-qualified names for classes, standalone functions,
/// and constants (`define()` and top-level `const`).
#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    /// Fully-qualified class, interface, trait, and enum names.
    pub classes: Vec<String>,
    /// Fully-qualified standalone function names.
    pub functions: Vec<String>,
    /// Constant names from `define('NAME', ...)` and top-level `const NAME`.
    pub constants: Vec<String>,
    /// Fully-qualified names `class_alias()` calls outside every function
    /// and class body give a class.  Filled by [`find_symbols`], not by
    /// [`find_classes`].
    pub class_aliases: Vec<String>,
    /// The global variables the file documents, imports or assigns.
    /// Filled by [`find_symbols_and_global_tags`](super::find_symbols_and_global_tags),
    /// not by [`find_symbols`].
    pub globals: GlobalNames,
    /// Each class-like with the parents it names.  Filled by
    /// [`find_class_headers`], [`find_classes_and_headers`] and
    /// [`find_symbols_and_headers`] only.
    pub headers: Vec<ClassHeader>,
    /// The method names declared.  Filled with [`headers`](Self::headers).
    pub methods: Vec<String>,
}

/// The global variables a file names, each once and with its `$`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlobalNames {
    /// Documented with an `@global` tag.
    pub tagged: Vec<String>,
    /// Imported by a `global` statement.
    pub imported: Vec<String>,
    /// Possibly assigned as the global itself: outside every function and
    /// class body, or inside one after a `global` statement of the file
    /// names it.  Only a parse tells which body imports it.
    pub assigned: Vec<String>,
}

impl GlobalNames {
    pub fn is_empty(&self) -> bool {
        self.tagged.is_empty() && self.imported.is_empty() && self.assigned.is_empty()
    }
}

/// What [`find_class_headers`] reads from a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileHeaders {
    /// Each class-like the file declares, with the parents it names.
    pub classes: Vec<ClassHeader>,
    /// The names of the methods the file declares, in code or by an
    /// `@method` tag, and the names its Eloquent scopes are called by.
    pub methods: Vec<String>,
}

/// A class-like declaration and the classes and interfaces it `extends`
/// and `implements`, as fully-qualified names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassHeader {
    pub fqn: String,
    pub parents: Vec<String>,
}

/// The **full-scan**: a single-pass byte-level scanner that extracts
/// fully-qualified class, function, and constant names from PHP source
/// bytes.
///
/// This is the extended version of [`find_classes`] (the PSR-4 scanner)
/// that also recognises `function` declarations, `define()` calls, and
/// top-level `const` statements.  It is used for both non-Composer
/// projects (full workspace scan) and Composer autoload files
/// (`autoload_files.php` and their `require_once` chains).
pub fn find_symbols(content: &[u8]) -> ScanResult {
    // Quick rejection — if the file has none of the relevant keywords
    // we can bail immediately.
    if !has_any_keyword(content) {
        return ScanResult::default();
    }
    let mut result = ScanResult::default();
    scan::<true, false, false>(content, &mut result);
    result
}

/// [`find_symbols`], also reading the global variables `global`
/// statements import and the ones the file may assign as the global itself
/// into [`ScanResult::globals`](super::ScanResult::globals).
///
/// A file of top-level code alone (`$CFG = new stdClass();`) declares
/// nothing [`find_symbols`] looks for, so it is not rejected for that.
pub(super) fn find_symbols_and_globals(content: &[u8]) -> ScanResult {
    if !has_any_keyword(content) && memchr(b'$', content).is_none() {
        return ScanResult::default();
    }
    let mut result = ScanResult::default();
    scan::<true, false, true>(content, &mut result);
    result
}

/// The **PSR-4 scanner**: a single-pass byte-level scanner that
/// extracts fully-qualified class, interface, trait, and enum names
/// from PHP source bytes.
///
/// This is the classes-only scanner used by the PSR-4 directory walker
/// and vendor package scanner.  For a scanner that also extracts
/// functions and constants, see [`find_symbols`] (the full-scan).
pub fn find_classes(content: &[u8]) -> Vec<String> {
    // Quick rejection — use SIMD to check if any class-like keywords exist
    if !has_class_keyword(content) {
        return Vec::new();
    }
    let mut result = ScanResult {
        classes: Vec::with_capacity(4),
        ..ScanResult::default()
    };
    scan::<false, false, false>(content, &mut result);
    result.classes
}

/// The **header scan**: the class-likes a file declares, each with the
/// fully-qualified names of the classes and interfaces it `extends` and
/// `implements`, resolved through the file's namespace and `use` imports.
///
/// Also lists the names of the methods the file declares, in code or by an
/// `@method` tag, and the names its Eloquent `scopeX()` methods are called
/// by, so a name no class declares can be ruled out without parsing.
///
/// Feeds the reverse inheritance index of files nothing has parsed, which
/// answers "which classes are below this one" across a whole vendor tree
/// without parsing it.  A trait's `use` inside a class body does not make
/// a subtype and is not recorded.
pub fn find_class_headers(content: &[u8]) -> FileHeaders {
    if !has_class_keyword(content) {
        return FileHeaders::default();
    }
    let mut result = ScanResult::default();
    scan::<true, true, false>(content, &mut result);
    FileHeaders {
        classes: result.headers,
        methods: result.methods,
    }
}

/// [`find_classes`] with what [`find_class_headers`] gives and the names
/// the file's `class_alias()` calls declare, from one pass over the file.
pub(super) fn find_classes_and_headers(content: &[u8]) -> ScanResult {
    let mut result = ScanResult::default();
    if has_class_keyword(content) || spells_class_alias(content) {
        scan::<true, true, false>(content, &mut result);
    }
    result
}

/// [`find_symbols_and_globals`] with what [`find_class_headers`] gives,
/// from one pass over the file.
pub(super) fn find_symbols_and_headers(content: &[u8]) -> ScanResult {
    let mut result = ScanResult::default();
    if has_any_keyword(content) || memchr(b'$', content).is_some() {
        scan::<true, true, true>(content, &mut result);
    }
    result
}

/// Whether `content` spells `class_alias` in any case.
fn spells_class_alias(content: &[u8]) -> bool {
    const NAME: &[u8] = b"class_alias";
    memchr::memchr_iter(b'_', content).any(|at| {
        at >= 5
            && content
                .get(at - 5..at - 5 + NAME.len())
                .is_some_and(|word| word.eq_ignore_ascii_case(NAME))
    })
}

/// The state machine behind the scanners, collecting into `result`.
///
/// Skips comments, strings, heredocs, and nowdocs inline without
/// allocating a separate "cleaned" buffer.  With `SYMBOLS` it also
/// tracks brace depth and collects top-level functions and constants;
/// without it, it collects only class-likes and compiles down to the
/// lean PSR-4 loop.  `HEADERS` (which needs `SYMBOLS` for the brace
/// depth) also reads the `use` imports and each class-like's parents.
/// `GLOBALS` (which needs `SYMBOLS` for the bodies) also reads the
/// variables `global` statements import and the assignments that may
/// write a global (see [`GlobalNames`]).
fn scan<const SYMBOLS: bool, const HEADERS: bool, const GLOBALS: bool>(
    content: &[u8],
    result: &mut ScanResult,
) {
    let mut namespace = String::new();
    // The current namespace's imports, as (alias, FQN): read as they come
    // with `HEADERS`, else from `import_offsets` when a call needs them.
    let mut imports: Vec<(String, String)> = Vec::new();
    // `SYMBOLS` without `HEADERS`: where the current namespace's `use`
    // statements start (just past `use`), read only once a `class_alias()`
    // call needs them, since few files make one.
    let mut import_offsets: Vec<usize> = Vec::new();
    let len = content.len();

    // Brace depth tracking for top-level `const` detection (`SYMBOLS`
    // only). Depth 0 = top-level, depth 1 = inside a class/namespace block.
    let mut brace_depth: u32 = 0;
    let mut in_braced_namespace = false;
    // The brace depth at which the current namespace was opened.
    // `const` declarations at this depth (or depth 0 outside braced
    // namespaces) are top-level.
    let mut namespace_brace_depth: u32 = 0;
    // Whether the scan is inside a class-like or function body, and the
    // depth that body's brace opened at. A `function` outside every body
    // declares a function even within a block, as in the
    // `if (! function_exists('foo')) { function foo() {} }` guard helper
    // files are written with.
    let mut in_body = false;
    let mut body_brace_depth: u32 = 0;
    // A class-like or function keyword was read outside every body, so
    // the next `{` opens one.
    let mut body_pending = false;
    // Where the name of the latest function or method starts (just past
    // `function`), and whether it was a method: the one a `define()` that
    // names a variable in a body sits in.
    let mut last_function: Option<(usize, bool)> = None;
    // The functions and methods that pass a parameter to `define()` as the
    // name (see `read_wrapper_defines`).
    let mut define_wrappers: Vec<DefineWrapper> = Vec::new();

    // The names already in `GlobalNames::imported` and `assigned`.  A long
    // script can assign tens of thousands of variables, so searching those
    // lists for each one would cost the square of its length.
    let mut imported_globals: HashSet<Cow<'_, str>> = HashSet::new();
    let mut assigned_globals: HashSet<Cow<'_, str>> = HashSet::new();

    let mut i = skip_inline_html(content, 0);
    while i < len {
        let b = content[i];

        // ── Words ───────────────────────────────────────────────────
        // Read whole, so a keyword never matches inside a longer name.
        if is_name_byte(b) {
            let start = i;
            i += 1;
            while i < len && is_name_byte(content[i]) {
                i += 1;
            }
            let word = &content[start..i];
            let Some(keyword) = keyword_of(word) else {
                continue;
            };
            let before = &content[..start];
            // The name of a member: `$node->class`, `Foo::class`.
            if before.ends_with(b"->") || before.ends_with(b"::") {
                continue;
            }
            // A part of a longer name (`Foo\Enum`), which only the calls
            // may be, spelled from the global namespace (`\define()`).
            if let Some(qualifier) = before.strip_suffix(b"\\")
                && (!matches!(keyword, Keyword::Define | Keyword::ClassAlias)
                    || qualifier.last().is_some_and(|&c| is_name_byte(c)))
            {
                continue;
            }

            match keyword {
                Keyword::Global => {
                    if GLOBALS {
                        read_global_names(
                            content,
                            &mut i,
                            &mut result.globals.imported,
                            &mut imported_globals,
                        );
                    }
                }

                Keyword::Namespace => {
                    let mut j = i;
                    skip_trivia(content, &mut j);
                    // `namespace\foo()` is a relative name, and without a
                    // name or a block the word is something else again
                    // (`const NAMESPACE = 'app';`).
                    let name = match content.get(j) {
                        Some(b'{') => &[],
                        Some(&c) if is_name_start(c) => read_name_bytes(content, &mut j),
                        // Back to the global namespace, unless it is an
                        // enum case of that name.
                        Some(b';') if !before.trim_ascii_end().ends_with(b"case") => &[],
                        _ => continue,
                    };
                    namespace = String::from_utf8_lossy(name).into_owned();
                    if !namespace.is_empty() && !namespace.ends_with('\\') {
                        namespace.push('\\');
                    }
                    imports.clear();
                    import_offsets.clear();
                    i = j;

                    // A braced namespace ends at its closing brace.
                    skip_trivia(content, &mut j);
                    if SYMBOLS && content.get(j) == Some(&b'{') {
                        in_braced_namespace = true;
                        namespace_brace_depth = brace_depth;
                        brace_depth += 1;
                        i = j + 1;
                    }
                }

                // An import, outside every body: inside a class body `use`
                // names a trait, and after a closure's parameters it lists
                // captured variables, which start with `(` instead of a
                // name.
                Keyword::Use => {
                    if SYMBOLS && !in_body {
                        if HEADERS {
                            read_imports(content, &mut i, Some(&mut imports));
                        } else {
                            import_offsets.push(i);
                            read_imports(content, &mut i, None);
                        }
                    }
                }

                Keyword::Class | Keyword::Interface | Keyword::Trait | Keyword::Enum => {
                    let mut j = i;
                    skip_trivia(content, &mut j);
                    let Some(name) =
                        read_identifier(content, &mut j).filter(|name| !continues_expression(name))
                    else {
                        // An anonymous class, `new class(…) {` or
                        // `new class extends Foo {`: its body still holds
                        // methods, not functions.  Reading the `extends`
                        // left `j` past it.
                        if SYMBOLS
                            && !in_body
                            && keyword == Keyword::Class
                            && (matches!(content.get(j), Some(b'(' | b'{'))
                                || is_name_byte(content[j - 1]) && j > i)
                        {
                            body_pending = true;
                        }
                        continue;
                    };
                    i = j;
                    if SYMBOLS && !in_body {
                        body_pending = true;
                    }
                    let fqn = format!("{namespace}{}", String::from_utf8_lossy(name));
                    if HEADERS {
                        let is_enum = keyword == Keyword::Enum;
                        let parents = read_parents(content, &mut i, is_enum, &namespace, &imports);
                        result.headers.push(ClassHeader {
                            fqn: fqn.clone(),
                            parents,
                        });
                    }
                    result.classes.push(fqn);
                }

                // A function outside every class-like and function body, or
                // with `HEADERS` a method inside one.
                Keyword::Function => {
                    if SYMBOLS {
                        last_function = Some((i, in_body));
                    }
                    if !SYMBOLS || (in_body && !HEADERS) {
                        continue;
                    }
                    let mut j = i;
                    skip_trivia(content, &mut j);
                    if content.get(j) == Some(&b'&') {
                        j += 1;
                        skip_trivia(content, &mut j);
                    }
                    if !in_body && content.get(j) == Some(&b'(') {
                        // A closure.
                        body_pending = true;
                    } else if let Some(name) = read_identifier(content, &mut j) {
                        i = j;
                        let name = String::from_utf8_lossy(name);
                        if in_body {
                            push_method_name(&mut result.methods, &name);
                        } else {
                            body_pending = true;
                            result.functions.push(format!("{namespace}{name}"));
                        }
                    }
                }

                // define('NAME', ...)
                Keyword::Define => {
                    if !SYMBOLS || names_class(before) {
                        continue;
                    }
                    let mut j = i;
                    skip_trivia(content, &mut j);
                    if content.get(j) == Some(&b'(') {
                        i = j + 1;
                        skip_trivia(content, &mut i);
                        if content.get(i) == Some(&b'$') {
                            // A method named `define` is declared, not called.
                            if in_body
                                && !declares_function(before)
                                && let Some((at, is_method)) = last_function
                                && let Some(wrapper) =
                                    read_define_wrapper(content, i, at, is_method)
                            {
                                define_wrappers.push(wrapper);
                            }
                        } else if let Some(name) = read_define_name(content, &mut i) {
                            result.constants.push(name);
                        }
                    }
                }

                // class_alias(Original::class, 'Alias'), outside every
                // function and class body, where it runs as the file is
                // included.
                Keyword::ClassAlias => {
                    if !SYMBOLS || in_body {
                        continue;
                    }
                    let mut j = i;
                    skip_trivia(content, &mut j);
                    if content.get(j) == Some(&b'(') {
                        i = j + 1;
                        if !HEADERS {
                            for &offset in &import_offsets {
                                let mut at = offset;
                                read_imports(content, &mut at, Some(&mut imports));
                            }
                            import_offsets.clear();
                        }
                        if let Some(alias) = read_class_alias(content, &mut i, &namespace, &imports)
                        {
                            result.class_aliases.push(alias);
                        }
                    }
                }

                // const A = …, B = …; (top-level only: depth 0 outside a
                // braced namespace, or directly inside one)
                Keyword::Const => {
                    let top_level_depth = if in_braced_namespace {
                        namespace_brace_depth + 1
                    } else {
                        0
                    };
                    if SYMBOLS && brace_depth == top_level_depth {
                        read_constant_names(content, i, &namespace, &mut result.constants);
                    }
                }

                // What follows is data, not code.
                Keyword::HaltCompiler => break,
            }
            continue;
        }

        match b {
            // Braces for depth tracking
            b'{' if SYMBOLS => {
                if body_pending {
                    body_pending = false;
                    in_body = true;
                    body_brace_depth = brace_depth;
                }
                brace_depth += 1;
                i += 1;
            }
            b'}' if SYMBOLS => {
                brace_depth = brace_depth.saturating_sub(1);
                if in_body && brace_depth == body_brace_depth {
                    in_body = false;
                }
                // Exiting a braced namespace block resets the namespace.
                if in_braced_namespace && brace_depth == namespace_brace_depth {
                    in_braced_namespace = false;
                    namespace.clear();
                    imports.clear();
                    import_offsets.clear();
                }
                i += 1;
            }

            b'/' | b'#' => {
                let start = i;
                if !skip_comment(content, &mut i) {
                    i += 1;
                } else if HEADERS && content[start..].starts_with(b"/*") {
                    read_method_tags(&content[start + 2..i], &mut result.methods);
                }
            }

            b'\'' | b'"' => skip_quoted(content, &mut i),

            b'<' if content[i..].starts_with(b"<<<") => skip_heredoc(content, &mut i),

            b'?' if content.get(i + 1) == Some(&b'>') => i = skip_inline_html(content, i + 2),

            // A variable, which an assignment may write to a global.  Its
            // name is skipped whole, so none of it reads as a keyword.  The
            // parameters of a declaration, between its keyword and its
            // body, are not assigned.
            b'$' => {
                let start = i + 1;
                i = start;
                while i < len && is_name_byte(content[i]) {
                    i += 1;
                }
                if GLOBALS
                    && i > start
                    && !content[start].is_ascii_digit()
                    && !body_pending
                    && is_assignment_at(content, i)
                {
                    let name = String::from_utf8_lossy(&content[start - 1..i]);
                    if (!in_body || imported_globals.contains(&name))
                        && !assigned_globals.contains(&name)
                    {
                        result.globals.assigned.push(name.to_string());
                        assigned_globals.insert(name);
                    }
                }
            }

            _ => i += 1,
        }
    }

    if !define_wrappers.is_empty() {
        read_wrapper_defines(content, &define_wrappers, &mut result.constants);
    }
}

/// The words [`scan`] acts on.  PHP reads every one of them in any case.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keyword {
    Namespace,
    Use,
    Class,
    Interface,
    Trait,
    Enum,
    Function,
    Const,
    Global,
    Define,
    ClassAlias,
    HaltCompiler,
}

/// The keyword `word` spells, if any.
///
/// Every word of every file passes through here, so its length and first
/// letter pick the one keyword it is compared with.
#[inline]
fn keyword_of(word: &[u8]) -> Option<Keyword> {
    let (spelling, keyword): (&[u8], Keyword) = match (word.len(), word[0] | 0x20) {
        (3, b'u') => (b"use", Keyword::Use),
        (4, b'e') => (b"enum", Keyword::Enum),
        (5, b'c') if word[1] | 0x20 == b'l' => (b"class", Keyword::Class),
        (5, b'c') => (b"const", Keyword::Const),
        (5, b't') => (b"trait", Keyword::Trait),
        (6, b'd') => (b"define", Keyword::Define),
        (6, b'g') => (b"global", Keyword::Global),
        (8, b'f') => (b"function", Keyword::Function),
        (9, b'i') => (b"interface", Keyword::Interface),
        (9, b'n') => (b"namespace", Keyword::Namespace),
        (11, b'c') => (b"class_alias", Keyword::ClassAlias),
        (15, _) => (b"__halt_compiler", Keyword::HaltCompiler),
        _ => return None,
    };
    word.eq_ignore_ascii_case(spelling).then_some(keyword)
}

/// Whether `b` can be part of a name.
#[inline]
fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Whether `b` can start a name.
#[inline]
fn is_name_start(b: u8) -> bool {
    is_name_byte(b) && !b.is_ascii_digit()
}

/// Whether `name`, read where a class-like's name goes, is a keyword that
/// continues an expression instead: an anonymous `new class extends Foo`,
/// or `use Enum as Suit`, which imports a class named like the keyword.
fn continues_expression(name: &[u8]) -> bool {
    [&b"extends"[..], b"implements", b"as"]
        .iter()
        .any(|keyword| name.eq_ignore_ascii_case(keyword))
}

/// Whether the name that follows `before` is a class's, instantiated or
/// used as an attribute (`new Define('x')`, `#[Define('x')]`).
fn names_class(before: &[u8]) -> bool {
    let before = before.strip_suffix(b"\\").unwrap_or(before);
    let before = before.trim_ascii_end();
    let Some(at) = before.len().checked_sub(3) else {
        return false;
    };
    matches!(before[before.len() - 1], b'[' | b',')
        || (before[at..].eq_ignore_ascii_case(b"new")
            && !before[..at].last().is_some_and(|&c| is_name_byte(c)))
}

/// The offset of the PHP code after the inline HTML that starts at `i`.
fn skip_inline_html(content: &[u8], i: usize) -> usize {
    memmem::find(&content[i..], b"<?").map_or(content.len(), |pos| i + pos + 2)
}

/// Step past the comment at `i`, or return `false` when none starts there.
///
/// `#[` opens an attribute, and a line comment ends before a `?>`.
fn skip_comment(content: &[u8], i: &mut usize) -> bool {
    let line_start = match (content[*i], content.get(*i + 1)) {
        (b'/', Some(b'*')) => {
            let body = *i + 2;
            *i = memmem::find(&content[body..], b"*/").map_or(content.len(), |pos| body + pos + 2);
            return true;
        }
        (b'/', Some(b'/')) => *i + 2,
        (b'#', next) if next != Some(&b'[') => *i + 1,
        _ => return false,
    };
    let line = &content[line_start..];
    let line = &line[..memchr(b'\n', line).unwrap_or(line.len())];
    *i = line_start + memmem::find(line, b"?>").unwrap_or(line.len());
    true
}

/// Advance `i` past whitespace and comments.
#[inline]
fn skip_trivia(content: &[u8], i: &mut usize) {
    while let Some(&b) = content.get(*i) {
        if b.is_ascii_whitespace() {
            *i += 1;
        } else if !matches!(b, b'/' | b'#') || !skip_comment(content, i) {
            return;
        }
    }
}

/// Step past the string literal whose opening quote is at `i`.
fn skip_quoted(content: &[u8], i: &mut usize) {
    let quote = content[*i];
    *i += 1;
    while let Some(pos) = content
        .get(*i..)
        .and_then(|rest| memchr::memchr2(quote, b'\\', rest))
    {
        *i += pos + 1;
        if content[*i - 1] == quote {
            return;
        }
        *i += 1; // the escaped character
    }
    *i = content.len();
}

/// Step past the heredoc or nowdoc whose `<<<` is at `i`, or past the
/// `<<<` alone when it opens none.
fn skip_heredoc(content: &[u8], i: &mut usize) {
    *i += 3;
    while matches!(content.get(*i), Some(b' ' | b'\t')) {
        *i += 1;
    }
    if matches!(content.get(*i), Some(b'\'' | b'"')) {
        *i += 1;
    }
    let Some(label) = read_identifier(content, i) else {
        return;
    };
    while let Some(pos) = memchr(b'\n', &content[*i..]) {
        *i += pos + 1;
        // The closing label may be indented, and code may follow it.
        let mut at = *i;
        while matches!(content.get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
        if content[at..].starts_with(label) {
            let end = at + label.len();
            if !content.get(end).is_some_and(|&c| is_name_byte(c)) {
                *i = end;
                return;
            }
        }
    }
    *i = content.len();
}

/// Read the names a `const` statement declares, with `i` just past the
/// keyword.
fn read_constant_names(content: &[u8], mut i: usize, namespace: &str, constants: &mut Vec<String>) {
    loop {
        skip_trivia(content, &mut i);
        let Some(name) = read_identifier(content, &mut i) else {
            return;
        };
        skip_trivia(content, &mut i);
        if content.get(i) != Some(&b'=') {
            return;
        }
        constants.push(format!("{namespace}{}", String::from_utf8_lossy(name)));
        if !skip_to_comma(content, &mut i) {
            return;
        }
    }
}

/// Step past the expression at `i` and the `,` after it, or return `false`
/// when it ends in anything else.
fn skip_to_comma(content: &[u8], i: &mut usize) -> bool {
    let mut depth = 0u32;
    while let Some(&b) = content.get(*i) {
        match b {
            b'\'' | b'"' => {
                skip_quoted(content, i);
                continue;
            }
            b'/' | b'#' if skip_comment(content, i) => continue,
            b'<' if content[*i..].starts_with(b"<<<") => {
                skip_heredoc(content, i);
                continue;
            }
            b'?' if content.get(*i + 1) == Some(&b'>') => return false,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => match depth.checked_sub(1) {
                Some(outer) => depth = outer,
                None => return false,
            },
            b';' if depth == 0 => return false,
            b',' if depth == 0 => {
                *i += 1;
                return true;
            }
            _ => {}
        }
        *i += 1;
    }
    false
}

/// Record a declared method's name, and for an Eloquent `scopeActive()`
/// also `Active`, the name the scope is called by.
fn push_method_name(methods: &mut Vec<String>, name: &str) {
    if let Some(scope) = name.get(5..)
        && !scope.is_empty()
        && name[..5].eq_ignore_ascii_case("scope")
    {
        methods.push(scope.to_string());
    }
    methods.push(name.to_string());
}

/// Record the names the `@method` tags of a docblock declare: the word
/// before the parameter list.
fn read_method_tags(comment: &[u8], methods: &mut Vec<String>) {
    for at in memmem::find_iter(comment, b"@method") {
        let rest = &comment[at + 7..];
        let line = &rest[..memchr(b'\n', rest).unwrap_or(rest.len())];
        let Some(paren) = memchr(b'(', line) else {
            continue;
        };
        let before = line[..paren].trim_ascii_end();
        let start = before
            .iter()
            .rposition(|&c| !is_name_byte(c))
            .map_or(0, |pos| pos + 1);
        if let Ok(name) = std::str::from_utf8(&before[start..])
            && !name.is_empty()
        {
            methods.push(name.to_string());
        }
    }
}

/// Read a possibly qualified name (`Foo`, `\Foo\Bar`, `namespace\Foo`),
/// or `None` when no name starts at `i`.
fn read_qualified<'a>(content: &'a [u8], i: &mut usize) -> Option<&'a str> {
    let name = std::str::from_utf8(read_name_bytes(content, i)).ok()?;
    (!name.is_empty() && name != "\\").then_some(name)
}

/// The bytes at `i` that belong to a possibly qualified name.
fn read_name_bytes<'a>(content: &'a [u8], i: &mut usize) -> &'a [u8] {
    let start = *i;
    while *i < content.len() && (is_name_byte(content[*i]) || content[*i] == b'\\') {
        *i += 1;
    }
    &content[start..*i]
}

/// Read the unqualified name at `i`, or `None` when none starts there.
#[inline]
fn read_identifier<'a>(content: &'a [u8], i: &mut usize) -> Option<&'a [u8]> {
    let start = *i;
    if !is_name_start(*content.get(start)?) {
        return None;
    }
    while *i < content.len() && is_name_byte(content[*i]) {
        *i += 1;
    }
    Some(&content[start..*i])
}

/// Read the word at `i` if it is `keyword` (in any case) followed by
/// something other than a name character, and step past it.
fn eat_keyword(content: &[u8], i: &mut usize, keyword: &[u8]) -> bool {
    let end = *i + keyword.len();
    let matches = end <= content.len()
        && content[*i..end].eq_ignore_ascii_case(keyword)
        && content.get(end).is_none_or(|&c| !is_name_byte(c));
    if matches {
        *i = end;
    }
    matches
}

/// Read the names of a `use` import statement, with `i` just past `use`,
/// into `imports` as (alias, FQN), or only step past it without `imports`.
/// `use function` and `use const` import no class and are left out.
fn read_imports(content: &[u8], i: &mut usize, mut imports: Option<&mut Vec<(String, String)>>) {
    skip_trivia(content, i);
    let skip_all = eat_import_kind(content, i);
    loop {
        skip_trivia(content, i);
        let Some(name) = read_qualified(content, i) else {
            return;
        };
        let name = name.trim_start_matches('\\');
        skip_trivia(content, i);
        if content.get(*i) == Some(&b'{') {
            // A group import: `use Foo\{Bar, Baz as Qux};`.
            *i += 1;
            loop {
                skip_trivia(content, i);
                let skip = eat_import_kind(content, i) || skip_all;
                skip_trivia(content, i);
                let Some(member) = read_qualified(content, i) else {
                    break;
                };
                let alias = read_alias(content, i);
                if !skip && let Some(imports) = imports.as_deref_mut() {
                    push_import(imports, format!("{name}{member}"), alias);
                }
                skip_trivia(content, i);
                if content.get(*i) == Some(&b',') {
                    *i += 1;
                    continue;
                }
                break;
            }
            skip_trivia(content, i);
            if content.get(*i) == Some(&b'}') {
                *i += 1;
            }
        } else {
            let alias = read_alias(content, i);
            if !skip_all && let Some(imports) = imports.as_deref_mut() {
                push_import(imports, name.to_string(), alias);
            }
        }
        skip_trivia(content, i);
        if content.get(*i) == Some(&b',') {
            *i += 1;
            continue;
        }
        if content.get(*i) == Some(&b';') {
            *i += 1;
        }
        return;
    }
}

/// Step past the `function` or `const` of an import, if it has one.  A
/// namespace may be named like either (`use Function\Foo;`).
fn eat_import_kind(content: &[u8], i: &mut usize) -> bool {
    let start = *i;
    if !eat_keyword(content, i, b"function") && !eat_keyword(content, i, b"const") {
        return false;
    }
    let is_kind = content.get(*i) != Some(&b'\\');
    if !is_kind {
        *i = start;
    }
    is_kind
}

/// Read an import's `as Alias`, if it has one.
fn read_alias<'a>(content: &'a [u8], i: &mut usize) -> Option<&'a str> {
    let save = *i;
    skip_trivia(content, i);
    if eat_keyword(content, i, b"as") {
        skip_trivia(content, i);
        if let Some(alias) = read_qualified(content, i) {
            return Some(alias);
        }
    }
    *i = save;
    None
}

/// Record an import of `fqn` under `alias`, or under its last segment.
fn push_import(imports: &mut Vec<(String, String)>, fqn: String, alias: Option<&str>) {
    let alias = alias.unwrap_or_else(|| fqn.rsplit('\\').next().unwrap_or(&fqn));
    imports.push((alias.to_string(), fqn));
}

/// Read the `extends` and `implements` lists after a class-like's name
/// (and an enum's backing type), resolved to fully-qualified names.
fn read_parents(
    content: &[u8],
    i: &mut usize,
    is_enum: bool,
    namespace: &str,
    imports: &[(String, String)],
) -> Vec<String> {
    let mut parents = Vec::new();
    loop {
        skip_trivia(content, i);
        if is_enum && content.get(*i) == Some(&b':') {
            *i += 1;
            skip_trivia(content, i);
            read_qualified(content, i);
            continue;
        }
        if !(eat_keyword(content, i, b"extends") || eat_keyword(content, i, b"implements")) {
            return parents;
        }
        loop {
            skip_trivia(content, i);
            let Some(name) = read_qualified(content, i) else {
                break;
            };
            parents.push(resolve_header_name(name, namespace, imports));
            skip_trivia(content, i);
            if content.get(*i) != Some(&b',') {
                break;
            }
            *i += 1;
        }
    }
}

/// Resolve a class name written in a declaration header the way PHP does:
/// fully qualified, relative to `namespace\`, through an import of its
/// first segment, or else in the current namespace.
fn resolve_header_name(name: &str, namespace: &str, imports: &[(String, String)]) -> String {
    if let Some(rest) = name.strip_prefix('\\') {
        return rest.to_string();
    }
    let (first, rest) = match name.split_once('\\') {
        Some((first, rest)) => (first, Some(rest)),
        None => (name, None),
    };
    if let Some(rest) = rest
        && first.eq_ignore_ascii_case("namespace")
    {
        return format!("{namespace}{rest}");
    }
    if let Some((_, fqn)) = imports
        .iter()
        .rev()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(first))
    {
        return match rest {
            Some(rest) => format!("{fqn}\\{rest}"),
            None => fqn.clone(),
        };
    }
    format!("{namespace}{name}")
}

/// The keywords that declare a class-like.
const CLASS_KEYWORDS: [&[u8]; 4] = [b"class", b"interface", b"trait", b"enum"];

/// The words that declare a symbol other than a class-like.
const SYMBOL_KEYWORDS: [&[u8]; 3] = [b"function", b"define", b"const"];

/// Pre-screening: check whether the content contains any of the
/// class-like keywords.
#[inline]
fn has_class_keyword(content: &[u8]) -> bool {
    contains_any(content, &CLASS_KEYWORDS) || contains_mixed_case_keyword(content, false)
}

/// Pre-screening: check whether the content contains any keyword relevant
/// to symbol extraction (classes, functions, constants).
#[inline]
fn has_any_keyword(content: &[u8]) -> bool {
    contains_any(content, &CLASS_KEYWORDS)
        || contains_any(content, &SYMBOL_KEYWORDS)
        || contains_mixed_case_keyword(content, true)
}

/// Whether `content` spells one of `words` in lowercase, as nearly all code
/// does, which a SIMD search answers.
fn contains_any(content: &[u8], words: &[&[u8]]) -> bool {
    words
        .iter()
        .any(|word| memmem::find(content, word).is_some())
}

/// Whether `content` spells a declaring keyword in any other case
/// (`CLASS`, `Function`), with `symbols` counting [`SYMBOL_KEYWORDS`] too.
///
/// Only the files [`contains_any`] finds nothing in get here: templates,
/// configuration and translations.
#[cold]
fn contains_mixed_case_keyword(content: &[u8], symbols: bool) -> bool {
    let mut i = 0;
    while i < content.len() {
        if !is_name_byte(content[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < content.len() && is_name_byte(content[i]) {
            i += 1;
        }
        match keyword_of(&content[start..i]) {
            Some(Keyword::Class | Keyword::Interface | Keyword::Trait | Keyword::Enum) => {
                return true;
            }
            Some(Keyword::Function | Keyword::Define | Keyword::Const) if symbols => return true,
            _ => {}
        }
    }
    false
}

/// Whether the code at `i`, just past a variable, assigns to it: `=` or a
/// compound assignment such as `.=` or `??=`, but not a comparison or a
/// `=>`.
fn is_assignment_at(content: &[u8], mut i: usize) -> bool {
    skip_trivia(content, &mut i);
    let rest = &content[i.min(content.len())..];
    let operator_len = match rest {
        [b'=', ..] => 0,
        [b'?', b'?', b'=', ..] | [b'*', b'*', b'=', ..] => 2,
        [b'<', b'<', b'=', ..] | [b'>', b'>', b'=', ..] => 2,
        [
            b'.' | b'+' | b'-' | b'*' | b'/' | b'%' | b'|' | b'&' | b'^',
            b'=',
            ..,
        ] => 1,
        _ => return false,
    };
    !matches!(rest.get(operator_len + 1), Some(b'=' | b'>'))
}

/// Read the variables of a `global` statement, with `i` just past the
/// keyword, into `names`, each once: `seen` holds the ones already there.
/// A variable variable names nothing.
fn read_global_names<'c>(
    content: &'c [u8],
    i: &mut usize,
    names: &mut Vec<String>,
    seen: &mut HashSet<Cow<'c, str>>,
) {
    loop {
        skip_trivia(content, i);
        if content.get(*i) != Some(&b'$') {
            return;
        }
        let start = *i + 1;
        *i = start;
        while *i < content.len() && is_name_byte(content[*i]) {
            *i += 1;
        }
        // PHP refuses to compile `global $this`, so it imports nothing.
        if *i > start && !content[start].is_ascii_digit() && &content[start..*i] != b"this" {
            let name = String::from_utf8_lossy(&content[start - 1..*i]);
            if !seen.contains(&name) {
                names.push(name.to_string());
                seen.insert(name);
            }
        }
        skip_trivia(content, i);
        if content.get(*i) != Some(&b',') {
            return;
        }
        *i += 1;
    }
}

/// Read the constant name from the first argument of a `define()` call.
///
/// Expects `i` to point at the first character after `define(` (with
/// whitespace already skipped), and steps past the string literal there,
/// whether or not it is a name this reads.  An escaped backslash
/// (`'App\\DEBUG'`) is the namespace separator it stands for.  A literal
/// that is only part of the argument (`'APP_' . $name`) names nothing.
fn read_define_name(content: &[u8], i: &mut usize) -> Option<String> {
    let quote = *content.get(*i)?;
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    let start = *i + 1;
    skip_quoted(content, i);
    let literal = content[start..*i].strip_suffix(&[quote])?;
    let interpolated = quote == b'"' && memchr(b'$', literal).is_some();
    if interpolated || memchr(quote, literal).is_some() {
        return None;
    }
    let mut end = *i;
    skip_trivia(content, &mut end);
    if !matches!(content.get(end), Some(b',' | b')')) {
        return None;
    }
    let name = std::str::from_utf8(literal).ok()?;
    Some(name.replace("\\\\", "\\"))
}

/// A function or method that passes its own parameter to `define()` as
/// the constant's name, so that a call to it with a literal declares that
/// constant, as WooCommerce's `$this->define('WC_ABSPATH', …)` does.
struct DefineWrapper {
    /// Where the name starts.
    name: (usize, usize),
    is_method: bool,
    /// The position of the parameter that names the constant.
    name_param: usize,
}

/// Whether the name that follows `before` is the one a declaration gives
/// (`function define(`, `function &define(`).
fn declares_function(before: &[u8]) -> bool {
    let before = before.trim_ascii_end();
    let before = before.strip_suffix(b"&").unwrap_or(before).trim_ascii_end();
    before.len() >= 8
        && before[before.len() - 8..].eq_ignore_ascii_case(b"function")
        && !before[..before.len() - 8]
            .last()
            .is_some_and(|&c| is_name_byte(c))
}

/// The wrapper a `define()` call whose name is the variable at `i` makes of
/// the function whose name starts at `function`, when that variable is one
/// of its parameters and the whole of the argument.
fn read_define_wrapper(
    content: &[u8],
    mut i: usize,
    function: usize,
    is_method: bool,
) -> Option<DefineWrapper> {
    let start = i + 1;
    i = start;
    while i < content.len() && is_name_byte(content[i]) {
        i += 1;
    }
    let variable = &content[start..i];
    skip_trivia(content, &mut i);
    if variable.is_empty() || !matches!(content.get(i), Some(b',' | b')')) {
        return None;
    }

    let mut j = function;
    skip_trivia(content, &mut j);
    if content.get(j) == Some(&b'&') {
        j += 1;
        skip_trivia(content, &mut j);
    }
    let name_start = j;
    read_identifier(content, &mut j)?;
    let name = (name_start, j);
    skip_trivia(content, &mut j);
    if content.get(j) != Some(&b'(') {
        return None;
    }
    j += 1;
    let mut position = 0;
    let mut depth = 0u32;
    while let Some(&b) = content.get(j) {
        match b {
            b'\'' | b'"' => {
                skip_quoted(content, &mut j);
                continue;
            }
            b'/' | b'#' if skip_comment(content, &mut j) => continue,
            b'$' if depth == 0 => {
                let param_start = j + 1;
                j = param_start;
                while j < content.len() && is_name_byte(content[j]) {
                    j += 1;
                }
                if &content[param_start..j] == variable {
                    return Some(DefineWrapper {
                        name,
                        is_method,
                        name_param: position,
                    });
                }
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' if depth == 0 => return None,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => position += 1,
            _ => {}
        }
        j += 1;
    }
    None
}

/// Read the constants the calls to `wrappers` with a literal name declare:
/// a method's through `$this->`, `self::` or `static::`, a function's by
/// its name.
fn read_wrapper_defines(content: &[u8], wrappers: &[DefineWrapper], constants: &mut Vec<String>) {
    let len = content.len();
    let mut i = skip_inline_html(content, 0);
    while i < len {
        let b = content[i];
        if is_name_byte(b) {
            let start = i;
            while i < len && is_name_byte(content[i]) {
                i += 1;
            }
            let word = &content[start..i];
            let before = &content[..start];
            let Some(wrapper) = wrappers.iter().find(|wrapper| {
                let name = &content[wrapper.name.0..wrapper.name.1];
                name.eq_ignore_ascii_case(word)
                    && if wrapper.is_method {
                        calls_own_method(before)
                    } else {
                        !before.ends_with(b"->") && !before.ends_with(b"::")
                    }
            }) else {
                continue;
            };
            let mut j = i;
            skip_trivia(content, &mut j);
            if content.get(j) != Some(&b'(') {
                continue;
            }
            j += 1;
            let mut reached = true;
            for _ in 0..wrapper.name_param {
                skip_trivia(content, &mut j);
                if !skip_to_comma(content, &mut j) {
                    reached = false;
                    break;
                }
            }
            skip_trivia(content, &mut j);
            if reached && let Some(name) = read_define_name(content, &mut j) {
                constants.push(name);
            }
            continue;
        }
        match b {
            b'/' | b'#' => {
                if !skip_comment(content, &mut i) {
                    i += 1;
                }
            }
            b'\'' | b'"' => skip_quoted(content, &mut i),
            b'<' if content[i..].starts_with(b"<<<") => skip_heredoc(content, &mut i),
            b'?' if content.get(i + 1) == Some(&b'>') => i = skip_inline_html(content, i + 2),
            // A variable's name is never a call's.
            b'$' => {
                i += 1;
                while i < len && is_name_byte(content[i]) {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
}

/// Whether the name that follows `before` is a method the object or class
/// calls on itself: `$this->`, `self::` or `static::`.
fn calls_own_method(before: &[u8]) -> bool {
    if let Some(object) = before.strip_suffix(b"->") {
        return object.ends_with(b"$this");
    }
    let Some(class) = before.strip_suffix(b"::") else {
        return false;
    };
    let start = class
        .iter()
        .rposition(|&c| !is_name_byte(c))
        .map_or(0, |at| at + 1);
    let word = &class[start..];
    (word.eq_ignore_ascii_case(b"self") || word.eq_ignore_ascii_case(b"static"))
        && !matches!(class[..start].last(), Some(b'$' | b'\\'))
        && !class[..start].ends_with(b"->")
        && !class[..start].ends_with(b"::")
}

/// Read the alias a `class_alias()` call declares, with `i` just past its
/// `(`, and step past the call's `)`.
///
/// The alias is the second positional argument or the one named `alias`.
/// It is read when it is a string literal, `Name::class`, `__NAMESPACE__`,
/// or a `.` joining them.  A relative `Name::class` is resolved through
/// `imports`, else taken to be in `namespace` (which ends in `\` when not
/// global).
fn read_class_alias(
    content: &[u8],
    i: &mut usize,
    namespace: &str,
    imports: &[(String, String)],
) -> Option<String> {
    let mut arguments: Vec<&[u8]> = Vec::new();
    let mut depth = 0u32;
    let mut start = *i;
    while *i < content.len() {
        match content[*i] {
            quote @ (b'\'' | b'"') => {
                *i += 1;
                while *i < content.len() && content[*i] != quote {
                    if content[*i] == b'\\' {
                        *i += 1;
                    }
                    *i += 1;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth > 0 => depth -= 1,
            b')' => {
                arguments.push(&content[start..*i]);
                *i += 1;
                break;
            }
            b',' if depth == 0 => {
                arguments.push(&content[start..*i]);
                start = *i + 1;
            }
            // A statement end before the closing parenthesis: not a call
            // this scan can read.
            b';' if depth == 0 => return None,
            _ => {}
        }
        *i += 1;
    }
    let mut positional = 0;
    let mut alias = None;
    for argument in arguments {
        let argument = argument.trim_ascii();
        match named_argument(argument) {
            Some((b"alias", value)) => alias = Some(value),
            Some(_) => {}
            None => {
                if positional == 1 {
                    alias = Some(argument);
                }
                positional += 1;
            }
        }
    }
    let alias = static_class_name(alias?, namespace, imports)?;
    let alias = alias.strip_prefix('\\').unwrap_or(&alias);
    let valid = !alias.is_empty()
        && alias.split('\\').all(|segment| {
            segment.bytes().next().is_some_and(|b| !b.is_ascii_digit())
                && segment.bytes().all(is_name_byte)
        });
    valid.then(|| alias.to_string())
}

/// The name and value of a named argument (`alias: 'Foo'`), or `None` for
/// a positional one.
fn named_argument(argument: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = memchr(b':', argument)?;
    let name = argument[..colon].trim_ascii_end();
    let is_name = !name.is_empty() && name.iter().all(|&b| is_name_byte(b));
    (is_name && argument.get(colon + 1) != Some(&b':'))
        .then(|| (name, argument[colon + 1..].trim_ascii()))
}

/// The class name `expr` spells, for the forms
/// [`read_class_alias`] reads.
fn static_class_name(expr: &[u8], namespace: &str, imports: &[(String, String)]) -> Option<String> {
    let mut name = String::new();
    for part in expr.split(|&b| b == b'.') {
        let part = part.trim_ascii();
        match part.first()? {
            b'\'' => {
                let inner = part.strip_prefix(b"'")?.strip_suffix(b"'")?;
                let text = std::str::from_utf8(inner).ok()?;
                name.push_str(&text.replace("\\\\", "\\"));
            }
            b'"' => {
                let inner = part.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
                if memchr(b'$', inner).is_some() {
                    return None;
                }
                let text = std::str::from_utf8(inner).ok()?;
                name.push_str(&text.replace("\\\\", "\\"));
            }
            _ if part.eq_ignore_ascii_case(b"__NAMESPACE__") => {
                name.push_str(namespace.strip_suffix('\\').unwrap_or(namespace));
            }
            _ => {
                let class = part.len().checked_sub(7).and_then(|end| {
                    part[end..]
                        .eq_ignore_ascii_case(b"::class")
                        .then(|| part[..end].trim_ascii_end())
                })?;
                let class = std::str::from_utf8(class).ok()?;
                if ["self", "static", "parent"]
                    .iter()
                    .any(|keyword| class.eq_ignore_ascii_case(keyword))
                {
                    return None;
                }
                name.push_str(&resolve_header_name(class, namespace, imports));
            }
        }
    }
    Some(name)
}

#[cfg(test)]
#[path = "lexer_tests.rs"]
mod tests;

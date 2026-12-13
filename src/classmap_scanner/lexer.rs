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
    /// [`find_classes`] (see [`find_class_aliases`]).
    pub class_aliases: Vec<String>,
    /// The global variables the file documents, imports or assigns.
    /// Filled by [`find_symbols_and_global_tags`](super::find_symbols_and_global_tags),
    /// not by [`find_symbols`].
    pub globals: GlobalNames,
    /// Each class-like with the parents it names.  Filled by
    /// [`find_class_headers`] only.
    pub headers: Vec<ClassHeader>,
    /// The method names declared.  Filled by [`find_class_headers`] only.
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

/// The names the file's `class_alias()` calls declare, as [`find_symbols`]
/// reads them, for the scans that read class declarations only.
///
/// Few files call `class_alias()`, so a file that never spells the name is
/// rejected without lexing it.
pub fn find_class_aliases(content: &[u8]) -> Vec<String> {
    const NAME: &[u8] = b"class_alias";
    let mentioned = memchr::memchr_iter(b'_', content).any(|at| {
        at >= 5
            && content
                .get(at - 5..at - 5 + NAME.len())
                .is_some_and(|word| word.eq_ignore_ascii_case(NAME))
    });
    if !mentioned {
        return Vec::new();
    }
    let mut result = ScanResult::default();
    scan::<true, false, false>(content, &mut result);
    result.class_aliases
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
    let mut i = 0;

    // Brace depth tracking for top-level `function` / `const` detection
    // (`SYMBOLS` only). Depth 0 = top-level, depth 1 = inside a
    // class/namespace block.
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

    // State flags
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut in_single_string = false;
    let mut in_double_string = false;
    let mut in_heredoc = false;
    let mut heredoc_id: &[u8] = &[];

    while i < len {
        // ── Skip: line comment (memchr to newline) ──────────────────
        if in_line_comment {
            if let Some(pos) = memchr(b'\n', &content[i..]) {
                i += pos + 1;
            } else {
                break; // rest of file is a comment
            }
            in_line_comment = false;
            continue;
        }

        // ── Skip: block comment (memmem to "*/") ────────────────────
        if in_block_comment {
            if let Some(pos) = memmem::find(&content[i..], b"*/") {
                i += pos + 2;
                in_block_comment = false;
            } else {
                break; // unclosed block comment
            }
            continue;
        }

        // ── Skip: single-quoted string (memchr to '\'' or '\\') ────
        if in_single_string {
            match memchr2_single_string(&content[i..]) {
                Some((offset, b'\\')) => {
                    i += offset + 2; // skip escaped char
                }
                Some((offset, _)) => {
                    // Found closing quote
                    i += offset + 1;
                    in_single_string = false;
                }
                None => break, // unclosed string
            }
            continue;
        }

        // ── Skip: double-quoted string (memchr to '"' or '\\') ─────
        if in_double_string {
            match memchr2_double_string(&content[i..]) {
                Some((offset, b'\\')) => {
                    i += offset + 2; // skip escaped char
                }
                Some((offset, _)) => {
                    // Found closing quote
                    i += offset + 1;
                    in_double_string = false;
                }
                None => break, // unclosed string
            }
            continue;
        }

        // ── Skip: heredoc / nowdoc (memchr to newline) ──────────────
        if in_heredoc {
            let line_start = i;
            // Skip leading whitespace (PHP 7.3+ flexible heredoc)
            while i < len && (content[i] == b' ' || content[i] == b'\t') {
                i += 1;
            }
            if i + heredoc_id.len() <= len && &content[i..i + heredoc_id.len()] == heredoc_id {
                let after = i + heredoc_id.len();
                if after >= len
                    || content[after] == b';'
                    || content[after] == b'\n'
                    || content[after] == b'\r'
                    || content[after] == b','
                    || content[after] == b')'
                {
                    in_heredoc = false;
                    i = after;
                    continue;
                }
            }
            // Skip to next line
            i = line_start;
            if let Some(pos) = memchr(b'\n', &content[i..]) {
                i += pos + 1;
            } else {
                break; // rest of file is inside heredoc
            }
            continue;
        }

        // ── Main code parsing ───────────────────────────────────────
        let b = content[i];

        // Braces for depth tracking
        if SYMBOLS {
            if b == b'{' {
                if body_pending {
                    body_pending = false;
                    in_body = true;
                    body_brace_depth = brace_depth;
                }
                brace_depth += 1;
                i += 1;
                continue;
            }
            if b == b'}' {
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
                continue;
            }
        }

        // Comments: // and /* */
        if b == b'/' && i + 1 < len {
            if content[i + 1] == b'/' {
                in_line_comment = true;
                i += 2;
                continue;
            }
            if content[i + 1] == b'*' {
                if HEADERS {
                    let end = memmem::find(&content[i + 2..], b"*/").map_or(len, |pos| i + 2 + pos);
                    read_method_tags(&content[i + 2..end], &mut result.methods);
                }
                in_block_comment = true;
                i += 2;
                continue;
            }
        }

        // Hash comments (but not PHP attributes #[...])
        if b == b'#' {
            if i + 1 < len && content[i + 1] == b'[' {
                // PHP attribute — skip past it (it's not a comment)
                i += 1;
                continue;
            }
            in_line_comment = true;
            i += 1;
            continue;
        }

        // Strings
        if b == b'\'' {
            in_single_string = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_double_string = true;
            i += 1;
            continue;
        }

        // Heredoc / nowdoc: <<<
        if b == b'<' && i + 2 < len && content[i + 1] == b'<' && content[i + 2] == b'<' {
            i += 3;
            while i < len && content[i] == b' ' {
                i += 1;
            }
            // Skip optional quote (nowdoc uses single quotes)
            if i < len && (content[i] == b'\'' || content[i] == b'"') {
                i += 1;
            }
            let id_start = i;
            while i < len && (content[i].is_ascii_alphanumeric() || content[i] == b'_') {
                i += 1;
            }
            if i > id_start {
                heredoc_id = &content[id_start..i];
                in_heredoc = true;
                // Skip closing quote
                if i < len && (content[i] == b'\'' || content[i] == b'"') {
                    i += 1;
                }
                while i < len && content[i] != b'\n' {
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            }
            continue;
        }

        // A variable, which an assignment may write to a global.  Its
        // name is skipped whole, so none of it reads as a keyword.  The
        // parameters of a declaration, between its keyword and its body,
        // are not assigned.
        if GLOBALS && b == b'$' {
            let start = i + 1;
            i = start;
            while i < len && is_variable_name_byte(content[i]) {
                i += 1;
            }
            if i > start
                && !content[start].is_ascii_digit()
                && !body_pending
                && is_assignment_at(content, i)
            {
                let name = String::from_utf8_lossy(&content[start - 1..i]);
                let globals = &mut result.globals;
                if (!in_body || globals.imported.iter().any(|seen| *seen == name))
                    && !globals.assigned.iter().any(|seen| *seen == name)
                {
                    globals.assigned.push(name.into_owned());
                }
            }
            continue;
        }

        // ── Keyword detection ───────────────────────────────────────
        // Only match at valid keyword boundaries to avoid matching
        // property accesses like `$node->class`.
        if is_keyword_boundary(content, i) {
            if GLOBALS
                && b == b'g'
                && content[i..].starts_with(b"global")
                && content.get(i + 6).is_some_and(u8::is_ascii_whitespace)
            {
                i += 6;
                read_global_names(content, &mut i, &mut result.globals.imported);
                continue;
            }

            if b == b'n'
                && i + 9 <= len
                && &content[i..i + 9] == b"namespace"
                && (i + 9 >= len
                    || content[i + 9].is_ascii_whitespace()
                    || content[i + 9] == b';'
                    || content[i + 9] == b'{')
            {
                i += 9;
                while i < len && content[i].is_ascii_whitespace() {
                    i += 1;
                }

                // Braced (`namespace Foo { ... }`) or semicolon form;
                // either way, read the name.
                let ns_start = i;
                while i < len {
                    let c = content[i];
                    if c.is_ascii_alphanumeric()
                        || c == b'_'
                        || c == b'\\'
                        || c.is_ascii_whitespace()
                    {
                        i += 1;
                    } else {
                        break;
                    }
                }
                namespace = content[ns_start..i]
                    .iter()
                    .filter(|&&c| !c.is_ascii_whitespace())
                    .map(|&c| c as char)
                    .collect();
                if !namespace.is_empty() && !namespace.ends_with('\\') {
                    namespace.push('\\');
                }
                imports.clear();
                import_offsets.clear();

                // A braced namespace ends at its closing brace.
                if SYMBOLS && i < len && content[i] == b'{' {
                    in_braced_namespace = true;
                    namespace_brace_depth = brace_depth;
                    brace_depth += 1;
                    i += 1;
                }
                continue;
            }

            // An import, outside every body: inside a class body `use`
            // names a trait, and after a closure's parameters it lists
            // captured variables, which start with `(` instead of a name.
            if SYMBOLS
                && !in_body
                && b == b'u'
                && content[i..].starts_with(b"use")
                && content.get(i + 3).is_some_and(u8::is_ascii_whitespace)
            {
                i += 3;
                if HEADERS {
                    read_imports(content, &mut i, &mut imports);
                } else {
                    import_offsets.push(i);
                }
                continue;
            }

            if let Some(keyword_len) = class_keyword_at(content, i) {
                let is_enum = b == b'e';
                i += keyword_len;
                if SYMBOLS && !in_body {
                    body_pending = true;
                }
                if let Some(name) = read_name(content, &mut i) {
                    let fqn = format!("{namespace}{name}");
                    if HEADERS {
                        let parents = read_parents(content, &mut i, is_enum, &namespace, &imports);
                        result.headers.push(ClassHeader {
                            fqn: fqn.clone(),
                            parents,
                        });
                    }
                    result.classes.push(fqn);
                }
                continue;
            }

            if SYMBOLS {
                // An anonymous class, `new class(…) {` or `new class{`,
                // which `class_keyword_at` leaves alone: its body still
                // holds methods, not functions.
                if !in_body
                    && b == b'c'
                    && content[i..].starts_with(b"class")
                    && matches!(content.get(i + 5), Some(b'(' | b'{'))
                {
                    body_pending = true;
                    i += 5;
                    continue;
                }

                // Only top-level declarations: depth 0 outside a braced
                // namespace, or directly inside the braced namespace.
                let is_top_level = || {
                    if in_braced_namespace {
                        brace_depth == namespace_brace_depth + 1
                    } else {
                        brace_depth == 0
                    }
                };

                // function (standalone — not inside a class-like or
                // function body)
                if b == b'f'
                    && i + 8 <= len
                    && &content[i..i + 8] == b"function"
                    && (i + 8 >= len
                        || content[i + 8].is_ascii_whitespace()
                        || content[i + 8] == b'(')
                {
                    i += 8;
                    // Skip `use function …;` import statements — these
                    // are not function declarations.
                    if is_preceded_by_use(content, i - 8) {
                        skip_use_statement(content, &mut i);
                    } else if HEADERS && in_body {
                        let mut j = i;
                        skip_whitespace(content, &mut j);
                        if content.get(j) == Some(&b'&') {
                            j += 1;
                        }
                        if let Some(name) = read_name(content, &mut j) {
                            push_method_name(&mut result.methods, name);
                            i = j;
                        }
                    } else if !in_body {
                        body_pending = true;
                        // Skip `function (` — that's a closure, not a named function.
                        let mut j = i;
                        while j < len && content[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if j < len && content[j] == b'(' {
                            // Anonymous function / closure — skip.
                            i = j;
                        } else if let Some(name) = read_name(content, &mut i) {
                            result.functions.push(format!("{namespace}{name}"));
                        }
                    }
                    continue;
                }

                // define('NAME', ...)
                if b == b'd'
                    && i + 6 <= len
                    && &content[i..i + 6] == b"define"
                    && (i + 6 < len && content[i + 6] == b'(')
                {
                    i += 7; // skip `define(`
                    while i < len && content[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    // Read the constant name from the string argument.
                    if let Some(name) = read_define_name(content, &mut i) {
                        result.constants.push(name.to_string());
                    }
                    continue;
                }

                // class_alias(Original::class, 'Alias'), outside every
                // function and class body, where it runs as the file is
                // included.
                if !in_body
                    && (b | 0x20) == b'c'
                    && content.len() >= i + 11
                    && content[i..i + 11].eq_ignore_ascii_case(b"class_alias")
                {
                    let mut j = i + 11;
                    skip_whitespace(content, &mut j);
                    if content.get(j) == Some(&b'(') {
                        i = j + 1;
                        if !HEADERS {
                            for &offset in &import_offsets {
                                let mut at = offset;
                                read_imports(content, &mut at, &mut imports);
                            }
                            import_offsets.clear();
                        }
                        if let Some(alias) = read_class_alias(content, &mut i, &namespace, &imports)
                        {
                            result.class_aliases.push(alias);
                        }
                        continue;
                    }
                }

                // const NAME = ... (top-level only)
                if b == b'c'
                    && i + 5 <= len
                    && &content[i..i + 5] == b"const"
                    && (i + 5 >= len || content[i + 5].is_ascii_whitespace())
                {
                    i += 5;
                    // Skip `use const …;` import statements.
                    if is_preceded_by_use(content, i - 5) {
                        skip_use_statement(content, &mut i);
                    } else if is_top_level()
                        && let Some(name) = read_name(content, &mut i)
                    {
                        // Top-level const names are FQN with namespace.
                        result.constants.push(format!("{namespace}{name}"));
                    }
                    continue;
                }
            }
        }

        i += 1;
    }
}

/// The length of the `class`, `interface`, `trait` or `enum` keyword
/// starting at `i` and followed by whitespace, if there is one.
#[inline(always)]
fn class_keyword_at(content: &[u8], i: usize) -> Option<usize> {
    let keyword: &[u8] = match content[i] {
        b'c' => b"class",
        b'i' => b"interface",
        b't' => b"trait",
        b'e' => b"enum",
        _ => return None,
    };
    let end = i + keyword.len();
    (end <= content.len()
        && &content[i..end] == keyword
        && (end >= content.len() || content[end].is_ascii_whitespace()))
    .then_some(keyword.len())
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
            .rposition(|&c| !(c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80))
            .map_or(0, |pos| pos + 1);
        if let Ok(name) = std::str::from_utf8(&before[start..])
            && !name.is_empty()
        {
            methods.push(name.to_string());
        }
    }
}

/// Advance `i` past whitespace.
#[inline]
fn skip_whitespace(content: &[u8], i: &mut usize) {
    while *i < content.len() && content[*i].is_ascii_whitespace() {
        *i += 1;
    }
}

/// Read a possibly qualified name (`Foo`, `\Foo\Bar`, `namespace\Foo`),
/// or `None` when no name starts at `i`.
fn read_qualified<'a>(content: &'a [u8], i: &mut usize) -> Option<&'a str> {
    let start = *i;
    while *i < content.len() {
        let c = content[*i];
        if c.is_ascii_alphanumeric() || c == b'_' || c == b'\\' || c >= 0x80 {
            *i += 1;
        } else {
            break;
        }
    }
    let name = std::str::from_utf8(&content[start..*i]).ok()?;
    (!name.is_empty() && name != "\\").then_some(name)
}

/// Read the word at `i` if it is `keyword` (in any case) followed by
/// something other than a name character, and step past it.
fn eat_keyword(content: &[u8], i: &mut usize, keyword: &[u8]) -> bool {
    let end = *i + keyword.len();
    let matches = end <= content.len()
        && content[*i..end].eq_ignore_ascii_case(keyword)
        && content
            .get(end)
            .is_none_or(|&c| !(c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80));
    if matches {
        *i = end;
    }
    matches
}

/// Read the names of a `use` import statement, with `i` just past `use`,
/// into `imports` as (alias, FQN).  `use function` and `use const` import
/// no class and are skipped.
fn read_imports(content: &[u8], i: &mut usize, imports: &mut Vec<(String, String)>) {
    skip_whitespace(content, i);
    if eat_keyword(content, i, b"function") || eat_keyword(content, i, b"const") {
        skip_use_statement(content, i);
        return;
    }
    loop {
        skip_whitespace(content, i);
        let Some(name) = read_qualified(content, i) else {
            return;
        };
        skip_whitespace(content, i);
        if content.get(*i) == Some(&b'{') {
            // A group import: `use Foo\{Bar, Baz as Qux};`.
            *i += 1;
            let prefix = name.trim_start_matches('\\');
            loop {
                skip_whitespace(content, i);
                let skip =
                    eat_keyword(content, i, b"function") || eat_keyword(content, i, b"const");
                skip_whitespace(content, i);
                let Some(member) = read_qualified(content, i) else {
                    break;
                };
                let alias = read_alias(content, i);
                if !skip {
                    push_import(imports, &format!("{prefix}{member}"), alias);
                }
                skip_whitespace(content, i);
                if content.get(*i) == Some(&b',') {
                    *i += 1;
                    continue;
                }
                break;
            }
            skip_whitespace(content, i);
            if content.get(*i) == Some(&b'}') {
                *i += 1;
            }
        } else {
            let alias = read_alias(content, i);
            push_import(imports, name.trim_start_matches('\\'), alias);
        }
        skip_whitespace(content, i);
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

/// Read an import's `as Alias`, if it has one.
fn read_alias<'a>(content: &'a [u8], i: &mut usize) -> Option<&'a str> {
    let save = *i;
    skip_whitespace(content, i);
    if eat_keyword(content, i, b"as") {
        skip_whitespace(content, i);
        if let Some(alias) = read_qualified(content, i) {
            return Some(alias);
        }
    }
    *i = save;
    None
}

/// Record an import of `fqn` under `alias`, or under its last segment.
fn push_import(imports: &mut Vec<(String, String)>, fqn: &str, alias: Option<&str>) {
    let alias = alias.unwrap_or_else(|| fqn.rsplit('\\').next().unwrap_or(fqn));
    imports.push((alias.to_string(), fqn.to_string()));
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
        skip_whitespace(content, i);
        if is_enum && content.get(*i) == Some(&b':') {
            *i += 1;
            skip_whitespace(content, i);
            read_qualified(content, i);
            continue;
        }
        if !(eat_keyword(content, i, b"extends") || eat_keyword(content, i, b"implements")) {
            return parents;
        }
        loop {
            skip_whitespace(content, i);
            let Some(name) = read_qualified(content, i) else {
                break;
            };
            parents.push(resolve_header_name(name, namespace, imports));
            skip_whitespace(content, i);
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

/// Advance `i` past the rest of a `use function` / `use const` import so
/// the names it lists are not mistaken for declarations.
#[inline]
fn skip_use_statement(content: &[u8], i: &mut usize) {
    let len = content.len();
    while *i < len && content[*i] != b';' && content[*i] != b'\n' {
        *i += 1;
    }
    if *i < len && content[*i] == b';' {
        *i += 1;
    }
}

/// SIMD-accelerated pre-screening: check whether the content contains
/// any of the class-like keywords.
#[inline]
fn has_class_keyword(content: &[u8]) -> bool {
    memmem::find(content, b"class").is_some()
        || memmem::find(content, b"interface").is_some()
        || memmem::find(content, b"trait").is_some()
        || memmem::find(content, b"enum").is_some()
}

/// SIMD-accelerated pre-screening: check whether the content contains
/// any keyword relevant to symbol extraction (classes, functions,
/// constants).
#[inline]
fn has_any_keyword(content: &[u8]) -> bool {
    memmem::find(content, b"class").is_some()
        || memmem::find(content, b"interface").is_some()
        || memmem::find(content, b"trait").is_some()
        || memmem::find(content, b"enum").is_some()
        || memmem::find(content, b"function").is_some()
        || memmem::find(content, b"define").is_some()
        || memmem::find(content, b"const").is_some()
}

/// Whether `b` can be part of a variable name after its `$`.
#[inline]
fn is_variable_name_byte(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80
}

/// Whether the code at `i`, just past a variable, assigns to it: `=` or a
/// compound assignment such as `.=` or `??=`, but not a comparison or a
/// `=>`.
fn is_assignment_at(content: &[u8], mut i: usize) -> bool {
    skip_whitespace(content, &mut i);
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
/// keyword, into `names`, each once.  A variable variable names nothing.
fn read_global_names(content: &[u8], i: &mut usize, names: &mut Vec<String>) {
    loop {
        skip_whitespace(content, i);
        if content.get(*i) != Some(&b'$') {
            return;
        }
        let start = *i + 1;
        *i = start;
        while *i < content.len() && is_variable_name_byte(content[*i]) {
            *i += 1;
        }
        // PHP refuses to compile `global $this`, so it imports nothing.
        if *i > start && !content[start].is_ascii_digit() && &content[start..*i] != b"this" {
            let name = String::from_utf8_lossy(&content[start - 1..*i]);
            if !names.iter().any(|seen| *seen == name) {
                names.push(name.into_owned());
            }
        }
        skip_whitespace(content, i);
        if content.get(*i) != Some(&b',') {
            return;
        }
        *i += 1;
    }
}

/// Check if a character is a valid boundary (not part of an identifier).
#[inline]
fn is_boundary_char(c: u8) -> bool {
    !c.is_ascii_alphanumeric() && c != b'_' && c != b':' && c != b'$'
}

/// Find the next single-quote or backslash in a slice, returning the
/// offset and the byte found.  Uses `memchr` for SIMD acceleration.
#[inline]
fn memchr2_single_string(haystack: &[u8]) -> Option<(usize, u8)> {
    memchr::memchr2(b'\'', b'\\', haystack).map(|pos| (pos, haystack[pos]))
}

/// Find the next double-quote or backslash in a slice, returning the
/// offset and the byte found.  Uses `memchr` for SIMD acceleration.
#[inline]
fn memchr2_double_string(haystack: &[u8]) -> Option<(usize, u8)> {
    memchr::memchr2(b'"', b'\\', haystack).map(|pos| (pos, haystack[pos]))
}

/// Check whether the keyword at position `i` is preceded by `use `
/// (with optional whitespace), indicating a `use function` or `use const`
/// import statement rather than a declaration.
fn is_preceded_by_use(content: &[u8], i: usize) -> bool {
    if i < 4 {
        return false;
    }
    // Walk backwards over whitespace.
    let mut j = i - 1;
    while j > 0 && content[j].is_ascii_whitespace() {
        j -= 1;
    }
    // Check for `use` (the 'e' is at j, 'u' at j-2).
    if j >= 2 && &content[j - 2..=j] == b"use" {
        // Make sure `use` itself is at a keyword boundary (not part
        // of a longer identifier like `reuse`).
        if j - 2 == 0 || is_boundary_char(content[j - 3]) {
            return true;
        }
    }
    false
}

/// Check whether a keyword can start at this offset.
///
/// Rejects property accesses like `$node->class` and
/// `$node?->class` to avoid false positives.
#[inline]
fn is_keyword_boundary(content: &[u8], i: usize) -> bool {
    if i == 0 {
        return true;
    }

    let prev = content[i - 1];
    if !is_boundary_char(prev) {
        return false;
    }

    // Reject object/nullsafe property access: ->class, ?->class
    if prev == b'>' && i >= 2 {
        let prev2 = content[i - 2];
        if prev2 == b'-' || prev2 == b'?' {
            return false;
        }
    }

    true
}

/// Read the constant name from the first argument of a `define()` call.
///
/// Expects `i` to point at the first character after `define(` (with
/// optional whitespace already skipped).  Handles both single-quoted
/// and double-quoted string literals.  Returns the raw name string
/// (without quotes).
#[inline]
fn read_define_name<'a>(content: &'a [u8], i: &mut usize) -> Option<&'a str> {
    let len = content.len();
    if *i >= len {
        return None;
    }
    let quote = content[*i];
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    *i += 1; // skip opening quote
    let start = *i;
    while *i < len && content[*i] != quote {
        if content[*i] == b'\\' && *i + 1 < len {
            let next = content[*i + 1];
            if next == quote || next == b'\\' {
                // Escaped quote or escaped backslash — the name
                // contains a real escape sequence, which is unusual
                // for constant names.  Bail out.
                return None;
            }
            // A bare backslash (e.g. namespace separator in
            // 'App\Config\DB_HOST') is literal in single-quoted
            // strings and safe to include.
        }
        *i += 1;
    }
    if *i >= len {
        return None;
    }
    let name = &content[start..*i];
    *i += 1; // skip closing quote
    std::str::from_utf8(name).ok()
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
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80)
        });
    valid.then(|| alias.to_string())
}

/// The name and value of a named argument (`alias: 'Foo'`), or `None` for
/// a positional one.
fn named_argument(argument: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = memchr(b':', argument)?;
    let name = argument[..colon].trim_ascii_end();
    let is_name = !name.is_empty()
        && name
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80);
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

/// Read a class/interface/trait/enum name after the keyword.
///
/// Skips whitespace, then reads an identifier.  Returns `None` for
/// keywords like `extends`/`implements` that can follow `class` in
/// anonymous class expressions (`new class extends Foo {}`).
#[inline]
fn read_name<'a>(content: &'a [u8], i: &mut usize) -> Option<&'a str> {
    let len = content.len();

    while *i < len && content[*i].is_ascii_whitespace() {
        *i += 1;
    }

    let start = *i;

    // Read identifier characters
    while *i < len {
        let c = content[*i];
        if c.is_ascii_alphanumeric() || c == b'_' {
            *i += 1;
        } else {
            break;
        }
    }

    if *i == start {
        return None;
    }

    let name = &content[start..*i];

    // Skip keywords that appear in anonymous class expressions
    if name == b"extends" || name == b"implements" {
        return None;
    }

    std::str::from_utf8(name).ok()
}

#[cfg(test)]
#[path = "lexer_tests.rs"]
mod tests;

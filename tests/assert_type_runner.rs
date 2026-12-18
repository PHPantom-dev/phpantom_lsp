//! PHPStan `assertType()` fixture runner.
//!
//! This harness processes PHP files from PHPStan's `assertType()` corpora
//! (`nsrt/`, and the `data/` fixtures its type-inference tests run under the
//! default configuration) and from Psalm's extracted assertions.
//! Each file contains calls like `assertType('expected_type', $expr)`.
//! The runner:
//!
//! 1. Parses the PHP source to find every `assertType()` call.
//! 2. Transforms each call into `$__phpantom_assert_N = expr;` so that
//!    the expression result is assigned to a variable we can hover on,
//!    followed by `unset($__phpantom_assert_N);` when the call is a
//!    statement of its own, so the variable is out of scope again for
//!    the code after it.
//! 3. Opens the transformed source in a test backend.
//! 4. Hovers on each `$__phpantom_assert_N` variable to resolve its type.
//! 5. Compares the hover type against the expected type string.
//!
//! Files are placed in `tests/phpstan_nsrt/`, `tests/phpstan_data/` (laid
//! out like upstream's `tests/PHPStan/`, minus the `data/` segment) or
//! `tests/psalm_assertions/`, and picked up automatically by
//! `datatest_stable`. Lines containing `assertNativeType` are ignored
//! (PHPantom does not track native vs PHPDoc types separately).
//! Fixtures ported from other analysers' test suites live in
//! `tests/phoxite/`, `tests/mago/`, `tests/mir/` and `tests/pun/`, each with a README
//! saying where they came from.
//!
//! The fixtures ported from PHPStan's Symfony, Doctrine, and PHPUnit
//! extensions (`tests/phpstan_symfony/data/`, `tests/phpstan_doctrine/data/`,
//! `tests/phpstan_phpunit/data/`) need a project around them: the framework classes, and the configuration a
//! booted application would answer from. So do the WordPress stubs' own
//! type tests (`tests/wordpress_stubs/data/`), which run against the
//! stubs as a stub path, and Larastan's (`tests/larastan/data/`, with the
//! assertions in its application's commands under
//! `tests/larastan/app/Console/`). A fixture inside a directory
//! holding a `composer.json` is opened in a backend rooted at that
//! directory (see `tests/support/fixture_project.rs`).
//!
//! To skip an assertion that PHPantom cannot yet handle, add `// SKIP`
//! on the same line as the `assertType()` call.
//!
//! A file that tests Laravel support outside `tests/larastan/` says so with
//! a `// requires: laravel` line, and a build without the feature skips it.
//!
//! Expected types are matched exactly, modulo the cosmetic spellings
//! `normalize_type` canonicalizes. In particular a scalar literal is not
//! interchangeable with its base type: an assertion expecting `string`
//! fails against `'foo'`. Where PHPantom resolves a value more precisely
//! than the upstream corpus does, record the precise type and say so in a
//! comment; where it is *less* precise, keep the upstream expectation and
//! mark the line `// SKIP` so the gap stays visible instead of being
//! absorbed by a lenient comparison.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

#[path = "support/fixture_project.rs"]
mod fixture_project;

// ─── Assertion extraction ───────────────────────────────────────────────────

/// A single `assertType('expected', expr)` call found in the source.
#[derive(Debug)]
struct AssertTypeCall {
    /// The expected type string from the first argument.
    expected: String,
    /// The raw expression text from the second argument.
    expr: String,
    /// 1-based line number in the original source.
    original_line: usize,
    /// Number of source lines the call spans (1 unless it is multi-line).
    line_count: usize,
    /// Byte range of the call within its line, from the function name to
    /// the closing `)`, for a call on a single line.  The call is replaced
    /// in place so the code around it keeps running: an assertion inside
    /// `(fn () => assertType(…, $this))->call($foo)` must still see the
    /// `$this` that `call()` binds.
    in_line: Option<(usize, usize)>,
}

/// Extract all `assertType()` calls from the PHP source.
///
/// This uses a simple text-based parser rather than a full AST walk,
/// since the PHPStan test files follow a very consistent format:
/// `assertType('expected', expr);`
///
/// Handles:
/// - Single-quoted and double-quoted expected strings
/// - `Foo::class` as expected type (resolved to the class name)
/// - `sprintf('$this(%s)', self::class)`, with `Foo::class` arguments
/// - Nested parentheses in the expression argument
/// - Multi-line assertType calls (rare but possible)
fn extract_assert_type_calls(source: &str) -> Vec<AssertTypeCall> {
    let mut results = Vec::new();
    let lines: Vec<&str> = source.lines().collect();

    let mut i = 0;
    let mut in_block_comment = false;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        // Skip the lines of a `/* … */` block comment, whatever they start
        // with: upstream comments out whole blocks of assertions this way.
        if in_block_comment {
            in_block_comment = !trimmed.contains("*/");
            i += 1;
            continue;
        }
        if trimmed.starts_with("/*") && !trimmed.contains("*/") {
            in_block_comment = true;
            i += 1;
            continue;
        }

        // Skip lines with SKIP annotation.
        if trimmed.contains("// SKIP") || trimmed.contains("/* SKIP */") {
            i += 1;
            continue;
        }

        // Skip commented-out lines (the assertType call is not active code).
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") {
            i += 1;
            continue;
        }

        // Skip assertNativeType calls.
        if trimmed.contains("assertNativeType") && !trimmed.contains("assertType") {
            i += 1;
            continue;
        }

        // Look for assertType( calls.
        if let Some(call_start) = find_assert_type_start(trimmed) {
            let after_paren = &trimmed[call_start..];

            // Collect the full call text, potentially spanning multiple lines.
            let (call_text, lines_consumed) = collect_call_text(after_paren, &lines, i);

            if let Some(mut parsed) = parse_assert_type_call(&call_text, source, &lines, i) {
                parsed.line_count = lines_consumed;
                if lines_consumed == 1
                    && let Some(close) = matching_close_paren(after_paren)
                {
                    let indent = line.len() - line.trim_start().len();
                    let name_start = trimmed[..call_start]
                        .rfind("assertType(")
                        .expect("the call starts with its name");
                    parsed.in_line = Some((indent + name_start, indent + call_start + close + 1));
                }
                results.push(parsed);
            }

            i += lines_consumed;
        } else {
            i += 1;
        }
    }

    results
}

/// Find the start index of `assertType(` in a trimmed line.
/// Returns the index right after the opening parenthesis.
fn find_assert_type_start(line: &str) -> Option<usize> {
    // Match both `assertType(` and `\PHPStan\Testing\assertType(`
    let patterns = ["assertType(", "\\PHPStan\\Testing\\assertType("];
    for pat in &patterns {
        if let Some(pos) = line.find(pat) {
            // Make sure it's not `assertNativeType`
            if pos > 0 && line[..pos].ends_with("Native") {
                continue;
            }
            return Some(pos + pat.len());
        }
    }
    None
}

/// Collect the full call text from `(` to matching `)`, potentially
/// spanning multiple source lines. Returns (call_text, lines_consumed).
fn collect_call_text(after_open_paren: &str, lines: &[&str], start_line: usize) -> (String, usize) {
    let mut text = after_open_paren.to_string();
    let mut depth: i32 = 1; // We're already past the opening `(`
    let mut consumed = 1;

    // Check if the call is complete on this line.
    for ch in after_open_paren.chars() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return (text, consumed);
                }
            }
            _ => {}
        }
    }

    // Multi-line: keep collecting.
    let mut line_idx = start_line + 1;
    while line_idx < lines.len() && depth > 0 {
        text.push('\n');
        text.push_str(lines[line_idx].trim());
        consumed += 1;

        for ch in lines[line_idx].chars() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return (text, consumed);
                    }
                }
                _ => {}
            }
        }

        line_idx += 1;
    }

    (text, consumed)
}

/// Parse the arguments of an `assertType(expected, expr)` call.
/// `call_text` starts right after `assertType(`.
fn parse_assert_type_call(
    call_text: &str,
    _source: &str,
    lines: &[&str],
    line_idx: usize,
) -> Option<AssertTypeCall> {
    let text = call_text.trim();

    // Parse the first argument (expected type).
    let (mut expected, mut rest) = match text
        .strip_prefix("sprintf(")
        .or_else(|| text.strip_prefix("\\sprintf("))
    {
        Some(args) => parse_sprintf_arguments(args, lines, line_idx)?,
        None => {
            let (expected, rest) = parse_first_argument(text)?;
            let is_class_constant = !text.starts_with(['\'', '"']);
            if is_class_constant {
                (class_constant_name(expected, lines, line_idx)?, rest)
            } else {
                (expected, rest)
            }
        }
    };
    // `Foo::class . '|null'` spells the expected type as a concatenation.
    while let Some(after_dot) = rest.trim_start().strip_prefix('.') {
        let (suffix, after) = parse_first_argument(after_dot.trim_start())?;
        expected.push_str(&suffix);
        rest = after;
    }

    // The rest should start with `,` after optional whitespace.
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(',')?;
    let rest = rest.trim_start();

    // Parse the second argument (expression) — everything up to the
    // closing `)` at depth 0.
    let expr = parse_second_argument(rest)?;

    Some(AssertTypeCall {
        expected,
        expr,
        original_line: line_idx + 1,
        line_count: 1,
        in_line: None,
    })
}

/// The class a `Name::class` argument names, given the `Name` it spells:
/// `self` and `static` are the enclosing class.
fn class_constant_name(name: String, lines: &[&str], line_idx: usize) -> Option<String> {
    if matches!(name.as_str(), "self" | "static") {
        return enclosing_class_name(lines, line_idx);
    }
    Some(name)
}

/// Parse the arguments of an expected type spelled
/// `sprintf('$this(%s)', self::class)`, which `args` starts right after
/// `sprintf(`: the format, with each `%s` replaced by the class the matching
/// `Name::class` argument names. Returns the type and the text after the
/// closing `)`, or `None` for a format or argument this does not read.
fn parse_sprintf_arguments<'t>(
    args: &'t str,
    lines: &[&str],
    line_idx: usize,
) -> Option<(String, &'t str)> {
    let args = args.trim_start();
    if !args.starts_with(['\'', '"']) {
        return None;
    }
    let (format, mut rest) = parse_first_argument(args)?;
    if format.replace("%s", "").contains('%') {
        return None;
    }
    let mut classes = Vec::new();
    loop {
        let next = rest.trim_start();
        if let Some(after) = next.strip_prefix(')') {
            rest = after;
            break;
        }
        let next = next.strip_prefix(',')?.trim_start();
        if next.starts_with(['\'', '"']) {
            return None;
        }
        let (name, after) = parse_first_argument(next)?;
        classes.push(class_constant_name(name, lines, line_idx)?);
        rest = after;
    }
    let mut pieces = format.split("%s");
    let mut expected = pieces.next()?.to_string();
    let mut classes = classes.into_iter();
    for piece in pieces {
        expected.push_str(&classes.next()?);
        expected.push_str(piece);
    }
    classes.next().is_none().then_some((expected, rest))
}

/// The class-like declared nearest above `line_idx`, which is the one an
/// assertion's `self::class` names: fixtures declare one class after
/// another, each closing before the next opens.
fn enclosing_class_name(lines: &[&str], line_idx: usize) -> Option<String> {
    lines[..=line_idx].iter().rev().find_map(|line| {
        let mut words = line.split_whitespace();
        while let Some(word) = words.next() {
            if matches!(word, "class" | "interface" | "trait" | "enum") {
                let name: String = words
                    .next()?
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                return (!name.is_empty()).then_some(name);
            }
            if word.starts_with("//") || word.starts_with('*') {
                return None;
            }
        }
        None
    })
}

/// Byte offset of the `)` closing a call whose arguments start `text`,
/// skipping parentheses inside string literals.
fn matching_close_paren(text: &str) -> Option<usize> {
    let mut depth = 1;
    let mut string_char = None;
    let mut escaped = false;
    for (i, ch) in text.char_indices() {
        if let Some(quote) = string_char {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == quote {
                string_char = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => string_char = Some(ch),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse the first argument of assertType, which is either:
/// - A string literal: `'int'` or `"int"`
/// - A class constant: `Foo::class`
///
/// Returns (expected_type, remaining_text).
fn parse_first_argument(text: &str) -> Option<(String, &str)> {
    if text.starts_with('\'') || text.starts_with('"') {
        let quote = text.as_bytes()[0] as char;
        let rest = &text[1..];
        // Find closing quote, handling escaped quotes.
        let mut i = 0;
        let bytes = rest.as_bytes();
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2; // Skip escaped character.
                continue;
            }
            if bytes[i] == quote as u8 {
                return Some((unescape_php_string(&rest[..i], quote), &rest[i + 1..]));
            }
            i += 1;
        }
        None
    } else {
        // Look for `SomeClass::class` pattern.
        let class_suffix = "::class";
        if let Some(pos) = text.find(class_suffix) {
            let class_name = text[..pos].trim();
            let rest = &text[pos + class_suffix.len()..];
            return Some((class_name.to_string(), rest));
        }
        None
    }
}

/// Apply PHP's escapes for a quoted string literal's body: `\\` and the
/// escaped quote character collapse to one character, and any other
/// backslash is kept (`'Foo\Bar'` stays as written).
fn unescape_php_string(value: &str, quote: char) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(&next) = chars.peek()
            && (next == '\\' || next == quote)
        {
            out.push(next);
            chars.next();
            continue;
        }
        out.push(ch);
    }
    out
}

/// Parse the second argument — the expression to type-check.
/// Handles nested parentheses and stops at the closing `)` at depth 0.
fn parse_second_argument(text: &str) -> Option<String> {
    let mut depth: i32 = 0;
    let mut end = 0;
    let mut in_string = false;
    let mut string_char: char = '\'';
    let bytes = text.as_bytes();

    while end < bytes.len() {
        let ch = bytes[end] as char;

        if in_string {
            if ch == '\\' {
                end += 2;
                continue;
            }
            if ch == string_char {
                in_string = false;
            }
            end += 1;
            continue;
        }

        match ch {
            '\'' | '"' => {
                in_string = true;
                string_char = ch;
            }
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    let expr = text[..end].trim();
                    if expr.is_empty() {
                        return None;
                    }
                    return Some(expr.to_string());
                }
                depth -= 1;
            }
            _ => {}
        }
        end += 1;
    }

    None
}

// ─── Source transformation ──────────────────────────────────────────────────

/// The right-hand side for an assertion's expression: the expression itself,
/// parenthesised only when it holds a keyword operator outside any brackets.
/// `=` binds tighter than `and`, `or` and `xor`, so `$v = $a or $b` would
/// assign `$a` alone. Other expressions stay bare, so the walk sees the
/// assignment shape a user writes.
fn rhs(expr: &str) -> String {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let bytes = expr.as_bytes();
    for (i, ch) in expr.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ' ' if depth == 0 => {
                let word: String = expr[i + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .collect();
                let after = bytes.get(i + 1 + word.len()).copied();
                if matches!(word.to_ascii_lowercase().as_str(), "and" | "or" | "xor")
                    && matches!(after, Some(b' ' | b'(' | b'$'))
                {
                    return format!("({expr})");
                }
            }
            _ => {}
        }
    }
    expr.to_string()
}

/// Where an assertion landed in the transformed source.
struct AssertionSite {
    var_name: String,
    expected: String,
    /// 0-based line in the transformed source.
    line: u32,
    /// 1-based line in the original source.
    original_line: usize,
    /// See [`calls_closure_value`].
    calls_closure_value: bool,
}

/// Whether `expr` calls a closure value (`$f()`, `(function () {})()`)
/// rather than a function or method by name.  PHPStan reads the `void` a
/// named callee returns as `null`, but keeps a closure value's `void`.
fn calls_closure_value(expr: &str) -> bool {
    let expr = expr.trim();
    let callee_end = if let Some(rest) = expr.strip_prefix('$') {
        let name_len = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        1 + name_len
    } else if let Some(inner) = expr.strip_prefix('(') {
        let inner = inner.trim_start();
        let is_closure = ["function", "fn", "static"].iter().any(|kw| {
            inner
                .strip_prefix(kw)
                .is_some_and(|after| after.starts_with([' ', '(']))
        });
        if !is_closure {
            return false;
        }
        match matching_close_paren(&expr[1..]) {
            Some(close) => close + 2,
            None => return false,
        }
    } else {
        return false;
    };
    expr[callee_end..].trim_start().starts_with('(')
}

/// Transform the PHP source by replacing each `assertType(...)` call
/// with `$__phpantom_assert_N = expr;` so we can hover on the variable.
///
/// Returns the transformed source and where each assertion landed in it.
fn transform_source(source: &str, assertions: &[AssertTypeCall]) -> (String, Vec<AssertionSite>) {
    if assertions.is_empty() {
        return (source.to_string(), Vec::new());
    }

    // Build a map from original 1-based line number to assertion index.
    let mut line_to_assertions: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, a) in assertions.iter().enumerate() {
        line_to_assertions
            .entry(a.original_line)
            .or_default()
            .push(i);
    }

    let mut result = String::with_capacity(source.len());
    let mut assertion_locations: Vec<AssertionSite> = Vec::new();
    let mut output_line: u32 = 0; // 0-based line counter in output
    // A multi-line call is replaced as a whole on its first line, so the
    // original lines it continues onto must not be copied through.
    let mut skip_until = 0;

    for (line_idx, line) in source.lines().enumerate() {
        let original_line_1based = line_idx + 1;

        if original_line_1based <= skip_until {
            continue;
        }

        if let Some(indices) = line_to_assertions.get(&original_line_1based) {
            for &idx in indices {
                let a = &assertions[idx];
                let var_name = format!("$__phpantom_assert_{}", idx);
                // An assertion that is a statement of its own is followed
                // by an `unset()`, so the variable is gone again by the
                // next statement: `get_defined_vars()` must not list it.
                let replacement = match a.in_line {
                    Some((start, end)) => {
                        // The name may be qualified (`\PHPStan\Testing\assertType`).
                        let before = line[..start]
                            .trim_end_matches(|c: char| c.is_alphanumeric() || "_\\".contains(c));
                        let after = &line[end..];
                        match after.trim_start().strip_prefix(';') {
                            Some(rest) if before.trim().is_empty() => format!(
                                "{before}{var_name} = {}; unset({var_name});{rest}",
                                rhs(&a.expr)
                            ),
                            _ => format!("{before}{var_name} = {}{after}", rhs(&a.expr)),
                        }
                    }
                    None => {
                        // Preserve indentation from the original line.
                        let indent = &line[..line.len() - line.trim_start().len()];
                        format!("{indent}{var_name} = {}; unset({var_name});", rhs(&a.expr))
                    }
                };
                result.push_str(&replacement);
                result.push('\n');

                assertion_locations.push(AssertionSite {
                    calls_closure_value: calls_closure_value(&a.expr),
                    var_name,
                    expected: a.expected.clone(),
                    line: output_line,
                    original_line: a.original_line,
                });
                output_line += replacement.lines().count() as u32;
                skip_until = skip_until.max(a.original_line + a.line_count - 1);
            }
        } else {
            result.push_str(line);
            result.push('\n');
            output_line += 1;
        }
    }

    (result, assertion_locations)
}

// ─── Type comparison ────────────────────────────────────────────────────────

/// Rewrite double-quoted string literals to single quotes.
///
/// PHPStan and Psalm always render a string literal with single quotes,
/// while PHPantom keeps the literal's source spelling, so `$a = "hello"`
/// resolves to `"hello"` and `$b = 'hello'` to `'hello'`. Only the quote
/// style differs, so canonicalize it on both sides and let upstream
/// expectations port verbatim.
///
/// Literals containing a backslash or a single quote are left untouched:
/// PHP's escape rules differ between the two quote styles, so rewriting
/// those would change which value the literal denotes.
fn canonicalize_literal_quotes(ty: &str) -> String {
    let mut result = String::with_capacity(ty.len());
    let mut rest = ty;

    while let Some(open) = rest.find('"') {
        result.push_str(&rest[..open]);
        let after = &rest[open + 1..];

        let Some(close) = after.find('"') else {
            result.push_str(&rest[open..]);
            return result;
        };

        let content = &after[..close];
        let quote = if content.contains('\\') || content.contains('\'') {
            '"'
        } else {
            '\''
        };
        result.push(quote);
        result.push_str(content);
        result.push(quote);

        rest = &after[close + 1..];
    }

    result.push_str(rest);
    result
}

/// `ty` with each `\\` and `\'` inside a single-quoted literal replaced by
/// a control character, so a scan that ends the literal at the next `'`
/// finds its real end. Both sides of a comparison go through this, so the
/// placeholders never need to be put back.
fn hide_single_quoted_escapes(ty: &str) -> String {
    let mut out = String::with_capacity(ty.len());
    let mut quote: Option<char> = None;
    let mut chars = ty.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Some('\'') if ch == '\\' => match chars.next() {
                Some('\\') => out.push('\u{2}'),
                Some('\'') => out.push('\u{1}'),
                Some(other) => {
                    out.push(ch);
                    out.push(other);
                }
                None => out.push(ch),
            },
            Some(q) if ch == q => {
                quote = None;
                out.push(ch);
            }
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Normalize a type string for comparison.
///
/// PHPStan and PHPantom may format the same type differently. This
/// function canonicalizes both sides so that cosmetic differences
/// (spacing, leading backslash, FQN vs short name, `?T` vs `T|null`,
/// literal quote style) don't cause spurious failures.
fn normalize_type(ty: &str) -> String {
    let mut s = canonicalize_literal_quotes(ty.trim());

    // Hide the escapes inside single-quoted literals (`'foo\'s bar'`) from
    // the scanners below, which end a literal at the next quote character.
    s = hide_single_quoted_escapes(&s);

    // Strip leading backslash from FQN types.
    if s.starts_with('\\') {
        s = s[1..].to_string();
    }

    // Normalize `?T` to `T|null`.
    if s.starts_with('?') && !s.contains('|') {
        s = format!("{}|null", &s[1..]);
    }

    // Normalize whitespace around `|` and `&`.
    s = s.replace(" | ", "|").replace(" & ", "&");

    // PHPStan spells a truthy `mixed` as `mixed` minus every falsy value;
    // PHPantom names the same type `non-empty-mixed`.
    s = s.replace("mixed~(0|0.0|''|'0'|array{}|false|null)", "non-empty-mixed");

    // Normalize callable return type syntax: `Closure(int): bool` → `Closure(int):bool`.
    s = s.replace("): ", "):");

    // Normalize shape syntax: `object{key: type}` → `object{key:type}`.
    // Remove spaces after colons inside curly braces.
    {
        let mut normalized = String::with_capacity(s.len());
        let mut brace_depth = 0i32;
        let mut cs = s.chars().peekable();
        while let Some(ch) = cs.next() {
            match ch {
                '{' => {
                    brace_depth += 1;
                    normalized.push(ch);
                }
                '}' => {
                    brace_depth -= 1;
                    normalized.push(ch);
                }
                ':' if brace_depth > 0 => {
                    normalized.push(':');
                    // Skip whitespace after colon inside shapes.
                    while cs.peek() == Some(&' ') {
                        cs.next();
                    }
                }
                ',' if brace_depth > 0 => {
                    normalized.push(',');
                    // Skip whitespace after comma inside shapes.
                    while cs.peek() == Some(&' ') {
                        cs.next();
                    }
                }
                _ => normalized.push(ch),
            }
        }
        s = normalized;
    }

    // Normalize `array<int, string>` vs `array<int,string>` etc.
    // Remove spaces after commas inside angle brackets.
    let mut result = String::with_capacity(s.len());
    let mut angle_depth = 0i32;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '<' => {
                angle_depth += 1;
                result.push(ch);
            }
            '>' => {
                angle_depth -= 1;
                result.push(ch);
            }
            ',' if angle_depth > 0 => {
                result.push(',');
                // Skip whitespace after comma inside generics.
                while chars.peek() == Some(&' ') {
                    chars.next();
                }
                // Add exactly one space for readability.
                result.push(' ');
            }
            _ => result.push(ch),
        }
    }

    let result = expand_array_key(&expand_nested_nullable(&list_shapes_as_array(&result)))
        // PHPantom may print an `array-key` key as `string|int`, which the
        // `array<int|string, V>` rewrites below would otherwise miss.
        .replace("array<string|int, ", "array<int|string, ")
        .replace("array<never, never>", "array{}")
        .replace("list<never>", "array{}")
        .replace("non-negative-int", "int<0, max>")
        .replace("non-positive-int", "int<min, 0>")
        .replace("positive-int", "int<1, max>")
        .replace("negative-int", "int<min, -1>")
        // PHPStan tells a `mixed` key written out apart from the implicit
        // one of `array<V>`, though both are the same type.
        .replace("array<mixed, ", "array<")
        .replace("array<mixed, mixed>", "array")
        .replace("array<mixed>", "array")
        .replace("list<mixed>", "list")
        .replace("iterable<mixed, mixed>", "iterable")
        .replace("iterable<mixed>", "iterable")
        .replace("non-empty-array<int|string, ", "non-empty-array<")
        .replace("non-empty-array<array-key, ", "non-empty-array<");
    canonicalize_union_spelling(&strip_nested_grouping_parens(
        &number_positional_shape_entries(&drop_sequential_shape_keys(&strip_template_scopes(
            &result,
        ))),
    ))
}

/// Spell a sealed list shape, Psalm's `list{int,string}`, as the
/// `array{int,string}` it is equal to. An array shape whose optional entries
/// all come last can only hold keys `0, 1, …` in order, so it is a list too:
/// `list{0: 'a', 1?: 'b'}` is `array{0: 'a', 1?: 'b'}`, and `list{}` is
/// `array{}`. A list shape with a `...` tail, or an optional entry ahead of a
/// required one, has no `array{…}` twin and is left alone.
///
/// Expects the output of the whitespace pass in [`normalize_type`].
fn list_shapes_as_array(ty: &str) -> String {
    const OPEN: &str = "list{";
    let mut out = String::with_capacity(ty.len());
    let mut rest = ty;
    while let Some(at) = rest.find(OPEN) {
        let prefixed = rest[..at]
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '\\'));
        let body_start = at + OPEN.len();
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        let mut body_end = None;
        for (i, ch) in rest[body_start..].char_indices() {
            if let Some(q) = quote {
                if ch == q {
                    quote = None;
                }
                continue;
            }
            match ch {
                '\'' | '"' => quote = Some(ch),
                '{' | '<' | '(' | '[' => depth += 1,
                '}' if depth == 0 => {
                    body_end = Some(body_start + i);
                    break;
                }
                '}' | '>' | ')' | ']' => depth -= 1,
                _ => {}
            }
        }
        let Some(body_end) = body_end else {
            break;
        };
        let body = &rest[body_start..body_end];
        let has_array_twin = !body.contains("...") && optional_entries_trail(body);
        out.push_str(&rest[..at]);
        out.push_str(if !prefixed && has_array_twin {
            "array{"
        } else {
            OPEN
        });
        out.push_str(&list_shapes_as_array(body));
        out.push('}');
        rest = &rest[body_end + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether no required entry of a shape body follows an optional one.
fn optional_entries_trail(body: &str) -> bool {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut entry_start = 0;
    let mut seen_optional = false;
    let mut entries = Vec::new();
    for (i, ch) in body.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '{' | '<' | '(' | '[' => depth += 1,
            '}' | '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                entries.push(&body[entry_start..i]);
                entry_start = i + 1;
            }
            _ => {}
        }
    }
    entries.push(&body[entry_start..]);
    for entry in entries {
        let entry = entry.trim();
        let key_end = entry.find(':').unwrap_or(0);
        let optional = entry[..key_end].ends_with('?')
            && entry[..key_end - 1].chars().all(|c| c.is_ascii_digit());
        if optional {
            seen_optional = true;
        } else if seen_optional && !entry.is_empty() {
            return false;
        }
    }
    true
}

/// Spell `array-key` as the `int|string` union it stands for, which is how
/// PHPStan prints it (`list<(int|string)>`).
fn expand_array_key(ty: &str) -> String {
    const KEYWORD: &str = "array-key";
    let is_name_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '\\');
    let mut out = String::with_capacity(ty.len());
    let mut rest = ty;
    while let Some(at) = rest.find(KEYWORD) {
        let before = rest[..at].chars().last().or(out.chars().last());
        let after = rest[at + KEYWORD.len()..].chars().next();
        out.push_str(&rest[..at]);
        if before.is_some_and(is_name_char) || after.is_some_and(is_name_char) {
            out.push_str(KEYWORD);
        } else {
            out.push_str("int|string");
        }
        rest = &rest[at + KEYWORD.len()..];
    }
    out.push_str(rest);
    out
}

/// Drop the parentheses PHPStan puts around a union nested inside another
/// type (a shape value, a generic argument), `array{a:(float|int)}`, which
/// PHPantom prints bare, and the ones around an intersection in a union,
/// `(A&B)|false`, which `&` binding tighter makes redundant. Only a `(` in a
/// type position is a grouping one; the one opening a callable's parameter
/// list follows its name. The one around a callable's return type is kept,
/// as without it the return's union would read as the callable's own.
fn strip_nested_grouping_parens(ty: &str) -> String {
    let mut out = String::with_capacity(ty.len());
    let mut grouping: Vec<bool> = Vec::new();
    let mut quote: Option<char> = None;
    for ch in ty.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            out.push(ch);
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                out.push(ch);
            }
            '(' => {
                let head = out.trim_end();
                let is_grouping = !head.ends_with("):")
                    && head
                        .chars()
                        .last()
                        .is_none_or(|prev| matches!(prev, ':' | '<' | ',' | '{' | '|' | '&'));
                grouping.push(is_grouping);
                if !is_grouping {
                    out.push(ch);
                }
            }
            ')' => {
                if !grouping.pop().unwrap_or(false) {
                    out.push(ch);
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Give the positional entries of every `array{…}` that also spells out a
/// key the integer key they sit at, the way PHPStan prints such a shape:
/// `array{foo:17,'a'}` is `array{foo:17,0:'a'}`.
///
/// Expects the output of the whitespace pass in [`normalize_type`], where
/// shape entries are separated by a bare `,` and keyed as `key:value`.
fn number_positional_shape_entries(ty: &str) -> String {
    const OPEN: &str = "array{";
    let Some(start) = ty.find(OPEN) else {
        return ty.to_string();
    };
    let body_start = start + OPEN.len();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut body_end = None;
    for (i, ch) in ty[body_start..].char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '{' | '<' | '(' | '[' => depth += 1,
            '}' if depth == 0 => {
                body_end = Some(body_start + i);
                break;
            }
            '}' | '>' | ')' | ']' => depth -= 1,
            _ => {}
        }
    }
    let Some(body_end) = body_end else {
        return ty.to_string();
    };

    let entries: Vec<(Option<&str>, &str)> = split_top_level(&ty[body_start..body_end], ',')
        .into_iter()
        .map(|entry| match split_top_level(entry, ':').as_slice() {
            [key, value] => (Some(*key), *value),
            _ => (None, entry),
        })
        .collect();
    let mixed = entries.iter().any(|(key, _)| key.is_some())
        && entries.iter().any(|(key, _)| key.is_none());
    let body: Vec<String> = if mixed {
        let mut next: i64 = 0;
        entries
            .iter()
            .map(|(key, value)| {
                let value = number_positional_shape_entries(value);
                match key {
                    Some(key) => {
                        if let Ok(index) = key.parse::<i64>() {
                            next = next.max(index + 1);
                        }
                        format!("{key}:{value}")
                    }
                    None => {
                        next += 1;
                        format!("{}:{value}", next - 1)
                    }
                }
            })
            .collect()
    } else {
        entries
            .iter()
            .map(|(key, value)| {
                let value = number_positional_shape_entries(value);
                match key {
                    Some(key) => format!("{key}:{value}"),
                    None => value,
                }
            })
            .collect()
    };
    format!(
        "{}{}{}}}{}",
        &ty[..start],
        OPEN,
        body.join(","),
        number_positional_shape_entries(&ty[body_end + 1..])
    )
}

/// Rewrite a nested `?T` (`list<array<?string>>`) to the `T|null` PHPStan
/// prints. Only a plain class or keyword name is expanded: `?Foo<int>` would
/// need its own brackets to stay unambiguous, and neither side prints it.
fn expand_nested_nullable(ty: &str) -> String {
    if !ty.chars().skip(1).any(|c| c == '?') {
        return ty.to_string();
    }
    let is_name_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '\\';
    let mut out = String::with_capacity(ty.len() + 8);
    let mut chars = ty.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        let after_boundary = ty[..i]
            .chars()
            .next_back()
            .is_some_and(|prev| matches!(prev, '<' | ',' | ' ' | '{' | ':' | '('));
        if ch != '?' || !after_boundary {
            out.push(ch);
            continue;
        }
        let name_start = i + 1;
        let name_end = ty[name_start..]
            .find(|c: char| !is_name_char(c))
            .map_or(ty.len(), |n| name_start + n);
        let followed_by_args = ty[name_end..].starts_with(['<', '{', '[', '(']);
        if name_end == name_start || followed_by_args {
            out.push(ch);
            continue;
        }
        out.push_str(&ty[name_start..name_end]);
        out.push_str("|null");
        while chars.peek().is_some_and(|&(j, _)| j < name_end) {
            chars.next();
        }
    }
    out
}

/// Remove the scope PHPStan appends to a template type's name
/// (`T (method Foo::bar(), argument)`, `T of array (class Foo, parameter)`).
fn strip_template_scopes(ty: &str) -> String {
    let mut out = String::with_capacity(ty.len());
    let mut rest = ty;
    while let Some(pos) = [" (class ", " (method ", " (function "]
        .iter()
        .filter_map(|marker| rest.find(marker))
        .min()
    {
        out.push_str(&rest[..pos]);
        drop_template_bound(&mut out);
        // The scope can itself hold parentheses (`method Foo::bar()`), so
        // find the `)` that closes the one opened at `pos + 1`.
        let mut depth = 0i32;
        let close = rest[pos + 1..].char_indices().find_map(|(i, ch)| {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
            None
        });
        match close {
            Some(close) => rest = &rest[pos + 1 + close + 1..],
            None => {
                rest = &rest[pos..];
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Cut the ` of Bound` off a template whose scope was just stripped
/// (`T of Foo&Bar` → `T`): PHPantom names a template without its bound,
/// the same way PHPStan prints an unbounded one.
///
/// Walks back from the end of `out` at bracket depth zero, so a bound that
/// is itself generic (`TEvent of Event<TTopic>`) or a union (`T of A|B`) is
/// cut whole.
fn drop_template_bound(out: &mut String) {
    let bytes = out.as_bytes();
    let mut depth = 0i32;
    let mut i = bytes.len();
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b'>' | b'}' | b')' => depth += 1,
            b'<' | b'{' | b'(' | b',' if depth == 0 => return,
            b'<' | b'{' | b'(' => depth -= 1,
            b' ' if depth == 0 && out[..i].ends_with(" of") => {
                let name_end = i - " of".len();
                let is_name_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
                let name_start = out[..name_end]
                    .rfind(|c: char| !is_name_char(c))
                    .map_or(0, |n| n + 1);
                if name_start < name_end {
                    out.truncate(name_end);
                }
                return;
            }
            _ => {}
        }
    }
}

/// Split `ty` at the `|` separators that are not nested inside brackets,
/// braces, parentheses, or quotes.
fn split_top_level_union(ty: &str) -> Vec<&str> {
    split_top_level(ty, '|')
}

/// Canonicalize spellings of the same type that PHPStan and PHPantom
/// print differently: `callable(): mixed` is `callable`, `array-key` is
/// `int|string`, `array&callable` is `callable-array`, `mixed[]` and
/// `array<int|string, V>` are `array` and `array<V>`, `(A|B)` is `A|B`,
/// a union with `mixed` in it is `mixed`, and `array{}` beside a wider
/// `array` member adds nothing.
fn canonicalize_union_spelling(ty: &str) -> String {
    let mut ty = ty.trim();
    while ty.starts_with('(')
        && ty.ends_with(')')
        && split_top_level_union(&ty[1..ty.len() - 1]).len() > 1
        && ty[1..ty.len() - 1].chars().filter(|&c| c == '(').count()
            == ty[1..ty.len() - 1].chars().filter(|&c| c == ')').count()
    {
        ty = &ty[1..ty.len() - 1];
    }
    let canonical_member = |member: &str| -> String {
        let member = member.trim();
        match member {
            "callable():mixed" => "callable".to_string(),
            "Closure():mixed" => "Closure".to_string(),
            "array-key" => "int|string".to_string(),
            "array&callable():mixed" | "array&callable" => "callable-array".to_string(),
            "mixed[]" | "array<mixed>" | "array<mixed, mixed>" => "array".to_string(),
            _ => {
                for prefix in ["array<int|string, ", "array<array-key, "] {
                    if let Some(rest) = member.strip_prefix(prefix) {
                        if rest == "mixed>" {
                            return "array".to_string();
                        }
                        return format!("array<{rest}");
                    }
                }
                // A member of an intersection is spelled the same way
                // (`callable(): mixed&Iterator`).
                let parts = split_top_level(member, '&');
                if parts.len() > 1 {
                    return parts
                        .into_iter()
                        .map(|part| match part.trim() {
                            "callable():mixed" => "callable",
                            "Closure():mixed" => "Closure",
                            other => other,
                        })
                        .collect::<Vec<_>>()
                        .join("&");
                }
                member.to_string()
            }
        }
    };
    let members: Vec<String> = split_top_level_union(ty)
        .into_iter()
        .map(canonical_member)
        .collect();
    if members.len() > 1 && members.iter().any(|m| m == "mixed") {
        return "mixed".to_string();
    }
    // `scalar`, `number`, `numeric` and `true|false` are other spellings of
    // a union PHPStan prints member by member.
    let mut members: Vec<String> = members
        .into_iter()
        .flat_map(|m| match m.as_str() {
            "scalar" => ["bool", "float", "int", "string"]
                .map(String::from)
                .to_vec(),
            "number" => ["float", "int"].map(String::from).to_vec(),
            "numeric" => ["float", "int", "numeric-string"]
                .map(String::from)
                .to_vec(),
            _ => vec![m],
        })
        .collect();
    if members.iter().any(|m| m == "true") && members.iter().any(|m| m == "false") {
        members.retain(|m| m != "true" && m != "false");
        members.push("bool".to_string());
    }
    let has_wider_array = members
        .iter()
        .any(|m| m == "array" || m.starts_with("array<"));
    // One template narrowed two ways (`T of A|T of B`) is spelled `T|T` once
    // its bounds are cut, and the hover prints such a member once.
    let mut kept: Vec<String> = Vec::with_capacity(members.len());
    for member in members {
        if !(has_wider_array && member == "array{}") && !kept.contains(&member) {
            kept.push(member);
        }
    }
    kept.join("|")
}

/// Rewrite every `array{0:A,1:B}` whose keys run 0, 1, 2, … with none
/// optional to the positional `array{A,B}` spelling PHPStan prints.
///
/// Expects the output of the whitespace pass in [`normalize_type`], where
/// shape entries are separated by a bare `,` and keyed as `key:value`.
fn drop_sequential_shape_keys(ty: &str) -> String {
    const OPEN: &str = "array{";
    let Some(start) = ty.find(OPEN) else {
        return ty.to_string();
    };
    let body_start = start + OPEN.len();
    // Find the matching `}` and split the body at its top-level commas.
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut entries: Vec<&str> = Vec::new();
    let mut entry_start = body_start;
    let mut body_end = None;
    for (i, ch) in ty[body_start..].char_indices() {
        let i = body_start + i;
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '{' | '<' | '(' | '[' => depth += 1,
            '}' if depth == 0 => {
                entries.push(&ty[entry_start..i]);
                body_end = Some(i);
                break;
            }
            '}' | '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                entries.push(&ty[entry_start..i]);
                entry_start = i + 1;
            }
            _ => {}
        }
    }
    let Some(body_end) = body_end else {
        return ty.to_string();
    };

    let positional: Option<Vec<&str>> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            // A shape nested in a generic argument keeps the space after
            // each comma.
            let (key, value) = entry.trim_start().split_once(':')?;
            (key == index.to_string()).then_some(value)
        })
        .collect();
    let body = match positional {
        Some(values) if !values.is_empty() => values.join(","),
        _ => ty[body_start..body_end].to_string(),
    };
    format!(
        "{}{}{}}}{}",
        &ty[..start],
        OPEN,
        drop_sequential_shape_keys(&body),
        drop_sequential_shape_keys(&ty[body_end + 1..])
    )
}

/// Compare expected (PHPStan) type with actual (PHPantom hover) type.
/// Returns true if they match after normalization.
fn types_match(expected: &str, actual: &str) -> bool {
    // `*NEVER*` is how PHPStan prints the bottom type, at any nesting level
    // (`iterable<array<*NEVER*>>`).
    let ne = normalize_type(&expected.replace("*NEVER*", "never"));
    let na = normalize_type(actual);

    if ne == na {
        return true;
    }

    // `*ERROR*` is PHPStan's type for an expression it cannot resolve;
    // PHPantom's counterpart is `mixed`.
    if ne == "*ERROR*" && na == "mixed" {
        return true;
    }

    // Generator<K, V> is semantically equivalent to Generator<K, V, mixed, mixed>.
    // Normalize both sides to compare without trailing `mixed` params.
    let ne_gen = normalize_generator_params(&ne);
    let na_gen = normalize_generator_params(&na);
    if ne_gen == na_gen {
        return true;
    }

    // PHPStan uses FQN in expected types but PHPantom may use short names.
    // Try matching against just the short name of each component.
    let ne_short = shorten_fqn_components(&ne_gen);
    let na_short = shorten_fqn_components(&na_gen);

    if ne_short == na_short {
        return true;
    }

    // Union and intersection member order may differ, at any nesting level
    // (`list<bool|string>` against `list<string|bool>`).
    sort_members_deep(&ne_short) == sort_members_deep(&na_short)
}

/// Split `ty` at the `sep` characters that are not nested inside brackets,
/// braces, parentheses, or quotes.
fn split_top_level(ty: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut start = 0;
    for (i, ch) in ty.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '{' | '<' | '(' | '[' => depth += 1,
            '}' | '>' | ')' | ']' => depth -= 1,
            _ if ch == sep && depth == 0 => {
                parts.push(&ty[start..i]);
                start = i + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&ty[start..]);
    parts
}

/// `ty` with the members of every union and intersection in it sorted, the
/// ones nested inside type arguments and shape entries included.
fn sort_members_deep(ty: &str) -> String {
    let mut members: Vec<String> = split_top_level(ty, '|')
        .into_iter()
        .map(|member| {
            let mut parts: Vec<String> = split_top_level(member, '&')
                .into_iter()
                .map(sort_nested_members)
                .collect();
            parts.sort();
            parts.join("&")
        })
        .collect();
    members.sort();
    members.join("|")
}

/// [`sort_members_deep`] applied to every argument inside the brackets of a
/// single union member (`array<K, V>`, `array{a: V}`, `Closure(A): R`).
/// A shape entry's key stays as written; only its value is sorted.
fn sort_nested_members(member: &str) -> String {
    let mut out = String::with_capacity(member.len());
    let mut quote: Option<char> = None;
    let mut chars = member.char_indices();
    while let Some((i, ch)) = chars.next() {
        out.push(ch);
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        let close_char = match ch {
            '\'' | '"' => {
                quote = Some(ch);
                continue;
            }
            '<' => '>',
            '{' => '}',
            '(' => ')',
            '[' => ']',
            _ => continue,
        };
        let body_start = i + 1;
        let mut depth = 0i32;
        let mut inner_quote: Option<char> = None;
        let mut body_end = None;
        for (j, c) in member[body_start..].char_indices() {
            if let Some(q) = inner_quote {
                if c == q {
                    inner_quote = None;
                }
                continue;
            }
            match c {
                '\'' | '"' => inner_quote = Some(c),
                '{' | '<' | '(' | '[' => depth += 1,
                _ if c == close_char && depth == 0 => {
                    body_end = Some(body_start + j);
                    break;
                }
                '}' | '>' | ')' | ']' => depth -= 1,
                _ => {}
            }
        }
        let Some(body_end) = body_end else {
            out.push_str(&member[body_start..]);
            return out;
        };
        // A generic argument keeps the space the whitespace pass puts after
        // its comma, which would otherwise sort as part of its first member.
        let args: Vec<String> = split_top_level(&member[body_start..body_end], ',')
            .into_iter()
            .map(str::trim_start)
            .map(|arg| match split_top_level(arg, ':').as_slice() {
                [key, value] => format!("{key}:{}", sort_members_deep(value)),
                _ => sort_members_deep(arg),
            })
            .collect();
        out.push_str(&args.join(","));
        out.push(close_char);
        for _ in member[body_start..=body_end].chars() {
            chars.next();
        }
    }
    out
}

/// Shorten FQN components in a type string.
/// `App\Models\User|null` → `User|null`
/// `static(App\Models\User)` → `static(User)`
fn shorten_fqn_components(ty: &str) -> String {
    let mut result = String::new();
    let mut word = String::new();
    for ch in ty.chars() {
        if ch == '\\' {
            word.clear();
        } else if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            word.push(ch);
        } else {
            result.push_str(&word);
            word.clear();
            result.push(ch);
        }
    }
    result.push_str(&word);
    result
}

/// Strip trailing `, mixed` params from Generator types so that
/// `Generator<int, stdClass>` matches `Generator<int, stdClass, mixed, mixed>`.
fn normalize_generator_params(ty: &str) -> String {
    // Simple regex-free approach: find `Generator<...>` and strip trailing `, mixed` entries.
    let mut result = ty.to_string();
    while let Some(start) = result.find("Generator<") {
        let gen_start = start + "Generator<".len();
        // Find matching `>`.
        let mut depth = 1i32;
        let mut end = gen_start;
        for (i, ch) in result[gen_start..].char_indices() {
            match ch {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        end = gen_start + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let inner = &result[gen_start..end];
        let trimmed = inner.trim_end_matches(", mixed").trim_end_matches(",mixed");
        // A lone `mixed` key left in front of the value is the default a
        // one-argument `Generator<TValue>` already implies.
        let trimmed = match trimmed.strip_prefix("mixed, ") {
            Some(value) if split_top_level(value, ',').len() == 1 => value,
            _ => trimmed,
        };
        if trimmed != inner {
            let new = format!("Generator<{}>", trimmed);
            result = format!("{}{}{}", &result[..start], new, &result[end + 1..]);
        } else {
            break;
        }
    }
    result
}

// ─── Hover helpers ──────────────────────────────────────────────────────────

/// Extract plain text from a Hover response.
fn extract_hover_text(hover: &Hover) -> String {
    match &hover.contents {
        Contents::MarkupContent(mc) => mc.value.clone(),
        other => panic!("expected a markup hover, got {other:?}"),
    }
}

/// Extract the type string from a variable hover result.
///
/// PHPantom hover for variables outputs something like:
/// ```text
/// ```php
/// <?php
/// $varname = TypeHere
/// ```
/// ```
///
/// This function extracts `TypeHere`.
fn extract_type_from_hover(hover_text: &str, var_name: &str) -> Option<String> {
    // Look for `$varname = Type` pattern.
    // When a union type has multiple class-like members, the hover
    // renders each member as a separate code block:
    //   ```php
    //   $var = Foo
    //   ```
    //   ---
    //   ```php
    //   $var = Bar
    //   ```
    // Collect all such occurrences and join them with `|`.
    let pattern = format!("{} = ", var_name);
    let mut found_types: Vec<String> = Vec::new();

    for line in hover_text.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find(&pattern) {
            let after = &trimmed[pos + pattern.len()..];
            let ty = after.trim();
            if !ty.is_empty() && !found_types.contains(&ty.to_string()) {
                found_types.push(ty.to_string());
            }
        }
    }

    if !found_types.is_empty() {
        return Some(found_types.join("|"));
    }

    // Fallback: look for any `= Type` after the var name in the whole text.
    if let Some(pos) = hover_text.find(&pattern) {
        let after = &hover_text[pos + pattern.len()..];
        // Take until newline or end of code block.
        let ty = after.lines().next().unwrap_or("").trim();
        if !ty.is_empty() {
            return Some(ty.to_string());
        }
    }

    None
}

// ─── Test runner ────────────────────────────────────────────────────────────

/// A backend for the fixture at `path`, rooted at its project when it has
/// one (see [`fixture_project`]).
fn create_assert_type_backend(path: &Path) -> Backend {
    match project_root_of(path) {
        Some(root) => fixture_project::project_backend(&root),
        None => Backend::new_test_with_full_stubs(),
    }
}

/// The nearest directory above `path`, below `tests/`, that holds a
/// `composer.json`: the fixture project `path` belongs to.
fn project_root_of(path: &Path) -> Option<PathBuf> {
    fixture_project::absolute_path(path)
        .ancestors()
        .skip(1)
        .take_while(|dir| dir.file_name().is_some_and(|name| name != "tests"))
        .find(|dir| dir.join("composer.json").is_file())
        .map(Path::to_path_buf)
}

fn fixture_uri(path: &Path) -> String {
    let absolute = fixture_project::absolute_path(path);

    Uri::from_file_path(&absolute)
        .expect("assert-type fixture path should convert to a file URI")
        .to_string()
}

/// PHPStan's `PHPStan\Testing` functions, as PHPStan declares them.
///
/// The rewrite replaces only `assertType()`; the other assertions stay in
/// the fixture as calls.  Undeclared, they would be calls to an unknown
/// function, which could take its arguments by reference and so make
/// every variable passed to one unknowable from there on.
const TESTING_FUNCTIONS: &str = r#"<?php
namespace PHPStan\Testing;

/** @return mixed */
function assertType(string $type, mixed $value) { return null; }
/** @return mixed */
function assertNativeType(string $type, mixed $value) { return null; }
/** @return mixed */
function assertSuperType(string $superType, mixed $value) { return null; }
/** @return mixed */
function assertVariableCertainty(\PHPStan\TrinaryLogic $certainty, mixed $variable) { return null; }
"#;

/// Make [`TESTING_FUNCTIONS`] known to `backend`, from a file beside the
/// fixture at `path`.
fn declare_testing_functions(backend: &Backend, path: &Path) {
    let file =
        fixture_project::absolute_path(path).with_file_name("__phpstan_testing_functions.php");
    let uri = Uri::from_file_path(&file)
        .expect("assert-type fixture path should convert to a file URI")
        .to_string();
    backend.update_ast(&uri, TESTING_FUNCTIONS);
}

fn run_assert_type(path: &Path, content: String) -> datatest_stable::Result<()> {
    if !cfg!(feature = "laravel")
        && content
            .lines()
            .any(|line| line.trim() == "// requires: laravel")
    {
        eprintln!("SKIPPED: {} needs the `laravel` feature", path.display());
        return Ok(());
    }

    // Parse assertions from original source.
    let assertions = extract_assert_type_calls(&content);

    if assertions.is_empty() {
        eprintln!("WARNING: No assertType() calls found in {}", path.display());
        return Ok(());
    }

    // Transform the source: replace assertType() calls with variable assignments.
    let (transformed, locations) = transform_source(&content, &assertions);

    // Create backend and open the file.
    let backend = create_assert_type_backend(path);
    let uri = fixture_uri(path);
    // Register the transformed source as the open document, the way
    // `didOpen` does. Anything that re-reads the file (the body of a
    // by-reference callee, say) would otherwise get the fixture from disk,
    // whose offsets stop matching the parsed ones after the first rewritten
    // `assertType()` call.
    backend
        .open_files()
        .write()
        .insert(uri.clone(), std::sync::Arc::new(transformed.clone()));
    backend.update_ast(&uri, &transformed);
    declare_testing_functions(&backend, path);

    let mut failures: Vec<String> = Vec::new();
    let mut passed = 0;
    let mut skipped = 0;
    let is_psalm = path
        .components()
        .any(|component| component.as_os_str() == "psalm_assertions");

    let transformed_lines: Vec<&str> = transformed.lines().collect();
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(transformed.match_indices('\n').map(|(i, _)| i + 1))
        .collect();

    for AssertionSite {
        var_name,
        expected,
        line,
        original_line,
        calls_closure_value,
    } in &locations
    {
        // Find the column of the variable in the transformed source.
        let target_line = *line as usize;

        if target_line >= transformed_lines.len() {
            failures.push(format!(
                "  Line {} (original {}): transformed line out of range",
                line, original_line
            ));
            continue;
        }

        let line_text = transformed_lines[target_line];
        let col = line_text.find(var_name.as_str()).unwrap_or(0) as u32;

        // Hover on the variable.
        let position = Position {
            line: *line,
            character: col + 1, // +1 to land inside the variable name (past $)
        };

        let hover = backend.handle_hover(&uri, &transformed, position);

        match hover {
            Some(h) => {
                let hover_text = extract_hover_text(&h);
                match extract_type_from_hover(&hover_text, var_name) {
                    Some(actual_type) => {
                        // A variable cannot hold `void`: assigned a `void`
                        // call, it holds `null`.  The expression, read where
                        // it is written, tells the two apart.
                        let rhs_offset =
                            line_starts[target_line] + col as usize + var_name.len() + 3;
                        let actual_type = if *calls_closure_value
                            && actual_type == "null"
                            && backend
                                .expression_type_at(&uri, &transformed, rhs_offset as u32)
                                .as_deref()
                                == Some("void")
                        {
                            "void".to_string()
                        } else {
                            actual_type
                        };
                        // Psalm does not mark a closure that takes no
                        // `$this` the way PHPStan does.
                        let actual_type = if is_psalm {
                            actual_type.replace("static-Closure", "Closure")
                        } else {
                            actual_type
                        };
                        if types_match(expected, &actual_type) {
                            passed += 1;
                        } else {
                            failures.push(format!(
                                "  Line {} (original {}): expected `{}`, got `{}`",
                                line, original_line, expected, actual_type
                            ));
                        }
                    }
                    None => {
                        // Could not extract type from hover — might be unresolved.
                        if expected == "mixed" || expected == "*ERROR*" {
                            // Unresolved hover is acceptable for mixed/error types.
                            passed += 1;
                        } else {
                            failures.push(format!(
                                "  Line {} (original {}): expected `{}`, hover returned no type. Hover text: {}",
                                line, original_line, expected,
                                hover_text.chars().take(200).collect::<String>()
                            ));
                        }
                    }
                }
            }
            None => {
                if expected == "mixed" || expected == "*ERROR*" {
                    passed += 1;
                } else {
                    skipped += 1;
                    // No hover result — expression type could not be resolved.
                    failures.push(format!(
                        "  Line {} (original {}): expected `{}`, no hover result",
                        line, original_line, expected
                    ));
                }
            }
        }
    }

    let total = locations.len();
    eprintln!(
        "{}: {}/{} passed, {} failed, {} skipped",
        path.display(),
        passed,
        total,
        failures.len(),
        skipped
    );

    if !failures.is_empty() {
        let msg = format!(
            "{}: {}/{} assertions failed:\n{}",
            path.display(),
            failures.len(),
            total,
            failures.join("\n")
        );
        return Err(msg.into());
    }

    Ok(())
}

/// The corpora, each run as `datatest_stable::harness!` would. The harness
/// macro cannot leave an entry out, so `main` is written out to leave out a
/// corpus whose framework support the build does not compile.
fn main() -> std::process::ExitCode {
    use datatest_stable::data_source_kinds::*;
    use datatest_stable::test_kinds::*;

    let corpus = |root: &str| {
        datatest_stable::Requirements::new(
            run_assert_type.kind().resolve(run_assert_type),
            "run_assert_type".to_string(),
            root.resolve_data_source(),
            r"\.php$".to_string(),
        )
    };
    let mut roots = vec![
        "tests/phpstan_nsrt",
        "tests/psalm_assertions",
        "tests/phpstan_data",
        "tests/phpstan_phpunit/data",
        "tests/phoxite",
        "tests/mago",
        "tests/mir",
        "tests/pun",
    ];
    if cfg!(feature = "doctrine") {
        roots.push("tests/phpstan_doctrine/data");
    }
    if cfg!(feature = "laravel") {
        roots.push("tests/larastan/data");
        roots.push("tests/larastan/app/Console");
    }
    if cfg!(feature = "symfony") {
        roots.push("tests/phpstan_symfony/data");
    }
    if cfg!(feature = "wordpress") {
        roots.push("tests/wordpress_stubs/data");
    }
    let requirements: Vec<_> = roots.into_iter().map(corpus).collect();
    datatest_stable::runner(&requirements)
}

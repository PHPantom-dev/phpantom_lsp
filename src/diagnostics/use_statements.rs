//! How a file's `use` imports are found and picked apart.
//!
//! One scanner, several questions.  [`scan_use_statements`] walks the file
//! once; the wrappers here present its result in the shapes the callers ask
//! for: the diagnostics suppress a class-name report on an import line,
//! `completion::use_edit::analyze_use_block` places a *new* import, and
//! `code_actions::range_touches_use_import` tells whether a code action
//! request touches one.

use std::iter::Peekable;

use super::helpers::ByteRange;
use crate::text_scan::{
    CodeOffsets, find_byte, is_ident_byte, skip_php_comment, skip_php_trivia, skip_string_forward,
};

/// One `use` import statement.
pub(crate) struct UseStatementScan {
    /// Byte offset of the start of the statement's first line, leading
    /// indentation included.
    pub(crate) line_start: usize,
    /// Byte offset of the `use` keyword itself.
    pub(crate) keyword_start: usize,
    /// Byte offset of the end of the statement's last line, excluding a
    /// CRLF file's `\r`.  A statement with no `;` yet ends with its own
    /// text instead.
    pub(crate) end: usize,
    /// Whether the statement sits at import depth: brace depth 0, or depth
    /// 1 inside a `namespace Foo { … }` block.  A trait `use` in a class
    /// body is deeper, and so is the `@php use …;` a Blade template writes,
    /// since the virtual PHP inlines an island inside the wrapper function.
    pub(crate) top_level: bool,
}

/// How far a `use` statement reaches.
#[derive(Debug, PartialEq)]
enum UseExtent {
    /// To the `;` at this offset.
    Terminated(usize),
    /// It has no `;` yet, and its own text ends at this offset.
    Open(usize),
    /// It names nothing, or it is no import: a closure's `use (…)`, a trait
    /// `use` with an empty conflict block.
    None,
}

/// Scan `content` for `use` imports.
///
/// A statement may wrap over several lines: a group import (`use Foo\{`
/// through its closing `};`), or a plain import split across lines without
/// braces.  Either way it is followed until its terminating `;`, or, while
/// that is still missing, until the code that cannot be part of it.
pub(crate) fn scan_use_statements(content: &str) -> Vec<UseStatementScan> {
    let bytes = content.as_bytes();
    let mut statements = Vec::new();
    let mut offset: usize = 0;
    // Track brace depth so we can distinguish namespace-level `use`
    // imports (depth 0, or depth 1 inside `namespace Foo { … }`) from
    // trait `use` statements inside class/trait/enum bodies (depth >= 1
    // or >= 2 under a braced namespace).
    let mut brace_depth: usize = 0;
    let mut namespace_brace_depth: Option<usize> = None;
    // Where the last statement ended: a line before it is part of it.
    let mut statement_end: usize = 0;
    // Tells an unterminated import from prose in a comment.  Built for the
    // first one, since a complete file has none.
    // Kept with the offset its stretch of PHP starts at.
    let mut code_offsets: Option<(usize, Peekable<CodeOffsets>)> = None;
    let mut markup: Option<Vec<ByteRange>> = None;

    for line in content.split('\n') {
        let line_brace_depth = brace_depth;

        // Brace-depth tracking is crude but sufficient — we only need an
        // approximate depth to tell top-level from class-body.  We skip
        // braces inside strings and comments only to the extent that
        // single-line `//` and `#` comments are trimmed, which covers
        // the vast majority of real-world PHP.
        let line_bytes = line.as_bytes();
        let comment = line_bytes.iter().enumerate().position(|(at, byte)| {
            *byte == b'#' || (*byte == b'/' && line_bytes.get(at + 1) == Some(&b'/'))
        });
        let code = &line_bytes[..comment.unwrap_or(line.len())];

        let trimmed = line.trim_start();

        // Detect `namespace Foo {` so we know that depth 1 is still
        // "top-level" for use-import purposes.
        if trimmed.starts_with("namespace ") && code.contains(&b'{') {
            // The opening brace on this line will bump brace_depth;
            // record that the namespace block starts at the *current*
            // depth (before the brace is counted).
            namespace_brace_depth = Some(brace_depth);
        }

        for byte in code {
            match byte {
                b'{' => brace_depth += 1,
                b'}' => {
                    brace_depth = brace_depth.saturating_sub(1);
                    // If we've closed the namespace block, clear the marker.
                    if namespace_brace_depth == Some(brace_depth) {
                        namespace_brace_depth = None;
                    }
                }
                _ => {}
            }
        }

        if offset >= statement_end && (trimmed.starts_with("use ") || trimmed.starts_with("use\t"))
        {
            let keyword_start = offset + (line.len() - trimmed.len());
            let top_level = line_brace_depth == namespace_brace_depth.map_or(0, |d| d + 1);
            let markup = markup.get_or_insert_with(|| markup_ranges(content));
            let before = markup.partition_point(|&(start, _)| start <= keyword_start);
            let php_start = before.checked_sub(1).map_or(0, |last| markup[last].1);
            let extent = if keyword_start < php_start {
                UseExtent::None
            } else {
                use_extent(bytes, keyword_start + "use".len(), top_level)
            };
            let end = match extent {
                UseExtent::Terminated(semicolon) => {
                    let line_end = find_byte(bytes, semicolon, b'\n').unwrap_or(bytes.len());
                    // A CRLF file's line still carries its `\r`; the
                    // statement ends before it.
                    Some(semicolon + content[semicolon..line_end].trim_end_matches('\r').len())
                }
                UseExtent::Open(end) => {
                    if code_offsets.as_ref().is_none_or(|(at, _)| *at != php_start) {
                        let mut offsets = CodeOffsets::new(bytes);
                        offsets.skip_to(php_start);
                        code_offsets = Some((php_start, offsets.peekable()));
                    }
                    let (_, offsets) = code_offsets.as_mut().expect("set above");
                    while offsets.next_if(|&at| at < keyword_start).is_some() {}
                    (offsets.peek() == Some(&keyword_start)).then_some(end)
                }
                UseExtent::None => None,
            };
            if let Some(end) = end {
                statements.push(UseStatementScan {
                    line_start: offset,
                    keyword_start,
                    end,
                    top_level,
                });
                statement_end = end;
            }
        }

        offset += line.len() + 1; // +1 for the '\n' that `split` consumed
    }

    statements
}

/// The parts of `content` that are page text rather than PHP: what comes
/// before the first opening tag, and what lies between a `?>` and the next
/// one.
///
/// Text with no opening tag at all is taken for a piece of PHP.  Blade's
/// `@php` counts as an opening tag, since templates are scanned as written.
fn markup_ranges(content: &str) -> Vec<ByteRange> {
    let bytes = content.as_bytes();
    let mut ranges = Vec::new();
    let Some(mut at) = php_opener(content, 0) else {
        return ranges;
    };
    if at > 0 {
        ranges.push((0, at));
    }
    // Most files never leave PHP, and need no walk to tell.
    if !content[at..].contains("?>") {
        return ranges;
    }
    while at < bytes.len() {
        if bytes[at..].starts_with(b"?>") {
            let end = php_opener(content, at).unwrap_or(bytes.len());
            ranges.push((at, end));
            at = end;
        } else if matches!(bytes[at], b'\'' | b'"') {
            at = skip_string_forward(bytes, at);
        } else if let Some(end) = skip_php_comment(bytes, at) {
            // Unlike a block comment, a line comment ends at a `?>`.
            at = if bytes[at..].starts_with(b"/*") {
                end
            } else {
                content[at..end].find("?>").map_or(end, |close| at + close)
            };
        } else {
            at += 1;
        }
    }
    ranges
}

/// The offset of the first tag at or after `from` that opens PHP.
fn php_opener(content: &str, from: usize) -> Option<usize> {
    let rest = &content[from..];
    let tag = rest
        .match_indices("<?")
        .map(|(at, _)| at)
        .find(|&at| !rest[at..].starts_with("<?xml"));
    // Only a directive ahead of the tag matters.
    let directive = rest[..tag.unwrap_or(rest.len())]
        .match_indices("@php")
        .map(|(at, _)| at)
        .find(|&at| {
            !rest
                .as_bytes()
                .get(at + "@php".len())
                .is_some_and(|&byte| byte == b'(' || is_name_byte(byte))
        });
    directive.or(tag).map(|at| from + at)
}

/// Follow the `use` statement whose keyword ends at `from`, for as long as
/// each token can continue an import list.
fn use_extent(bytes: &[u8], from: usize, top_level: bool) -> UseExtent {
    /// What the statement needs next.
    #[derive(PartialEq)]
    enum Expect {
        Name,
        /// The name after an `as`.
        Alias,
        /// A `,`, an `as`, or the end of the list or statement.
        Separator,
    }

    let mut expect = Expect::Name;
    let mut at = from;
    // The end of the text known to belong to the statement.
    let mut end = None;
    // Set while the last token is a name that starts a line: where the
    // statement ends should that line turn out to be a statement of its own.
    let mut end_before_line: Option<Option<usize>> = None;
    let mut in_group = false;
    // A `function` or `const` modifier came before the name, and whether it
    // started a line.
    let mut modifier: Option<bool> = None;

    loop {
        let start = skip_php_trivia(bytes, at);
        let on_new_line = bytes[at.min(start)..start].contains(&b'\n');
        let token_end = start
            + bytes[start..]
                .iter()
                .take_while(|&&byte| is_name_byte(byte))
                .count();
        let token = &bytes[start..token_end];

        match bytes.get(start) {
            Some(b';') => return UseExtent::Terminated(start),
            Some(b',') if expect == Expect::Separator => {
                expect = Expect::Name;
                modifier = None;
                end_before_line = None;
                at = start + 1;
                end = Some(at);
            }
            Some(b'{') if expect == Expect::Separator && !in_group && bytes[at - 1] == b'\\' => {
                in_group = true;
                end_before_line = None;
                at = start + 1;
                // A group that is closed is read as a whole, so that a comma
                // missing between two members does not end it early.
                if let Some(close) = closed_group_end(bytes, at) {
                    at = close;
                } else {
                    expect = Expect::Name;
                }
                end = Some(at);
            }
            // A trait `use` opening its conflict-resolution block.
            Some(b'{') if expect == Expect::Separator && !in_group && !top_level => {
                let mut offsets = CodeOffsets::new(bytes);
                offsets.skip_to(start + 1);
                return match offsets.find(|&at| matches!(bytes[at], b';' | b'}')) {
                    Some(at) if bytes[at] == b';' => UseExtent::Terminated(at),
                    _ => UseExtent::None,
                };
            }
            Some(_) if !token.is_empty() => {
                match expect {
                    _ if on_new_line && is_bare_statement(token) => {
                        return open(end, end_before_line, on_new_line);
                    }
                    Expect::Name
                        if modifier.is_none()
                            && (in_group || end.is_none())
                            && (token.eq_ignore_ascii_case(b"function")
                                || token.eq_ignore_ascii_case(b"const")) =>
                    {
                        modifier = Some(on_new_line);
                        at = token_end;
                        continue;
                    }
                    Expect::Name | Expect::Alias => {
                        let starts_line = on_new_line || modifier == Some(true);
                        end_before_line = starts_line.then_some(end);
                        expect = Expect::Separator;
                    }
                    Expect::Separator if token.eq_ignore_ascii_case(b"as") => {
                        end_before_line = None;
                        expect = Expect::Alias;
                    }
                    // The `\` of a group set off from its prefix.
                    Expect::Separator if token == b"\\" => {}
                    // The comma before this name is still missing.
                    Expect::Separator if on_new_line && list_goes_on(bytes, token_end) => {
                        end_before_line = None;
                    }
                    Expect::Separator => return open(end, end_before_line, on_new_line),
                }
                at = token_end;
                end = Some(at);
            }
            _ => return open(end, end_before_line, on_new_line),
        }
    }
}

/// The extent of a statement that runs into a token it cannot continue with.
///
/// `end_before_line` is set when the token before that one is a name that
/// starts a line.  With the offending token on the same line, the line is a
/// statement of its own (`class Order`, `foo()`) that only looked like the
/// next name after a trailing comma, so the import ends ahead of it.
fn open(
    end: Option<usize>,
    end_before_line: Option<Option<usize>>,
    on_new_line: bool,
) -> UseExtent {
    let end = match end_before_line {
        Some(before) if !on_new_line => before,
        _ => end,
    };
    end.map_or(UseExtent::None, UseExtent::Open)
}

/// Whether `token` is a keyword that can be a statement all by itself, and
/// so is followed by a `;` just as the last name of an import list is.
fn is_bare_statement(token: &[u8]) -> bool {
    const KEYWORDS: &[&str] = &[
        "return",
        "exit",
        "die",
        "break",
        "continue",
        "yield",
        "endif",
        "endfor",
        "endforeach",
        "endwhile",
        "endswitch",
        "enddeclare",
    ];
    KEYWORDS
        .iter()
        .any(|keyword| token.eq_ignore_ascii_case(keyword.as_bytes()))
}

/// Whether what follows the name ending at `name_end` is what follows a
/// name in an import list: a `,`, a `;`, an `as`, or the `{` of a group.
fn list_goes_on(bytes: &[u8], name_end: usize) -> bool {
    let next = skip_php_trivia(bytes, name_end);
    match bytes.get(next) {
        Some(b',' | b';') => true,
        Some(b'{') => bytes[name_end - 1] == b'\\',
        _ => {
            let word = bytes[next..].iter().take_while(|&&byte| is_name_byte(byte));
            word.count() == 2 && bytes[next..next + 2].eq_ignore_ascii_case(b"as")
        }
    }
}

/// The offset just past the `}` of the import group whose members start at
/// `at`, or `None` when something other than members comes first.
fn closed_group_end(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        at = skip_php_trivia(bytes, at);
        match *bytes.get(at)? {
            b'}' => return Some(at + 1),
            byte if byte == b',' || is_name_byte(byte) => at += 1,
            _ => return None,
        }
    }
}

/// Whether `byte` can appear in a name, qualified or not.
fn is_name_byte(byte: u8) -> bool {
    byte == b'\\' || byte >= 0x80 || is_ident_byte(byte)
}

/// Which byte ranges of the file are occupied by its namespace-level `use`
/// imports.
///
/// Answers "is this offset part of an import statement?" for callers that
/// need to suppress a diagnostic on the class name an import spells out.
/// Each range starts at the beginning of the statement's first line
/// (indentation included), so `is_offset_in_ranges` covers the whole line.
///
/// Deeper `use` statements are left out: a trait import inside a class body
/// is a real reference to the trait and must keep its diagnostics.
pub(crate) fn compute_use_line_ranges(content: &str) -> Vec<ByteRange> {
    crate::parser::use_statements(content)
        .iter()
        .filter(|stmt| stmt.top_level)
        .map(|stmt| (stmt.line_start, stmt.end))
        .collect()
}

/// Where each of the file's `use` statements begins and ends.
///
/// Answers "which statements are the imports?" for callers that go on to
/// pick one apart with [`find_use_statement`].  Each span starts at the
/// `use` keyword (leading indentation excluded) and ends at the end of the
/// statement's last line.
///
/// Unlike [`compute_use_line_ranges`] this keeps the deeper statements
/// too, because a Blade template's `@php use App\Models\Post; @endphp`
/// lands inside the wrapper function of its virtual PHP and is still the
/// import a rename or an unused-import fix has to edit.  Callers pair this
/// with an alias from the file's import table, so a trait `use` in a class
/// body is only ever reached when no real import matched.
pub(crate) fn compute_use_statement_spans(content: &str) -> Vec<ByteRange> {
    crate::parser::use_statements(content)
        .iter()
        .map(|stmt| (stmt.keyword_start, stmt.end))
        .collect()
}

/// Strip the leading `use` keyword and any `function` / `const` modifier
/// from a `use` statement, returning the remainder.
pub(crate) fn use_statement_body(stmt: &str) -> Option<&str> {
    let body = stmt.strip_prefix("use ")?.trim_start();
    Some(
        body.strip_prefix("function ")
            .or_else(|| body.strip_prefix("const "))
            .unwrap_or(body)
            .trim_start(),
    )
}

/// Whether joining a group import's prefix and a member name yields `fqn`.
///
/// Compared segment-for-segment without allocating, so `App\Models` +
/// `User` matches `App\Models\User` but not `App\Models\SuperUser`.
pub(crate) fn joined_name_matches(prefix: &str, name: &str, fqn: &str) -> bool {
    let name = name.trim_start_matches('\\');
    if prefix.is_empty() {
        return fqn == name;
    }
    fqn.len() == prefix.len() + 1 + name.len()
        && fqn.starts_with(prefix)
        && fqn.as_bytes()[prefix.len()] == b'\\'
        && fqn.ends_with(name)
}

/// Trim whitespace and comments from both ends of a group import member,
/// returning the span of what is left within `item`.
///
/// A wrapped group may carry comments between its members, as in
/// `Nonexistent, // could be namespace`, and the comment belongs to
/// whichever member `split(',')` happened to attach it to.
pub(crate) fn member_content_span(item: &str) -> (usize, usize) {
    let mut start = 0;

    loop {
        let rest = &item[start..];
        start += rest.len() - rest.trim_start().len();

        let rest = &item[start..];
        let skipped = if rest.starts_with("//") || rest.starts_with('#') {
            rest.find('\n').map(|i| i + 1)
        } else if rest.starts_with("/*") {
            rest.find("*/").map(|i| i + 2)
        } else {
            break;
        };

        match skipped {
            Some(n) => start += n,
            // An unterminated comment swallows the rest of the member.
            None => return (item.len(), item.len()),
        }
    }

    let tail = &item[start..];
    let content_len = ["//", "#", "/*"]
        .iter()
        .filter_map(|opener| tail.find(opener))
        .min()
        .unwrap_or(tail.len());
    (start, start + tail[..content_len].trim_end().len())
}

/// A match for one member of a `use` statement's import list: either a
/// group (`use Prefix\{Bar, Baz as B};`) or a plain, brace-less list
/// (`use Foo\Bar;` or `use Foo\Bar, Baz\Qux;`), with byte offsets relative
/// to the `decl` text passed to [`find_use_member`].
pub(crate) struct UseMemberMatch<'a> {
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// How many items the statement has (a trailing comma does not add
    /// one). Always `1` for a plain single-class import.
    pub(crate) member_count: usize,
    /// The group's shared prefix (`Prefix` in `use Prefix\{...}`), with no
    /// leading or trailing `\`. Empty for a brace-less list, where each
    /// item already spells its own full name.
    pub(crate) prefix: &'a str,
}

/// Locate the item in a `use` statement's import list that imports `fqn`
/// under `alias`: a group member (`use Foo\{Bar, Baz as B};`), or one item
/// of a plain comma-separated list (including the ordinary single-import
/// case, `use Foo\Bar;`).
///
/// `decl` may span several lines, since PHP allows both shapes to be
/// wrapped.
pub(crate) fn find_use_member<'a>(
    decl: &'a str,
    fqn: &str,
    alias: &str,
) -> Option<UseMemberMatch<'a>> {
    let body = use_statement_body(decl)?;
    let body_start = decl.len() - body.len();

    // A group has a shared prefix ahead of its `{`; a plain list has no
    // prefix and its items span the whole body.
    let (prefix, items_start, items_end) = match decl.find('{') {
        Some(brace_open) => {
            let brace_close = decl.rfind('}')?;
            if brace_close < brace_open {
                return None;
            }
            // Everything between the `use` keyword and the `{` is the
            // shared prefix: `use App\Models\{` → `App\Models`.
            let prefix = decl
                .get(body_start..brace_open)?
                .trim()
                .trim_end_matches('\\')
                .trim_start_matches('\\');
            (prefix, brace_open + 1, brace_close)
        }
        None => ("", body_start, decl.len()),
    };

    let fqn = fqn.trim_start_matches('\\');

    let mut member_count = 0;
    let mut found = None;
    let mut offset = items_start;

    for item in decl[items_start..items_end].split(',') {
        let item_start = offset;
        offset += item.len() + 1; // +1 for the comma `split` consumed

        let (content_start, content_end) = member_content_span(item);
        let entry = &item[content_start..content_end];
        if entry.is_empty() {
            // A trailing comma before the closing brace is legal PHP, and
            // so is a comment sitting on a line of its own.
            continue;
        }
        member_count += 1;

        if found.is_some() {
            continue;
        }

        // A mixed group spells the modifier per member:
        // `use Foo\{function bar, const BAZ, Qux};`
        let entry = entry
            .strip_prefix("function ")
            .or_else(|| entry.strip_prefix("const "))
            .unwrap_or(entry)
            .trim_start();
        let (name, member_alias) = match entry.split_once(" as ") {
            Some((n, a)) => (n.trim(), Some(a.trim())),
            None => (entry, None),
        };
        let short_name = crate::util::short_name(name);

        if joined_name_matches(prefix, name, fqn) && member_alias.unwrap_or(short_name) == alias {
            found = Some((item_start + content_start, item_start + content_end));
        }
    }

    let (start, end) = found?;
    Some(UseMemberMatch {
        start,
        end,
        member_count,
        prefix,
    })
}

/// Where a `use` import for `fqn` (imported as `alias`) sits in `content`:
/// the whole statement, plus the specific item within its import list that
/// names the class (which is the whole list for an ordinary single-class
/// import).
pub(crate) struct UseStatementLocation<'a> {
    /// The whole statement's byte range.
    pub(crate) statement: ByteRange,
    /// The item's byte range within `content` (already offset from the
    /// statement's start), covering any `as` clause.
    pub(crate) member: ByteRange,
    /// How many items the statement's import list has.
    pub(crate) member_count: usize,
    /// The group's shared prefix, with no leading or trailing `\`. Empty
    /// when the statement has no `{}` group.
    pub(crate) prefix: &'a str,
}

/// Find the `use` statement (and, within it, the specific list item) that
/// imports `fqn` under `alias` in `content`.
///
/// `use_statement_spans` is the result of [`compute_use_statement_spans`];
/// callers that already need it for another purpose pass it in rather than
/// have it recomputed here.
pub(crate) fn find_use_statement<'a>(
    content: &'a str,
    use_statement_spans: &[ByteRange],
    fqn: &str,
    alias: &str,
) -> Option<UseStatementLocation<'a>> {
    for &(stmt_start, stmt_end) in use_statement_spans {
        let Some(stmt) = content.get(stmt_start..stmt_end) else {
            continue;
        };

        // Match against the declaration only, so a trailing comment can't
        // be mistaken for a group body.
        let decl = stmt.split(';').next().unwrap_or(stmt);

        let Some(member) = find_use_member(decl, fqn, alias) else {
            continue;
        };
        return Some(UseStatementLocation {
            statement: (stmt_start, stmt_end),
            member: (stmt_start + member.start, stmt_start + member.end),
            member_count: member.member_count,
            prefix: member.prefix,
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::{
        compute_use_line_ranges, compute_use_statement_spans, find_use_statement,
        scan_use_statements,
    };

    /// The text of each statement the scan finds in `body`, a file's code
    /// after its opening tag.
    fn scanned(body: &str) -> Vec<String> {
        let content = format!("<?php\n{body}");
        scan_use_statements(&content)
            .iter()
            .map(|stmt| content[stmt.keyword_start..stmt.end].to_string())
            .collect()
    }

    /// An import with no `;` yet ends with its own text, whatever follows.
    #[test]
    fn an_unterminated_import_ends_before_the_code_below_it() {
        for next in [
            "class Order\n{\n    private int $total = 0;\n}\n",
            "final class Order { public $a; }\n",
            "enum Suit: string { case A = 'a'; }\n",
            "#[Attr]\nclass Order { public $a; }\n",
            "/** Doc; */\nclass Order { public $a; }\n",
            "function total() { return 1; }\n",
            "const TOTAL = 1;\n",
            "const int TOTAL = 1;\n",
            "total();\n",
            "return;\n",
            "endif;\n",
            "$total = 1;\n",
            "",
        ] {
            for import in [
                "use App\\Order",
                "use App\\Order,",
                "use App\\Order as",
                "use App\\Order as Sale",
                "use App\\",
                "use App\\Order,\n    App\\Item",
                "use App\\Order,\n    App\\Item,",
                "use App\\{Order, Item}",
                "use App\\{\n    Order",
                "use App\\{\n    Order,",
                "use function App\\order",
            ] {
                for gap in ["\n", "\n\n", "\r\n\r\n", " // note;\n"] {
                    let body = format!("{import}{gap}{next}");
                    assert_eq!(scanned(&body), [import], "{body}");
                }
            }
        }
    }

    #[test]
    fn an_unterminated_import_leaves_the_next_one_alone() {
        assert_eq!(
            scanned("use App\\Order\nuse App\\Item;\n"),
            ["use App\\Order", "use App\\Item;"]
        );
        assert_eq!(
            scanned("use App\\Order,\nuse App\\{\n    Item,\n};\n"),
            ["use App\\Order,", "use App\\{\n    Item,\n};"]
        );
        assert_eq!(scanned("use \nuse App\\Item;\n"), ["use App\\Item;"]);
    }

    #[test]
    fn a_wrapped_import_is_followed_to_its_semicolon() {
        for import in [
            "use App\\Order\n    as Sale;",
            "use App\\Order as\n    Sale;",
            "use App\\Order\n    , App\\Item\n    ;",
            "use App\\Order, // one; two\n\n    # three\n    App\\Item;",
            "use function\n    App\\order;",
            "use App\\\n{\n    Order,\n    function total,\n    const MAX,\n};",
            "use App\\{\n    Order as Sale, /* a } */\n    Sub\\Item\n}\n;",
            // A comma still missing between two names.
            "use App\\Order\n    App\\Item;",
            "use App\\Order\n    App\\Item as Thing,\n    App\\Sale;",
            "use App\\Order\n    App\\Sub\\{Item};",
            "use App\\{\n    Order\n    Item,\n};",
        ] {
            let body = format!("{import}\nclass X {{ public $a; }}\n");
            assert_eq!(scanned(&body), [import], "{body}");
        }
    }

    #[test]
    fn a_trait_use_is_scanned_like_an_import() {
        assert_eq!(
            scanned("class X {\n    use A,\n        B {\n        A::go insteadof B;\n    }\n}\n"),
            ["use A,\n        B {\n        A::go insteadof B;"]
        );
        assert_eq!(
            scanned("class X {\n    use A {}\n    use B\n    public $a;\n}\n"),
            ["use B"]
        );
    }

    /// Page text is no import, with or without a `;` further on, and an
    /// apostrophe in it does not hide the imports of the PHP after it.
    #[test]
    fn page_text_is_not_an_import() {
        for (content, expected) in [
            (
                "Don't\nuse this;\n<?php\nuse App\\Order;\nuse App\\Item\n?>\n<p>\nuse it, don't\nuse that;\n</p>\n<?php\nuse App\\Sale\n\nclass X {}\n",
                &["use App\\Order;", "use App\\Item", "use App\\Sale"][..],
            ),
            ("<?php // note ?>\nuse this;\n<?= $a ?>\nuse that;\n", &[]),
            (
                "<?php\n$a = '?>'; /* ?> */\nuse App\\Order;\n",
                &["use App\\Order;"],
            ),
            (
                "<?xml version=\"1.0\" ?>\nuse this;\n<?php\nuse App\\Order;\n",
                &["use App\\Order;"],
            ),
            // A Blade template, scanned as written.
            (
                "<?php $a = 1; ?>\nuse this;\n@php\nuse App\\Order;\n@endphp\n",
                &["use App\\Order;"],
            ),
            ("use App\\Order;\n", &["use App\\Order;"]),
        ] {
            let found: Vec<&str> = scan_use_statements(content)
                .iter()
                .map(|stmt| &content[stmt.keyword_start..stmt.end])
                .collect();
            assert_eq!(found, expected, "{content}");
        }
    }

    /// A line of a comment that starts with the word is no import, and
    /// neither are the variables a closure captures.
    #[test]
    fn prose_and_closures_are_not_unterminated_imports() {
        assert_eq!(
            scanned("/*\n use this file\n use it\n*/\nuse App\\Order\n\nclass X {}\n"),
            ["use App\\Order"]
        );
        assert!(scanned("$f = function ()\n    use ($a) {\n    go();\n};\n").is_empty());
    }

    #[test]
    fn use_line_ranges_lf() {
        let content = "<?php\nuse App\\Foo;\nnew Foo();\n";
        let ranges = compute_use_line_ranges(content);
        assert_eq!(ranges.len(), 1);
        let (start, end) = ranges[0];
        assert_eq!(&content[start..end], "use App\\Foo;");
    }

    /// The range lands exactly on the statement even though every line
    /// carries a two-byte `\r\n` terminator, and it stops before the `\r`.
    #[test]
    fn use_line_ranges_crlf() {
        let content = "<?php\r\nuse App\\Foo;\r\nnew Foo();\r\n";
        let ranges = compute_use_line_ranges(content);
        assert_eq!(ranges.len(), 1);
        let (start, end) = ranges[0];
        assert_eq!(&content[start..end], "use App\\Foo;");
    }

    /// A `use` inside a class body is a trait import, not a namespace
    /// import, and one under a braced namespace still counts.
    #[test]
    fn use_line_ranges_follow_brace_depth() {
        let content = "<?php\nnamespace App {\n    use Foo\\Bar;\n    class A {\n        use SomeTrait;\n    }\n}\n";
        let ranges = compute_use_line_ranges(content);
        assert_eq!(ranges.len(), 1);
        let (start, end) = ranges[0];
        assert_eq!(&content[start..end], "    use Foo\\Bar;");
    }

    /// A brace-less multi-import list wrapped across lines is still
    /// followed to its terminating `;` instead of being dropped.
    #[test]
    fn use_statement_spans_follow_a_wrapped_comma_list() {
        let content = "<?php\nuse App\\Models\\User,\n    App\\Models\\Post;\nnew User();\n";
        let spans = compute_use_statement_spans(content);
        assert_eq!(spans.len(), 1);
        let (start, end) = spans[0];
        assert_eq!(
            &content[start..end],
            "use App\\Models\\User,\n    App\\Models\\Post;"
        );
    }

    #[test]
    fn find_use_statement_locates_one_item_of_a_wrapped_comma_list() {
        let content = "<?php\nuse App\\Models\\User,\n    App\\Models\\Post;\nnew Post();\n";
        let spans = compute_use_statement_spans(content);
        let location =
            find_use_statement(content, &spans, "App\\Models\\Post", "Post").expect("located");
        assert_eq!(
            &content[location.member.0..location.member.1],
            "App\\Models\\Post"
        );
        assert_eq!(location.member_count, 2);
        assert_eq!(location.prefix, "");
    }

    #[test]
    fn find_use_statement_locates_a_group_member() {
        let content = "<?php\nuse App\\Models\\{User, Post};\n";
        let spans = compute_use_statement_spans(content);
        let location =
            find_use_statement(content, &spans, "App\\Models\\Post", "Post").expect("located");
        assert_eq!(&content[location.member.0..location.member.1], "Post");
        assert_eq!(location.member_count, 2);
        assert_eq!(location.prefix, "App\\Models");
    }
}

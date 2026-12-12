//! The `@removed` and `@since` version tags of phpstorm-stubs
//! declarations, read from the stub source without parsing it.
//!
//! Shared between `build.rs`, which reads the tags of every embedded stub
//! file into tables so the server never has to touch the source for them,
//! and the server, which reads them from the stubs a project supplies.  It
//! must depend on nothing but `std` and [`PhpVersion`].

use crate::types::PhpVersion;

/// The kind of stub symbol a declaration introduces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StubSymbolKind {
    Function,
    Class,
    Constant,
}

/// Every function, class-like, and global constant in `source` with an
/// `@removed` tag, by its short name, with the earliest PHP version the
/// docblock says removed it, in source order.
pub fn removed_declarations(source: &str) -> Vec<(StubSymbolKind, &str, PhpVersion)> {
    let mut found = Vec::new();
    for_each_tagged_declaration(source, "@removed", |docblock, declared| {
        if let Declared::Symbol(kind, name) = declared
            && let Some(removed) = docblock_removed(docblock)
        {
            found.push((kind, name, removed));
        }
    });
    found
}

/// Every declaration in `source` with an `@since` tag that names a PHP
/// version, with that version, in source order.  A function, class-like,
/// or global constant comes with its kind and short name; a method, class
/// constant, or enum case with `None` and its name.
pub fn since_declarations(source: &str) -> Vec<(Option<StubSymbolKind>, &str, PhpVersion)> {
    let mut found = Vec::new();
    for_each_tagged_declaration(source, "@since", |docblock, declared| {
        let Some(since) = docblock_since(docblock) else {
            return;
        };
        found.push(match declared {
            Declared::Symbol(kind, name) => (Some(kind), name, since),
            Declared::Member(name) => (None, name, since),
        });
    });
    found
}

/// Call `f` with the docblock and the declaration of every docblock in
/// `source` that holds `tag`.
///
/// The docblock is attributed to the first declaration that follows it
/// before the next docblock opens.
fn for_each_tagged_declaration<'a>(
    source: &'a str,
    tag: &str,
    mut f: impl FnMut(&'a str, Declared<'a>),
) {
    let mut search_from = 0;
    while let Some(rel) = source[search_from..].find(tag) {
        let tag_pos = search_from + rel;
        let Some(doc_end) = source[tag_pos..].find("*/").map(|p| tag_pos + p + 2) else {
            break;
        };
        search_from = doc_end;
        let Some(doc_start) = source[..tag_pos].rfind("/**") else {
            continue;
        };
        let after = &source[doc_end..];
        let after = &after[..after.find("/**").unwrap_or(after.len())];
        if let Some(declared) = first_declaration(after) {
            f(&source[doc_start..doc_end], declared);
        }
    }
}

/// The PHP version a docblock's `@since` tag names, if it names one.
fn docblock_since(docblock: &str) -> Option<PhpVersion> {
    docblock.lines().find_map(|line| {
        let trimmed = line
            .trim()
            .trim_start_matches("/**")
            .trim_start_matches('*');
        PhpVersion::from_since_tag(trimmed.trim().strip_prefix("@since")?)
    })
}

/// The earliest version an `@removed X.Y` tag of a docblock names.
fn docblock_removed(docblock: &str) -> Option<PhpVersion> {
    docblock
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim().trim_start_matches('*').trim();
            trimmed
                .strip_prefix("@removed")
                .map(str::trim_start)
                .filter(|rest| !rest.is_empty())
                .and_then(PhpVersion::from_composer_constraint)
        })
        .min()
}

/// What a stub docblock documents.
enum Declared<'a> {
    /// A function, class-like, or global constant, by its short name.
    Symbol(StubSymbolKind, &'a str),
    /// A method, class constant, or enum case, by its name.  A property is
    /// left out.
    Member(&'a str),
}

/// Find the earliest declaration keyword in `text` and return what it
/// declares.
///
/// A declaration with a visibility modifier, which every member in
/// phpstorm-stubs carries, and an enum `case` are class members.
fn first_declaration(text: &str) -> Option<Declared<'_>> {
    const KEYWORDS: [(&str, Option<StubSymbolKind>); 14] = [
        ("function ", Some(StubSymbolKind::Function)),
        ("function&", Some(StubSymbolKind::Function)),
        ("class ", Some(StubSymbolKind::Class)),
        ("interface ", Some(StubSymbolKind::Class)),
        ("trait ", Some(StubSymbolKind::Class)),
        ("enum ", Some(StubSymbolKind::Class)),
        ("const ", Some(StubSymbolKind::Constant)),
        ("define('", Some(StubSymbolKind::Constant)),
        ("define(\"", Some(StubSymbolKind::Constant)),
        ("public ", None),
        ("protected ", None),
        ("private ", None),
        ("var ", None),
        ("case ", None),
    ];
    let bytes = text.as_bytes();
    let (pos, keyword, kind) = KEYWORDS
        .iter()
        .flat_map(|&(keyword, kind)| {
            text.match_indices(keyword)
                .find(|&(pos, _)| {
                    pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_')
                })
                .map(|(pos, _)| (pos, keyword, kind))
        })
        .min_by_key(|&(pos, _, _)| pos)?;
    let Some(kind) = kind else {
        // The name is the last word before the parameter list, the
        // initializer, or the end of the declaration.
        let head = &text[pos..];
        let head = &head[..head.find(['(', '=', ';', '{']).unwrap_or(head.len())];
        let name = head.split_whitespace().next_back()?.trim_start_matches('&');
        let is_name = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80);
        return is_name.then_some(Declared::Member(name));
    };
    let rest = text[pos + keyword.len()..].trim_start_matches([' ', '\t', '&']);
    let len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80)
        .count();
    (len > 0).then(|| Declared::Symbol(kind, &rest[..len]))
}

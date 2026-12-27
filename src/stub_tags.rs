//! The versions phpstorm-stubs declarations were added and removed in,
//! read from the stub source without parsing it: the `@removed` and
//! `@since` tags, and the `#[PhpStormStubsElementAvailable]` ranges.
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
/// version, with that version, in source order, then the functions and
/// methods only their `#[PhpStormStubsElementAvailable]` ranges say were
/// added later (see [`for_each_added_by_range`]).  A function, class-like,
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
    for_each_added_by_range(source, |kind, name, from| {
        if !found.contains(&(kind, name, from)) {
            found.push((kind, name, from));
        }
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

/// Call `f` with every function (kind `Function`) and method (`None`) in
/// `source` whose `#[PhpStormStubsElementAvailable]` range has a start.
///
/// A function split into several declarations was added by the earliest of
/// them, and is left out when one of them has no start.  A method comes
/// once per declaration, whether it was added or its signature changed:
/// member names only preselect the accesses whose class is looked at.
fn for_each_added_by_range<'a>(
    source: &'a str,
    mut f: impl FnMut(Option<StubSymbolKind>, &'a str, PhpVersion),
) {
    const ATTRIBUTE: &str = "PhpStormStubsElementAvailable";
    let attribute = source
        .split_once("PhpStormStubsElementAvailable as ")
        .and_then(|(_, alias)| alias.split_once(';'))
        .map_or(ATTRIBUTE, |(alias, _)| alias.trim());

    let mut functions: Vec<(&str, PhpVersion, usize)> = Vec::new();
    for (pos, _) in source.match_indices(attribute) {
        let is_word_start = !source[..pos].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let Some(arguments) = source[pos + attribute.len()..].strip_prefix('(') else {
            continue;
        };
        if !is_word_start {
            continue;
        }
        let Some(from) = range_start(arguments) else {
            continue;
        };
        // On a parameter the attribute is followed by its type or name.
        let Some(declaration) = after_attributes(arguments) else {
            continue;
        };
        let is_function = ["function", "public ", "protected ", "private "]
            .into_iter()
            .chain(["static ", "abstract ", "final "])
            .any(|word| declaration.starts_with(word));
        if !is_function {
            continue;
        }
        match first_declaration(declaration) {
            Some(Declared::Symbol(StubSymbolKind::Function, name)) => {
                match functions.iter_mut().find(|(known, ..)| *known == name) {
                    Some((_, earliest, count)) => {
                        *earliest = from.min(*earliest);
                        *count += 1;
                    }
                    None => functions.push((name, from, 1)),
                }
            }
            Some(Declared::Member(name)) => f(None, name, from),
            _ => {}
        }
    }
    for (name, from, count) in functions {
        if count == function_declarations(source, name) {
            f(Some(StubSymbolKind::Function), name, from);
        }
    }
}

/// How many times `source` declares the function `name`, not counting
/// methods, which phpstorm-stubs always give a visibility.
fn function_declarations(source: &str, name: &str) -> usize {
    source
        .match_indices(name)
        .filter(|&(pos, _)| {
            let line = source[..pos].rsplit('\n').next().unwrap_or_default();
            source[pos + name.len()..].starts_with('(')
                && matches!(line.trim(), "function" | "function &")
        })
        .count()
}

/// The version a `#[PhpStormStubsElementAvailable]` range starts at, read
/// from the text that follows the opening parenthesis: the `from`
/// argument, or a leading positional one.
fn range_start(arguments: &str) -> Option<PhpVersion> {
    let arguments = arguments[..arguments.find(')')?].trim_start();
    let value = match arguments.split_once("from:") {
        Some((_, value)) => value.trim_start(),
        None => arguments,
    };
    let quote = value.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    PhpVersion::from_composer_constraint(value[1..].split(quote).next()?)
}

/// The text after the attribute list that `text` starts inside of, past any
/// whitespace, comments, and further attribute lists.
fn after_attributes(text: &str) -> Option<&str> {
    let mut rest = text;
    loop {
        let mut depth = 1usize;
        let mut quote = None;
        let mut bytes = rest.bytes().enumerate();
        let end = loop {
            let (i, byte) = bytes.next()?;
            match (quote, byte) {
                (Some(_), b'\\') => {
                    bytes.next();
                }
                (Some(open), _) if byte == open => quote = None,
                (Some(_), _) => {}
                (None, b'\'' | b'"') => quote = Some(byte),
                (None, b'[') => depth += 1,
                (None, b']') => {
                    depth -= 1;
                    if depth == 0 {
                        break i + 1;
                    }
                }
                _ => {}
            }
        };
        rest = rest[end..].trim_start();
        while let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/")?.1.trim_start();
        }
        match rest.strip_prefix("#[") {
            Some(next) => rest = next,
            None => return Some(rest),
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

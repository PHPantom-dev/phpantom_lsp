//! The variables and paths an expression's text reads, spelled the way the
//! forward walker keys them in its scope.
//!
//! What an expression resolves to depends on where it is written only
//! through the scope there, so a cache keyed by the expression's text has
//! to add what the scope holds for the variables and paths in it.

use crate::text_scan::find_matching_forward;
use crate::type_engine::variable::forward_walk::Locals;
use crate::types::ResolvedType;

/// Append every variable and path `text` reads to `out`, each at its full
/// length: `$order->customer` for a read of it, not `$order` as well.
pub(crate) fn collect_paths(text: &str, out: &mut Vec<String>) {
    for_each_variable(text, |start, name_end| {
        let mut path = text[start..name_end].to_string();
        let mut link = name_end;
        while let Some(next) = push_link(text, link, &mut path) {
            link = next;
        }
        out.push(path);
    });
}

/// Visit the entries `scope` holds for the variables and paths `text`
/// reads.
///
/// A path is looked up under each of its prefixes, since a write to
/// `$this->order` changes what `$this->order->customer` reads.  Variables
/// in arguments and indices count too: `pick($x)` may return what `$x` is.
pub(crate) fn for_each_held<'s>(
    text: &str,
    scope: &'s Locals,
    mut visit: impl FnMut(&str, &'s Vec<ResolvedType>),
) {
    let mut key = String::new();
    // Every access of a fluent chain asks about all the links before it, so
    // reading the chain out each time would cost the square of its length.
    // Once it has more links than the scope has paths, it is only read as
    // far as the longest of those reaches.
    let mut longest = None;
    for_each_variable(text, |start, name_end| {
        key.clear();
        key.push_str(&text[start..name_end]);
        let mut link = name_end;
        let mut links = 0;
        loop {
            if let Some(types) = scope.get_named(&key) {
                visit(&key, types);
            }
            links += 1;
            if links > scope.compound_len() {
                let longest = *longest.get_or_insert_with(|| {
                    let lengths = scope.compound_keys().map(|path| path.len());
                    lengths.max().unwrap_or(0)
                });
                if key.len() >= longest {
                    break;
                }
            }
            let Some(next) = push_link(text, link, &mut key) else {
                break;
            };
            link = next;
        }
    });
}

/// Visit the prefixes of `path`, one of those [`collect_paths`] found,
/// shortest first and ending with `path` itself.
pub(crate) fn for_each_prefix(path: &str, mut visit: impl FnMut(&str)) {
    let Some(dollar) = path.find('$') else {
        return;
    };
    let mut link = identifier_end(path.as_bytes(), dollar + 1);
    // A class held in a variable (`$class::$repo`) is not a prefix of its own.
    if path[link..].starts_with("::$") {
        link = identifier_end(path.as_bytes(), link + "::$".len());
    }
    visit(&path[..link]);
    // The path is spelled as a key already, so its links are read only for
    // where they end.
    let mut scratch = String::new();
    while let Some(next) = push_link(path, link, &mut scratch) {
        scratch.clear();
        link = next;
        visit(&path[..link]);
    }
}

/// Where each prefix of the chain `path` ends, from its base, which ends at
/// `base_end`, outward.  The base need not be a variable: a check on
/// `make()->owner` is held too.
pub(crate) fn link_ends(path: &str, base_end: usize) -> impl Iterator<Item = usize> + '_ {
    let mut scratch = String::new();
    std::iter::successors(Some(base_end), move |&at| {
        scratch.clear();
        push_link(path, at, &mut scratch)
    })
}

/// Visit where each variable in `text` starts and where its name ends.  A
/// static property starts at its class (`self::$repo`).
fn for_each_variable(text: &str, mut visit: impl FnMut(usize, usize)) {
    let bytes = text.as_bytes();
    let mut at = 0;
    while let Some(found) = text[at..].find('$') {
        let dollar = at + found;
        at = identifier_end(bytes, dollar + 1);
        if at > dollar + 1 {
            visit(path_start(bytes, dollar), at);
        }
    }
}

/// Where the path whose variable is written at `dollar` starts: at the class
/// of a static property (`Foo` in `Foo::$bar`), at `dollar` itself for a
/// variable.
fn path_start(bytes: &[u8], dollar: usize) -> usize {
    let Some(class) = bytes[..dollar].strip_suffix(b"::") else {
        return dollar;
    };
    class
        .iter()
        .rposition(|&b| !(is_identifier_byte(b) || matches!(b, b'\\' | b'$')))
        .map_or(0, |before| before + 1)
}

/// Append the property, call, or index at `at` to `key`, spelled the way
/// the forward walker keys it, and return where it ends.
fn push_link(subject: &str, at: usize, key: &mut String) -> Option<usize> {
    let rest = &subject[at..];
    if rest.starts_with("->") || rest.starts_with("?->") {
        let name = at + rest.find('>')? + 1;
        let end = identifier_end(subject.as_bytes(), name);
        if end == name {
            return None;
        }
        key.push_str("->");
        key.push_str(&subject[name..end]);
        return Some(end);
    }
    let (open, close) = match rest.as_bytes().first()? {
        b'(' => ('(', ')'),
        b'[' => ('[', ']'),
        _ => return None,
    };
    let end = find_matching_forward(subject, at, open as u8, close as u8)?;
    let inner = subject[at + 1..end].trim();
    // `$a[0]`, `$a['0']` and `$a["0"]` are one element.
    let literal = (open == '[')
        .then(|| {
            if !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_digit()) {
                return Some(inner);
            }
            ['\'', '"']
                .iter()
                .find_map(|&quote| inner.strip_prefix(quote)?.strip_suffix(quote))
        })
        .flatten();
    key.push(open);
    match literal {
        Some(literal) => {
            key.push('"');
            key.push_str(literal);
            key.push('"');
        }
        None => key.push_str(inner),
    }
    key.push(close);
    Some(end + 1)
}

/// The end of the identifier starting at `start`, `start` itself when none
/// does.
fn identifier_end(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .position(|&b| !is_identifier_byte(b))
        .map_or(bytes.len(), |len| start + len)
}

fn is_identifier_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        collect_paths(text, &mut out);
        out
    }

    #[test]
    fn paths_are_spelled_as_scope_keys() {
        assert_eq!(paths("$this?->order->customer"), ["$this->order->customer"]);
        assert_eq!(paths("$rows[0]['id']"), ["$rows[\"0\"][\"id\"]"]);
        assert_eq!(paths("self::$repo->find()"), ["self::$repo->find()"]);
        assert_eq!(paths("$class::$repo"), ["$class", "$class::$repo"]);
        assert_eq!(paths("Foo::make(1), 'x'"), Vec::<String>::new());
    }

    #[test]
    fn variables_inside_a_path_are_read_too() {
        assert_eq!(
            paths("$this->rows[$i], $x->get($y->id)"),
            ["$this->rows[$i]", "$i", "$x->get($y->id)", "$y->id"]
        );
    }

    #[test]
    fn a_static_property_is_the_shortest_prefix_of_its_paths() {
        for (path, expected) in [
            ("self::$repo->id", ["self::$repo", "self::$repo->id"]),
            ("$class::$repo->id", ["$class::$repo", "$class::$repo->id"]),
        ] {
            let mut prefixes = Vec::new();
            for_each_prefix(path, |prefix| prefixes.push(prefix.to_string()));
            assert_eq!(prefixes, expected);
        }
    }

    #[test]
    fn a_chain_ends_at_its_base_and_each_link_after_it() {
        let path = "make()->owner->get($x)";
        let prefixes: Vec<&str> = link_ends(path, "make()".len())
            .map(|end| &path[..end])
            .collect();
        assert_eq!(
            prefixes,
            [
                "make()",
                "make()->owner",
                "make()->owner->get",
                "make()->owner->get($x)"
            ]
        );
    }

    #[test]
    fn a_path_has_each_of_its_links_as_a_prefix() {
        let mut prefixes = Vec::new();
        for_each_prefix("$a->b[\"k\"]->c($d)", |prefix| {
            prefixes.push(prefix.to_string());
        });
        assert_eq!(
            prefixes,
            [
                "$a",
                "$a->b",
                "$a->b[\"k\"]",
                "$a->b[\"k\"]->c",
                "$a->b[\"k\"]->c($d)"
            ]
        );
    }
}

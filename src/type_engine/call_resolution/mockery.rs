//! The classes a Mockery mock is of, read off the call that creates it.
//!
//! Mockery's factories take `...$args`, and every argument before the
//! first array (constructor arguments or expectations) or closure that
//! names a class adds it to the mock: `Foo::class`, a string listing
//! several (`Foo::class . ', ' . Bar::class`), with an `alias:` or
//! `overload:` prefix or a `[method]` suffix that only says how to build
//! the mock. `namedMock()` takes the mock's own name first. This is how
//! PHPStan's Mockery extension types the result, which `TMock` of the
//! patched signature (see [`crate::stub_patches::mockery`]) is bound to.

use std::collections::HashMap;

use crate::atom::atom;
use crate::php_type::PhpType;
use crate::stub_patches::mockery::{MOCK_TEMPLATE, names_the_mock};

/// The binding of `TMock` for a call to the factory `name` with
/// `arg_texts`, each argument typed by `resolve`.
///
/// `MockInterface` itself when the arguments name no class, which the
/// return type's own `MockInterface` absorbs.
pub(crate) fn mock_template_subs(
    name: &str,
    arg_texts: &[&str],
    resolve: impl Fn(&str) -> Option<PhpType>,
) -> HashMap<String, PhpType> {
    let skip = usize::from(names_the_mock(name));
    let mut classes: Vec<PhpType> = Vec::new();
    for text in arg_texts.iter().skip(skip).map(|text| text.trim()) {
        if text.starts_with("...") || opens_array(text) {
            break;
        }
        let Some(ty) = resolve(text) else {
            continue;
        };
        if ty.is_array_like() || ty.is_closure() {
            break;
        }
        if let Some(content) = ty.as_literal().and_then(|l| l.exact_string_content()) {
            for name in content.split(',').filter_map(class_in_spec) {
                push_new(&mut classes, PhpType::named(atom(name)));
            }
        } else if let Some(inner) = ty.unwrap_class_string_inner()
            && matches!(inner.kind(), crate::php_type::TypeKind::Named(_))
        {
            push_new(&mut classes, inner.clone());
        }
    }
    let bound = match classes.len() {
        0 => PhpType::named(atom("Mockery\\MockInterface")),
        1 => classes.pop().expect("checked length"),
        _ => PhpType::intersection(classes),
    };
    HashMap::from([(MOCK_TEMPLATE.to_string(), bound)])
}

fn push_new(classes: &mut Vec<PhpType>, class: PhpType) {
    if !classes.contains(&class) {
        classes.push(class);
    }
}

/// Whether an argument is written as an array, which ends the class
/// names without being resolved.
fn opens_array(text: &str) -> bool {
    text.starts_with('[')
        || text
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("array("))
}

/// The class one comma-separated entry of a mock spec names, without the
/// `alias:`/`overload:` prefix or `[method]` suffix.
fn class_in_spec(entry: &str) -> Option<&str> {
    let entry = entry.trim();
    let entry = entry
        .strip_prefix("alias:")
        .or_else(|| entry.strip_prefix("overload:"))
        .unwrap_or(entry);
    let entry = match entry.find('[') {
        Some(open) if entry.ends_with(']') => &entry[..open],
        _ => entry,
    };
    let entry = entry.trim().trim_start_matches('\\');
    (!entry.is_empty()
        && entry
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '\\' || !c.is_ascii()))
    .then_some(entry)
}

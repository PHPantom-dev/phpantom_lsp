//! Cache key for per-pass member-access subject resolution.
//!
//! A single file can contain hundreds of member-access spans that share
//! the same subject text (e.g. 60 occurrences of `$this->assertEquals`,
//! `$this->assertTrue`, …).  Without caching, each span triggers the
//! full resolution pipeline including `resolve_variable_types`, which
//! re-parses the entire file via `with_parsed_program`.
//!
//! Every diagnostic that caches subject resolutions must key that cache
//! the same way, because the key is what decides whether two accesses
//! are guaranteed to see the same type.  A key that is too coarse leaks
//! one access's type into another: keying only by `(variable_name,
//! class_name)` reports a deprecation against a same-named parameter in
//! a *different* method of the same class.  [`SubjectCacheKey::build`]
//! is the one place that decision lives, so all consumers share it.
//!
//! The key deliberately omits per-access byte offsets so the cache stays
//! effective — a service file with 200 accesses to `$model->` resolves
//! the variable once, not 200 times.  What tells two accesses apart is
//! the state the forward walker holds for the variables and paths the
//! subject reads: a write to `$this->repo`, or a call that may write it,
//! separates the accesses around it, and nothing else does.
//! Expression-level narrowing
//! (ternary `instanceof`, inline `&&` chains) can refine a type at a
//! single byte offset without creating a narrowing block; consumers that
//! care handle it with an uncached re-resolution fallback rather than by
//! making the key finer.

use crate::atom::Atom;
use crate::text_scan::find_matching_forward;
use crate::type_engine::variable::forward_walk::{Locals, with_diagnostic_snapshot};
use crate::types::{AccessKind, ClassInfo};

use super::helpers::FileDiagnosticContext;

/// Scope identifier for the subject resolution cache.
///
/// Two member accesses share the same scope when they are inside the
/// same class body (identified by class name and byte offset of the
/// opening brace), or outside any class in the same `namespace` block,
/// **and** in the same function/method/closure body (identified by its
/// start offset).  This prevents two methods in the same class from
/// sharing a cache entry when a same-named variable has a different
/// type in each method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ScopeKey {
    /// Inside a class at the given byte offset, within a specific
    /// function/method/closure scope.  `fn_scope_start` is the byte
    /// offset of the enclosing function body (from
    /// [`SymbolMap::find_enclosing_scope`](crate::symbol_map::SymbolMap::find_enclosing_scope)),
    /// or `0` for class-level code outside any method.
    Class {
        name: Atom,
        start_offset: u32,
        fn_scope_start: u32,
    },
    /// Top-level code outside any class, within a specific
    /// function scope (`0` when truly top-level).
    ///
    /// `namespace_start` is the start of the `namespace` block the code
    /// is in (see [`FileContext::block_start_at`](crate::types::FileContext::block_start_at)).
    /// Every block's top-level code is function scope `0`, but each block
    /// resolves names through its own namespace and imports, so the same
    /// `make()` or `Foo::` can name something different in each.
    TopLevel {
        namespace_start: u32,
        fn_scope_start: u32,
    },
}

/// Cache key combining the subject text, access kind, and scope.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SubjectCacheKey {
    subject_text: String,
    access_kind: AccessKind,
    scope: ScopeKey,
    /// The `effective_from` offset of the active variable definition at
    /// the point of access, or `0` for non-variable subjects.  This
    /// ensures that accesses before and after a reassignment get
    /// separate cache entries.
    var_def_offset: u32,
    /// The innermost narrowing block containing the access for variable
    /// subjects, or `0` for non-variable subjects.
    /// This ensures that accesses inside different instanceof-narrowing
    /// contexts (e.g. different if-bodies) get independent cache
    /// entries.  Without this, the first access caches a narrowed type
    /// and subsequent accesses in a different narrowing context reuse
    /// the wrong result.
    narrowing_offset: u32,
    /// The offset of the most recent `assert($var instanceof …)`
    /// statement preceding this access, or `0` if there is none.
    /// Assert-instanceof statements act as sequential narrowing
    /// boundaries: they change the variable's resolved type without
    /// creating a block scope, so accesses before and after the
    /// assert must get separate cache entries.
    assert_offset: u32,
    /// The scope entries the subject reads, as [`scope_entries`] finds
    /// them.  Empty when no forward walk has recorded the position.
    scope_entries: Vec<usize>,
}

/// The entries `scope` holds for the variables and paths `subject` reads,
/// each identified by its address (see [`with_diagnostic_snapshot`]).
///
/// A path is looked up under each of its prefixes, since a write to
/// `$this->order` changes what `$this->order->customer` reads.  Variables
/// in arguments and indices count too: `pick($x)` may return what `$x` is.
/// A static property is read under its class, as `self::$order`.
fn scope_entries(subject: &str, scope: &Locals) -> Vec<usize> {
    let bytes = subject.as_bytes();
    let mut entries = Vec::new();
    let mut key = String::new();
    // Where each prefix of `key` that names a variable or path ends.
    let mut ends = Vec::new();
    let mut at = 0;
    while let Some(found) = subject[at..].find('$') {
        let start = at + found;
        let name_end = identifier_end(bytes, start + 1);
        at = name_end;
        if name_end == start + 1 {
            continue;
        }
        key.clear();
        ends.clear();
        key.push_str(&subject[static_class_start(subject, start)..name_end]);
        ends.push(key.len());
        // Every access of a fluent chain asks about all the links before
        // it, so reading the chain out each time would cost the square of
        // its length.  Once it has more links than the scope has paths, it
        // is only read as far as the longest of those reaches.
        let mut longest = None;
        let mut link = name_end;
        loop {
            if ends.len() > scope.compound_len() {
                let longest = *longest.get_or_insert_with(|| {
                    let lengths = scope.compound_keys().map(|path| path.len());
                    lengths.max().unwrap_or(0)
                });
                if key.len() >= longest {
                    break;
                }
            }
            let Some(next) = push_link(subject, link, &mut key) else {
                break;
            };
            ends.push(key.len());
            link = next;
        }

        for &end in &ends {
            if let Some(types) = scope.get_named(&key[..end]) {
                entries.push(std::ptr::from_ref(types).addr());
            }
        }
    }
    entries.sort_unstable();
    entries
}

/// Where the class of the static property whose `$` is at `dollar` starts
/// (`Foo` in `Foo::$bar`), or `dollar` itself for a variable.
fn static_class_start(subject: &str, dollar: usize) -> usize {
    let Some(class) = subject[..dollar].strip_suffix("::") else {
        return dollar;
    };
    class
        .bytes()
        .rposition(|b| {
            !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'\\' | b'$') || b >= 0x80)
        })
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
        .position(|&b| !(b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80))
        .map_or(bytes.len(), |len| start + len)
}

impl SubjectCacheKey {
    /// Build the cache key for a member access on `subject_text` at
    /// `access_offset`.
    pub(crate) fn build(
        ctx: &FileDiagnosticContext,
        current_class: Option<&ClassInfo>,
        subject_text: &str,
        access_kind: AccessKind,
        access_offset: u32,
    ) -> Self {
        let symbol_map = &ctx.symbol_map;
        let fn_scope_start = symbol_map.find_enclosing_scope(access_offset);

        // For variable subjects (excluding $this), compute the active
        // definition offset so that accesses before and after a
        // reassignment get separate cache entries.
        let var_def_offset = if subject_text.starts_with('$')
            && subject_text != "$this"
            && !subject_text.starts_with("$this->")
        {
            // Extract the bare variable name (e.g. "$file" from "$file"
            // or from a chain like "$file->foo()").  A null-safe hop is
            // already normalised to `->` by the subject-text lowering,
            // so there is no `?` to strip here.
            let var_name = subject_text
                .find("->")
                .map(|i| &subject_text[..i])
                .unwrap_or(subject_text);
            symbol_map.active_var_def_offset(
                &var_name[1..], // strip leading '$'
                access_offset,
            )
        } else {
            0
        };

        // Narrowing discrimination applies to every variable subject:
        // regular variables (`$var`), property chains (`$this->prop`), and
        // bare `$this` itself.  `if ($this instanceof GenericObjectType)`
        // narrows `$this` exactly as an `instanceof` on a parameter
        // narrows that, so a cache entry shared across the branch
        // boundary hands the branch the class the method was declared on
        // and reports every subclass member missing.
        let needs_narrowing_discriminator = subject_text.starts_with('$');
        let (narrowing_offset, assert_offset) = if needs_narrowing_discriminator {
            (
                symbol_map.find_narrowing_block(access_offset),
                symbol_map.find_preceding_assert_offset(access_offset),
            )
        } else {
            (0, 0)
        };

        let scope_entries =
            with_diagnostic_snapshot(access_offset, |scope| scope_entries(subject_text, scope))
                .unwrap_or_default();

        let scope = match current_class {
            Some(cc) => ScopeKey::Class {
                name: cc.name,
                start_offset: cc.start_offset,
                fn_scope_start,
            },
            None => ScopeKey::TopLevel {
                namespace_start: ctx.file.block_start_at(access_offset),
                fn_scope_start,
            },
        };

        SubjectCacheKey {
            subject_text: subject_text.to_string(),
            access_kind,
            scope,
            var_def_offset,
            narrowing_offset,
            assert_offset,
            scope_entries,
        }
    }

    /// The scope the access sits in.
    pub(crate) fn scope(&self) -> ScopeKey {
        self.scope
    }
}

//! Keeping what an open file declares while it is half typed.
//!
//! An unclosed `/**`, `#[` or string takes the code below it with it, and a
//! class without a name or a body is no class to the parser.  Withdrawing
//! those declarations would make them unknown to every other file until the
//! edit that completes the code, so the last parse that had them stands for
//! as long as the text is broken and still writes them.
//!
//! A held class goes to [`SymbolIndex::held_classes`], not among the classes
//! of the file, whose offsets have to describe the text.  A held function or
//! constant is published again with its offset in the text.
//!
//! [`SymbolIndex::held_classes`]: crate::symbol_index::SymbolIndex::held_classes

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::Backend;
use crate::types::{ANONYMOUS_CLASS_PREFIX, ClassInfo};
use crate::util::short_name;

use super::index_update::AstIndexUpdate;

/// The declarations a text writes, wherever it writes them: the parser
/// takes the ones that matter here for the inside of a comment or string.
#[derive(Default)]
struct WrittenDeclarations<'a> {
    /// The offset of the `class` (or `interface`, ...) keyword by the name
    /// after it, in lower case.
    classes: HashMap<String, u32>,
    /// The offset of each function's name, by that name in lower case.
    functions: HashMap<String, u32>,
    /// The offset [`DefineInfo::name_offset`](crate::types::DefineInfo)
    /// records, by the constant's name without its namespace.
    constants: HashMap<&'a str, u32>,
    /// How many classes are written without a name.
    nameless_classes: usize,
    /// Whether a `namespace` statement misses the end of its name or its
    /// `;`, which puts the classes below it in another namespace.
    unfinished_namespace: bool,
    /// Whether a `namespace ;` is written, which the parser accepts.
    nameless_namespace: bool,
}

fn is_name_byte(byte: u8) -> bool {
    crate::text_scan::is_ident_byte(byte) || !byte.is_ascii()
}

fn skip_whitespace(bytes: &[u8], mut at: usize) -> usize {
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

/// The name at `at`, empty when there is none.
fn name_at(content: &str, at: usize) -> &str {
    let bytes = content.as_bytes();
    let len = bytes[at..].iter().take_while(|b| is_name_byte(**b)).count();
    content.get(at..at + len).unwrap_or_default()
}

impl<'a> WrittenDeclarations<'a> {
    fn read(content: &'a str) -> Self {
        let bytes = content.as_bytes();
        let mut written = Self::default();
        // The two words before the current one, for `new readonly class`.
        let (mut before, mut previous) = ("", "");
        let mut at = 0;
        while at < bytes.len() {
            if !is_name_byte(bytes[at]) {
                at += 1;
                continue;
            }
            let word = name_at(content, at);
            let start = at;
            at += word.len().max(1);
            // `$class`, `->class`, `Order::class` and `Some\\Function`.
            if start > 0 && matches!(bytes[start - 1], b'$' | b'>' | b':' | b'\\') {
                (before, previous) = (previous, word);
                continue;
            }
            let is = |keyword: &str| word.eq_ignore_ascii_case(keyword);
            let next = skip_whitespace(bytes, at);
            if is("class") || is("interface") || is("trait") || is("enum") {
                let name = name_at(content, next);
                let anonymous = previous.eq_ignore_ascii_case("new")
                    || (previous.eq_ignore_ascii_case("readonly")
                        && before.eq_ignore_ascii_case("new"));
                let nameless = name.eq_ignore_ascii_case("extends")
                    || name.eq_ignore_ascii_case("implements")
                    || matches!(bytes.get(next), None | Some(b'{'));
                if nameless {
                    written.nameless_classes += usize::from(!anonymous);
                } else if !name.is_empty() {
                    let name = name.to_ascii_lowercase();
                    written.classes.entry(name).or_insert(start as u32);
                }
            } else if is("function") {
                let next = match bytes.get(next) {
                    Some(b'&') => skip_whitespace(bytes, next + 1),
                    _ => next,
                };
                let name = name_at(content, next);
                if !name.is_empty() {
                    let name = name.to_ascii_lowercase();
                    written.functions.entry(name).or_insert(next as u32);
                }
            } else if is("const") {
                let name = name_at(content, next);
                if !name.is_empty() {
                    written.constants.entry(name).or_insert(next as u32);
                }
            } else if is("define") {
                if let Some(name) = defined_name(content, next) {
                    written.constants.entry(name).or_insert(start as u32);
                }
            } else if is("namespace") && bytes.get(at) != Some(&b'\\') {
                written.read_namespace(content, start, next);
            }
            (before, previous) = (previous, word);
        }
        written
    }

    /// Note whether the `namespace` keyword at `start`, followed by `next`,
    /// makes a finished statement.  Prose that uses the word does not start
    /// a line with it.
    fn read_namespace(&mut self, content: &str, start: usize, next: usize) {
        let line = content[..start].rfind('\n').map_or(0, |at| at + 1);
        let lead = content[line..start].trim();
        if !(lead.is_empty() || lead.ends_with([';', '}']) || lead.ends_with("<?php")) {
            return;
        }
        let bytes = content.as_bytes();
        let mut end = next;
        while bytes
            .get(end)
            .is_some_and(|b| is_name_byte(*b) || *b == b'\\')
        {
            end += 1;
        }
        let follows = bytes.get(skip_whitespace(bytes, end));
        if end == next {
            self.nameless_namespace |= follows == Some(&b';');
            self.unfinished_namespace |= follows != Some(&b'{');
        } else {
            self.unfinished_namespace |=
                bytes[end - 1] == b'\\' || !matches!(follows, Some(b';' | b'{' | b'?' | b'/'));
        }
    }

    /// Whether the text still writes the declaration of `fqn`, which
    /// `declared` lacks, given `names`, the ones of its kind it writes.
    ///
    /// One the parse found in another namespace has moved there, unless the
    /// `namespace` statement is what is being typed.
    fn still_writes(&self, names: &HashMap<String, u32>, fqn: &str, declared: &Names) -> bool {
        let short = short_name(fqn).to_ascii_lowercase();
        names.contains_key(&short)
            && (self.unfinished_namespace || !declared.short.contains(&short))
    }
}

/// The name, without its namespace, that the arguments of a `define` whose
/// `(` is at `open` give a constant.
fn defined_name(content: &str, open: usize) -> Option<&str> {
    let rest = content.get(open..)?.strip_prefix('(')?.trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let literal = &rest[1..];
    Some(short_name(&literal[..literal.find(quote)?]))
}

/// The names a parse declares, in lower case.
struct Names {
    fqns: HashSet<String>,
    short: HashSet<String>,
}

impl Names {
    fn new(fqns: impl Iterator<Item = String>) -> Self {
        let fqns: HashSet<String> = fqns.map(|fqn| fqn.to_ascii_lowercase()).collect();
        let short = fqns.iter().map(|fqn| short_name(fqn).to_owned()).collect();
        Self { fqns, short }
    }

    fn lacks(&self, fqn: &str) -> bool {
        !self.fqns.contains(&fqn.to_ascii_lowercase())
    }
}

impl Backend {
    /// Add to `update`, the parse of an open file's `content`, what the file
    /// declared until now that the parse lacks only because the text is half
    /// typed.
    pub(super) fn hold_half_typed_declarations(&self, content: &str, update: &mut AstIndexUpdate) {
        let uri = update.uri.as_str();
        let classes = Names::new(update.classes.iter().map(|class| class.fqn().to_string()));
        let functions = Names::new(update.functions.iter().map(
            |function| match &function.namespace {
                Some(ns) => format!("{ns}\\{}", function.name),
                None => function.name.to_string(),
            },
        ));
        let missing_classes: Vec<Arc<ClassInfo>> = self
            .symbols
            .classes_declared_by(uri)
            .into_iter()
            .filter(|class| {
                !class.name.starts_with(ANONYMOUS_CLASS_PREFIX) && classes.lacks(&class.fqn())
            })
            .collect();
        let (mut missing_functions, mut missing_constants) = self
            .symbols
            .uri_globals_index
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        missing_functions.retain(|fqn| functions.lacks(fqn));
        if !missing_constants.is_empty() {
            let declared: HashSet<&str> = update
                .defines
                .iter()
                .map(|(name, _)| name.as_str())
                .collect();
            missing_constants.retain(|name| !declared.contains(name.as_str()));
        }
        if missing_classes.is_empty()
            && missing_functions.is_empty()
            && missing_constants.is_empty()
        {
            return;
        }

        let written = WrittenDeclarations::read(content);
        if update.parse_errors.is_empty() && !written.nameless_namespace {
            return;
        }

        let (mut held, nameless): (Vec<_>, Vec<_>) = missing_classes
            .into_iter()
            .partition(|class| written.still_writes(&written.classes, &class.fqn(), &classes));
        // A class whose name is being replaced.  With fewer nameless ones
        // than names gone, which of them it was cannot be told.
        let gone: Vec<_> = nameless
            .into_iter()
            .filter(|class| {
                !written
                    .classes
                    .contains_key(&class.name.to_ascii_lowercase())
            })
            .collect();
        if gone.len() <= written.nameless_classes {
            held.extend(gone);
        }

        let held_functions: Vec<_> = missing_functions
            .iter()
            .filter(|fqn| written.still_writes(&written.functions, fqn, &functions))
            .filter_map(|fqn| {
                let mut function = self.function_declared_by(fqn, uri)?;
                function.name_offset = written.functions[&function.name.to_ascii_lowercase()];
                Some(function)
            })
            .collect();
        let held_constants: Vec<_> = {
            let defines = self.symbols.global_defines.read();
            missing_constants
                .into_iter()
                .filter_map(|name| {
                    let offset = *written.constants.get(short_name(&name))?;
                    let moved = update
                        .defines
                        .iter()
                        .any(|(other, _)| short_name(other) == short_name(&name));
                    if moved && !written.unfinished_namespace {
                        return None;
                    }
                    let mut define = defines.get(&name).filter(|d| d.file_uri == uri)?.clone();
                    define.name_offset = offset;
                    Some((name, define))
                })
                .collect()
        };
        update.held_classes = held;
        update.functions.extend(held_functions);
        update.defines.extend(held_constants);
    }
}

/// The offset of the keyword that declares the class `fqn` in `content`,
/// for one the parse of `content` lacks.
pub(crate) fn held_class_offset(content: &str, fqn: &str) -> Option<u32> {
    let written = WrittenDeclarations::read(content);
    let name = short_name(fqn).to_ascii_lowercase();
    written.classes.get(&name).copied()
}

#[cfg(test)]
#[path = "held_declarations_tests.rs"]
mod tests;

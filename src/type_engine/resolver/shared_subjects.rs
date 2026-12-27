//! Subjects resolved from text the caller holds for the whole pass, so a
//! call in a fluent chain finds its receiver without parsing the chain
//! before it again.
//!
//! A diagnostic resolves a call site from its text, and the text of a call
//! in a fluent chain spells every link before it.  Parsing that text and
//! working out the keys of every link of it costs the length of the chain
//! at every call, and so the square of it over the chain.  But the texts
//! the checks resolve are slices of a few buffers the pass holds throughout
//! (the file, and the symbol map's arenas, where each link of a chain
//! slices the same rendering), so the place a text lies in one of them
//! names it.  Each such subject is parsed and keyed once, reusing what was
//! worked out for the receiver inside it, and found again by that place
//! rather than by reading the text.

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::type_engine::subject_expr::{SubjectExpr, parse_shared};
use crate::types::*;

use super::ResolutionCtx;
use super::chain_keys::{
    ChainKeyMaker, LinkFacts, lookup_chain_cache, lookup_scope_for_subject, push_base_paths,
    push_link_paths, push_link_text, subject_scope_key,
};
use super::context::CHAIN_CACHE;

thread_local! {
    /// The buffers held by a live [`HeldText`], with the number naming each.
    static HELD_TEXTS: RefCell<Vec<HeldRange>> = const { RefCell::new(Vec::new()) };
    /// The number the next held buffer is named by.  Numbers are never
    /// reused, so a key made while a buffer was held matches nothing once
    /// it is released, even if another buffer takes its place in memory.
    static NEXT_HELD_ID: Cell<u64> = const { Cell::new(0) };
}

struct HeldRange {
    id: u64,
    start: usize,
    end: usize,
}

/// Declares that `text` stays alive and unchanged while this guard lives,
/// so subjects sliced from it can be found by where they lie in it.
pub(crate) struct HeldText<'a> {
    id: u64,
    // Borrows the text for as long as the guard lives, and keeps the guard
    // on the thread whose registry it is in.
    _text: PhantomData<(&'a str, *const ())>,
}

impl<'a> HeldText<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let id = NEXT_HELD_ID.with(|next| {
            let id = next.get();
            next.set(id + 1);
            id
        });
        let start = text.as_ptr() as usize;
        HELD_TEXTS.with(|held| {
            held.borrow_mut().push(HeldRange {
                id,
                start,
                end: start + text.len(),
            });
        });
        HeldText {
            id,
            _text: PhantomData,
        }
    }
}

impl Drop for HeldText<'_> {
    fn drop(&mut self) {
        HELD_TEXTS.with(|held| held.borrow_mut().retain(|range| range.id != self.id));
        // Nothing can find the subjects of the text any more, and a chain
        // cache active around several passes would otherwise keep them all.
        CHAIN_CACHE.with(|cell| {
            if let Ok(mut cache) = cell.try_borrow_mut()
                && let Some(cache) = cache.as_mut()
            {
                cache.subjects.retain(|key, _| key.buffer != self.id);
            }
        });
    }
}

/// Where a text lies in a held buffer.  Two texts at the same place are
/// the same text for as long as the buffer is held.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct HeldKey {
    buffer: u64,
    start: u32,
    len: u32,
}

impl HeldKey {
    fn of(text: &str) -> Option<Self> {
        let start = text.as_ptr() as usize;
        let end = start + text.len();
        HELD_TEXTS.with(|held| {
            held.borrow()
                .iter()
                .rev()
                .find(|range| range.start <= start && end <= range.end)
                .map(|range| HeldKey {
                    buffer: range.id,
                    start: (start - range.start) as u32,
                    len: text.len() as u32,
                })
        })
    }
}

/// A subject parsed from held text, with what its chain cache and scope
/// keys depend on that the text alone fixes.
pub(super) struct SharedSubject {
    expr: Rc<SubjectExpr>,
    /// Where the text lies in its buffer.
    start: u32,
    len: u32,
    /// The receiver, when the subject is a method call or property link of
    /// a spine (see `resolve_target_classes_expr`).
    below: Option<Rc<SharedSubject>>,
    /// `None` when they could not be worked out from the receiver's.
    keys: Option<SubjectKeys>,
}

/// Each subject holds its receiver's, so the derived drop glue recurses
/// through the chain once the last other holder lets go: freed bottom up,
/// the outermost subject is the only one left holding the rest.  Release
/// the chain iteratively instead.
impl Drop for SharedSubject {
    fn drop(&mut self) {
        let mut below = self.below.take();
        while let Some(subject) = below {
            below = Rc::try_unwrap(subject)
                .ok()
                .and_then(|mut subject| subject.below.take());
        }
    }
}

struct SubjectKeys {
    facts: LinkFacts,
    /// The subject's text as numbered by
    /// [`ChainCache::intern`](super::context::ChainCache::intern).
    chain: u32,
    /// The length of the text of the base the subject's links start from.
    base_len: u32,
    /// The variables and paths the subject reads beyond the links of its
    /// own path (see [`push_base_paths`] and [`push_link_paths`]), sorted
    /// and without repeats.
    vars: Rc<[String]>,
    /// Whether the subject and every link below it are written exactly as
    /// the chain cache and the scope spell them, each one's text starting
    /// where the subject's does.  Then each link's scope key is a prefix
    /// of the subject's own text.
    verbatim: bool,
}

/// The shared subject for `text`, parsing and keying whatever part of it
/// has not been seen before.  `None` when no chain cache is active or the
/// text is not held.
fn shared_subject(text: &str) -> Option<Rc<SharedSubject>> {
    let key = HeldKey::of(text)?;
    let known = |key: HeldKey| {
        CHAIN_CACHE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|cache| cache.subjects.get(&key).cloned())
        })
    };
    if let Some(hit) = known(key)? {
        return Some(hit);
    }

    // The last subject `parse_shared` took or made is the receiver of the
    // next one it makes, when that one is a link.
    let last: RefCell<Option<Rc<SharedSubject>>> = RefCell::new(None);
    let buffer_start = text.as_ptr() as usize - key.start as usize;
    parse_shared(
        text,
        &mut |inner| {
            let hit = known(HeldKey::of(inner)?).flatten()?;
            let expr = Rc::clone(&hit.expr);
            *last.borrow_mut() = Some(hit);
            Some(expr)
        },
        &mut |inner, expr| {
            let start = (inner.as_ptr() as usize - buffer_start) as u32;
            let below = last.borrow_mut().take();
            let subject = Rc::new(make_subject(inner, start, expr, below));
            CHAIN_CACHE.with(|cell| {
                if let Some(cache) = cell.borrow_mut().as_mut() {
                    let key = HeldKey {
                        buffer: key.buffer,
                        start,
                        len: inner.len() as u32,
                    };
                    cache.subjects.insert(key, Rc::clone(&subject));
                }
            });
            *last.borrow_mut() = Some(subject);
        },
    );
    last.into_inner()
}

/// Key the subject `text`, which starts `start` bytes into its buffer and
/// parsed as `expr`.  `below` is the subject parsed just before it, which
/// is its receiver when `expr` is a link.
fn make_subject(
    text: &str,
    start: u32,
    expr: &Rc<SubjectExpr>,
    below: Option<Rc<SharedSubject>>,
) -> SharedSubject {
    let receiver = match expr.as_ref() {
        SubjectExpr::CallExpr { callee, .. } => match callee.as_ref() {
            SubjectExpr::MethodCall { base, .. } => Some(base),
            _ => None,
        },
        SubjectExpr::PropertyChain { base, .. } => Some(base),
        _ => None,
    };
    let (below, keys) = match receiver {
        Some(receiver) => {
            let below = below.filter(|below| Rc::ptr_eq(&below.expr, receiver));
            let keys = below
                .as_ref()
                .and_then(|below| link_keys(text, start, expr, below));
            (below, keys)
        }
        None => (None, Some(base_keys(text, expr))),
    };
    SharedSubject {
        expr: Rc::clone(expr),
        start,
        len: text.len() as u32,
        below,
        keys,
    }
}

fn base_keys(text: &str, expr: &SubjectExpr) -> SubjectKeys {
    let rendered = expr.to_subject_text();
    let chain = intern(None, &rendered);
    let mut vars = Vec::new();
    push_base_paths(expr, &mut vars);
    vars.sort();
    vars.dedup();
    SubjectKeys {
        // A bare name's scope key is not its text, so it is never verbatim
        // and these facts are not read for it, whatever it is followed by.
        facts: LinkFacts::of_base(expr, AccessKind::DoubleColon),
        chain,
        base_len: text.len() as u32,
        vars: vars.into(),
        verbatim: rendered == text && subject_scope_key(expr) == rendered,
    }
}

fn link_keys(
    text: &str,
    start: u32,
    expr: &SubjectExpr,
    below: &SharedSubject,
) -> Option<SubjectKeys> {
    let below_keys = below.keys.as_ref()?;
    let mut link_text = String::new();
    push_link_text(expr, &mut link_text);
    let chain = intern(Some(below_keys.chain), &link_text);

    let mut read = Vec::new();
    push_link_paths(expr, &mut read);
    read.retain(|var| below_keys.vars.binary_search(var).is_err());
    let vars = if read.is_empty() {
        Rc::clone(&below_keys.vars)
    } else {
        let mut vars = below_keys.vars.to_vec();
        vars.append(&mut read);
        vars.sort();
        vars.dedup();
        vars.into()
    };

    let below_len = below.len as usize;
    let verbatim = below_keys.verbatim
        && below.start == start
        && text.len() == below_len + link_text.len()
        && text[below_len..] == link_text;
    Some(SubjectKeys {
        facts: LinkFacts::of_link(expr, &below_keys.facts),
        chain,
        base_len: below_keys.base_len,
        vars,
        verbatim,
    })
}

fn intern(parent: Option<u32>, link: &str) -> u32 {
    CHAIN_CACHE.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let cache = borrow
            .as_mut()
            .expect("a shared subject is only made while the chain cache is active");
        cache.intern(parent, link, &mut String::new())
    })
}

/// A subject parsed from held text, with the text of its receiver when it
/// is a method call or property access whose receiver lies in the text.
pub(crate) struct ParsedSubject<'t> {
    pub(crate) expr: Rc<SubjectExpr>,
    pub(crate) receiver_text: Option<&'t str>,
}

/// Parse `text` as [`SubjectExpr::parse`] does, sharing what has been
/// parsed of held text before.  `None` when `text` is not held or no chain
/// cache is active.
pub(crate) fn parse_held_subject(text: &str) -> Option<ParsedSubject<'_>> {
    let subject = shared_subject(text)?;
    let receiver_text = subject.below.as_ref().and_then(|below| {
        let from = below.start.checked_sub(subject.start)? as usize;
        text.get(from..from + below.len as usize)
    });
    Some(ParsedSubject {
        expr: Rc::clone(&subject.expr),
        receiver_text,
    })
}

/// [`resolve_target_classes`](super::resolve_target_classes) for held text,
/// reading each link from the subject parsed for it rather than from the
/// text.  `None` when `text` is not held or no chain cache is active.
///
/// Probes the links outermost first for a cached or narrowed answer and
/// resolves the ones above the first hit, exactly as
/// `resolve_target_classes_expr` does with the keys of `SpineKeys`, but
/// works out the keys only of the links it reaches.
pub(super) fn resolve_held_subject(
    text: &str,
    access_kind: AccessKind,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let subject = shared_subject(text)?;
    let Some(outer_keys) = subject.keys.as_ref().filter(|keys| keys.verbatim) else {
        return Some(super::resolve_target_classes_expr(
            &subject.expr,
            access_kind,
            ctx,
        ));
    };

    let base_len = outer_keys.base_len as usize;
    let mut maker = ChainKeyMaker::new(ctx, text, base_len);
    let mut pending = Vec::new();
    let mut receiver = None;
    let mut link = subject.as_ref();
    let mut link_access = access_kind;
    loop {
        let keys = link
            .keys
            .as_ref()
            .expect("every link below a verbatim subject is keyed");
        let cache_key = maker.key(
            &keys.facts,
            keys.chain,
            &keys.vars,
            link.len as usize - base_len,
        );
        // A verbatim link's scope key is its text, which starts where the
        // subject's does.
        let hit = cache_key.as_ref().and_then(lookup_chain_cache).or_else(|| {
            keys.facts
                .narrowable()
                .then(|| lookup_scope_for_subject(&text[..link.len as usize], ctx))
                .flatten()
        });
        if let Some(hit) = hit {
            if pending.is_empty() {
                return Some(super::read_as_accessed(
                    &subject.expr,
                    hit,
                    access_kind,
                    ctx,
                ));
            }
            receiver = Some(hit);
            break;
        }
        pending.push((link, link_access, cache_key));
        let Some(below) = link.below.as_deref() else {
            break;
        };
        // A method call reads its receiver through `->`, while a property
        // chain passes its own access kind down.
        if matches!(link.expr.as_ref(), SubjectExpr::CallExpr { .. }) {
            link_access = AccessKind::Arrow;
        }
        link = below;
    }

    for (link, link_access, cache_key) in pending.into_iter().rev() {
        receiver = Some(super::resolve_chain_link(
            &link.expr,
            link_access,
            cache_key.as_ref(),
            receiver.take(),
            ctx,
        ));
    }
    Some(super::read_as_accessed(
        &subject.expr,
        receiver.unwrap_or_default(),
        access_kind,
        ctx,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The links of a chain, each one's text a prefix of the next one's.
    fn chain(links: usize) -> (String, Vec<usize>) {
        let mut text = String::from("$start");
        let mut ends = vec![text.len()];
        for _ in 0..links {
            text.push_str("->a()");
            ends.push(text.len());
        }
        (text, ends)
    }

    #[test]
    fn each_link_reuses_the_subject_of_the_link_inside_it() {
        let (text, ends) = chain(3);
        let _cache = super::super::with_chain_resolution_cache();
        let _held = HeldText::new(&text);
        let inner = shared_subject(&text[..ends[2]]).expect("held text");
        let outer = shared_subject(&text).expect("held text");
        let below = outer.below.as_ref().expect("a link has a receiver");
        assert!(Rc::ptr_eq(below, &inner));
        assert!(outer.keys.as_ref().is_some_and(|keys| keys.verbatim));
        assert_eq!(*outer.expr, SubjectExpr::parse(&text));

        let parsed = parse_held_subject(&text).expect("held text");
        assert_eq!(parsed.receiver_text, Some(&text[..ends[2]]));
    }

    #[test]
    fn text_that_is_not_held_is_not_shared() {
        let (text, _) = chain(2);
        let _cache = super::super::with_chain_resolution_cache();
        assert!(shared_subject(&text).is_none());
        {
            let _held = HeldText::new(&text);
            assert!(shared_subject(&text).is_some());
        }
        assert!(shared_subject(&text).is_none());
    }

    #[test]
    fn a_long_chain_of_shared_subjects_is_freed_without_recursing() {
        let (text, ends) = chain(100_000);
        let _cache = super::super::with_chain_resolution_cache();
        let held = HeldText::new(&text);
        // The checks of a chain meet its links innermost first.
        let mut outermost = None;
        for end in ends {
            outermost = shared_subject(&text[..end]);
        }
        // Releasing the text forgets every link but the one held here, which
        // is then the only holder of the whole chain.
        drop(held);
        drop(outermost);
    }
}

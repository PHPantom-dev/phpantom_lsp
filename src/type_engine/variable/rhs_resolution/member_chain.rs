//! Member chains (`$x->a()->b->c()`), folded outward from their base
//! instead of recursing once per link.

use mago_syntax::cst::*;

use crate::atom::bytes_to_str;
use crate::type_engine::resolver::VarResolutionCtx;
use crate::types::ResolvedType;

use super::method_calls::{
    resolve_method_call_on_receiver, resolve_method_receiver, selected_member_names,
};
use super::nullsafe::{ReceiverNullability, apply_nullsafe_short_circuit, chain_has_nullsafe};
use super::property_access::instance_property_type;
use super::scope_reads::{narrowed_subject_from_scope, refine_remembered_call};
use super::{calls, peel_type_transparent, resolve_rhs_expression, runtime_named_member_type};
use crate::type_engine::type_ops::condition_facts::{expr_to_subject_key, push_member_key};

/// One link of a member chain: `->method(args)` or `->property` applied to
/// `object`.
struct ChainLink<'b> {
    /// The expression the link was peeled from, which is what a check
    /// written on it is keyed under.
    expr: &'b Expression<'b>,
    object: &'b Expression<'b>,
    selector: &'b ClassLikeMemberSelector<'b>,
    /// The arguments of a call; `None` for a property read.
    argument_list: Option<&'b ArgumentList<'b>>,
    nullsafe: bool,
    /// Where the key a check on the link is recorded under ends, and in
    /// which buffer (see [`link_keys`]).  `None` when the link has no key.
    key: Option<(usize, usize)>,
    /// What the scope knows a property read holds, kept for the fold when
    /// a `?->` on the way still has to add the `null` it evaluates to.
    narrowed: Option<Vec<ResolvedType>>,
    /// The properties a read whose name is not spelled out can name.
    names: Vec<String>,
}

impl<'b> ChainLink<'b> {
    /// The link `peeled` is, if it is a method call or a property read.
    fn of(peeled: &'b Expression<'b>) -> Option<Self> {
        let (object, selector, argument_list, nullsafe) = match peeled {
            Expression::Call(Call::Method(call)) => {
                (call.object, &call.method, Some(&call.argument_list), false)
            }
            Expression::Call(Call::NullSafeMethod(call)) => {
                (call.object, &call.method, Some(&call.argument_list), true)
            }
            Expression::Access(Access::Property(access)) => {
                (access.object, &access.property, None, false)
            }
            Expression::Access(Access::NullSafeProperty(access)) => {
                (access.object, &access.property, None, true)
            }
            _ => return None,
        };
        Some(Self {
            expr: peeled,
            object,
            selector,
            argument_list,
            nullsafe,
            key: None,
            narrowed: None,
            names: Vec::new(),
        })
    }
}

/// Resolve a method call or a property read, walking its receiver spine
/// iteratively.
///
/// `$x->a()->b->c()` nests one member access per link, and each link's
/// receiver is the link before it — a chain, not a tree.  Resolving the
/// outermost link and recursing into its receiver therefore costs a stack
/// frame per link, so a long enough chain overflows the stack whatever
/// size it is given.  Hand-written code stays short, but generated query
/// builders and generated API clients do not.
///
/// So the spine is peeled into a `Vec` and folded outward from the base
/// instead: only the innermost link resolves an object expression (which
/// is where `$this`, a bare variable, or `(new Foo)` is read), and every
/// link after it is handed the previous link's result as its receiver.
///
/// The fold starts at the outermost link whose type is known without its
/// receiver, so nothing inside that link is resolved at all.
pub(super) fn resolve_member_chain<'b>(
    expr: &'b Expression<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // What the link being folded reads from: the result of the link inside
    // it, or `None` at the base of the spine, which is left to the
    // innermost link because it knows how to read it as a receiver.
    let mut receiver: Option<Vec<ResolvedType>> = None;
    let mut links: Vec<ChainLink<'b>> = Vec::new();
    let mut current = expr;
    loop {
        let peeled = peel_type_transparent(current);
        let Some(link) = ChainLink::of(peeled) else {
            break;
        };
        // A link the walker typed before a call in the chain changed what
        // it reads (`$qb->from(…)` in `$qb->from(…)->getQuery()`, where the
        // call changes `$qb`) is what the rest of the chain was handed, so
        // the fold starts there rather than at a base that now reads the
        // changed scope.  The outermost link is the expression itself,
        // which the caller has already looked up.
        if !links.is_empty()
            && let Some(recorded) = ctx.recorded_expr_type(current).or_else(|| {
                (!std::ptr::eq(peeled, current))
                    .then(|| ctx.recorded_expr_type(peeled))
                    .flatten()
            })
        {
            receiver = Some(recorded.to_vec());
            break;
        }
        current = link.object;
        links.push(link);
    }
    let keys = link_keys(&mut links);

    // A property read the scope already knows needs nothing from its
    // receiver, so the fold starts at the outermost one.
    let mut fold = links.len();
    for (index, link) in links.iter_mut().enumerate() {
        if link.argument_list.is_some() {
            continue;
        }
        let Some(key) = key_of(&keys, link) else {
            if !matches!(link.selector, ClassLikeMemberSelector::Identifier(_)) {
                // A name holding known strings reads whichever property
                // it holds; any other is a member named at runtime (see
                // `runtime_named_member_type`).
                link.names = selected_member_names(link.selector, ctx);
                if link.names.is_empty() {
                    receiver = Some(runtime_named_member_type());
                    fold = index;
                    break;
                }
            }
            continue;
        };
        // A ternary or match arm narrows the whole path, not just the
        // variable it is rooted at: `$a->alt ? $a->alt : $a->title`
        // proves `$a->alt` truthy for its own then-arm, and that proof is
        // keyed under the path.  Checked before the scope lookup because
        // the arm describes this branch specifically, where the scope
        // entry describes the statement as a whole.
        if !ctx.match_arm_narrowing.is_empty()
            && let Some(narrowed) = ctx.match_arm_narrowing.get(key)
        {
            receiver = Some(narrowed.clone());
            fold = index;
            break;
        }
        // A read narrowed through if/elseif conditions, or assigned inside
        // a guarded `if`.
        if let Some(from_scope) = narrowed_subject_from_scope(key, link.expr, ctx) {
            // The key is shared by the `->` and `?->` spellings and holds
            // what the read finds with every receiver set, so a `?->` on
            // the way adds back the `null` its short-circuit evaluates to,
            // which takes the receiver to tell.
            if !ctx.nullsafe_receivers_set && (link.nullsafe || chain_has_nullsafe(link.object)) {
                link.narrowed = Some(from_scope);
                continue;
            }
            receiver = Some(from_scope);
            fold = index;
            break;
        }
    }

    // Whether the receiver being folded was read with a plain `->` off a
    // value that can be `null`.  PHP gives `null` for that read (with a
    // warning), so a `?->` after it short-circuits: `$h->item?->get()` on
    // a `?Holder $h`.  The read keeps its declared type, because the
    // mistake is the read off `null`, not whatever is done with the result.
    let mut read_from = ReceiverNullability::Never;
    for link in links[..fold].iter_mut().rev() {
        let (mut resolved, nullability) = match link.argument_list {
            Some(argument_list) => {
                let (owners, receiver_resolved) = match receiver.take() {
                    Some(resolved) => {
                        (ResolvedType::into_arced_classes(resolved.clone()), resolved)
                    }
                    None => resolve_method_receiver(link.object, ctx),
                };
                let nullability = ReceiverNullability::of(&receiver_resolved);
                let mut resolved = resolve_method_call_on_receiver(
                    link.object,
                    link.selector,
                    argument_list,
                    Some((owners, receiver_resolved)),
                    ctx,
                );
                calls::finish_return_constant_operands(&mut resolved, ctx);
                // A check written on the call itself (`if ($h->get()
                // instanceof Foo)`, `if ($this->option('from') !== null)`)
                // is keyed under the call's own text, so a later occurrence
                // of that text reads the narrowed type instead of the
                // method's declared return type.  The key holds what the
                // call returns with its receiver set, which is shared by
                // the `->` and `?->` spellings, so the short-circuit `null`
                // is folded in after it.
                if let Some(narrowed) = key_of(&keys, link)
                    .and_then(|key| narrowed_subject_from_scope(key, link.expr, ctx))
                {
                    resolved = refine_remembered_call(narrowed, resolved, ctx);
                }
                (resolved, nullability)
            }
            None => match (link.narrowed.take(), link.selector) {
                (Some(narrowed), _) => {
                    let receiver = receiver
                        .take()
                        .unwrap_or_else(|| resolve_rhs_expression(link.object, ctx));
                    (narrowed, ReceiverNullability::of(&receiver))
                }
                (None, ClassLikeMemberSelector::Identifier(ident)) => instance_property_type(
                    link.object,
                    bytes_to_str(ident.value),
                    receiver.take(),
                    ctx,
                ),
                (None, _) => {
                    let receiver = receiver.take();
                    let mut results: Vec<ResolvedType> = Vec::new();
                    let mut nullability = ReceiverNullability::Never;
                    for name in &link.names {
                        let (read, read_nullability) =
                            instance_property_type(link.object, name, receiver.clone(), ctx);
                        nullability = nullability.or_read_from(read_nullability);
                        for rt in read {
                            ResolvedType::push_unique(&mut results, rt);
                        }
                    }
                    (results, nullability)
                }
            },
        };
        let nullability = nullability.or_read_from(read_from);
        if !ctx.nullsafe_receivers_set {
            apply_nullsafe_short_circuit(&mut resolved, nullability, link.nullsafe, link.object);
        }
        // A plain call on `null` throws, so what it returns was never read
        // from one, and a `?->` has put its `null` in the type already.
        read_from = if link.nullsafe || link.argument_list.is_some() {
            ReceiverNullability::Never
        } else {
            nullability
        };
        receiver = Some(resolved);
    }
    // `links` always holds at least the link this was entered on.
    receiver.unwrap_or_default()
}

/// Give every link the key a check on it is recorded under, and return
/// the buffers those keys are read from.
///
/// A link's key is the key of the link inside it plus what the link adds,
/// so the keys of a chain are prefixes of its outermost link's key and
/// share one buffer.  Rendering each from scratch, or holding each as its
/// own string, would cost the length of the chain at every link of it.  A
/// link whose receiver is wrapped (`($a->b)->c`) is not a prefix of
/// anything and starts a buffer of its own.
fn link_keys<'b>(links: &mut [ChainLink<'b>]) -> Vec<String> {
    let mut buffers: Vec<String> = Vec::new();
    // The expression and key of the link inside the one being keyed.
    let mut inner: Option<(&'b Expression<'b>, Option<(usize, usize)>)> = None;
    for link in links.iter_mut().rev() {
        link.key = match inner {
            Some((inner_expr, inner_key)) if std::ptr::eq(link.object, inner_expr) => inner_key
                .and_then(|(buffer, _)| {
                    let key = &mut buffers[buffer];
                    push_member_key(key, link.selector, link.argument_list)?;
                    Some((buffer, key.len()))
                }),
            _ => expr_to_subject_key(link.expr).map(|key| {
                buffers.push(key);
                (buffers.len() - 1, buffers[buffers.len() - 1].len())
            }),
        };
        inner = Some((link.expr, link.key));
    }
    buffers
}

/// The key [`link_keys`] gave `link`, read from the buffers it returned.
fn key_of<'k>(keys: &'k [String], link: &ChainLink<'_>) -> Option<&'k str> {
    link.key.map(|(buffer, end)| &keys[buffer][..end])
}

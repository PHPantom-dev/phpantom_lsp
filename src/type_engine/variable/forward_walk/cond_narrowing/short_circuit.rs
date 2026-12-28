//! A check on a `?->` chain holds in two worlds: one where every receiver
//! along the chain was set and the chain read its member, and one where a
//! receiver was `null` and the chain short-circuited to `null`.
//!
//! The scope key a chain is narrowed under is shared with the same chain
//! spelled with `->` (see [`condition_facts::expr_to_subject_key`]), so it
//! describes the first world only.  Narrowing it alone treats a check the
//! short-circuit `null` could have passed as one only the member's value
//! could: `if ($m?->items())`, with `items()` returning an object, leaves
//! no member value for the else branch, so the branch reads as dead, and
//! the join after the `if` keeps the `if` body's non-null `$m`.  The
//! second world is narrowed beside the first and joined back in when the
//! check could pass on it.

use super::*;

/// One `?->` chain a condition reads.
pub(crate) struct ShortCircuitChain {
    /// The scope key the chain's value is narrowed under.
    pub(super) key: String,
    /// The receivers a `?->` in the chain short-circuits on, outermost
    /// first; `None` for one that is not a narrowing subject (`make()?->x`).
    receivers: Vec<Option<String>>,
}

/// The `?->` chains `condition` checks directly.
///
/// Only a whole chain counts: `$a?->b()->c()` is one chain, keyed under
/// its outermost link.  A chain inside an argument of another chain, or on
/// the left of `??`, is not the value the condition tests.
pub(crate) fn short_circuit_chains(condition: &Expression<'_>) -> Vec<ShortCircuitChain> {
    let mut chains = Vec::new();
    collect_chains(condition, &mut chains);
    chains
}

fn collect_chains(expr: &Expression<'_>, out: &mut Vec<ShortCircuitChain>) {
    match expr {
        Expression::Parenthesized(inner) => collect_chains(inner.expression, out),
        Expression::UnaryPrefix(prefix) => collect_chains(prefix.operand, out),
        Expression::Binary(binary) if !binary.operator.is_null_coalesce() => {
            collect_chains(binary.lhs, out);
            collect_chains(binary.rhs, out);
        }
        Expression::Call(Call::Function(call)) => {
            for argument in call.argument_list.arguments.iter() {
                collect_chains(argument.value(), out);
            }
        }
        Expression::Construct(Construct::Isset(isset)) => {
            for value in isset.values.iter() {
                collect_chains(value, out);
            }
        }
        Expression::Construct(Construct::Empty(empty)) => collect_chains(empty.value, out),
        Expression::Access(Access::Property(_) | Access::NullSafeProperty(_))
        | Expression::Call(Call::Method(_) | Call::NullSafeMethod(_)) => {
            let mut receivers = Vec::new();
            let mut node = expr;
            while let Some((receiver, nullsafe)) = chain_receiver(node) {
                if nullsafe {
                    receivers.push(condition_facts::expr_to_subject_key(receiver));
                }
                node = receiver;
            }
            if receivers.is_empty() {
                return;
            }
            if let Some(key) = condition_facts::expr_to_subject_key(expr) {
                out.push(ShortCircuitChain { key, receivers });
            }
        }
        _ => {}
    }
}

/// The scope `entry` becomes where `chain` short-circuited, before the
/// condition narrows it: the chain is `null`, and so is its receiver when
/// only one of them could be.  `None` when no receiver can be `null`.
pub(crate) fn short_circuit_world(
    chain: &ShortCircuitChain,
    entry: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ScopeState> {
    let mut world = entry.clone();
    let mut nullable: Vec<&str> = Vec::new();
    let mut unknown = false;
    for receiver in &chain.receivers {
        let Some(receiver) = receiver else {
            unknown = true;
            continue;
        };
        seed_synthetic_key_if_needed(receiver, &mut world, ctx);
        let types = world.get(receiver);
        if types.is_empty() {
            unknown = true;
        } else if types.iter().any(|rt| rt.type_string.accepts_null()) {
            nullable.push(receiver);
        }
    }
    match (nullable.as_slice(), unknown) {
        ([], false) => return None,
        ([only], false) => {
            let only = only.to_string();
            world.set(&only, vec![ResolvedType::from_type_string(PhpType::null())]);
        }
        _ => {}
    }
    world.set(
        &chain.key,
        vec![ResolvedType::from_type_string(PhpType::null())],
    );
    Some(world)
}

/// Join the short-circuited `world`, once the condition has narrowed it,
/// into `scope`, the world where `chain` read its member, when the
/// condition could hold on a `null` chain.
///
/// Every receiver is set in `scope` itself, so it is narrowed to that
/// first.  A condition that cannot hold on a `null` chain, as
/// `empty($item?->names)` failing cannot, leaves `scope` the only world
/// there is, receivers and all.
///
/// The chain's key keeps what `scope` says of it: it describes the chain
/// with its receivers set, which the short-circuited world says nothing
/// about.
pub(crate) fn join_short_circuit_world(
    chain: &ShortCircuitChain,
    mut world: ScopeState,
    entry: &ScopeState,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if !scope.unreachable {
        for receiver in chain.receivers.iter().flatten() {
            seed_synthetic_key_if_needed(receiver, scope, ctx);
            strip_null_from_scope(receiver, scope, ctx);
        }
    }
    if world.unreachable {
        return;
    }
    let key_source = if scope.unreachable { entry } else { &*scope };
    match key_source.get(&chain.key) {
        [] => world.remove(&chain.key),
        types => world.set(&chain.key, types.to_vec()),
    }
    scope.merge_branch(&world);
}

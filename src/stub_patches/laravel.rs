//! The closures Laravel's query builder hands a builder to.
//!
//! `Illuminate\Database\Query\Builder` documents its closure parameters as
//! a bare `\Closure`, where the Eloquent builder spells out
//! `\Closure(static): mixed`. Each of them is called with a query of its
//! own: a nested `where()` or `having()` gets `forNestedWhere()`, a
//! subquery (`whereExists()`, `fromSub()`, `orderBy()`, `union()`) gets
//! `forSubQuery()` or `newQuery()`, and a join's `$first` gets the
//! `JoinClause` the join is building. Without the signature, the
//! closure's untyped `$query` or `$join` has no members.

use crate::php_type::{PhpType, TypeKind};
use crate::types::ClassInfo;

use super::classes::update_method_at;

const QUERY_BUILDER: &str = "Illuminate\\Database\\Query\\Builder";
const JOIN_CLAUSE: &str = "Illuminate\\Database\\Query\\JoinClause";

/// Type the closures of Laravel's query builder; `false` for any other
/// class.
pub(super) fn patch(class: &mut ClassInfo) -> bool {
    if class.fqn().as_str() != QUERY_BUILDER {
        return false;
    }
    for idx in 0..class.methods.len() {
        let typed: Vec<(usize, PhpType)> = class.methods[idx]
            .parameters
            .iter()
            .enumerate()
            .filter_map(|(position, param)| {
                let closure = closure_receives(&param.name)?;
                let hint = param.type_hint.as_ref()?;
                Some((position, with_typed_closure(hint, closure)?))
            })
            .collect();
        if typed.is_empty() {
            continue;
        }
        update_method_at(class, idx, |method| {
            let parameters = method.parameters.make_mut();
            for (position, hint) in typed {
                parameters[position].type_hint = Some(hint);
            }
        });
    }
    true
}

/// The closure the parameter `name` takes, typed with what it is called
/// with. `paginate()`'s `$perPage` and `$total` closures get no builder.
fn closure_receives(name: &str) -> Option<PhpType> {
    match name {
        "$first" => Some(PhpType::parse(&format!("Closure({JOIN_CLAUSE}): mixed"))),
        "$column" | "$query" | "$callback" | "$table" => {
            Some(PhpType::parse("Closure(static): mixed"))
        }
        _ => None,
    }
}

/// `hint` with its bare `\Closure` alternative replaced by `closure`, or
/// `None` when it has no such alternative.
fn with_typed_closure(hint: &PhpType, closure: PhpType) -> Option<PhpType> {
    let TypeKind::Union(members) = hint.kind() else {
        return None;
    };
    let is_bare_closure = |m: &PhpType| matches!(m.kind(), TypeKind::Named(_)) && m.is_closure();
    if !members.iter().any(is_bare_closure) {
        return None;
    }
    Some(PhpType::union(
        members
            .iter()
            .map(|m| {
                if is_bare_closure(m) {
                    closure.clone()
                } else {
                    m.clone()
                }
            })
            .collect(),
    ))
}

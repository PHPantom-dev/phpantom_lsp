//! What joining and comparing large types came to, kept for the length of a
//! request or a file's diagnostic pass.
//!
//! Every pass over a loop body, and every walk of the method around it,
//! joins and compares the same shapes at the same places, and doing so for
//! two shapes of a hundred entries goes through every value they hold.  The
//! answer is the same for the same types wherever it is asked, and types are
//! interned, so finding the last one costs a hash of a few pointers.

use std::cell::RefCell;
use std::hash::Hash;

use super::shapes::ShapeFold;
use super::{FxMap, PhpType, TypeKind};
use crate::type_engine::{MemoGuard, MemoScope, activate_memo};

/// The shapes joined, the group of each, and how they were folded.
type ShapeJoin = (Vec<PhpType>, Option<Vec<usize>>, ShapeFold);

#[derive(Default)]
pub(crate) struct TypeMemo {
    values: FxMap<Vec<PhpType>, PhpType>,
    shapes: FxMap<ShapeJoin, Vec<PhpType>>,
    subshapes: FxMap<(PhpType, PhpType), bool>,
}

thread_local! {
    static TYPE_MEMO: RefCell<Option<TypeMemo>> = const { RefCell::new(None) };
}

/// The guard [`with_type_memo`] hands back.
pub(crate) type TypeMemoGuard = MemoGuard<TypeMemo>;

/// Activate the memo for the current thread.  Its answers hold for
/// every pass, so a nested one always shares it.
pub(crate) fn with_type_memo() -> TypeMemoGuard {
    activate_memo(&TYPE_MEMO, MemoScope::Shared)
}

/// `join(members)`, for the join of runtime values.
pub(super) fn joined_values(
    members: Vec<PhpType>,
    join: impl FnOnce(Vec<PhpType>) -> PhpType,
) -> PhpType {
    // Joining a few names and literals is no more work than looking it up.
    let is_plain =
        |ty: &PhpType| matches!(ty.raw_kind(), TypeKind::Named(_) | TypeKind::Literal(_));
    if members.iter().all(is_plain) {
        return join(members);
    }
    memoized(|memo| &mut memo.values, members, join)
}

/// `join(members, groups)`, for the join of array shapes `fold` describes.
pub(super) fn joined_shapes(
    members: Vec<PhpType>,
    groups: Option<&[usize]>,
    fold: ShapeFold,
    join: impl FnOnce(Vec<PhpType>) -> Vec<PhpType>,
) -> Vec<PhpType> {
    if members.len() < 2 {
        return join(members);
    }
    let key = (members, groups.map(<[usize]>::to_vec), fold);
    memoized(|memo| &mut memo.shapes, key, |(members, ..)| join(members))
}

/// `compare()`, for whether the shape `sub` is a subtype of the shape
/// `wider`.
pub(super) fn is_subshape(sub: &PhpType, wider: &PhpType, compare: impl FnOnce() -> bool) -> bool {
    memoized(
        |memo| &mut memo.subshapes,
        (sub.clone(), wider.clone()),
        |_| compare(),
    )
}

fn memoized<K: Clone + Eq + Hash, V: Clone>(
    table: fn(&mut TypeMemo) -> &mut FxMap<K, V>,
    key: K,
    work_out: impl FnOnce(K) -> V,
) -> V {
    let known = TYPE_MEMO.with(|memo| {
        memo.borrow_mut()
            .as_mut()
            .map(|memo| table(memo).get(&key).cloned())
    });
    match known {
        Some(Some(answer)) => answer,
        // What is worked out while two recursive types are being compared can
        // rest on their being taken for equal, which may turn out wrong.
        Some(None) if !super::recursive::is_comparing() => {
            let answer = work_out(key.clone());
            TYPE_MEMO.with(|memo| {
                if let Some(memo) = memo.borrow_mut().as_mut() {
                    table(memo).insert(key, answer.clone());
                }
            });
            answer
        }
        _ => work_out(key),
    }
}

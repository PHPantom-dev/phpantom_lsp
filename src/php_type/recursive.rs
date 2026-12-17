//! Types that contain themselves: PHPStan's `__recursive<…>`.
//!
//! A [`Recursive`](TypeKind::Recursive) type is a body that holds the whole
//! type again where it has a [`Recursion`](TypeKind::Recursion). The
//! references count binders outwards (`1` is the innermost one around
//! them), so two types that spell the same recursion are one interned node
//! whatever their references were called.
//!
//! The node never refers to itself: the body holds the reference, not the
//! type, and [`PhpType::unfold_recursive`] builds the one-level-deeper form
//! afresh where a question needs to look inside. A handle cycle would keep
//! the node alive forever, since the interner frees a type only when its
//! last handle goes.

use std::cell::RefCell;
use std::collections::HashSet;

use super::*;

impl PhpType {
    /// `__recursive<body>`: the type that is `body` with itself where
    /// `body` holds `__recursion`.
    ///
    /// A body that never refers to the type is just the body. One that
    /// refers to it outside of anything holding it (`__recursion|int`)
    /// does not describe any particular values, so it reads as `mixed`.
    pub fn recursive(body: PhpType) -> PhpType {
        if !refers_to(&body, 1) {
            return body;
        }
        if !is_guarded(&body) {
            return PhpType::mixed();
        }
        let widened = substitute_recursion(&body, 1, &erasure(&body));
        TypeKind::Recursive(Box::new(RecursiveType { body, widened })).into()
    }

    /// `__recursion` (`level` 1) or `__recursion<level>`: the recursive type
    /// `level` binders out from where it is written.
    pub fn recursion(level: u32) -> PhpType {
        TypeKind::Recursion(level).into()
    }

    /// One level deeper: the body of this recursive type with the type
    /// itself where the body refers to it, so that what a question reads
    /// out of it, like the value of an offset, is the recursive type again
    /// rather than a reference. Any other type comes back as it is.
    pub fn unfold_recursive(&self) -> PhpType {
        match self.as_recursive() {
            Some(recursive) => substitute_recursion(&recursive.body, 1, self),
            None => self.clone(),
        }
    }

    /// The answer to a subtype question one of whose sides is a recursive
    /// type, or `None` when neither is.
    ///
    /// Each side that is one is unfolded and the question asked again. A
    /// question met again while it is being answered holds: the types
    /// repeat there, so nothing below it can tell them apart that the
    /// levels above did not already (the coinductive reading, which is the
    /// one that makes `__recursive<array{next: __recursion|null}>` a
    /// subtype of itself written out one level).
    pub(super) fn subtype_of_recursive(&self, supertype: &PhpType) -> Option<bool> {
        if self.as_recursive().is_none() && supertype.as_recursive().is_none() {
            return None;
        }
        // The alternatives of a union are compared one by one first, so that
        // only the ones that need it are unfolded.
        if self.as_recursive().is_none() && matches!(self.raw_kind(), TypeKind::Union(_)) {
            return None;
        }
        thread_local! {
            static ASSUMED: RefCell<HashSet<(PhpType, PhpType)>> = RefCell::new(HashSet::new());
        }
        let pair = (self.clone(), supertype.clone());
        if !ASSUMED.with(|assumed| assumed.borrow_mut().insert(pair.clone())) {
            return Some(true);
        }
        let answer = self
            .unfold_recursive()
            .is_subtype_of(&supertype.unfold_recursive());
        ASSUMED.with(|assumed| assumed.borrow_mut().remove(&pair));
        Some(answer)
    }

    /// This type, what a value the body of a loop computes from itself holds
    /// when one pass of the body begins, with each value the body nests in
    /// itself folded into a type that contains itself, or `None` when it
    /// holds none. `before` is what the value held when the pass before
    /// began, and `entered` what it held when the loop was entered.
    ///
    /// An alternative that nests one of `before` becomes the type that
    /// contains itself (see [`fold_repetition`](Self::fold_repetition)),
    /// and one that such a type already holds, like the type written out one
    /// level, becomes that type: the passes after it add nothing. An array
    /// whose entries are values of their own (`$list['head']` in
    /// `$list['head'] = ['next' => $list['head']]`) is folded entry by entry,
    /// against the same entry of the arrays with the same keys before.
    ///
    /// What the value held before the loop is where the nesting ends, not a
    /// pass nested in the next one, so it is neither folded nor folded into.
    pub(crate) fn fold_loop_nesting(&self, before: &PhpType, entered: &PhpType) -> Option<PhpType> {
        fold_alternatives(
            self,
            &alternatives(before),
            &alternatives(entered),
            Folding::Entry,
        )
    }

    /// This type, what a value the body of a loop computes from itself holds
    /// when the last pass of the body ends, with each alternative that nests
    /// what the value held when that pass began (`before`) as the type that
    /// contains itself written out one level, or `None` when none does.
    ///
    /// The passes before the last one walk a loop nested in the body only
    /// once, so a value they fold holds what the nested loop leaves after
    /// one pass. The last pass walks it in full and nests that type in a
    /// value that holds more; the type that contains itself holds both.
    /// What the type already holds stays as it is.
    pub(crate) fn fold_loop_exit(&self, before: &PhpType, entered: &PhpType) -> Option<PhpType> {
        fold_alternatives(
            self,
            &alternatives(before),
            &alternatives(entered),
            Folding::Exit,
        )
    }

    /// This alternative of a value a loop nests in itself on every pass, like
    /// `$node = ['next' => $node]`, as a type that contains itself, or `None`
    /// when it does not hold one of `previous`, the non-empty arrays the
    /// value was when the pass began.
    ///
    /// Where this type holds one of them below an array (or below another
    /// type that is not a union), it holds itself instead. That type has to
    /// hold both this type and the arrays it replaced, or the passes were
    /// not repeating one step: `['previous' => $b['value']]` holds part of
    /// the value before it, not the value.
    ///
    /// An empty array or a scalar the value held is a value of its own, like
    /// the `[]` a list starts from, not the previous pass nested in it.
    fn fold_repetition(&self, previous: &[&PhpType]) -> Option<PhpType> {
        if previous.is_empty() || self.as_recursive().is_some() || !self.is_array_like() {
            return None;
        }
        let replaced: RefCell<Vec<PhpType>> = RefCell::new(Vec::new());
        let body = replace_nested(self, false, &|ty| {
            if !previous.contains(&ty) {
                return None;
            }
            let mut replaced = replaced.borrow_mut();
            if !replaced.contains(ty) {
                replaced.push(ty.clone());
            }
            Some(PhpType::recursion(1))
        })?;
        let replaced = replaced.into_inner();
        let recursive = PhpType::recursive(body);
        (recursive.as_recursive().is_some()
            && self.is_subtype_of(&recursive)
            && replaced.iter().all(|ty| ty.is_subtype_of(&recursive)))
        .then(|| recursive.minimized())
    }

    /// This recursive type with the shapes in its body that list the same
    /// keys as the body itself taken for the type again, when that is the
    /// same type.
    ///
    /// Loops nested in each other nest a value more than one level per pass
    /// of the outer loop: `$a = [$a]` in two loops folds into
    /// `__recursive<array{0|array{0|__recursion}}>`, which holds the same
    /// values as `__recursive<array{0|__recursion}>`.
    fn minimized(self) -> PhpType {
        let Some(recursive) = self.as_recursive() else {
            return self;
        };
        let Some(keys) = shape_keys(&recursive.body) else {
            return self;
        };
        let Some(body) = replace_nested(&recursive.body, false, &|ty| {
            (ty.as_recursive().is_none() && shape_keys(ty).as_ref() == Some(&keys))
                .then(|| PhpType::recursion(1))
        }) else {
            return self;
        };
        let candidate = PhpType::recursive(body);
        if candidate.as_recursive().is_some() && candidate.equivalent(&self) {
            candidate
        } else {
            self
        }
    }
}

/// Where in a pass of a loop a value is folded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Folding {
    /// Where the pass begins, the value the next walk starts from: see
    /// [`PhpType::fold_loop_nesting`].
    Entry,
    /// Where the last pass ends, the value the loop leaves: see
    /// [`PhpType::fold_loop_exit`].
    Exit,
}

/// [`PhpType::fold_loop_nesting`] or [`PhpType::fold_loop_exit`] on `now`,
/// against the alternatives `before` and `entered`.
fn fold_alternatives(
    now: &PhpType,
    before: &[&PhpType],
    entered: &[&PhpType],
    folding: Folding,
) -> Option<PhpType> {
    let members = alternatives(now);
    let mut recursive: Vec<PhpType> = before
        .iter()
        .chain(&members)
        .filter(|member| member.as_recursive().is_some())
        .map(|member| (*member).clone())
        .collect();
    let previous: Vec<&PhpType> = before
        .iter()
        .copied()
        .filter(|member| !entered.contains(member) && member.is_provably_non_empty())
        .collect();
    let mut changed = false;
    let rebuilt: Vec<PhpType> = members
        .iter()
        .map(|member| {
            if member.as_recursive().is_some()
                || entered.contains(member)
                || !member.is_array_like()
            {
                return (*member).clone();
            }
            if let Some(holder) = recursive.iter().find(|r| member.is_subtype_of(r)) {
                if folding == Folding::Exit {
                    return (*member).clone();
                }
                changed = true;
                return holder.clone();
            }
            if let Some(folded) = member.fold_repetition(&previous) {
                changed = true;
                recursive.push(folded.clone());
                return match folding {
                    Folding::Entry => folded,
                    Folding::Exit => folded.unfold_recursive(),
                };
            }
            match fold_entries(member, before, entered, folding) {
                Some(folded) => {
                    changed = true;
                    folded
                }
                None => (*member).clone(),
            }
        })
        .collect();
    changed.then(|| PhpType::union(rebuilt))
}

/// The shape `shape` with each entry folded (see
/// [`PhpType::fold_loop_nesting`] and [`PhpType::fold_loop_exit`]) against the same entry of the shapes
/// among `before` that list the same keys, or `None` when none changed.
fn fold_entries(
    shape: &PhpType,
    before: &[&PhpType],
    entered: &[&PhpType],
    folding: Folding,
) -> Option<PhpType> {
    let keys = shape_keys(shape)?;
    let same_keys = |ty: &&&PhpType| shape_keys(ty).as_ref() == Some(&keys);
    let before: Vec<&PhpType> = before
        .iter()
        .filter(same_keys)
        .filter(|ty| !entered.contains(ty))
        .copied()
        .collect();
    if before.is_empty() {
        return None;
    }
    let entered: Vec<&PhpType> = entered.iter().filter(same_keys).copied().collect();
    let values_at = |shapes: &[&PhpType], key: &str| -> Vec<PhpType> {
        shapes
            .iter()
            .filter_map(|shape| shape.shape_value_type(key))
            .flat_map(alternatives)
            .cloned()
            .collect()
    };
    let entries = shape.shape_entries()?;
    let mut changed = false;
    let folded: Vec<ShapeEntry> = entries
        .iter()
        .zip(&keys)
        .map(|(entry, key)| {
            let held = values_at(&before, key);
            let held_on_entry = values_at(&entered, key);
            let held: Vec<&PhpType> = held.iter().collect();
            let held_on_entry: Vec<&PhpType> = held_on_entry.iter().collect();
            match fold_alternatives(&entry.value_type, &held, &held_on_entry, folding) {
                Some(value_type) => {
                    changed = true;
                    ShapeEntry {
                        value_type,
                        ..entry.clone()
                    }
                }
                None => entry.clone(),
            }
        })
        .collect();
    if !changed {
        return None;
    }
    with_entries(shape, folded)
}

/// The shape `shape` with `entries` in place of its own, keeping what the
/// markers around it say about its keys.
fn with_entries(shape: &PhpType, entries: Vec<ShapeEntry>) -> Option<PhpType> {
    Some(match shape.raw_kind() {
        TypeKind::ArrayShape(_, order) => PhpType::array_shape_ordered(entries, *order),
        TypeKind::ListShape(inner) => PhpType::as_list_shape(with_entries(inner, entries)?),
        TypeKind::NonEmptyShape(inner) => PhpType::non_empty_shape(with_entries(inner, entries)?),
        TypeKind::NextIndexShape(inner, next) => {
            PhpType::with_next_index(with_entries(inner, entries)?, *next)
        }
        _ => return None,
    })
}

/// The alternatives of `ty`, with a type that contains itself kept whole.
pub(super) fn alternatives(ty: &PhpType) -> Vec<&PhpType> {
    match ty.raw_kind() {
        TypeKind::Union(members) => members.iter().collect(),
        _ => vec![ty],
    }
}

/// The keys a sealed array shape lists, in order, or `None` for any other
/// type.
pub(super) fn shape_keys(ty: &PhpType) -> Option<Vec<String>> {
    if ty.as_unsealed_shape().is_some() || ty.as_recursive().is_some() {
        return None;
    }
    match ty.kind() {
        TypeKind::ArrayShape(entries, _) => runtime_shape_keys(entries),
        _ => None,
    }
}

/// `ty` with the parts `replace` gives a type for replaced by it, among the
/// parts below an array or another type that is not a union, or `None`
/// when it gives none. The alternatives of a union, at the top or anywhere,
/// are not below it, and neither is what a marker on a shape (`list{…}`,
/// `non-empty-array{…}`) wraps. `nested` says whether `ty` itself is below
/// something.
///
/// A type that contains itself is not walked into: its body refers to
/// itself, which would make a part of the body look like a value of its
/// own.
fn replace_nested(
    ty: &PhpType,
    nested: bool,
    replace: &dyn Fn(&PhpType) -> Option<PhpType>,
) -> Option<PhpType> {
    // Most values nest nothing, and rebuilding them would intern every node
    // again only to find the same ones.
    nests(ty, nested, replace).then(|| rebuild_nested(ty, nested, replace))
}

/// Whether [`replace_nested`] replaces anything in `ty`.
pub(super) fn nests(
    ty: &PhpType,
    nested: bool,
    replace: &dyn Fn(&PhpType) -> Option<PhpType>,
) -> bool {
    if nested && replace(ty).is_some() {
        return true;
    }
    children_nested(ty, nested)
        .is_some_and(|nested| ty.any_child(&mut |child| nests(child, nested, replace)))
}

/// [`replace_nested`] on a type it replaces something in.
fn rebuild_nested(
    ty: &PhpType,
    nested: bool,
    replace: &dyn Fn(&PhpType) -> Option<PhpType>,
) -> PhpType {
    if nested && let Some(replacement) = replace(ty) {
        return replacement;
    }
    let Some(nested) = children_nested(ty, nested) else {
        return ty.clone();
    };
    ty.map_children(&|child| {
        if nests(child, nested, replace) {
            rebuild_nested(child, nested, replace)
        } else {
            child.clone()
        }
    })
}

/// Whether the children of `ty` are below something, for
/// [`replace_nested`], or `None` when they are not to be walked.
fn children_nested(ty: &PhpType, nested: bool) -> Option<bool> {
    match ty.raw_kind() {
        TypeKind::Recursive(_) | TypeKind::Recursion(_) => None,
        TypeKind::Union(_)
        | TypeKind::Intersection(_)
        | TypeKind::Nullable(_)
        | TypeKind::Benevolent(_)
        | TypeKind::ListShape(_)
        | TypeKind::NonEmptyShape(_)
        | TypeKind::NextIndexShape(..)
        | TypeKind::KeyedList(..) => Some(nested),
        _ => Some(true),
    }
}

/// `ty` with `replacement` where it refers to the recursive type `level`
/// binders out.
///
/// `replacement` must not refer to any recursive type around `ty` itself:
/// it is put below the binders `ty` holds without renumbering it.
pub(super) fn substitute_recursion(ty: &PhpType, level: u32, replacement: &PhpType) -> PhpType {
    if !refers_to(ty, level) {
        return ty.clone();
    }
    match ty.raw_kind() {
        TypeKind::Recursion(_) => replacement.clone(),
        TypeKind::Recursive(recursive) => PhpType::recursive(substitute_recursion(
            &recursive.body,
            level + 1,
            replacement,
        )),
        _ => ty.map_children(&|child| substitute_recursion(child, level, replacement)),
    }
}

/// Whether `ty` refers to the recursive type `level` binders out.
fn refers_to(ty: &PhpType, level: u32) -> bool {
    match ty.raw_kind() {
        TypeKind::Recursion(n) => *n == level,
        TypeKind::Recursive(recursive) => refers_to(&recursive.body, level + 1),
        _ => ty.any_child(&mut |child| refers_to(child, level)),
    }
}

/// Whether every reference `body` makes to its own recursive type is below
/// something that holds it: an array, a generic type, a shape, a callable.
/// A union of the type with something else (`__recursion|int`) would be
/// nothing on its own.
fn is_guarded(body: &PhpType) -> bool {
    match body.raw_kind() {
        TypeKind::Recursion(1) => false,
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            members.iter().all(is_guarded)
        }
        TypeKind::Nullable(inner) | TypeKind::Benevolent(inner) => is_guarded(inner),
        _ => true,
    }
}

/// What a reference to the recursive type with body `body` reads as to the
/// code that does not unfold it: the kind of value the body is, without
/// what it holds (`array` for a shape, `Foo` for `Foo<…>`).
fn erasure(body: &PhpType) -> PhpType {
    let erase = |member: &PhpType| -> PhpType {
        if member.is_array_like() {
            return PhpType::array();
        }
        match member.kind() {
            TypeKind::Generic(generic) => PhpType::named(generic.name),
            TypeKind::Callable(callable) => PhpType::named(callable.kind),
            TypeKind::ObjectShape(_) => PhpType::object(),
            _ => PhpType::mixed(),
        }
    };
    match body.kind() {
        TypeKind::Union(members) => PhpType::union(members.iter().map(erase).collect()),
        _ => erase(body),
    }
}

//! Folding a value that loops nest in itself faster, or in more ways, than
//! one repeated step describes.
//!
//! [`PhpType::fold_loop_nesting`] recognises one step a loop repeats: the
//! value now is an array around the value before. Two shapes of code escape
//! it. Loops nested in each other that each wrap the value put many arrays
//! around it per pass of the outer one, a different number on each path, so
//! no two passes repeat the same step. And a loop that wraps the value in one
//! of several arrays leaves alternatives that hold each other rather than
//! themselves.
//!
//! [`PhpType::fold_loop_growth`] gives up telling the levels apart there. All
//! arrays with the same keys, at whatever depth, become one array whose
//! entries hold what any of them held, and which holds itself where any of
//! them held another. That is a wider type, but one another pass adds nothing
//! to.

use std::collections::{HashMap, HashSet};

use super::recursive::{Folding, alternatives, nests, shape_keys};
use super::*;

/// How many arrays with the same keys a loop-carried value may hold one
/// inside the other before its levels are no longer told apart.
const MAX_TOLD_APART_LEVELS: usize = 5;

/// How many kinds of array holding each other are told apart. Each one
/// spells out the others inside it, so the type grows with the factorial of
/// their number; past this the value is just an `array`.
const MAX_TOLD_APART_KINDS: usize = 3;

/// The arrays taken for one another when levels are folded: the shapes with
/// the same keys, or the generic arrays of the same name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum ArrayKind {
    Shape(Vec<String>),
    Generic(String),
}

/// How many arrays of each kind a type holds one inside the other.
type LevelCounts = HashMap<ArrayKind, usize>;

impl PhpType {
    /// This type, what a value the body of a loop computes from itself holds,
    /// with the arrays it nests in itself folded into types that contain
    /// themselves, or `None` when it nests no more than the repeated step
    /// [`fold_loop_nesting`](Self::fold_loop_nesting) and
    /// [`fold_loop_exit`](Self::fold_loop_exit) look for.
    ///
    /// `before` is what the value held when the pass before began, and
    /// `entered` what it held when the loop was entered, which is kept as it
    /// is.
    pub(crate) fn fold_loop_growth(
        &self,
        before: &PhpType,
        entered: &PhpType,
        folding: Folding,
    ) -> Option<PhpType> {
        let members = alternatives(self);
        let before = alternatives(before);
        let entered = alternatives(entered);
        let holders: Vec<&PhpType> = before
            .iter()
            .chain(&members)
            .copied()
            .filter(|member| member.as_recursive().is_some())
            .collect();
        let grown: Vec<&PhpType> = members
            .iter()
            .copied()
            .filter(|member| {
                array_kind(member).is_some()
                    && !entered.contains(member)
                    // What such a type already holds is folded into it as it
                    // is, so only the value a loop leaves needs looking at.
                    && (folding == Folding::Exit
                        || !holders.iter().any(|holder| member.is_subtype_of(holder)))
            })
            .collect();
        if grown.is_empty() {
            return None;
        }

        let mut counter = LevelCounter::default();
        let held = counter.deepest(&before);
        let now = counter.deepest(&grown);
        let too_deep = now.iter().any(|(kind, &levels)| {
            levels > MAX_TOLD_APART_LEVELS && levels > held.get(kind).copied().unwrap_or(0)
        });
        let mut kinds: Vec<ArrayKind> = if too_deep {
            now.into_iter()
                .filter(|(_, levels)| *levels > 1)
                .map(|(kind, _)| kind)
                .collect()
        } else if folding == Folding::Entry {
            kinds_nesting_each_other(&grown, &before, &entered)?
        } else {
            return None;
        };
        // The types that contain themselves already are folded again with
        // the rest, so that one type holds every level.
        for holder in &holders {
            counter.deepest(&[holder]);
        }
        kinds.extend(counter.cyclic);
        kinds.sort_unstable();
        kinds.dedup();

        let folded = FoldedKinds::new(kinds, holders.iter().chain(&grown).copied(), folding);
        let rebuilt: Vec<PhpType> = members
            .iter()
            .map(|member| {
                if grown.contains(member) || (folding == Folding::Entry && holders.contains(member))
                {
                    folded.replace(member)
                } else {
                    (*member).clone()
                }
            })
            .collect();
        let rebuilt = PhpType::union(rebuilt);
        (rebuilt != *self).then_some(rebuilt)
    }
}

/// The kinds of the arrays among `grown` that nest an array the value was when
/// the pass began, when one of them nests an array of another kind that
/// nests one too: the body wraps the value in one of several arrays.
fn kinds_nesting_each_other(
    grown: &[&PhpType],
    before: &[&PhpType],
    entered: &[&PhpType],
) -> Option<Vec<ArrayKind>> {
    let previous: Vec<(&PhpType, ArrayKind)> = before
        .iter()
        .copied()
        .filter(|member| !entered.contains(member) && member.is_provably_non_empty())
        .filter_map(|member| Some((member, array_kind(member)?)))
        .collect();
    let nesting: Vec<(&PhpType, ArrayKind)> = grown
        .iter()
        .copied()
        .filter(|member| {
            nests(member, false, &|ty| {
                previous
                    .iter()
                    .any(|(held, _)| *held == ty)
                    .then(PhpType::never)
            })
        })
        .filter_map(|member| Some((member, array_kind(member)?)))
        .collect();
    let kinds: Vec<ArrayKind> = nesting.iter().map(|(_, kind)| kind.clone()).collect();
    let nests_another = nesting.iter().any(|(member, kind)| {
        nests(member, false, &|ty| {
            previous
                .iter()
                .any(|(held, other)| *held == ty && other != kind && kinds.contains(other))
                .then(PhpType::never)
        })
    });
    nests_another.then_some(kinds)
}

/// The kind of array `ty` is, or `None` when it is none that holds values:
/// not an array, the empty one, or one that says nothing about them.
fn array_kind(ty: &PhpType) -> Option<ArrayKind> {
    let ty = match ty.as_recursive() {
        Some(recursive) => &recursive.body,
        None => ty,
    };
    if let Some(keys) = shape_keys(ty) {
        return (!keys.is_empty()).then_some(ArrayKind::Shape(keys));
    }
    match ty.raw_kind() {
        TypeKind::Generic(generic)
            if matches!(
                generic.name.as_str(),
                "array" | "non-empty-array" | "list" | "non-empty-list"
            ) =>
        {
            Some(ArrayKind::Generic(generic.name.to_string()))
        }
        _ => None,
    }
}

/// Counts the levels of each kind of array types hold. A type that contains
/// itself counts once, with the kinds it repeats noted in `cyclic`.
#[derive(Default)]
struct LevelCounter {
    counted: HashMap<PhpType, LevelCounts>,
    cyclic: HashSet<ArrayKind>,
}

impl LevelCounter {
    /// The most levels any of `types` holds of each kind.
    fn deepest(&mut self, types: &[&PhpType]) -> LevelCounts {
        let mut deepest = LevelCounts::new();
        for ty in types {
            keep_deepest(&mut deepest, self.count(ty));
        }
        deepest
    }

    fn count(&mut self, ty: &PhpType) -> LevelCounts {
        if let Some(counts) = self.counted.get(ty) {
            return counts.clone();
        }
        let mut counts = LevelCounts::new();
        if let Some(recursive) = ty.as_recursive() {
            counts = self.count(&recursive.body);
        } else {
            let mut children = Vec::new();
            ty.any_child(&mut |child| {
                children.push(child.clone());
                false
            });
            for child in &children {
                keep_deepest(&mut counts, self.count(child));
            }
            if let Some(kind) = array_kind(ty) {
                if holds_recursion(ty) {
                    self.cyclic.insert(kind.clone());
                }
                *counts.entry(kind).or_insert(0) += 1;
            }
        }
        // A marker around a shape (`list{…}`) is the same level as the shape.
        if let TypeKind::ListShape(inner)
        | TypeKind::NonEmptyShape(inner)
        | TypeKind::NextIndexShape(inner, _) = ty.raw_kind()
        {
            counts = self.count(inner);
        }
        self.counted.insert(ty.clone(), counts.clone());
        counts
    }
}

fn keep_deepest(deepest: &mut LevelCounts, counts: LevelCounts) {
    for (kind, levels) in counts {
        let held = deepest.entry(kind).or_insert(0);
        *held = levels.max(*held);
    }
}

/// Whether `ty` refers to a recursive type around it.
fn holds_recursion(ty: &PhpType) -> bool {
    matches!(ty.raw_kind(), TypeKind::Recursion(_)) || ty.any_child(&mut holds_recursion)
}

/// Every level of one kind of array, taken for one.
struct FoldedLevel {
    /// The entries of a shape, or the type arguments of a generic array as
    /// entries without a key.
    slots: Vec<FoldedSlot>,
    order: KeyOrder,
    /// The name of a generic array, or `None` for a shape.
    generic: Option<Atom>,
}

impl FoldedLevel {
    /// The array holding `entries` in the slots of this level.
    fn build(&self, entries: Vec<ShapeEntry>) -> PhpType {
        match self.generic {
            Some(name) => PhpType::generic_atom(
                name,
                entries.into_iter().map(|entry| entry.value_type).collect(),
            ),
            None => PhpType::array_shape_ordered(entries, self.order),
        }
    }
}

struct FoldedSlot {
    key: Option<String>,
    optional: bool,
    /// What the levels hold here besides an array of a folded kind.
    values: Vec<PhpType>,
    /// Whether a level holds an array of a folded kind here.
    nests: bool,
}

/// The kinds of array a value nests in itself, each folded into one type that
/// contains itself and the others.
struct FoldedKinds {
    kinds: Vec<ArrayKind>,
    folded: Vec<PhpType>,
}

impl FoldedKinds {
    /// Fold the arrays of `kinds` that `types` hold.
    fn new<'t>(
        kinds: Vec<ArrayKind>,
        types: impl Iterator<Item = &'t PhpType>,
        folding: Folding,
    ) -> Self {
        if kinds.len() > MAX_TOLD_APART_KINDS {
            let folded = vec![PhpType::array(); kinds.len()];
            return FoldedKinds { kinds, folded };
        }
        let mut levels: Vec<Option<FoldedLevel>> = kinds.iter().map(|_| None).collect();
        let mut seen = HashSet::new();
        for ty in types {
            collect_levels(ty, &kinds, &mut levels, &mut seen);
        }
        let folded = (0..kinds.len())
            .map(|index| {
                let ty = fold_level(index, &levels, &mut Vec::new());
                match folding {
                    Folding::Entry => ty,
                    Folding::Exit => ty.unfold_recursive(),
                }
            })
            .collect();
        FoldedKinds { kinds, folded }
    }

    /// `ty` with each array of a folded kind replaced by what the kind was
    /// folded into.
    fn replace(&self, ty: &PhpType) -> PhpType {
        if let Some(index) = kind_index(ty, &self.kinds) {
            return self.folded[index].clone();
        }
        if ty.as_recursive().is_some() {
            return ty.clone();
        }
        ty.map_children(&|child| self.replace(child))
    }
}

/// Where in `kinds` the kind of array `ty` is stands.
fn kind_index(ty: &PhpType, kinds: &[ArrayKind]) -> Option<usize> {
    let kind = array_kind(ty)?;
    kinds.iter().position(|folded| *folded == kind)
}

/// Add every array of `kinds` that `ty` is or holds to `levels`.
fn collect_levels(
    ty: &PhpType,
    kinds: &[ArrayKind],
    levels: &mut [Option<FoldedLevel>],
    seen: &mut HashSet<PhpType>,
) {
    if !seen.insert(ty.clone()) {
        return;
    }
    let unfolded = ty.unfold_recursive();
    let Some(index) = kind_index(&unfolded, kinds) else {
        unfolded.any_child(&mut |child| {
            collect_levels(child, kinds, levels, seen);
            false
        });
        return;
    };

    let (held, order, generic) = match unfolded.kind() {
        TypeKind::ArrayShape(entries, order) => (entries.to_vec(), *order, None),
        TypeKind::Generic(generic) => (
            generic
                .args
                .iter()
                .map(|arg| ShapeEntry {
                    key: None,
                    value_type: arg.clone(),
                    optional: false,
                })
                .collect::<Vec<_>>(),
            KeyOrder::Listed,
            Some(generic.name),
        ),
        _ => return,
    };
    let level = levels[index].get_or_insert_with(|| FoldedLevel {
        slots: held
            .iter()
            .map(|entry| FoldedSlot {
                key: entry.key.clone(),
                optional: false,
                values: Vec::new(),
                nests: false,
            })
            .collect(),
        order,
        generic,
    });
    if order == KeyOrder::Unknown {
        level.order = order;
    }
    // `array<V>` and `array<K, V>` are the same kind but say different
    // things about the keys, so only the value is shared.
    if level.slots.len() > held.len() {
        level.slots.drain(..level.slots.len() - held.len());
    }
    let skipped = held.len() - level.slots.len();
    let mut nested = Vec::new();
    for (slot, entry) in level.slots.iter_mut().zip(&held[skipped..]) {
        slot.optional |= entry.optional;
        for value in alternatives(&entry.value_type) {
            let (value, nullable) = match value.raw_kind() {
                TypeKind::Nullable(inner) => (inner, true),
                _ => (value, false),
            };
            if nullable && !slot.values.contains(&PhpType::null()) {
                slot.values.push(PhpType::null());
            }
            if kind_index(value, kinds).is_some() {
                slot.nests = true;
                nested.push(value.clone());
            } else if !slot.values.contains(value) {
                slot.values.push(value.clone());
            }
        }
    }
    for value in &nested {
        collect_levels(value, kinds, levels, seen);
    }
}

/// The type of the arrays of the kind at `index`, inside the recursive types
/// of the kinds `around` it, outermost first.
///
/// An entry that holds an array of one folded kind is taken to hold any of
/// them. Besides keeping the type small, that makes every type built here
/// that refers to one around it refer to itself too, so the number of
/// binders between a reference and its type is always the number of kinds
/// between them.
fn fold_level(index: usize, levels: &[Option<FoldedLevel>], around: &mut Vec<usize>) -> PhpType {
    let Some(level) = &levels[index] else {
        return PhpType::array();
    };
    around.push(index);
    let entries: Vec<ShapeEntry> = level
        .slots
        .iter()
        .map(|slot| {
            let mut value_type = PhpType::join_runtime_value_types(slot.values.clone());
            if slot.nests && !value_type.is_mixed() {
                let mut held: Vec<PhpType> = if slot.values.is_empty() {
                    Vec::new()
                } else {
                    alternatives(&value_type).into_iter().cloned().collect()
                };
                for other in (0..levels.len()).filter(|other| levels[*other].is_some()) {
                    held.push(match around.iter().rev().position(|kind| *kind == other) {
                        Some(binders) => PhpType::recursion(binders as u32 + 1),
                        None => fold_level(other, levels, around),
                    });
                }
                value_type = PhpType::union(held);
            }
            ShapeEntry {
                key: slot.key.clone(),
                value_type,
                optional: slot.optional,
            }
        })
        .collect();
    around.pop();
    PhpType::recursive(level.build(entries))
}

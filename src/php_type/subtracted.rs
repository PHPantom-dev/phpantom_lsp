//! `mixed~T`: a `mixed` that a failed check has ruled some values out of.

use super::*;

impl PhpType {
    /// `base~removed`. Only a `mixed` base carries a subtraction; any other
    /// base is returned unchanged, and so is a `removed` that rules nothing
    /// out. A base that already carries one rules out both.
    pub fn subtracted(base: PhpType, removed: &PhpType) -> PhpType {
        if !base.is_mixed() || removed.is_never() || removed.is_mixed() {
            return base;
        }
        let mut parts: Vec<PhpType> = base.subtracted_part().map_or_else(Vec::new, |known| {
            known.union_members().into_iter().cloned().collect()
        });
        for part in removed.union_members() {
            if part.is_mixed() {
                return base;
            }
            if !parts.iter().any(|known| part.is_subtype_of(known)) {
                parts.retain(|known| !known.is_subtype_of(part));
                parts.push(part.clone());
            }
        }
        TypeKind::Subtracted(PhpType::mixed(), PhpType::union(parts).simplified()).into()
    }

    /// The values ruled out of this `mixed`, when it is a
    /// [`Subtracted`](TypeKind::Subtracted) one.
    #[inline]
    pub fn subtracted_part(&self) -> Option<&PhpType> {
        match &*self.0 {
            TypeKind::Subtracted(_, removed) => Some(removed),
            _ => None,
        }
    }

    /// This type with the values of `removed` ruled out, when it is a
    /// `mixed` (possibly one that already rules some out). `None` for any
    /// other type, whose own members say what is left.
    pub fn mixed_without(&self, removed: &PhpType) -> Option<PhpType> {
        self.is_mixed()
            .then(|| PhpType::subtracted(self.clone(), removed))
    }
}

/// The `mixed` a union holding `mixed` members joins to: plain `mixed`
/// unless every one of them rules some values out, and then only the
/// values every one of them rules out and no sibling holds.
///
/// `mixed~null` joined with `null` is `mixed`, and with `int` stays
/// `mixed~null`.
pub(crate) fn join_mixed_members<'a>(members: impl IntoIterator<Item = &'a PhpType>) -> PhpType {
    let mut removed: Option<Vec<PhpType>> = None;
    let mut siblings: Vec<&PhpType> = Vec::new();
    for member in members {
        if !member.is_mixed() {
            siblings.push(member);
            continue;
        }
        let Some(part) = member.subtracted_part() else {
            return PhpType::mixed();
        };
        let parts = part.union_members();
        match &mut removed {
            None => removed = Some(parts.into_iter().cloned().collect()),
            Some(known) => {
                known.retain(|k| parts.iter().any(|p| k.is_subtype_of(p)));
            }
        }
    }
    let Some(mut removed) = removed else {
        return PhpType::mixed();
    };
    removed.retain(|part| {
        siblings
            .iter()
            .all(|sibling| values_disjoint(part, sibling))
    });
    if removed.is_empty() {
        return PhpType::mixed();
    }
    PhpType::subtracted(PhpType::mixed(), &PhpType::union(removed))
}

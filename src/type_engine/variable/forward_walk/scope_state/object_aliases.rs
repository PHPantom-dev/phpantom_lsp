//! Names that hold the same object.
//!
//! `$c = $a` copies a handle, not the object: `$c->v = null` writes the
//! property `$a->v` reads, and `$c->reset()` changes the object `$a` holds.
//! Narrowed properties are kept per path (`$a->v`, `$c->v`), so a write or
//! a call through one name has to reach the paths of every other name that
//! may hold the same object.
//!
//! A link joins two keys: variables (`$c`, `$this`) or property paths
//! (`$a->next`). It lasts until either side is written, which is when the
//! names stop sharing the object.

use crate::atom::{Atom, atom};

use super::ScopeState;

/// Two keys holding the same object, at least on some path.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ObjectAlias {
    left: Atom,
    right: Atom,
    /// Every path here made the link. A link only some path made (a
    /// ternary choosing between the object and another, a branch that
    /// assigned it) may or may not hold, so a write through one side can
    /// only make the other side's property unknown.
    certain: bool,
}

impl ObjectAlias {
    fn mentions(&self, key: &Atom) -> bool {
        self.left == *key || self.right == *key
    }
}

/// The links one path holds, boxed behind [`ScopeState::object_aliases`]
/// because scopes are cloned far more often than objects are copied.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ObjectAliases(Vec<ObjectAlias>);

/// Whether `key` can stand on one side of a link: a variable, or a chain
/// of property reads off one. A call result or an array element is not
/// a place the walker follows writes to.
pub(crate) fn is_aliasable_key(key: &str) -> bool {
    let Some(rest) = key.strip_prefix('$') else {
        return false;
    };
    rest.split("->").all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80)
    })
}

/// `key` read through `from` instead of `to`, when `key` is `to` itself or
/// a property path below it.
fn rebased(key: &str, from: &str, to: &str) -> Option<String> {
    let rest = key.strip_prefix(from)?;
    if rest.is_empty() || rest.starts_with("->") {
        Some(format!("{to}{rest}"))
    } else {
        None
    }
}

impl ScopeState {
    /// Record that `left` and `right` now hold the same object, `certain`ly
    /// or only on some path. Must follow the write that put the object in
    /// `left`, which drops what `left` was linked to before.
    pub fn link_object_alias(&mut self, left: &str, right: &str, certain: bool) {
        if left == right {
            return;
        }
        let (left, right) = (atom(left), atom(right));
        let links = &mut self.object_aliases.get_or_insert_with(Box::default).0;
        if let Some(existing) = links
            .iter_mut()
            .find(|link| link.mentions(&left) && link.mentions(&right))
        {
            existing.certain |= certain;
            return;
        }
        links.push(ObjectAlias {
            left,
            right,
            certain,
        });
    }

    /// Stop `key`, and every path read through it, sharing an object with
    /// anything, for a write that replaces what `key` holds.
    ///
    /// Names linked to each other only through `key`
    /// (`$b = $a; $c = $b;` before `$b` is reassigned) still hold the same
    /// object afterwards, so they are linked directly.
    pub(super) fn unlink_object_aliases(&mut self, key: &str) {
        use crate::type_engine::type_ops::condition_facts::key_reads_variable;
        let Some(links) = self.object_aliases.as_mut() else {
            return;
        };
        let key_atom = atom(key);
        let stale = |side: &Atom| *side == key_atom || key_reads_variable(side, key);
        if !links
            .0
            .iter()
            .any(|link| stale(&link.left) || stale(&link.right))
        {
            return;
        }
        let mut neighbours: Vec<(Atom, bool)> = Vec::new();
        for link in &links.0 {
            if link.left == key_atom && !stale(&link.right) {
                neighbours.push((link.right, link.certain));
            } else if link.right == key_atom && !stale(&link.left) {
                neighbours.push((link.left, link.certain));
            }
        }
        links
            .0
            .retain(|link| !stale(&link.left) && !stale(&link.right));
        for (i, (first, first_certain)) in neighbours.iter().enumerate() {
            for (second, second_certain) in &neighbours[i + 1..] {
                if first == second
                    || links
                        .0
                        .iter()
                        .any(|link| link.mentions(first) && link.mentions(second))
                {
                    continue;
                }
                links.0.push(ObjectAlias {
                    left: *first,
                    right: *second,
                    certain: *first_certain && *second_certain,
                });
            }
        }
        if links.0.is_empty() {
            self.object_aliases = None;
        }
    }

    /// Drop the links to a property path read through `subject`, for a call
    /// that may have replaced the properties of the object `subject` holds.
    /// The paths in `kept` are ones the call is known to leave alone.
    pub(crate) fn unlink_object_aliases_through(&mut self, subject: &str, kept: &[String]) {
        use crate::type_engine::type_ops::condition_facts::key_reads_variable;
        let Some(links) = self.object_aliases.as_mut() else {
            return;
        };
        let stale = |side: &Atom| {
            key_reads_variable(side, subject) && !kept.iter().any(|k| k.as_str() == side.as_str())
        };
        links
            .0
            .retain(|link| !stale(&link.left) && !stale(&link.right));
        if links.0.is_empty() {
            self.object_aliases = None;
        }
    }

    /// Every other key that reads the object `key` reads, or a property of
    /// it, with whether it certainly does.
    ///
    /// `$c->v` gives `$a->v` once `$c = $a`, and `$a->next->v` once
    /// `$c = $a->next`. Each link is followed once, which bounds the walk
    /// when links rebase keys onto longer ones in a cycle
    /// (`$a = $b->x; $b = $a->y;`).
    pub(crate) fn object_aliases_of(&self, key: &str) -> Vec<(String, bool)> {
        let Some(links) = self.object_aliases.as_deref() else {
            return Vec::new();
        };
        let mut used = vec![false; links.0.len()];
        let mut found: Vec<(String, bool)> = Vec::new();
        let mut pending: Vec<(String, bool)> = vec![(key.to_string(), true)];
        while let Some((current, certain)) = pending.pop() {
            for (i, link) in links.0.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let other = rebased(&current, &link.left, &link.right)
                    .or_else(|| rebased(&current, &link.right, &link.left));
                let Some(other) = other else {
                    continue;
                };
                used[i] = true;
                if other == key {
                    continue;
                }
                let certain = certain && link.certain;
                match found.iter_mut().find(|(k, _)| *k == other) {
                    Some((_, seen)) => *seen |= certain,
                    None => {
                        found.push((other.clone(), certain));
                        pending.push((other, certain));
                    }
                }
            }
        }
        found
    }

    /// Join the links two paths hold, as one step of
    /// [`merge_branch`](Self::merge_branch).
    ///
    /// A link either path holds may hold past the join, so it is kept; it
    /// is certain only when both paths made it certain.
    pub(super) fn join_object_aliases(&mut self, other: &ScopeState) {
        let theirs = other.object_aliases.as_deref();
        if self.object_aliases.is_none() && theirs.is_none() {
            return;
        }
        let mine = &mut self.object_aliases.get_or_insert_with(Box::default).0;
        let shared_certainly = |link: &ObjectAlias| {
            theirs.is_some_and(|theirs| {
                theirs
                    .0
                    .iter()
                    .any(|t| t.certain && t.mentions(&link.left) && t.mentions(&link.right))
            })
        };
        for link in mine.iter_mut() {
            link.certain = link.certain && shared_certainly(link);
        }
        for link in theirs.into_iter().flat_map(|theirs| theirs.0.iter()) {
            if !mine
                .iter()
                .any(|m| m.mentions(&link.left) && m.mentions(&link.right))
            {
                mine.push(ObjectAlias {
                    certain: false,
                    ..link.clone()
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliasable_keys_are_variables_and_property_paths() {
        assert!(is_aliasable_key("$a"));
        assert!(is_aliasable_key("$this->next->node"));
        assert!(!is_aliasable_key("$a[0]"));
        assert!(!is_aliasable_key("$a->get()"));
        assert!(!is_aliasable_key("Foo::$bar"));
        assert!(!is_aliasable_key("$a->"));
    }

    #[test]
    fn a_write_reaches_through_a_chain_of_links() {
        let mut scope = ScopeState::new();
        scope.link_object_alias("$b", "$a", true);
        scope.link_object_alias("$c", "$b->next", true);
        let mut aliases = scope.object_aliases_of("$b->next->v");
        aliases.sort();
        assert_eq!(
            aliases,
            vec![
                ("$a->next->v".to_string(), true),
                ("$c->v".to_string(), true)
            ]
        );
    }

    #[test]
    fn reassigning_the_middle_of_a_chain_keeps_its_ends_linked() {
        let mut scope = ScopeState::new();
        scope.link_object_alias("$b", "$a", true);
        scope.link_object_alias("$c", "$b", true);
        scope.link_object_alias("$n", "$b->next", true);
        scope.unlink_object_aliases("$b");
        assert_eq!(
            scope.object_aliases_of("$c"),
            vec![("$a".to_string(), true)]
        );
        assert!(scope.object_aliases_of("$n").is_empty());
    }

    #[test]
    fn rebasing_cycles_terminate() {
        let mut scope = ScopeState::new();
        scope.link_object_alias("$a", "$b->x", true);
        scope.link_object_alias("$b", "$a->y", true);
        assert!(scope.object_aliases_of("$a->v").len() <= 2);
    }

    #[test]
    fn a_link_one_path_made_is_uncertain_past_the_join() {
        let mut linked = ScopeState::new();
        linked.link_object_alias("$d", "$a", true);
        let mut joined = ScopeState::new();
        joined.join_object_aliases(&linked);
        assert_eq!(
            joined.object_aliases_of("$d"),
            vec![("$a".to_string(), false)]
        );
        linked.join_object_aliases(&ScopeState::new());
        assert_eq!(
            linked.object_aliases_of("$d"),
            vec![("$a".to_string(), false)]
        );
    }
}

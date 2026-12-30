//! `ResolvedType` resolution, narrowing, and join logic.

use super::*;
use std::collections::HashSet;

/// The result of resolving a single type reference.
///
/// Carries the full PHPStan-style type string (preserving generics,
/// shapes, scalars, unions) alongside the resolved [`ClassInfo`] when
/// the type names a class-like.  Consumers pick whichever
/// representation they need without re-resolving.
///
/// This is the core type of the unified type resolution engine.
/// Instead of maintaining parallel resolvers that return `Vec<ClassInfo>`
/// (losing the type string) or `Option<String>` (losing the class info),
/// every expression resolver returns `Vec<ResolvedType>` and each
/// consumer reads the field it needs.
#[derive(Clone, Debug)]
pub struct ResolvedType {
    /// Structured type expression, e.g. `TypeKind::Generic("Collection", [PhpType::named("int"), PhpType::named("User")])`.
    ///
    /// Call `.to_string()` when a display string is needed.
    pub type_string: PhpType,

    /// Resolved class info, present when the base type names a
    /// class/interface/trait/enum.  `None` for scalars, shapes
    /// where the base is `array`, and unresolvable types.
    pub class_info: Option<Arc<ClassInfo>>,

    /// How many models an Eloquent factory value builds.
    ///
    /// [`FactoryCount::Unknown`] for every type that is not a factory,
    /// which is what the constructors set.  See the enum's own
    /// documentation for why the state travels with the value.
    pub factory_count: FactoryCount,
}

impl ResolvedType {
    /// Create a `ResolvedType` from a [`ClassInfo`], using its name as
    /// the type string.
    ///
    /// Use this when the original type string is not available (e.g.
    /// when a deep helper returns only `ClassInfo`).  The type string
    /// will be the class name, which is correct for non-generic types
    /// but loses generic parameters.  Future sprints will populate the
    /// type string from the actual return type annotation.
    pub fn from_class(class: ClassInfo) -> Self {
        let type_string = PhpType::named(class.fqn());
        Self {
            type_string,
            class_info: Some(Arc::new(class)),
            factory_count: FactoryCount::Unknown,
        }
    }

    /// Create a `ResolvedType` from an `Arc<ClassInfo>`, using its name
    /// as the type string.  Avoids cloning when the caller already holds
    /// an `Arc`.
    pub fn from_arc(class: Arc<ClassInfo>) -> Self {
        let type_string = PhpType::named(class.fqn());
        Self {
            type_string,
            class_info: Some(class),
            factory_count: FactoryCount::Unknown,
        }
    }

    /// Create a `ResolvedType` from a type string with no associated
    /// class info.
    ///
    /// Use this for scalar types (`"int"`, `"string"`), array shapes
    /// (`"array{name: string}"`), and other non-class types.
    pub fn from_type_string(type_string: PhpType) -> Self {
        Self {
            type_string,
            class_info: None,
            factory_count: FactoryCount::Unknown,
        }
    }

    /// Create a `ResolvedType` carrying both a type string and a
    /// [`ClassInfo`].
    ///
    /// Use this when the original type string is available (e.g. the
    /// return type annotation of a method).  The type string preserves
    /// generic parameters that would otherwise be lost when resolving
    /// to `ClassInfo`.
    pub fn from_both(type_string: PhpType, class: ClassInfo) -> Self {
        Self {
            type_string,
            class_info: Some(Arc::new(class)),
            factory_count: FactoryCount::Unknown,
        }
    }

    /// Create a `ResolvedType` carrying both a type string and an
    /// `Arc<ClassInfo>`.  Avoids cloning when the caller already holds
    /// an `Arc`.
    pub fn from_both_arc(type_string: PhpType, class: Arc<ClassInfo>) -> Self {
        Self {
            type_string,
            class_info: Some(class),
            factory_count: FactoryCount::Unknown,
        }
    }

    /// Strip null from the type, preserving class info (since
    /// null-stripping never invalidates the class).
    pub(crate) fn strip_null(&mut self) {
        if let Some(non_null) = self.type_string.non_null_type() {
            self.type_string = non_null;
        }
    }

    /// Drop the `type_string` union alternatives that a definite
    /// narrowing to the classes `survives` accepts has ruled out.
    ///
    /// One entry's `type_string` can carry a whole union while its
    /// `class_info` names a single class — a conditional return type
    /// such as `UploadedFile|array<UploadedFile>|null` resolves that
    /// way.  Narrowing that works on the `class_info` layer therefore
    /// leaves the ruled-out members in place unless it comes back
    /// through here.
    ///
    /// A template keeps standing for the value: what is restricted is the
    /// bound it is known by (see [`PhpType::narrowed_template`]).
    pub(crate) fn restrict_type_string_to_classes(&mut self, survives: &impl Fn(&str) -> bool) {
        let restricted = match self.type_string.as_template_param() {
            Some((name, bound)) => restrict_union_to_classes(bound, survives)
                .map(|left| PhpType::narrowed_template(name, left)),
            None => restrict_union_to_classes(&self.type_string, survives),
        };
        if let Some(restricted) = restricted {
            self.type_string = restricted;
        }
    }

    /// Replace the type string and clear `class_info` when the new type
    /// no longer matches the original class.
    pub(crate) fn replace_type(&mut self, new_type: PhpType) {
        let still_matches = self.class_info.as_ref().is_some_and(|ci| {
            // Check base_name first (fast path for simple Named/Generic types).
            if let Some(bn) = new_type.base_name() {
                let bn = bn.strip_prefix('\\').unwrap_or(bn);
                if bn == ci.name || bn == ci.fqn() {
                    return true;
                }
            }
            // For unions/intersections, check whether the class still
            // appears as a top-level member (e.g. `Foobar|int` still
            // contains `Foobar`).
            let new_names = new_type.top_level_class_names();
            if new_names.iter().any(|name| {
                let name = name.strip_prefix('\\').unwrap_or(name);
                name == ci.name || name == ci.fqn()
            }) {
                return true;
            }
            // A name the loader maps to a class spelled differently (the
            // configured Laravel date class) never matches the class's own
            // name, but the class still stands for it when the old type
            // named that one class alone and the new type names nothing
            // else, as when a `null` is narrowed away.
            let old_names = self.type_string.top_level_class_names();
            let [old_name] = old_names.as_slice() else {
                return false;
            };
            !new_names.is_empty() && new_names.iter().all(|name| name == old_name)
        });
        if !still_matches {
            self.class_info = None;
        }
        self.type_string = new_type;
    }

    /// Extract just the class info, discarding the type string.
    ///
    /// Convenience method for callers that only need the `ClassInfo`
    /// (e.g. the completion builder).
    pub fn into_class_info(self) -> Option<Arc<ClassInfo>> {
        self.class_info
    }

    /// Push a `ResolvedType` into `results` only if no existing entry
    /// shares the same class FQN (when both have class info) or the
    /// same type string (when comparing non-class types).
    ///
    /// Keying on the FQN rather than the short name keeps `NsA\Thing` and
    /// `NsB\Thing` apart, so a union over both retains the members of each.
    ///
    /// Two different cases of one enum share its class but are different
    /// values, so both are kept; a case beside its whole enum is one of it,
    /// and the entry that stays reads as the enum.
    ///
    /// Two closure signatures share the `Closure` class but are different
    /// closures, so they are kept apart by their signatures.
    pub(crate) fn push_unique(results: &mut Vec<ResolvedType>, rt: ResolvedType) {
        let rt_case = enum_case_value(&rt.type_string);
        let is_signature = |ty: &PhpType| matches!(ty.kind(), TypeKind::Callable(_));
        let dominating =
            results
                .iter_mut()
                .find(|existing| match (&existing.class_info, &rt.class_info) {
                    (Some(a), Some(b)) => {
                        a.fqn() == b.fqn()
                            && (existing.type_string == rt.type_string
                                || !is_signature(&existing.type_string)
                                    && !is_signature(&rt.type_string))
                            && match (&rt_case, enum_case_value(&existing.type_string)) {
                                (Some(new), Some(old)) => *new == old,
                                _ => true,
                            }
                            && (existing.type_string == rt.type_string
                                || existing.type_string.as_dql_builder().is_none()
                                || rt.type_string.as_dql_builder().is_none())
                    }
                    (None, None) => existing.type_string == rt.type_string,
                    _ => false,
                });
        match dominating {
            // The entry that stays speaks for the one that was dropped,
            // so it may only keep a factory count both agreed on.
            Some(existing) => {
                existing.factory_count = existing.factory_count.join(rt.factory_count);
                if rt_case.is_none() && enum_case_value(&existing.type_string).is_some() {
                    existing.type_string = rt.type_string.clone();
                }
                // A builder whose DQL is not known may be one that built
                // anything, so it speaks for one that built known DQL.
                if rt.type_string.as_dql_builder().is_none()
                    && existing.type_string.as_dql_builder().is_some()
                {
                    existing.type_string = rt.type_string.clone();
                }
                // An instance of the class or a subclass speaks for one that
                // is the class itself.
                if existing.type_string.is_exact_class()
                    && !rt.type_string.is_exact_class()
                    && rt.type_string.kind() == existing.type_string.kind()
                {
                    existing.type_string = rt.type_string.clone();
                }
                // `Foo` and `?Foo` share a class, but the merged entry has
                // to admit the `null` the dropped one carried.
                if existing.class_info.is_some()
                    && rt.type_string.has_null_member()
                    && !existing.type_string.accepts_null()
                {
                    existing.type_string = existing.type_string.clone().or_null();
                }
            }
            None => results.push(rt),
        }
    }

    /// [`push_unique`](Self::push_unique) for one alternative of a union:
    /// what a call returns for each member of a union receiver. Two
    /// instances of one generic class with different arguments are
    /// different alternatives (`BelongsTo<Group, User>|BelongsTo<Group,
    /// Account>`), so both are kept rather than one speaking for the other.
    pub(crate) fn push_union_member(results: &mut Vec<ResolvedType>, rt: ResolvedType) {
        let distinct_instance = |existing: &ResolvedType| {
            matches!(
                (existing.type_string.kind(), rt.type_string.kind()),
                (TypeKind::Generic(a), TypeKind::Generic(b)) if a.name == b.name && a.args != b.args
            )
        };
        if !results
            .iter()
            .any(|existing| existing.type_string == rt.type_string)
            && results.iter().any(distinct_instance)
        {
            results.push(rt);
        } else {
            Self::push_unique(results, rt);
        }
    }

    /// Extend `results` with entries from `new`, skipping duplicates.
    pub(crate) fn extend_unique(results: &mut Vec<ResolvedType>, new: Vec<ResolvedType>) {
        for rt in new {
            Self::push_unique(results, rt);
        }
    }

    /// Convert a `Vec<ClassInfo>` into `Vec<ResolvedType>`, using each
    /// class's name as the type string.
    ///
    /// This is a migration helper for code paths that still produce
    /// `Vec<ClassInfo>` internally (e.g. `type_hint_to_classes_typed`).
    /// Future sprints will populate proper type strings at the source.
    pub(crate) fn from_classes(classes: Vec<Arc<ClassInfo>>) -> Vec<ResolvedType> {
        classes.into_iter().map(ResolvedType::from_arc).collect()
    }

    /// Give every entry the same intersection `type_string` naming all of
    /// the classes in `results`.
    ///
    /// Narrowing an `instanceof` against a class the subject does not
    /// nominally implement (a mock or dynamic proxy that is the declared
    /// class *and* implements the checked interface) keeps both classes,
    /// because the value satisfies them simultaneously.  Each entry keeps
    /// its own `class_info` so member lookup still finds members from
    /// every class, while the shared intersection `type_string` tells
    /// [`Self::types_joined`] to report `A&B` instead of wrapping the
    /// entries in an `A|B` union — a compatibility check against a
    /// parameter naming just one member has to pass, not be judged
    /// against the other member too.
    ///
    /// A single entry is already unambiguous, and a set with a non-class
    /// entry (a scalar, an array shape) is not an intersection of
    /// classes, so both are left alone.
    ///
    /// An entry that holds its class late-bound (`$this(C)`, `static(C)`)
    /// joins the intersection in that form: `$this` narrowed to an interface
    /// is still the instance at hand, `$this(C)&I`, which is what lets the
    /// join after the check fold it back into `$this(C)`.
    pub(crate) fn tag_as_intersection(results: &mut [ResolvedType]) {
        if results.len() < 2 {
            return;
        }
        let Some(members) = results
            .iter()
            .map(|rt| {
                let class = rt.class_info.as_ref()?;
                let fqn = class.fqn();
                // The class keeps the type arguments its entry spelled it
                // with: `Box<int>` intersected with `Other` is
                // `Box<int>&Other`, not the raw `Box&Other`.
                let generic_form = || {
                    rt.type_string.intersection_members().into_iter().find(|m| {
                        matches!(m.kind(), TypeKind::Generic(_))
                            && m.base_name().is_some_and(|n| n.eq_ignore_ascii_case(&fqn))
                    })
                };
                Some(
                    rt.type_string
                        .late_bound_form_of(&fqn)
                        .or_else(generic_form)
                        .cloned()
                        .unwrap_or_else(|| PhpType::named(fqn)),
                )
            })
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let intersection = PhpType::intersection(members);
        for rt in results.iter_mut() {
            rt.type_string = intersection.clone();
        }
    }

    /// Convert a `Vec<ClassInfo>` into `Vec<ResolvedType>`, preserving
    /// the original type hint string.
    ///
    /// When exactly one class was resolved, the full `type_hint` is
    /// attached (preserving generics like `"Collection<int, User>"`).
    /// When multiple classes were resolved (union split by
    /// `type_hint_to_classes_typed`), each class uses its own name as the
    /// type string because the hint was already split into parts.
    pub(crate) fn from_classes_with_hint(
        mut classes: Vec<Arc<ClassInfo>>,
        type_hint: PhpType,
    ) -> Vec<ResolvedType> {
        // `(A&I)|A` is `A`: the intersection would otherwise tag the `A`
        // entry with itself below and read the whole value back as `A&I`.
        // The classes only the dropped intersection named go with it.
        if classes.len() > 1
            && let Some(wider) = type_hint.without_subsumed_intersections()
        {
            let names = |ty: &PhpType| -> Vec<String> {
                ty.union_members()
                    .into_iter()
                    .flat_map(|m| m.intersection_members())
                    .filter_map(|p| p.base_name().map(str::to_string))
                    .collect()
            };
            let kept = names(&wider);
            let dropped: Vec<String> = names(&type_hint)
                .into_iter()
                .filter(|n| !kept.contains(n))
                .collect();
            let named_by = |c: &ClassInfo, list: &[String]| {
                let fqn = c.fqn();
                list.iter()
                    .any(|n| *n == *fqn || crate::util::short_name(&fqn) == n)
            };
            classes.retain(|c| !named_by(c, &dropped) || named_by(c, &kept));
            return Self::from_classes_with_hint(classes, wider);
        }
        if classes.len() > 1
            && let Some(expanded) = intersect_trait_requirements(&type_hint, &classes)
        {
            return Self::from_classes_with_hint(classes, expanded);
        }
        if classes.len() == 1 {
            let class = classes.into_iter().next().unwrap();
            // A bare `self` (or `?self`) names exactly the class it resolved
            // to, so spell that class out: `self` read later in another
            // class's context would name that class instead.  Only the bare
            // form qualifies; in `Collection<self>` the resolved class is the
            // collection, not the one `self` names.
            let type_hint = match type_hint.non_null_type() {
                Some(inner) if is_bare_self(&inner) => type_hint.replace_bare_self(&class.fqn()),
                None if is_bare_self(&type_hint) => PhpType::named(class.fqn()),
                _ => type_hint,
            };
            vec![ResolvedType::from_both_arc(type_hint, class)]
        } else if let Some((name, bound)) = type_hint.as_template_param()
            && !matches!(bound.kind(), TypeKind::Intersection(_))
        {
            // A template bounded by a union is one of the alternatives, so
            // each entry is that template bounded by its own alternative:
            // narrowing can still drop entries one class at a time, and the
            // join reads the survivors back as the template.
            let mut results = Self::from_classes_with_hint(classes, bound.clone());
            for rt in &mut results {
                rt.type_string = PhpType::template_param(name, rt.type_string.clone());
            }
            results
        } else if matches!(&type_hint.kind(), TypeKind::Intersection(_)) {
            // Intersection types: all classes contribute members to a
            // single value.  Emit one ResolvedType per class (so
            // `into_arced_classes` sees every member set) but tag each
            // entry with the full intersection PhpType so that
            // `types_joined` can reconstruct the intersection instead
            // of wrapping them in a union.
            classes
                .into_iter()
                .map(|c| ResolvedType::from_both_arc(type_hint.clone(), c))
                .collect()
        } else {
            let mut results: Vec<ResolvedType> =
                classes.into_iter().map(ResolvedType::from_arc).collect();

            // A generic union member (`Collection<int, Order>`) resolves to
            // the class its base name holds, so it belongs on that class's
            // entry rather than beside it as a member of its own — otherwise
            // the value reads as `Collection|Order|Collection<int, Order>`,
            // naming the same collection twice.
            let mut attached: Vec<PhpType> = Vec::new();
            if let TypeKind::Union(members) = type_hint.kind() {
                for member in members {
                    if !matches!(member.kind(), TypeKind::Generic(_)) {
                        continue;
                    }
                    let Some(base) = member.base_name() else {
                        continue;
                    };
                    let entry = results.iter_mut().find(|rt| {
                        !matches!(rt.type_string.kind(), TypeKind::Generic(_))
                            && rt.class_info.as_ref().is_some_and(|c| {
                                let fqn = c.fqn().to_string();
                                fqn == base || crate::util::short_name(&fqn) == base
                            })
                    });
                    if let Some(entry) = entry {
                        entry.type_string = member.clone();
                        attached.push(member.clone());
                    }
                }

                // An intersection union member (`(A&I)|B`) resolved each of
                // its classes into its own flat `results` entry above, which
                // would otherwise read as `A|I|B` — the intersection's
                // members listed as independent alternatives. Tag every one
                // of them with the whole intersection instead, the way a
                // top-level intersection is tagged: the entries stay apart
                // so each class still contributes its members, and the join
                // reads them back as the one intersection they are.
                for member in members {
                    let TypeKind::Intersection(inner) = member.kind() else {
                        continue;
                    };
                    // An object shape part (`Model&object{pivot: Pivot}`)
                    // resolves to the synthetic class every shape shares.
                    let inner_fqns: Option<Vec<String>> = inner
                        .iter()
                        .map(|part| match part.kind() {
                            TypeKind::ObjectShape(_) => Some("__object_shape".to_string()),
                            _ => part.base_name().map(str::to_string),
                        })
                        .collect();
                    let Some(inner_fqns) = inner_fqns else {
                        continue;
                    };
                    let matches = |rt: &ResolvedType, name: &str| {
                        rt.class_info.as_ref().is_some_and(|c| {
                            let fqn = c.fqn().to_string();
                            fqn == name || crate::util::short_name(&fqn) == name
                        })
                    };
                    // A part that could not be loaded has no entry, but the
                    // parts that did still hold one value with it.
                    let mut tagged = false;
                    for rt in results.iter_mut() {
                        if inner_fqns.iter().any(|name| matches(rt, name)) {
                            rt.type_string = member.clone();
                            tagged = true;
                        }
                    }
                    if tagged {
                        attached.push(member.clone());
                    }
                }

                // A late-bound member (`$this(C)`, `static(C)`) belongs on
                // the entry it resolved to, so the value keeps reading as
                // late-bound.  That entry is the class it names, or, when
                // the member was resolved on the declaring class (a
                // `parent::` call binds `$this` to the caller but resolves
                // it on the parent), the one entry no member names.
                // Otherwise the value reads as `P|Other|$this(C)`, naming
                // the late-bound class twice.
                let names = |rt: &ResolvedType, name: &str| {
                    rt.class_info.as_ref().is_some_and(|c| {
                        let fqn = c.fqn();
                        let name = name.strip_prefix('\\').unwrap_or(name);
                        fqn == name || crate::util::short_name(&fqn) == name
                    })
                };
                let named_by_member = |rt: &ResolvedType| {
                    members.iter().any(|m| match m.kind() {
                        TypeKind::Named(n)
                        | TypeKind::StaticType(n, _)
                        | TypeKind::ThisType(n, _) => names(rt, n),
                        _ => attached.contains(m),
                    })
                };
                let orphans: Vec<usize> = results
                    .iter()
                    .enumerate()
                    .filter(|(_, rt)| !named_by_member(rt))
                    .map(|(i, _)| i)
                    .collect();
                let mut late_bound = members.iter().filter(|m| {
                    matches!(m.kind(), TypeKind::StaticType(..) | TypeKind::ThisType(..))
                });
                if let Some(member) = late_bound.next()
                    && late_bound.next().is_none()
                    && let Some(name) = member.base_name()
                {
                    let entry = results.iter().position(|rt| names(rt, name)).or(
                        match orphans.as_slice() {
                            [only] => Some(*only),
                            _ => None,
                        },
                    );
                    if let Some(i) = entry {
                        results[i].type_string = member.clone();
                        attached.push(member.clone());
                    }
                }
            }

            // When the original type hint is a union or nullable,
            // preserve non-class members (scalars like `int`, `string`,
            // `null`) as explicit `ResolvedType` entries so that type
            // guard narrowing (e.g. `is_object()`, `is_int()`,
            // `is_null()`) can filter them like any other union member.
            // Without this, `int` in `Foo|Bar|int` or `null` in
            // `Foo|null` would be silently dropped because they have
            // no ClassInfo.
            let class_fqns: Vec<String> = results
                .iter()
                .filter_map(|rt| rt.class_info.as_ref().map(|c| c.fqn().to_string()))
                .collect();
            let extra_members: Vec<PhpType> = match &type_hint.kind() {
                TypeKind::Nullable(_) => vec![PhpType::null()],
                TypeKind::Union(members) => members
                    .iter()
                    .filter(|m| {
                        // Keep members that were not resolved to a class.
                        match m.kind() {
                            TypeKind::Named(n)
                            | TypeKind::StaticType(n, _)
                            | TypeKind::ThisType(n, _) => {
                                let stripped = n.strip_prefix('\\').unwrap_or(n);
                                !attached.contains(m)
                                    && !class_fqns.iter().any(|fqn| {
                                        fqn == stripped || crate::util::short_name(fqn) == stripped
                                    })
                            }
                            _ => !attached.contains(m),
                        }
                    })
                    .cloned()
                    .collect(),
                _ => vec![],
            };
            for member in extra_members {
                results.push(ResolvedType::from_type_string(member));
            }

            results
        }
    }

    /// Extract `Vec<ClassInfo>` from `Vec<ResolvedType>`, discarding
    /// entries that have no class info.
    ///
    /// This is a migration helper for callers that currently expect
    /// `Vec<ClassInfo>`.
    #[cfg(test)]
    pub(crate) fn into_classes(resolved: Vec<ResolvedType>) -> Vec<ClassInfo> {
        resolved
            .into_iter()
            .filter_map(|rt| rt.class_info.map(Arc::unwrap_or_clone))
            .collect()
    }

    /// Extract `Vec<Arc<ClassInfo>>` from `Vec<ResolvedType>`, returning
    /// the inner `Arc`s directly (no wrapping needed since `class_info`
    /// is already `Arc<ClassInfo>`).
    ///
    /// This is the primary conversion used by callers of
    /// `resolve_target_classes` that need `Arc<ClassInfo>` for
    /// downstream resolution (completion, hover, definition, etc.).
    pub(crate) fn into_arced_classes(resolved: Vec<ResolvedType>) -> Vec<Arc<ClassInfo>> {
        resolved
            .into_iter()
            .filter_map(|rt| rt.class_info)
            .collect()
    }

    /// Run a narrowing function that operates on `&mut Vec<Arc<ClassInfo>>`
    /// against a `Vec<ResolvedType>`, preserving type strings.
    ///
    /// Narrowing functions (instanceof, assert, custom type guards)
    /// work on `ClassInfo` values — they add, remove, or replace
    /// classes in the result set based on runtime type checks.  This
    /// adapter extracts the `ClassInfo` layer, runs the narrowing
    /// closure, then reconciles the `ResolvedType` vec:
    ///
    ///   - Entries whose class was removed by narrowing are dropped.
    ///   - Entries that narrowing introduced (e.g. instanceof narrows
    ///     to a new class) are added via `from_class`.
    ///   - Non-class entries (scalars, shapes) are kept unchanged —
    ///     narrowing never affects them, UNLESS `f` reports a definite
    ///     (inclusion-style) narrowing (return `true`), in which case
    ///     leftover non-class `mixed` entries are dropped too — see
    ///     below.
    ///
    /// `f` returns whether it applied a *definite* (inclusion-style)
    /// narrowing — one that concludes the variable's type outright
    /// (e.g. `instanceof` proving membership), as opposed to an
    /// *exclusion*-style narrowing that only rules out one possibility
    /// and leaves the rest of the union (including an unresolved
    /// `mixed` component) intact.
    pub(crate) fn apply_narrowing(
        results: &mut Vec<ResolvedType>,
        f: impl FnOnce(&mut Vec<Arc<ClassInfo>>) -> bool,
    ) {
        // What `if ($x)` leaves of a `mixed` is as open to being the class.
        let is_mixed = |ty: &PhpType| ty.is_mixed() || ty.is_named("non-empty-mixed");
        let mut classes: Vec<Arc<ClassInfo>> = results
            .iter()
            .filter_map(|rt| rt.class_info.clone())
            .collect();
        let definite = f(&mut classes);

        // Remove entries whose class was removed by narrowing.
        // Compare by FQN (namespace + name) so that same-named classes
        // from different namespaces (e.g. Contracts\Provider vs
        // Concrete\Provider) are correctly distinguished.
        results.retain_mut(|rt| match &rt.class_info {
            Some(c) => {
                if classes.iter().any(|nc| nc.fqn() == c.fqn()) {
                    return true;
                }
                // A definite narrowing concludes the value is one of the
                // surviving classes outright, so an entry it ruled out
                // carries nothing worth keeping.
                if definite {
                    return false;
                }
                // An exclusion only rules out the one class, and the
                // entry's `type_string` can carry union alternatives the
                // `class_info` layer `f` operates on never saw: a union
                // that resolves to exactly one class collapses onto a
                // single entry, so `Decimal|float` is one `ResolvedType`
                // whose `class_info` names `Decimal` alone.  Dropping it
                // would take `float` down with the class the check ruled
                // out, leaving the guarded branch with no type at all
                // instead of the half the check proved.
                let (name, fqn) = (c.name, c.fqn());
                let ruled_out = |member: &str| member == name || member == fqn;
                match subtract_classes_from_union(&rt.type_string, &ruled_out) {
                    Some(rest) => {
                        rt.type_string = rest;
                        rt.class_info = None;
                        true
                    }
                    None => false,
                }
            }
            // Non-class entries (scalars, shapes) are never affected
            // by narrowing — keep them.
            None => true,
        });

        // A definite narrowing proves the value is an instance of one
        // of the surviving classes, so every alternative that is not
        // one of them is ruled out.  A surviving entry can still carry
        // such an alternative out of reach of the `class_info` layer
        // `f` operates on: one conditional return type resolves to a
        // single entry whose `type_string` is the whole union
        // (`UploadedFile|array<UploadedFile>|null`) while its
        // `class_info` names only `UploadedFile`.  Left in place, the
        // array member keeps reaching consumers that read
        // `type_string`, so an argument check after an `instanceof`
        // guard still judges the parameter against it.
        if definite && !classes.is_empty() {
            let survives = |name: &str| classes.iter().any(|c| c.name == name || c.fqn() == name);
            for rt in results.iter_mut() {
                rt.restrict_type_string_to_classes(&survives);
            }
            // The same proof about the alternatives that sit in entries of
            // their own: `A|B|array|null` resolves to one entry per class
            // and one each for the `array` and the `null`, which no
            // class-level narrowing ever sees.  Only an entry that can
            // never hold an object is ruled out; `mixed`, a template, or an
            // unloaded class name might be the surviving class.
            // `mixed` and a bare `object` narrow to the surviving classes
            // themselves, which are added below, so they go too.
            results.retain(|rt| {
                rt.class_info.is_some()
                    || !(never_an_object(&rt.type_string)
                        || is_mixed(&rt.type_string)
                        || rt.type_string.is_object())
            });
        }

        // Add entries that narrowing introduced (e.g. instanceof
        // narrows to a new class that wasn't in the original set).
        let mut added_new = false;
        for cls in classes {
            if !results
                .iter()
                .any(|rt| rt.class_info.as_ref().is_some_and(|c| c.fqn() == cls.fqn()))
            {
                results.push(ResolvedType::from_arc(cls));
                added_new = true;
            }
        }

        // Once narrowing has definitely constrained the value to a
        // specific class, `mixed` is no longer an accurate remaining
        // possibility and would cause false-positive diagnostics after
        // branch merges (where subsumption lets `mixed` swallow the
        // narrowed class type).  `mixed` is kept by the `None => true`
        // retain branch above because it has no `class_info`, so it
        // must be dropped explicitly here.
        //
        // This fires both when narrowing introduced a class that
        // wasn't previously present (`added_new`) and whenever `f`
        // reports a definite (inclusion-style) conclusion (`definite`)
        // — the latter also covers the case where the narrowed class
        // was already one of several possibilities (e.g. a union of a
        // known class and an unresolved `mixed` component), which
        // `added_new` alone cannot detect.
        if added_new || definite {
            results.retain(|rt| !(rt.class_info.is_none() && is_mixed(&rt.type_string)));
        }
    }

    /// Collapse scalar literals made redundant by broader runtime-value
    /// alternatives while preserving class-backed entries and their metadata.
    ///
    /// Branch resolution can return class and scalar alternatives side by
    /// side. Joining the entire vector would discard `class_info`, but leaving
    /// every entry untouched produces unions such as `Foo|'fixed'|string`.
    /// Normalize only the non-class alternatives.
    ///
    /// `mixed` absorbs every literal beside it, and that is the point: a
    /// branch the resolver could not type is `mixed`, and the union it joins
    /// must not go on advertising a sibling literal as if it were the whole
    /// answer. The exception is a `mixed` buried in a compound alternative
    /// such as `mixed|Foo`, where absorbing would drop the `Foo` that carries
    /// the completion fallback.
    pub(crate) fn collapse_redundant_runtime_literals(
        results: Vec<ResolvedType>,
    ) -> Vec<ResolvedType> {
        // `true` and `false` are spelled as keyword names rather than
        // `TypeKind::Literal`, but they are literal values all the same:
        // a branch that assigned `false` beside one that produced `bool`
        // has nothing extra to say, and `true` beside `false` is `bool`.
        fn contains_scalar_literal(ty: &PhpType) -> bool {
            match ty.kind() {
                TypeKind::Literal(_) => true,
                TypeKind::Named(name) => {
                    name.eq_ignore_ascii_case("true") || name.eq_ignore_ascii_case("false")
                }
                TypeKind::Union(members) => members.iter().any(contains_scalar_literal),
                TypeKind::Nullable(inner) => contains_scalar_literal(inner),
                _ => false,
            }
        }

        fn mixed_hides_alternatives(ty: &PhpType) -> bool {
            match ty.kind() {
                TypeKind::Union(members) => {
                    members.len() > 1 && members.iter().any(PhpType::contains_mixed)
                }
                TypeKind::Nullable(inner) => inner.contains_mixed(),
                _ => false,
            }
        }

        let non_class_types: Vec<PhpType> = results
            .iter()
            .filter(|result| result.class_info.is_none())
            .map(|result| result.type_string.clone())
            .collect();
        if non_class_types.is_empty()
            || !non_class_types.iter().any(contains_scalar_literal)
            || non_class_types.iter().any(mixed_hides_alternatives)
        {
            return results;
        }

        // Splitting a union apart to normalize it loses the benevolence
        // marker sitting above it, and a `false` branch is exactly what
        // brings a lenient union through here in the first place. A scope
        // that merely rejoined must not make it enforceable again, so the
        // marker is carried across — but only while every contributing
        // type had it, since one the code did spell out makes the whole
        // union worth enforcing.
        let all_lenient = non_class_types.iter().all(PhpType::is_benevolent);
        // Several entries are folded into one even when the join drops
        // nothing: left apart, a variable assigned a different literal in
        // every `switch` case carries one entry per case, and every later
        // join compares those entries pairwise.
        let original = match non_class_types.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        };
        let mut normalized = PhpType::join_runtime_value_types(non_class_types);
        if all_lenient {
            normalized = PhpType::benevolent(normalized);
        }
        // Without the marker carried across, this comparison would see two
        // types differing by nothing else and rebuild the entry anyway.
        if original.is_some_and(|original| normalized == original) {
            return results;
        }

        let mut collapsed = Vec::with_capacity(results.len());
        let mut inserted_non_class = false;
        for result in results {
            if result.class_info.is_some() {
                collapsed.push(result);
            } else if !inserted_non_class {
                collapsed.push(ResolvedType::from_type_string(normalized.clone()));
                inserted_non_class = true;
            }
        }
        collapsed
    }

    /// Whether any entry holds an array, alone or in a union.
    pub(crate) fn any_array(entries: &[ResolvedType]) -> bool {
        entries.iter().any(|rt| match rt.type_string.raw_kind() {
            TypeKind::Union(members) => members.iter().any(PhpType::is_array_like),
            _ => rt.type_string.is_array_like(),
        })
    }

    /// Whether any entry holds an array beside something else, which
    /// [`split_arrays_apart`](Self::split_arrays_apart) takes apart.
    pub(crate) fn any_array_beside_other(entries: &[ResolvedType]) -> bool {
        entries.iter().any(ResolvedType::holds_array_beside_other)
    }

    /// Whether this entry is a union of an array and something else. Without
    /// a class, `null` does not count: the joins of shapes read a nullable
    /// one as it is.
    fn holds_array_beside_other(&self) -> bool {
        matches!(self.type_string.raw_kind(), TypeKind::Union(members)
        if members.iter().any(PhpType::is_array_like)
            && members.iter().any(|member| {
                !member.is_array_like() && (self.class_info.is_some() || !member.is_null())
            }))
    }

    /// Give each array an entry holds beside something else an entry of its
    /// own, after the rest: a union that resolves to exactly one class
    /// (`Foo|array<int>`), or to none, is a single entry, where one naming
    /// several classes already has its arrays apart.
    pub(crate) fn split_arrays_apart(entries: &mut Vec<ResolvedType>) {
        let mut split = Vec::with_capacity(entries.len() + 1);
        for mut rt in entries.drain(..) {
            if !rt.holds_array_beside_other() {
                split.push(rt);
                continue;
            }
            let (arrays, rest): (Vec<PhpType>, Vec<PhpType>) = rt
                .type_string
                .union_members()
                .into_iter()
                .cloned()
                .partition(PhpType::is_array_like);
            rt.type_string = match <[PhpType; 1]>::try_from(rest) {
                Ok([only]) => only,
                Err(rest) => PhpType::union(rest),
            };
            Self::push_unique(&mut split, rt);
            for array in arrays {
                Self::push_unique(&mut split, ResolvedType::from_type_string(array));
            }
        }
        *entries = split;
    }

    /// Join the array shapes the entries hold the way the shapes of two paths
    /// join (see [`PhpType::join_shape_alternatives`]), in the place of the
    /// first entry holding one.
    ///
    /// An entry may hold a shape, a union of shapes, and `null` beside
    /// them, and each shape takes part on its own: the shape one path wrote
    /// joins the one of a docblock union the other path kept. The shapes of
    /// one entry are not joined with each other.
    ///
    /// What is left is one entry, however many shapes stay apart, so the
    /// next join compares only the shapes a path adds with these rather
    /// than every pair of them again: a `switch` assigning a differently
    /// tagged shape in each of hundreds of cases keeps each one.
    pub(crate) fn join_shape_entries(entries: &mut Vec<ResolvedType>) {
        let mut holders = vec![false; entries.len()];
        let mut first = None;
        let mut shapes = Vec::new();
        let mut groups = Vec::new();
        let mut nullable = false;
        for (index, rt) in entries.iter().enumerate() {
            if rt.class_info.is_none()
                && collect_shapes(&rt.type_string, &mut shapes, &mut nullable)
            {
                groups.resize(shapes.len(), index);
                holders[index] = true;
                first.get_or_insert(index);
            }
        }
        let Some(first) = first else {
            return;
        };
        if groups.last() == Some(&first) {
            return;
        }
        PhpType::join_shape_alternatives(&mut shapes, &groups);
        let joined = match shapes.as_slice() {
            [only] if nullable => PhpType::nullable(only.clone()),
            _ => {
                if nullable {
                    shapes.push(PhpType::null());
                }
                PhpType::union_of_joined_shapes(shapes)
            }
        };
        entries[first] = ResolvedType::from_type_string(joined);
        holders[first] = false;
        crate::util::retain_by_mask(
            entries,
            &holders.iter().map(|held| !held).collect::<Vec<_>>(),
        );
    }

    /// Fold every entry holding a generic array (`array<K, V>`, `list<V>`)
    /// into the first one, as [`join_generic_arrays`] joins two of them:
    /// branches that each produce a different array give one array of what
    /// they produce together, as PHPStan joins them.
    ///
    /// [`join_generic_arrays`]: crate::php_type::join_generic_arrays
    pub(crate) fn join_generic_array_entries(entries: &mut Vec<ResolvedType>) {
        use crate::php_type::{is_foldable_generic_array, join_generic_arrays};

        let foldable = |rt: &ResolvedType| {
            rt.class_info.is_none() && is_foldable_generic_array(&rt.type_string)
        };
        let Some(mut first) = entries.iter().position(foldable) else {
            return;
        };
        // An unsealed shape beside a generic array is a key one path wrote
        // or proved, which the other path's array may lack, so the two join
        // as the array the shape widens to.
        let widened = |rt: &ResolvedType| {
            (rt.class_info.is_none() && rt.type_string.as_unsealed_shape().is_some())
                .then(|| PhpType::from(rt.type_string.kind().clone()))
        };
        let mut index = 0;
        while index < entries.len() {
            if index == first {
                index += 1;
                continue;
            }
            let joined = if foldable(&entries[index]) {
                join_generic_arrays(&entries[first].type_string, &entries[index].type_string)
            } else {
                widened(&entries[index])
                    .and_then(|widened| join_generic_arrays(&entries[first].type_string, &widened))
            };
            match joined {
                Some(joined) => {
                    entries[first].type_string = joined;
                    entries.remove(index);
                    if index < first {
                        first -= 1;
                    }
                }
                None => index += 1,
            }
        }
    }

    /// Widen a `non-empty-mixed` entry back to `mixed` once the entries
    /// beside it hold every falsy value, which is where the two sides of
    /// an `if ($x)` on a `mixed` subject meet again.
    pub(crate) fn widen_truthy_mixed_entries(entries: &mut [ResolvedType]) {
        let is_truthy_mixed = |rt: &ResolvedType| {
            rt.class_info.is_none() && rt.type_string.is_named("non-empty-mixed")
        };
        if entries.len() < 2
            || !entries.iter().any(is_truthy_mixed)
            || !PhpType::hold_every_falsy_value(entries.iter().map(|rt| &rt.type_string))
        {
            return;
        }
        for rt in entries.iter_mut().filter(|rt| is_truthy_mixed(rt)) {
            rt.type_string = PhpType::mixed();
        }
    }

    /// Remove entries whose type is a subset of another entry's, e.g.
    /// `string|null` ⊆ `int|string|null` drops the former.
    ///
    /// Shared by every merge point that produces a `Vec<ResolvedType>` for
    /// one variable/expression from more than one branch: real `if`/`else`
    /// scope joins ([`ScopeState::merge_branch`](crate::type_engine::variable::forward_walk::scope_state::ScopeState::merge_branch))
    /// and single-expression branch merges (ternaries, match arms) alike.
    /// A narrowed type from a branch that does not exit leaks into the
    /// post-merge scope and pollutes subsequent narrowing unless the
    /// broader sibling that already covers it wins here.
    ///
    /// `mixed_absorbs_siblings` controls whether a bare `mixed` entry may
    /// cover (and so drop) any narrower sibling, and an `object` entry any
    /// class. A real scope join needs this: `if ($mixed instanceof Foo)
    /// { … }` with no `else` must not leave `Foo` sitting beside `mixed`
    /// once the branch's proof no longer applies, and the same goes for
    /// `object` (`ScopeState::merge_branch` passes `true`). A
    /// ternary/match-arm value merge must not (pass `false`): the
    /// narrower arm's value is one this expression can actually produce,
    /// not a proof that stopped holding.
    pub(crate) fn drop_subsumed_entries(
        entries: &mut Vec<ResolvedType>,
        mixed_absorbs_siblings: bool,
    ) {
        if entries.len() <= 1 {
            return;
        }
        join_subtracted_mixed_entries(entries);
        let types: Vec<PhpType> = entries.iter().map(|rt| rt.type_string.clone()).collect();
        let mut keep = vec![true; types.len()];
        for i in 0..types.len() {
            if !keep[i] {
                continue;
            }
            for j in 0..types.len() {
                if i == j || !keep[j] {
                    continue;
                }
                if types[i].is_mixed() && !types[j].is_mixed() && !mixed_absorbs_siblings {
                    continue;
                }
                // Nothing narrower than `mixed` holds every value it does.
                // The subtype rules read `mixed` leniently (it passes as an
                // `object`), so without this the `object`
                // an `is_object()` branch left would drop the `mixed` the
                // other branch joined back to.
                if types[j].is_mixed() && !types[i].is_mixed() {
                    continue;
                }
                // If j is a strict subset of i, drop j.
                if types[j] != types[i]
                    && (types[j].is_subset_of(&types[i])
                        || array_snapshot_covered_by(&types[j], &types[i])
                        || intersection_covered_by(&types[j], &types[i])
                        || runtime_values_covered_by(&types[j], &types[i])
                        || (mixed_absorbs_siblings
                            && (object_covers(&types[i], &types[j])
                                || callable_covers(&types[i], &types[j]))))
                {
                    keep[j] = false;
                }
            }
        }
        crate::util::retain_by_mask(entries, &keep);
    }

    /// Replace the entries that each hold one case of an enum with a single
    /// entry for the enum, wherever every one of its cases is held.
    ///
    /// A join of the branches a comparison split an enum into gets each
    /// case back from its own branch, and the value is the whole enum
    /// again once all of them are.
    pub(crate) fn join_complete_enum_entries(entries: &mut Vec<ResolvedType>) {
        // Each enum is checked once, the first time one of its cases is
        // met: a narrowing that peels cases off a large enum one `match`
        // arm at a time joins hundreds of case entries, and checking every
        // entry against every case at each of them is what made a long
        // `match` over a big enum hang.
        let mut checked: Vec<Atom> = Vec::new();
        let mut index = 0;
        while index < entries.len() {
            let Some(cls) = entries[index].class_info.as_ref() else {
                index += 1;
                continue;
            };
            if cls.kind != ClassLikeKind::Enum
                || enum_case_value(&entries[index].type_string).is_none()
            {
                index += 1;
                continue;
            }
            let fqn = cls.fqn();
            if checked.contains(&fqn) {
                index += 1;
                continue;
            }
            checked.push(fqn);
            let cls = Arc::clone(cls);
            let same_enum = |rt: &ResolvedType| {
                rt.class_info.as_ref().is_some_and(|c| c.fqn() == fqn)
                    && enum_case_value(&rt.type_string).is_some()
            };
            let mut nullable = false;
            let held: HashSet<&str> = entries
                .iter()
                .filter(|rt| same_enum(rt))
                .filter_map(|rt| {
                    nullable |= rt.type_string.has_null_member();
                    enum_case_name(&rt.type_string)
                })
                .collect();
            let mut cases = cls.constants.iter().filter(|c| c.is_enum_case).peekable();
            let complete =
                cases.peek().is_some() && cases.all(|case| held.contains(case.name.as_str()));
            drop(held);
            if !complete {
                index += 1;
                continue;
            }
            let mut whole = ResolvedType::from_arc(Arc::clone(&cls));
            if nullable {
                whole.type_string = whole.type_string.or_null();
            }
            let mut position = 0;
            entries.retain(|rt| {
                position += 1;
                position - 1 == index || !same_enum(rt)
            });
            entries[index] = whole;
            index += 1;
        }
    }

    /// Widen each `non-empty-*` array entry to the array it refines when a
    /// sibling adds nothing to it but the empty array.
    ///
    /// Ruling out an array type that holds `[]` (`-if-true list<string>`
    /// failing) leaves its branch a `non-empty-array<mixed>`, and the branch
    /// that passed brings back a `list<string>`: joined, that is every
    /// `array<mixed>` again.  The widened entry then covers the sibling,
    /// which [`drop_subsumed_entries`](Self::drop_subsumed_entries) drops.
    pub(crate) fn join_emptied_arrays(entries: &mut [ResolvedType]) {
        if entries.len() < 2 {
            return;
        }
        let empty = PhpType::array_shape(Vec::new());
        for index in 0..entries.len() {
            let non_empty = &entries[index].type_string;
            if entries[index].class_info.is_some() || !non_empty.is_provably_non_empty() {
                continue;
            }
            let widened = non_empty.possibly_empty_array_form();
            if &widened == non_empty {
                continue;
            }
            let restores_empty = entries.iter().enumerate().any(|(other, sibling)| {
                other != index
                    && sibling.class_info.is_none()
                    && empty.is_subtype_of(&sibling.type_string)
                    && sibling.type_string.is_subtype_of(&widened)
            });
            if restores_empty {
                entries[index].type_string = widened;
            }
        }
    }

    /// Combine the type strings of all entries into a single [`PhpType`].
    ///
    /// When there is exactly one entry, returns its `type_string` directly.
    /// When there are multiple entries, wraps them in a [`TypeKind::Union`].
    /// When the slice is empty, returns `PhpType::mixed()` as a safe
    /// fallback (callers should check emptiness beforehand).
    ///
    /// Callers that need a display string can call `.to_string()` on the
    /// result, which produces a `|`-joined string while preserving the
    /// structured [`PhpType`] for any intermediate consumers that benefit
    /// from it.
    pub(crate) fn types_joined(resolved: &[ResolvedType]) -> PhpType {
        match resolved.len() {
            0 => PhpType::mixed(),
            1 => resolved[0].type_string.clone(),
            _ => {
                // When all entries share the same intersection type,
                // they came from a single intersection — return it
                // directly instead of wrapping in a Union.
                if let TypeKind::Intersection(_) = &resolved[0].type_string.kind()
                    && resolved
                        .iter()
                        .all(|rt| rt.type_string == resolved[0].type_string)
                {
                    return resolved[0].type_string.clone();
                }
                // An entry that is itself a union contributes its own
                // alternatives rather than nesting: `$name ?? pathinfo(…)`
                // joins a `string` entry with a `string|array{…}` one, and
                // without flattening the repeated `string` is invisible to
                // the union's own deduplication. A marked union is left
                // whole, since the marker (benevolence, list ordering) sits
                // above the union and would be lost by lifting its members
                // out: an unflattened `__benevolent<string|false>` still
                // says its failure branch is not worth enforcing.
                // A `?T` entry is lifted the same way, with its `null` moved
                // to the end, so `Foo|Bar` whose methods return `?string` and
                // `?int` joins to `string|int|null` rather than `?string|?int`.
                let mut members: Vec<PhpType> = Vec::with_capacity(resolved.len());
                let mut lifted_null = false;
                for rt in resolved {
                    match rt.type_string.raw_kind() {
                        TypeKind::Union(alternatives) => {
                            members.extend(alternatives.iter().cloned())
                        }
                        TypeKind::Nullable(inner) => {
                            match inner.kind() {
                                TypeKind::Union(alternatives) => {
                                    members.extend(alternatives.iter().cloned())
                                }
                                _ => members.push(inner.clone()),
                            }
                            lifted_null = true;
                        }
                        _ => members.push(rt.type_string.clone()),
                    }
                }
                if lifted_null && !members.iter().any(PhpType::is_null) {
                    members.push(PhpType::null());
                }
                // The `[]` a variable was initialised to says nothing
                // beside the array a later write produced: `array{}` is the
                // empty array, and an array alternative that demands no
                // entry already contains it. Dropping it is what keeps a
                // loop accumulator and a by-ref closure capture from
                // reporting `array{}|list<string>`, whose offset reads then
                // carry a spurious `null` from the empty half.
                if members.iter().any(PhpType::is_empty_array_shape)
                    && members.iter().any(PhpType::accepts_empty_array)
                {
                    members.retain(|m| !m.is_empty_array_shape());
                }
                // A `mixed~T` covers every sibling but those it gives
                // back `T` for, so the union is the `mixed` they join to.
                if members.iter().any(|m| m.subtracted_part().is_some()) {
                    return crate::php_type::join_mixed_members(&members);
                }
                merge_template_alternatives(&mut members);
                join_complete_enum_cases(&mut members, |fqn| {
                    resolved
                        .iter()
                        .filter_map(|rt| rt.class_info.as_deref())
                        .find(|cls| cls.fqn().eq_ignore_ascii_case(fqn))
                });
                PhpType::union(members)
            }
        }
    }
}

/// Add the alternatives of `ty` to `shapes` when each is a sealed array
/// shape or `null`, noting a `null` in `nullable`, and say whether it did.
/// Nothing is added for any other type.
fn collect_shapes(ty: &PhpType, shapes: &mut Vec<PhpType>, nullable: &mut bool) -> bool {
    let is_shape = |member: &PhpType| {
        matches!(
            member.raw_kind(),
            TypeKind::ArrayShape(..) | TypeKind::ListShape(_) | TypeKind::UnsealedShape(_)
        )
    };
    let (members, has_null): (Vec<&PhpType>, bool) = match ty.raw_kind() {
        TypeKind::ArrayShape(..) | TypeKind::ListShape(_) | TypeKind::UnsealedShape(_) => {
            (vec![ty], false)
        }
        TypeKind::Nullable(inner) => (vec![inner], true),
        TypeKind::Union(members) => (
            members.iter().filter(|member| !member.is_null()).collect(),
            members.iter().any(PhpType::is_null),
        ),
        _ => return false,
    };
    if members.is_empty() || !members.iter().all(|member| is_shape(member)) {
        return false;
    }
    shapes.extend(members.into_iter().cloned());
    *nullable |= has_null;
    true
}

/// Fold the members that are the same template, each bounded by one
/// alternative (what [`ResolvedType::from_classes_with_hint`] splits a
/// union-bounded template into), back into that template bounded by
/// their union, in the place the first of them held.
fn merge_template_alternatives(members: &mut Vec<PhpType>) {
    let mut i = 0;
    while i < members.len() {
        let Some((name, _)) = members[i].as_template_param() else {
            i += 1;
            continue;
        };
        let same = |m: &PhpType| m.as_template_param().is_some_and(|(n, _)| n == name);
        if members[i + 1..].iter().any(same) {
            let bounds: Vec<PhpType> = members[i..]
                .iter()
                .filter_map(|m| m.as_template_param().filter(|(n, _)| *n == name))
                .map(|(_, bound)| bound.clone())
                .collect();
            members[i] = PhpType::template_param(name, PhpType::union(bounds));
            let mut j = i + 1;
            while j < members.len() {
                if same(&members[j]) {
                    members.remove(j);
                } else {
                    j += 1;
                }
            }
        }
        i += 1;
    }
}

/// Restrict a union `type_string` to the members naming a class that
/// `survives` accepts, dropping the alternatives a definite class
/// narrowing has ruled out.
///
/// Returns `None` when there is nothing to restrict: a type that is not
/// a union, one whose members all survive, and one where no member
/// names a surviving class (an `instanceof` against a class the union
/// never mentioned narrows to an intersection, which the callers model
/// separately).
fn restrict_union_to_classes(ty: &PhpType, survives: &impl Fn(&str) -> bool) -> Option<PhpType> {
    // `?Foo` carries the null alternative in the wrapper rather than as
    // a union member, so unwrapping it is itself a restriction.
    if let TypeKind::Nullable(inner) = ty.kind() {
        return Some(restrict_union_to_classes(inner, survives).unwrap_or_else(|| inner.clone()));
    }
    // An intersection whose members are themselves unions restricts one
    // member at a time: `(FunctionNode|MethodNode)&MockObject` proven to
    // be a `MethodNode` is `MethodNode&MockObject`. The `MockObject` side
    // names no surviving class and is kept — it is a conjunct the value
    // still satisfies, not an alternative the proof ruled out.
    if let TypeKind::Intersection(members) = ty.kind() {
        let mut restricted = false;
        let narrowed: Vec<PhpType> = members
            .iter()
            .map(|m| match restrict_union_to_classes(m, survives) {
                Some(inner) => {
                    restricted = true;
                    inner
                }
                None => m.clone(),
            })
            .collect();
        return restricted.then(|| PhpType::intersection(narrowed));
    }
    filter_union_members(ty, |m| union_member_names_class(m, survives))
}

/// Drop the `type_string` union alternatives that name a class an
/// *exclusion* narrowing ruled out, returning what is left, or `None`
/// when nothing is.
///
/// The dual of [`restrict_union_to_classes`], and needed for the same
/// reason: a union resolving to one class collapses onto a single entry
/// carrying the whole union in its `type_string`, so narrowing on the
/// `class_info` layer cannot see the alternatives it must preserve.
fn subtract_classes_from_union(ty: &PhpType, ruled_out: &impl Fn(&str) -> bool) -> Option<PhpType> {
    // `?Foo` carries the null alternative in the wrapper rather than as
    // a union member, so ruling `Foo` out leaves a bare `null`.
    if let TypeKind::Nullable(inner) = ty.kind() {
        return match subtract_classes_from_union(inner, ruled_out) {
            Some(rest) => Some(PhpType::nullable(rest)),
            None if union_member_names_class(inner, ruled_out) => Some(PhpType::null()),
            None => None,
        };
    }
    // Nothing left, or the ruled-out class was never named here and the
    // union says nothing about what narrowing concluded.  Either way
    // `filter_union_members` reports `None` and the caller drops the
    // entry, as it did before this refinement.
    filter_union_members(ty, |m| !union_member_names_class(m, ruled_out))
}

/// Keep the union members `keep` accepts, or `None` when that changes
/// nothing: either every member survives, or none does.
///
/// `PhpType::union` does not normalise, so a lone survivor is unwrapped
/// rather than left as a one-member union.
fn filter_union_members(ty: &PhpType, keep: impl Fn(&PhpType) -> bool) -> Option<PhpType> {
    let TypeKind::Union(members) = ty.kind() else {
        return None;
    };
    let kept: Vec<PhpType> = members.iter().filter(|m| keep(m)).cloned().collect();
    if kept.is_empty() || kept.len() == members.len() {
        return None;
    }
    match kept.len() {
        1 => kept.into_iter().next(),
        _ => Some(PhpType::union(kept)),
    }
}

/// Report whether a union member describes one of the surviving
/// classes.  An intersection member counts when any of its parts does:
/// `Foo&Countable` is still a `Foo`.  A closure signature
/// (`Closure(int): string`) is the class `Closure`, which it carries no
/// base name for.
fn union_member_names_class(member: &PhpType, survives: &impl Fn(&str) -> bool) -> bool {
    match member.kind() {
        TypeKind::Intersection(parts) => {
            parts.iter().any(|p| union_member_names_class(p, survives))
        }
        TypeKind::Callable(callable) if callable.is_closure() => survives("Closure"),
        _ => member.base_name().is_some_and(survives),
    }
}

/// Whether an array-like `covered` is already covered by a parameterised
/// array-like `cover`.
///
/// Two branches producing different array snapshots of the same variable
/// (a loop appending an element, an early-return leaving an empty array)
/// and keeping them all produces self-overlapping unions like
/// `array{}|array<int, A>|array<int, A|B>`.  Dropping every snapshot a
/// sibling already covers leaves the single widest one.
///
/// A bare `array` never covers a parameterised sibling: it carries no
/// element information, so collapsing onto it would trade the only useful
/// snapshot for the least useful one.  Two arrays that describe genuinely
/// different values (`array<int, int>` and `array<int, string>` from
/// separate assignments) cover neither way and both survive.  A snapshot
/// that carries no element information either (`array{mixed, mixed}`, from
/// a `count()` check on a bare `list`) has nothing to lose, so a bare
/// sibling does cover it.
///
/// A union is covered when each of its alternatives is, which is how the
/// shapes a join keeps apart in one entry are covered.
fn array_snapshot_covered_by(covered: &PhpType, cover: &PhpType) -> bool {
    if let TypeKind::Union(members) = covered.kind() {
        return members
            .iter()
            .all(|member| array_snapshot_covered_by(member, cover));
    }
    covered.is_array_like()
        && cover.is_array_like()
        && (!matches!(cover.kind(), TypeKind::Named(_)) || holds_only_mixed(covered))
        && covered.is_subtype_of(cover)
        && !entries_read_int_as_float(covered, cover)
}

/// Whether `covered`, an array `cover` accepts, is only accepted because
/// an `int` it holds passes where `cover` holds a `float`.  That is a
/// parameter coercion: the array still holds an `int`, which `cover` does
/// not say.
fn entries_read_int_as_float(covered: &PhpType, cover: &PhpType) -> bool {
    fn value_reads_int_as_float(covered: &PhpType, cover: &PhpType) -> bool {
        let cover_members = cover.union_members();
        covered.union_members().into_iter().any(|member| {
            if member.is_int_subtype() {
                return cover_members.iter().any(|m| m.is_float_subtype())
                    && !cover_members.iter().any(|m| {
                        m.is_mixed() || crate::php_type::is_runtime_value_subtype(member, m)
                    });
            }
            if !member.is_array_like() {
                return false;
            }
            let mut accepting = cover_members
                .iter()
                .filter(|m| m.is_array_like() && member.is_subtype_of(m))
                .peekable();
            accepting.peek().is_some() && accepting.all(|m| entries_read_int_as_float(member, m))
        })
    }

    if covered == cover {
        return false;
    }
    let element = cover.iterable_element_type();
    let keyed = covered
        .shape_entries()
        .and_then(|entries| Some((entries, crate::php_type::runtime_shape_keys(entries)?)));
    match keyed {
        Some((entries, keys)) => entries.iter().zip(&keys).any(|(entry, key)| {
            cover
                .shape_value_type(key)
                .or(element.as_ref())
                .is_some_and(|held| value_reads_int_as_float(&entry.value_type, held))
        }),
        None => covered
            .iterable_element_type()
            .zip(element)
            .is_some_and(|(value, held)| value_reads_int_as_float(&value, &held)),
    }
}

/// Whether `ty` is a shape whose every entry is `mixed`, beyond the listed
/// ones too when it is unsealed (`array{5: mixed, ...}`, from proving a key
/// on a bare `array`). A truthy `mixed`, which `!empty()` proves of such a
/// key, says as little about the array once the check no longer holds.
fn holds_only_mixed(ty: &PhpType) -> bool {
    let is_mixed = |value: &PhpType| value.is_mixed() || value.is_named("non-empty-mixed");
    ty.shape_parts().is_some_and(|parts| {
        !parts.entries.is_empty()
            && parts
                .entries
                .iter()
                .all(|entry| is_mixed(&entry.value_type))
            && parts.tail.is_none_or(|(_, value)| is_mixed(value))
    })
}

/// Whether an intersection produced by one branch is already covered by
/// a sibling alternative.
///
/// `if ($r instanceof Verbose) { … }` narrows `$r` to `Base&Verbose` for
/// the length of the branch.  The path that skipped the branch still has
/// a plain `Base`, and every `Base&Verbose` is a `Base`, so the join is
/// `Base` — keeping both would report `Base|Base&Verbose` and leave the
/// branch-local proof visible after the branch it belongs to.
///
/// The covering type may name the part as one alternative among several
/// rather than on its own: the path that skipped the branch above often
/// carries `?Base`, and `Base&Verbose` is still one of the values that
/// describes.
///
/// A class part only counts when the covering type names it verbatim.
/// Widening a part to its parent would need the class loader, and the case
/// that matters (a branch narrowing the very type the sibling path carries)
/// names it exactly.  A scalar refinement is covered by the scalar it
/// refines: `lowercase-string&non-falsy-string` under `string`.
fn intersection_covered_by(covered: &PhpType, cover: &PhpType) -> bool {
    let TypeKind::Intersection(parts) = covered.kind() else {
        return false;
    };
    parts
        .iter()
        .any(|part| part.is_subset_of(cover) || runtime_values_covered_by(part, cover))
}

/// Whether every scalar value `covered` can hold is one `cover` already
/// holds, e.g. `non-falsy-string` under `string`.
///
/// [`PhpType::is_subset_of`] matches alternatives by spelling, so it never
/// sees a refinement as part of the type it refines.
fn runtime_values_covered_by(covered: &PhpType, cover: &PhpType) -> bool {
    covered
        .union_members()
        .iter()
        .all(|member| crate::php_type::is_runtime_value_subtype(member, cover))
}

/// Whether `cover` holds an `object` alternative that every value of
/// `covered` already falls under, e.g. `object|null` over `Foo`.
///
/// [`PhpType::is_subset_of`] matches alternatives by spelling, so it never
/// sees a class as part of `object`.  Only the object alternatives are read
/// through the subtype rules: those also let `float` cover `int`, and the
/// join would then lose the `int` one of its paths held.
fn object_covers(cover: &PhpType, covered: &PhpType) -> bool {
    cover
        .union_members()
        .iter()
        .any(|member| member.is_object())
        && covered.union_members().iter().all(|member| {
            member.is_subset_of(cover) || (member.is_object_like() && member.is_subtype_of(cover))
        })
}

/// Whether `cover` holds a bare `callable` alternative that every value of
/// `covered` already falls under, e.g. `callable` over `Closure` or over
/// the `callable-object` an `is_object()` check left.
///
/// Read through the subtype rules for the same reason as [`object_covers`],
/// and only for the callables, so `callable` takes in no class it cannot
/// see is invokable.
fn callable_covers(cover: &PhpType, covered: &PhpType) -> bool {
    let bare_callable = |member: &PhpType| match member.kind() {
        TypeKind::Named(name) => name.eq_ignore_ascii_case("callable"),
        TypeKind::Callable(callable) => {
            !callable.is_closure()
                && callable.params.is_empty()
                && callable
                    .return_type
                    .as_ref()
                    .is_none_or(|ret| ret.is_mixed())
        }
        _ => false,
    };
    cover.union_members().into_iter().any(bare_callable)
        && covered.union_members().iter().all(|member| {
            member.is_subset_of(cover)
                || member.is_closure()
                || member.is_subtype_of(&PhpType::callable())
        })
}

/// `hint` with each alternative naming a trait spelled out as the trait
/// intersected with the classes it requires of its users, when `classes`
/// (what `hint` resolved to) holds those classes beside the trait.
///
/// Resolving a type that names a trait yields the trait followed by its
/// `@phpstan-require-*` classes, because only a class using the trait can
/// be an instance of it (likewise an interface and the class its
/// `@phpstan-require-extends` names).  The hint still names the trait
/// alone, and read as written the extra classes would become alternatives
/// of a union.
///
/// Returns `None` when no alternative names such a trait or interface.
fn intersect_trait_requirements(hint: &PhpType, classes: &[Arc<ClassInfo>]) -> Option<PhpType> {
    let present = |name: &str| classes.iter().any(|c| c.fqn().eq_ignore_ascii_case(name));
    let traits: Vec<(&ClassInfo, Vec<PhpType>)> = classes
        .iter()
        .filter(|c| matches!(c.kind, ClassLikeKind::Trait | ClassLikeKind::Interface))
        .filter_map(|c| {
            let required: Vec<PhpType> = c
                .require_extends
                .iter()
                .chain(&c.require_implements)
                .filter(|name| present(name))
                .map(|name| PhpType::named(*name))
                .collect();
            (!required.is_empty()).then_some((c.as_ref(), required))
        })
        .collect();
    if traits.is_empty() {
        return None;
    }

    let expand = |member: &PhpType| -> Option<PhpType> {
        // `static(Stamps)` and `$this(Stamps)` name a class using the trait
        // as well; which one late static binding picks is unknown inside
        // the trait, so they read as the same intersection.
        let (TypeKind::Named(name) | TypeKind::StaticType(name, _) | TypeKind::ThisType(name, _)) =
            member.kind()
        else {
            return None;
        };
        // `self`, `static` or `$this` can only name a trait here when the
        // hint was read in that trait's body, and then it is the only trait
        // the hint names.
        let (cls, required) = match traits.as_slice() {
            [only] if crate::php_type::is_self_ref_name(name) => only,
            _ => traits
                .iter()
                .find(|(c, _)| c.fqn().eq_ignore_ascii_case(name))?,
        };
        let mut parts = Vec::with_capacity(required.len() + 1);
        parts.push(PhpType::named(cls.fqn()));
        parts.extend(required.iter().cloned());
        Some(PhpType::intersection(parts))
    };

    let null = PhpType::null();
    let alternatives: Vec<&PhpType> = match hint.kind() {
        TypeKind::Nullable(inner) => vec![inner, &null],
        _ => hint.union_members(),
    };
    let mut changed = false;
    let members: Vec<PhpType> = alternatives
        .into_iter()
        .map(|member| match expand(member) {
            Some(expanded) => {
                changed = true;
                expanded
            }
            None => member.clone(),
        })
        .collect();
    changed.then(|| PhpType::union(members))
}

/// Whether `ty` is the bare `self` keyword.
fn is_bare_self(ty: &PhpType) -> bool {
    matches!(ty.kind(), TypeKind::Named(name) if name.eq_ignore_ascii_case("self"))
}

/// Give back to each `mixed~T` entry what its siblings hold, so a join of the
/// two sides of `if ($x !== null)` is `mixed` again rather than a
/// `mixed~null` that the `null` beside it is then dropped into. The `mixed`
/// entries all become the one entry they join to.
fn join_subtracted_mixed_entries(entries: &mut Vec<ResolvedType>) {
    if !entries
        .iter()
        .any(|rt| rt.type_string.subtracted_part().is_some())
    {
        return;
    }
    let joined = crate::php_type::join_mixed_members(entries.iter().map(|rt| &rt.type_string));
    let mut seen_mixed = false;
    entries.retain_mut(|rt| {
        if !rt.type_string.is_mixed() {
            return true;
        }
        if seen_mixed {
            return false;
        }
        seen_mixed = true;
        rt.type_string = joined.clone();
        true
    });
}

/// Whether no value of `ty` can be an object: every alternative is `null`,
/// a scalar, or an array.
pub(crate) fn never_an_object(ty: &PhpType) -> bool {
    ty.union_members().iter().all(|member| {
        member.is_null()
            || member.is_bool()
            || member.is_true()
            || member.is_false()
            || member.is_int_subtype()
            || member.is_float_subtype()
            || member.is_subtype_of(&PhpType::string())
            || member.is_array_like()
    })
}

/// The enum case `ty` holds, seen past a `null` beside it: `Suit::Hearts`
/// for `Suit::Hearts` and `?Suit::Hearts` alike.
fn enum_case_value(ty: &PhpType) -> Option<&PhpType> {
    if ty.as_enum_case().is_some() {
        return Some(ty);
    }
    // A union holding anything beside the case and `null` is no case, which
    // the members say without building the union of the non-null ones.
    let only = match ty.kind() {
        TypeKind::Nullable(inner) => inner,
        TypeKind::Union(members) => {
            let mut non_null = members.iter().filter(|member| !member.is_null());
            match (non_null.next(), non_null.next()) {
                (Some(only), None) => only,
                _ => return None,
            }
        }
        _ => return None,
    };
    only.as_enum_case().is_some().then_some(only)
}

/// The name of the case an enum-case type (possibly nullable) holds.
fn enum_case_name(ty: &PhpType) -> Option<&str> {
    enum_case_value(ty)
        .and_then(PhpType::as_enum_case)
        .map(|(_, case)| case)
}

/// Read every case of an enum among `members` back as the enum itself,
/// wherever all of its cases are there: `Suit::Hearts|Suit::Spades` is
/// `Suit` for an enum with no other case.
///
/// `enum_class` finds the enum a case names, which is what lists the cases
/// it has. The enum takes the place the first of its cases held.
pub(crate) fn join_complete_enum_cases<'c>(
    members: &mut Vec<PhpType>,
    enum_class: impl Fn(&str) -> Option<&'c ClassInfo>,
) {
    // Each enum is checked once, the way `join_complete_enum_entries` does.
    let mut checked: Vec<PhpType> = Vec::new();
    let mut index = 0;
    while index < members.len() {
        if members[index].as_enum_case().is_none() {
            index += 1;
            continue;
        }
        let whole = members[index].enum_cases_as_enums();
        let TypeKind::Named(enum_name) = whole.kind() else {
            index += 1;
            continue;
        };
        if checked.contains(&whole) {
            index += 1;
            continue;
        }
        let enum_name = enum_name.as_str();
        let is_case_of = |member: &PhpType| {
            member
                .as_enum_case()
                .is_some_and(|(name, _)| name.eq_ignore_ascii_case(enum_name))
        };
        let complete = enum_class(enum_name).is_some_and(|cls| {
            let held: HashSet<&str> = members
                .iter()
                .filter(|member| is_case_of(member))
                .filter_map(|member| member.as_enum_case().map(|(_, case)| case))
                .collect();
            let mut cases = cls.constants.iter().filter(|c| c.is_enum_case).peekable();
            cases.peek().is_some() && cases.all(|case| held.contains(case.name.as_str()))
        });
        checked.push(whole.clone());
        if !complete {
            index += 1;
            continue;
        }
        let mut position = 0;
        members.retain(|member| {
            position += 1;
            position - 1 == index || !is_case_of(member)
        });
        members[index] = whole.clone();
        index += 1;
    }
}

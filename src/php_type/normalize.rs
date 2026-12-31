//! Union/intersection simplification and normalization.

use std::collections::{HashSet, hash_map::Entry};
use std::hash::{Hash, Hasher};

use super::intern::FxHasher;
use super::*;

impl PhpType {
    // -----------------------------------------------------------------------
    // Union / intersection simplification
    // -----------------------------------------------------------------------

    /// Return a simplified copy of this type.
    ///
    /// Applies the following normalisations recursively:
    ///
    /// - Deduplicates union and intersection members.
    /// - `true | false` → `bool` (in either order, including with
    ///   extra members).
    /// - Unions containing `mixed` collapse to `mixed`.
    /// - Unions containing both `T` and `null` where `T` is a single
    ///   type collapse to `?T`.
    /// - Scalar refinement absorption: `positive-int | int` → `int`,
    ///   `non-empty-string | string` → `string`, etc.
    /// - Intersection supertype absorption: `string&'foo'` → `'foo'`.
    /// - Single-member unions/intersections are unwrapped.
    /// - `?T` where `T` is `never` simplifies to `null`.
    /// - Nested unions are flattened (`(A|B)|C` → `A|B|C`).
    /// - Nested intersections are flattened (`(A&B)&C` → `A&B&C`).
    pub fn simplified(&self) -> PhpType {
        if let TypeKind::Benevolent(inner) = self.raw_kind() {
            return PhpType::benevolent(inner.simplified());
        }
        if let Some((name, bound)) = self.as_template_param() {
            return PhpType::template_param(name, bound.simplified());
        }
        // Rebuilding either marker through `kind()` would keep only the
        // wider type it reads as.
        if self.as_unsealed_shape().is_some()
            || self.as_recursive().is_some()
            || self.is_exact_value_marker()
        {
            return self.clone();
        }
        match self.kind() {
            TypeKind::Union(members) => {
                let mut simplified: Vec<PhpType> = Vec::with_capacity(members.len());
                for m in members {
                    let s = m.simplified();
                    // Flatten nested unions.
                    if let TypeKind::Union(inner) = s.kind() {
                        simplified.extend(inner.iter().cloned());
                    } else {
                        simplified.push(s);
                    }
                }

                if simplified.iter().any(|m| m.is_mixed()) {
                    return join_mixed_members(&simplified);
                }
                if simplified.iter().any(|m| m.is_named("non-empty-mixed"))
                    && PhpType::hold_every_falsy_value(simplified.iter())
                {
                    return PhpType::mixed();
                }

                // Deduplicate without folding case-sensitive literal payloads.
                dedup_types(&mut simplified);

                simplify_bool_union(&mut simplified);
                absorb_scalar_refinements(&mut simplified);
                absorb_subsumed_intersections(&mut simplified);
                absorb_subsumed_shapes(&mut simplified);

                if simplified.len() == 1 {
                    return simplified.into_iter().next().unwrap();
                }
                if simplified.is_empty() {
                    return PhpType::never();
                }

                PhpType::union(simplified)
            }
            TypeKind::Intersection(members) => {
                let mut simplified: Vec<PhpType> = Vec::with_capacity(members.len());
                for m in members {
                    let s = m.simplified();
                    // Flatten nested intersections.
                    if let TypeKind::Intersection(inner) = s.kind() {
                        simplified.extend(inner.iter().cloned());
                    } else {
                        simplified.push(s);
                    }
                }

                dedup_types(&mut simplified);
                absorb_intersection_supertypes(&mut simplified);

                if simplified.iter().any(|m| m.is_never()) {
                    return PhpType::never();
                }

                if simplified.len() == 1 {
                    return simplified.into_iter().next().unwrap();
                }
                if simplified.is_empty() {
                    return PhpType::mixed();
                }

                PhpType::intersection(simplified)
            }
            TypeKind::Nullable(inner) => {
                let s = inner.simplified();
                if s.is_never() || s.is_null() {
                    PhpType::null()
                } else if s.is_mixed() {
                    PhpType::mixed()
                } else {
                    PhpType::nullable(s)
                }
            }
            TypeKind::Generic(g) => {
                let simplified_args: Vec<PhpType> = g.args.iter().map(|a| a.simplified()).collect();
                PhpType::generic_atom(g.name, simplified_args)
            }
            TypeKind::Array(inner) => PhpType::array_of(inner.simplified()),
            TypeKind::ClassString(inner) => {
                PhpType::class_string(inner.as_ref().map(|i| i.simplified()))
            }
            TypeKind::InterfaceString(inner) => {
                PhpType::interface_string(inner.as_ref().map(|i| i.simplified()))
            }
            TypeKind::KeyOf(inner) => PhpType::key_of(inner.simplified()),
            TypeKind::ValueOf(inner) => PhpType::value_of(inner.simplified()),
            // Leaf types are already simplified.
            _ => self.clone(),
        }
    }

    /// Widen scalar literal values at a mutable-collection boundary.
    ///
    /// Literal members inside unions and nullable wrappers are widened as
    /// well, then duplicate alternatives are removed. Structural payloads
    /// such as generic arguments, callable signatures, and existing shapes
    /// are deliberately left untouched: storing `Box<'draft'>` in an array
    /// must not rewrite the type carried by `Box`.
    ///
    /// `true` and `false` are not widened. Unlike `'draft'`, which stands
    /// for one value out of an open domain, a boolean half names one of the
    /// only two values there are, and it is how PHP's failure-signal unions
    /// (`realpath(): string|false`) are spelled. Widening it to `bool` adds
    /// an alternative the expression can never produce, which a later
    /// `!false` assertion then leaves behind as a phantom `true`.
    #[must_use]
    pub(crate) fn widen_scalar_literals(&self) -> PhpType {
        if let TypeKind::Benevolent(inner) = self.raw_kind() {
            return PhpType::benevolent(inner.widen_scalar_literals());
        }
        if let Some((name, bound)) = self.as_template_param() {
            return PhpType::template_param(name, bound.widen_scalar_literals());
        }
        match self.kind() {
            TypeKind::Literal(value) => match &**value {
                LiteralValue::Int(_) => PhpType::int(),
                LiteralValue::Float(_) => PhpType::float(),
                LiteralValue::String(_) => PhpType::string(),
            },
            TypeKind::Union(members) => {
                let mut widened: Vec<PhpType> = Vec::with_capacity(members.len());
                let mut seen = HashSet::with_capacity(members.len());
                for member in members {
                    let member = member.widen_scalar_literals();
                    // Recursive widening can expose an existing nested union.
                    // Flatten only this top-level value set; do not recurse
                    // into generic, callable, or shape payloads.
                    for alternative in member.union_members() {
                        if seen.insert(alternative.clone()) {
                            widened.push(alternative.clone());
                        }
                    }
                }
                if widened.len() == 1 {
                    widened.into_iter().next().unwrap()
                } else {
                    PhpType::union(widened)
                }
            }
            TypeKind::Nullable(inner) => PhpType::nullable(inner.widen_scalar_literals()),
            _ => self.clone(),
        }
    }

    /// Replace the `true` and `false` halves of this type with `bool`.
    ///
    /// `true` and `false` are types in their own right from PHP 8.2 on, and
    /// the type engine tracks them so a truthiness check has something to
    /// subtract. A declaration written back into source is a different
    /// matter: `bool` is what the author would have typed, it does not
    /// commit the signature to one half, and it parses on every supported
    /// PHP version.
    #[must_use]
    pub(crate) fn widen_boolean_literals(&self) -> PhpType {
        if let TypeKind::Benevolent(inner) = self.raw_kind() {
            return PhpType::benevolent(inner.widen_boolean_literals());
        }
        if let Some((name, bound)) = self.as_template_param() {
            return PhpType::template_param(name, bound.widen_boolean_literals());
        }
        match self.kind() {
            TypeKind::Named(name)
                if name.eq_ignore_ascii_case("true") || name.eq_ignore_ascii_case("false") =>
            {
                PhpType::bool()
            }
            TypeKind::Union(members) => PhpType::union(
                members
                    .iter()
                    .map(PhpType::widen_boolean_literals)
                    .collect(),
            ),
            TypeKind::Nullable(inner) => PhpType::nullable(inner.widen_boolean_literals()),
            _ => self.clone(),
        }
    }

    /// Drop the alternatives of this type that a native declaration of
    /// `native` forbids.
    ///
    /// An implementation without its own docblock inherits the interface's
    /// `@return`, but its own native hint is a promise the interface's wider
    /// union does not get to override: an interface declaring
    /// `@return array<string, mixed>|list<mixed>|string` and an
    /// implementation declaring `: array` can only ever return an array.
    ///
    /// Only alternatives whose value domain is unmistakable take part. Class
    /// names, templates, `object`, `callable`, and `iterable` all straddle
    /// several domains (a class can be `Traversable`, a string can be
    /// callable), so anything that cannot be classified on both sides is
    /// kept — the result is never narrower than what can be proved.
    ///
    /// `None` when the native declaration forbids every alternative, as it
    /// does a lone `string` under `: View`: the type then describes nothing
    /// the declaration can return.
    #[must_use]
    pub(crate) fn without_alternatives_the_native_type_forbids(
        &self,
        native: &PhpType,
    ) -> Option<PhpType> {
        let Some(allowed) = native_value_domains(native) else {
            return Some(self.clone());
        };
        let members = self.union_members();
        let kept: Vec<PhpType> = members
            .iter()
            .filter(|member| match value_domain(member) {
                Some(domain) => allowed.contains(&domain),
                None => true,
            })
            .map(|member| (*member).clone())
            .collect();

        if kept.is_empty() {
            None
        } else if kept.len() == members.len() {
            Some(self.clone())
        } else {
            Some(PhpType::union(kept))
        }
    }

    // -----------------------------------------------------------------------
    // Intersection distribution over unions
    // -----------------------------------------------------------------------

    /// Distribute intersections over unions.
    ///
    /// Transforms `(A|B) & C` into `(A&C) | (B&C)`, producing a
    /// union of intersections (disjunctive normal form for types).
    ///
    /// This is useful for type narrowing: when an intersection type
    /// contains union members, distributing lets each branch be
    /// checked independently.
    ///
    /// If the type is not an intersection containing unions, returns
    /// a clone unchanged. The result is also simplified.
    pub fn distribute_intersection(&self) -> PhpType {
        match self.kind() {
            TypeKind::Intersection(members) => {
                let has_union = members
                    .iter()
                    .any(|m| matches!(m.kind(), TypeKind::Union(_)));
                if !has_union {
                    return self.clone();
                }

                // Collect each member as a list of alternatives.
                // Non-union members are singleton lists.
                let alternatives: Vec<Vec<PhpType>> = members
                    .iter()
                    .map(|m| match m.kind() {
                        TypeKind::Union(u) => u.to_vec(),
                        _ => vec![m.clone()],
                    })
                    .collect();

                // Compute the cartesian product to produce union members.
                let mut product: Vec<Vec<PhpType>> = vec![vec![]];
                for alt_set in &alternatives {
                    let mut new_product = Vec::with_capacity(product.len() * alt_set.len());
                    for existing in &product {
                        for alt in alt_set {
                            let mut combo = existing.clone();
                            combo.push(alt.clone());
                            new_product.push(combo);
                        }
                    }
                    product = new_product;
                }

                // Each product element becomes an intersection.
                let union_members: Vec<PhpType> = product
                    .into_iter()
                    .map(|combo| {
                        if combo.len() == 1 {
                            combo.into_iter().next().unwrap()
                        } else {
                            PhpType::intersection(combo)
                        }
                    })
                    .collect();

                if union_members.len() == 1 {
                    union_members.into_iter().next().unwrap().simplified()
                } else {
                    PhpType::union(union_members).simplified()
                }
            }
            _ => self.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Simplification helpers (private)
// ---------------------------------------------------------------------------

/// A runtime value domain that no other domain overlaps.
///
/// Deliberately excludes `object`, `callable`, `iterable`, and `resource`:
/// each of those admits values from more than one domain (a `callable` may
/// be a string, an array, or an object), so a type naming one proves
/// nothing about which domain a sibling alternative belongs to.
#[derive(PartialEq, Eq, Clone, Copy)]
pub(crate) enum ValueDomain {
    Array,
    String,
    Int,
    Float,
    Bool,
    Null,
}

/// The domains a native declaration of `ty` admits, or `None` when it
/// admits values this classification cannot pin down.
fn native_value_domains(ty: &PhpType) -> Option<Vec<ValueDomain>> {
    match ty.kind() {
        TypeKind::Nullable(inner) => {
            let mut domains = native_value_domains(inner)?;
            domains.push(ValueDomain::Null);
            Some(domains)
        }
        TypeKind::Union(members) => {
            let mut domains = Vec::with_capacity(members.len());
            for member in members {
                domains.extend(native_value_domains(member)?);
            }
            Some(domains)
        }
        // A class admits only objects, which belong to none of the domains.
        _ if ty.class_name().is_some() && !ty.is_mixed() => Some(Vec::new()),
        _ => {
            let mut domains = vec![value_domain(ty)?];
            // A native `float` accepts an `int` return and coerces it, so a
            // docblock naming `int` beside it is describing what the body
            // produces rather than contradicting the declaration.
            if domains == [ValueDomain::Float] {
                domains.push(ValueDomain::Int);
            }
            Some(domains)
        }
    }
}

/// The single domain every value of `ty` belongs to, or `None` when `ty`
/// spans several (or names something this cannot classify).
fn value_domain(ty: &PhpType) -> Option<ValueDomain> {
    match ty.kind() {
        TypeKind::Array(_) | TypeKind::ArrayShape(..) | TypeKind::ListShape(_) => {
            Some(ValueDomain::Array)
        }
        TypeKind::ClassString(_) | TypeKind::InterfaceString(_) => Some(ValueDomain::String),
        TypeKind::IntRange(_, _) => Some(ValueDomain::Int),
        TypeKind::Literal(value) => Some(match &**value {
            LiteralValue::Int(_) => ValueDomain::Int,
            LiteralValue::Float(_) => ValueDomain::Float,
            LiteralValue::String(_) => ValueDomain::String,
        }),
        TypeKind::Generic(generic) => named_value_domain(&generic.name),
        TypeKind::Named(name) => named_value_domain(name),
        _ => None,
    }
}

/// The domain a keyword type name belongs to, or `None` for class names,
/// templates, and the keywords that straddle domains.
fn named_value_domain(name: &str) -> Option<ValueDomain> {
    match native_scalar_name(name)? {
        "array" => Some(ValueDomain::Array),
        "string" => Some(ValueDomain::String),
        "int" => Some(ValueDomain::Int),
        "float" => Some(ValueDomain::Float),
        "bool" | "true" | "false" => Some(ValueDomain::Bool),
        "null" => Some(ValueDomain::Null),
        _ => None,
    }
}

/// Give closure signatures that differ only in how they are bound the
/// binding of a value that may be either, so the dedup that follows keeps
/// one of them without claiming the binding of whichever came first.
pub(crate) fn join_closure_bindings(types: &mut [PhpType]) {
    let binding_of = |ty: &PhpType| match ty.raw_kind() {
        TypeKind::Callable(c) => Some(c.binding),
        _ => None,
    };
    for i in 1..types.len() {
        let Some(binding) = binding_of(&types[i]) else {
            continue;
        };
        for j in 0..i {
            let Some(other) = binding_of(&types[j]) else {
                continue;
            };
            if other != binding && equivalent_for_dedup(&types[i], &types[j]) {
                let joined = binding.join(other);
                for at in [i, j] {
                    if let TypeKind::Callable(c) = types[at].raw_kind() {
                        types[at] = PhpType::callable_type(CallableType {
                            binding: joined,
                            ..(**c).clone()
                        });
                    }
                }
            }
        }
    }
}

/// Drop each member a benevolent union beside it already holds.
///
/// `Exception::getCode()` is `(int|string)` and `LogicException::getCode()`
/// is `int`, so a receiver that may be either answers with the benevolent
/// union alone rather than spelling the `int` twice.
pub(crate) fn absorb_into_benevolent(types: &mut Vec<PhpType>) {
    let Some(at) = types
        .iter()
        .position(|t| matches!(t.raw_kind(), TypeKind::Benevolent(_)))
    else {
        return;
    };
    let TypeKind::Benevolent(inner) = types[at].raw_kind() else {
        return;
    };
    let inner = inner.clone();
    let held = inner.union_members();
    let mut index = 0;
    types.retain(|t| {
        let keep = index == at || !held.iter().any(|h| h.equivalent(t));
        index += 1;
        keep
    });
}

/// The most query builders with known DQL that one union keeps apart.
///
/// A branch join over a builder keeps the builder of each alternative, so
/// each conditional `addSelect()` doubles them: fifteen in a row leave
/// 32,768 builders, each with its own DQL, and building and comparing them
/// takes minutes. Past this count the builders give up the DQL they built
/// and stand for their class alone, so a call or a return type is still the
/// builder's.
const DQL_BUILDER_ALTERNATIVES: usize = 8;

/// Reduce the builders of a union to their class once it holds more than
/// [`DQL_BUILDER_ALTERNATIVES`] distinct ones.
pub(crate) fn cap_dql_builder_alternatives(types: &mut [PhpType]) {
    let is_builder = |ty: &&PhpType| ty.as_dql_builder().is_some();
    if types.iter().filter(is_builder).count() <= DQL_BUILDER_ALTERNATIVES {
        return;
    }
    // Duplicates are only dropped after this pass, and one builder listed
    // twice is still one alternative.
    let distinct: HashSet<&PhpType> = types.iter().filter(is_builder).collect();
    if distinct.len() <= DQL_BUILDER_ALTERNATIVES {
        return;
    }
    for ty in types.iter_mut() {
        if let Some((class, _)) = ty.as_dql_builder() {
            *ty = class.clone();
        }
    }
}

/// Drop each `Foo::class` that sits beside the `class-string<Foo>` it is
/// one of, and each `Suit::Hearts` that sits beside its enum `Suit`, since
/// the wider type already says everything the exact one does.
///
/// The two read the same through `kind()`, so without this they would show
/// as `class-string<Foo>|class-string<Foo>`, and dedup keeping whichever
/// came first could leave the narrower one standing for both.
pub(crate) fn absorb_exact_values(types: &mut Vec<PhpType>) {
    if !types.iter().any(PhpType::is_exact_value_marker) {
        return;
    }
    let wider: Vec<*const TypeKind> = types
        .iter()
        .filter(|ty| !ty.is_exact_value_marker())
        .map(|ty| std::ptr::from_ref(ty.kind()))
        .collect();
    types.retain(|ty| {
        !ty.is_exact_value_marker() || !wider.contains(&std::ptr::from_ref(ty.kind()))
    });
}

/// Give lists of the same values one key type between them, so whichever
/// the dedup keeps does not claim fewer keys than another had.
///
/// [`TypeKind::KeyedList`] is invisible to the comparisons that fold
/// `list<1|2>|list<1|2>` into one member, which would otherwise keep the
/// first list's keys and drop the second's. A list without the tag may
/// hold any number of keys, so the group loses it.
pub(crate) fn share_list_keys(types: &mut [PhpType]) {
    if !types.iter().any(|ty| ty.list_key_type().is_some()) {
        return;
    }
    let list_value = |ty: &PhpType| match ty.kind() {
        TypeKind::Generic(g)
            if g.args.len() == 1
                && matches!(
                    crate::ci_map::fold(&g.name).as_ref(),
                    "list" | "non-empty-list"
                ) =>
        {
            Some(g.args[0].clone())
        }
        _ => None,
    };
    for index in 0..types.len() {
        if types[index].list_key_type().is_none() {
            continue;
        }
        let Some(value) = list_value(&types[index]) else {
            continue;
        };
        let group: Vec<usize> = (0..types.len())
            .filter(|&other| list_value(&types[other]).is_some_and(|v| v.equivalent(&value)))
            .collect();
        let keys: Option<Vec<PhpType>> = group
            .iter()
            .map(|&member| types[member].list_key_type().cloned())
            .collect();
        let key = keys.map(PhpType::join_runtime_value_types);
        for member in group {
            let list = match types[member].raw_kind() {
                TypeKind::KeyedList(list, _) => list.clone(),
                _ => types[member].clone(),
            };
            types[member] = match &key {
                Some(key) => PhpType::with_list_key(list, key.clone()),
                None => list,
            };
        }
    }
}

/// Whether `types` names the same alternative more than once.
///
/// [`dedup_types`] allocates a hash table, which is wasted work on the
/// overwhelmingly common case of a union that is already distinct. Unions
/// are small (two or three members in almost every real type), so a
/// pairwise scan answers the question without touching the allocator.
pub(crate) fn has_duplicate_members(types: &[PhpType]) -> bool {
    types.iter().enumerate().skip(1).any(|(index, ty)| {
        types[..index]
            .iter()
            .any(|seen| equivalent_for_dedup(seen, ty))
    })
}

/// Deduplicate types while treating identifiers, but not literal payloads, as
/// case-insensitive.
///
/// PHP type and class names are case-insensitive, whereas string literal values
/// and shape keys are not. Lower-casing the complete display form would merge
/// distinct types such as `'A'|'a'` and `Box<'A'>|Box<'a'>`.
pub(crate) fn dedup_types(types: &mut Vec<PhpType>) {
    // Hashing reads a type all the way down, while comparing two different
    // ones usually ends at their first difference.
    const PAIRWISE_UP_TO: usize = 8;
    if types.len() <= PAIRWISE_UP_TO {
        let mut kept = 0;
        for index in 0..types.len() {
            if !types[..kept]
                .iter()
                .any(|seen| equivalent_for_dedup(seen, &types[index]))
            {
                types.swap(kept, index);
                kept += 1;
            }
        }
        types.truncate(kept);
        return;
    }

    enum DedupBucket {
        One(PhpType),
        Many(Box<[PhpType]>),
    }

    impl DedupBucket {
        fn contains(&self, ty: &PhpType) -> bool {
            match self {
                Self::One(existing) => equivalent_for_dedup(existing, ty),
                Self::Many(existing) => existing
                    .iter()
                    .any(|existing| equivalent_for_dedup(existing, ty)),
            }
        }

        fn push_collision(&mut self, ty: PhpType) {
            match self {
                Self::One(existing) => {
                    *self = Self::Many(vec![existing.clone(), ty].into_boxed_slice());
                }
                Self::Many(existing) => {
                    let mut expanded = existing.to_vec();
                    expanded.push(ty);
                    *existing = expanded.into_boxed_slice();
                }
            }
        }
    }

    // Keep expected complexity linear without trusting hashes for equality:
    // the inline singleton makes the common path allocation-free, while an
    // actual hash collision spills to a boxed slice for explicit comparison.
    let mut buckets: FxMap<u64, DedupBucket> =
        FxMap::with_capacity_and_hasher(types.len(), Default::default());
    types.retain(|ty| {
        let mut hasher = FxHasher::default();
        hash_for_dedup(ty, &mut hasher);
        match buckets.entry(hasher.finish()) {
            Entry::Vacant(entry) => {
                entry.insert(DedupBucket::One(ty.clone()));
                true
            }
            Entry::Occupied(mut entry) => {
                if entry.get().contains(ty) {
                    false
                } else {
                    entry.get_mut().push_collision(ty.clone());
                    true
                }
            }
        }
    });
}

fn named_identifiers_equivalent(left: &str, right: &str) -> bool {
    if left.eq_ignore_ascii_case("number") && right.eq_ignore_ascii_case("number") {
        // Only the exact lowercase spelling is PHPantom's `number`
        // pseudo-type. Other casing may denote a real class such as
        // `BcMath\Number`.
        return (left == "number") == (right == "number");
    }
    left.eq_ignore_ascii_case(right)
}

fn identifiers_equivalent(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn hash_identifier<H: Hasher>(value: &str, state: &mut H) {
    // Eight letters at a time: a type of any size spells out many names.
    let (words, rest) = value.as_bytes().as_chunks::<8>();
    for word in words {
        state.write_u64(u64::from_le_bytes(
            word.map(|byte| byte.to_ascii_lowercase()),
        ));
    }
    for byte in rest {
        state.write_u8(byte.to_ascii_lowercase());
    }
}

fn hash_named_identifier<H: Hasher>(value: &str, state: &mut H) {
    let is_number_pseudo_type = value == "number";
    is_number_pseudo_type.hash(state);
    hash_identifier(value, state);
}

/// A hash that agrees with the equivalence [`dedup_types`] merges by: two
/// types it would merge hash the same.  For two literals that equivalence
/// is [`literals_equal`].
pub(crate) fn dedup_hash(ty: &PhpType) -> u64 {
    let mut hasher = FxHasher::default();
    hash_for_dedup(ty, &mut hasher);
    hasher.finish()
}

fn hash_for_dedup<H: Hasher>(ty: &PhpType, state: &mut H) {
    std::mem::discriminant(ty.kind()).hash(state);
    // A builder reads as its class through `kind()`, but two builders are
    // the same only when they are the same interned type, so hashing the
    // class alone would put every builder of one class in one bucket.
    if ty.as_dql_builder().is_some() {
        ty.identity().hash(state);
        return;
    }
    if let Some((_, case)) = ty.as_enum_case() {
        case.hash(state);
    }
    match ty.kind() {
        TypeKind::Named(name) => hash_named_identifier(name, state),
        TypeKind::StaticType(name, _) | TypeKind::ThisType(name, _) => hash_identifier(name, state),
        TypeKind::Nullable(inner)
        | TypeKind::Array(inner)
        | TypeKind::KeyOf(inner)
        | TypeKind::ValueOf(inner) => hash_for_dedup(inner, state),
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            members.len().hash(state);
            for member in members {
                hash_for_dedup(member, state);
            }
        }
        TypeKind::Generic(generic) => {
            hash_identifier(&generic.name, state);
            generic.args.len().hash(state);
            for argument in &generic.args {
                hash_for_dedup(argument, state);
            }
        }
        TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => {
            entries.len().hash(state);
            for entry in entries {
                entry.key.hash(state);
                entry.optional.hash(state);
                hash_for_dedup(&entry.value_type, state);
            }
        }
        TypeKind::Callable(callable) => {
            hash_identifier(&callable.kind, state);
            callable.params.len().hash(state);
            for parameter in &callable.params {
                parameter.optional.hash(state);
                parameter.variadic.hash(state);
                hash_for_dedup(&parameter.type_hint, state);
            }
            callable.return_type.is_some().hash(state);
            if let Some(return_type) = &callable.return_type {
                hash_for_dedup(return_type, state);
            }
        }
        TypeKind::Conditional(conditional) => {
            conditional.param.hash(state);
            conditional.negated.hash(state);
            hash_for_dedup(&conditional.condition, state);
            hash_for_dedup(&conditional.then_type, state);
            hash_for_dedup(&conditional.else_type, state);
        }
        TypeKind::ClassString(inner) | TypeKind::InterfaceString(inner) => {
            inner.is_some().hash(state);
            if let Some(inner) = inner {
                hash_for_dedup(inner, state);
            }
        }
        TypeKind::IndexAccess(key, value) => {
            hash_for_dedup(key, state);
            hash_for_dedup(value, state);
        }
        TypeKind::Literal(value) => match &**value {
            LiteralValue::Int(raw) => {
                0_u8.hash(state);
                match value.parse_i64() {
                    Some(parsed) => {
                        0_u8.hash(state);
                        parsed.hash(state);
                    }
                    None => {
                        1_u8.hash(state);
                        raw.hash(state);
                    }
                }
            }
            LiteralValue::Float(raw) => {
                1_u8.hash(state);
                match value.parse_f64() {
                    Some(parsed) if parsed.is_nan() => {
                        0_u8.hash(state);
                        raw.hash(state);
                    }
                    Some(parsed) => {
                        1_u8.hash(state);
                        let bits = if parsed == 0.0 { 0 } else { parsed.to_bits() };
                        bits.hash(state);
                    }
                    None => {
                        2_u8.hash(state);
                        raw.hash(state);
                    }
                }
            }
            LiteralValue::String(raw) => {
                2_u8.hash(state);
                match value.string_content() {
                    Some(content) => {
                        0_u8.hash(state);
                        content.hash(state);
                    }
                    None => {
                        1_u8.hash(state);
                        raw.hash(state);
                    }
                }
            }
        },
        // Exact structural equality is pointer equality because PhpType is
        // interned. Identity therefore hashes every remaining equivalence
        // class consistently.
        _ => ty.identity().hash(state),
    }
}

pub(super) fn equivalent_for_dedup(left: &PhpType, right: &PhpType) -> bool {
    if left == right {
        return true;
    }
    if left.as_unsealed_shape().is_some() || right.as_unsealed_shape().is_some() {
        return false;
    }
    if left.as_recursive().is_some() || right.as_recursive().is_some() {
        return false;
    }
    // A shape that promises an entry is narrower than the same entries
    // without the promise, which may be the empty array.
    if left.is_non_empty_shape() != right.is_non_empty_shape() {
        return false;
    }
    if left.as_class_name_literal().is_some() != right.as_class_name_literal().is_some() {
        return false;
    }
    // Two builders are the same value only when they built the same DQL,
    // which the interned comparison above already answered.
    if left.as_dql_builder().is_some() || right.as_dql_builder().is_some() {
        return false;
    }
    if left.is_exact_class() || right.is_exact_class() {
        return false;
    }
    // Two templates are separate values whatever their bounds share.
    if let (Some((left_name, _)), Some((right_name, _))) =
        (left.as_template_param(), right.as_template_param())
        && left_name != right_name
    {
        return false;
    }
    // `static(Foo<T>)` is narrower than the `Foo<T>` it reads as.
    if left.is_late_bound_generic() || right.is_late_bound_generic() {
        return false;
    }
    if left.as_enum_case().is_some() || right.as_enum_case().is_some() {
        return match (left.as_enum_case(), right.as_enum_case()) {
            (Some((left_enum, left_case)), Some((right_enum, right_case))) => {
                left_case == right_case && identifiers_equivalent(left_enum, right_enum)
            }
            _ => false,
        };
    }

    match (left.kind(), right.kind()) {
        (TypeKind::Named(a), TypeKind::Named(b)) => named_identifiers_equivalent(a, b),
        (TypeKind::StaticType(a, _), TypeKind::StaticType(b, _))
        | (TypeKind::ThisType(a, _), TypeKind::ThisType(b, _)) => identifiers_equivalent(a, b),
        (TypeKind::Nullable(a), TypeKind::Nullable(b))
        | (TypeKind::Array(a), TypeKind::Array(b))
        | (TypeKind::KeyOf(a), TypeKind::KeyOf(b))
        | (TypeKind::ValueOf(a), TypeKind::ValueOf(b)) => equivalent_for_dedup(a, b),
        (TypeKind::Union(a), TypeKind::Union(b))
        | (TypeKind::Intersection(a), TypeKind::Intersection(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|(a, b)| equivalent_for_dedup(a, b))
        }
        (TypeKind::Generic(a), TypeKind::Generic(b)) => {
            identifiers_equivalent(&a.name, &b.name)
                && a.args.len() == b.args.len()
                && a.args
                    .iter()
                    .zip(b.args.iter())
                    .all(|(a, b)| equivalent_for_dedup(a, b))
        }
        (TypeKind::ArrayShape(a, _), TypeKind::ArrayShape(b, _))
        | (TypeKind::ObjectShape(a), TypeKind::ObjectShape(b)) => {
            a.len() == b.len()
                && a.iter().zip(b.iter()).all(|(a, b)| {
                    a.key == b.key
                        && a.optional == b.optional
                        && equivalent_for_dedup(&a.value_type, &b.value_type)
                })
        }
        // A callable's own template reads as its bound, so the template
        // lists tell `Closure<T>(T): T` from `Closure(mixed): mixed`.
        (TypeKind::Callable(a), TypeKind::Callable(b)) => {
            identifiers_equivalent(&a.kind, &b.kind)
                && a.templates == b.templates
                && a.params.len() == b.params.len()
                && a.params.iter().zip(b.params.iter()).all(|(a, b)| {
                    a.optional == b.optional
                        && a.variadic == b.variadic
                        && equivalent_for_dedup(&a.type_hint, &b.type_hint)
                })
                && match (&a.return_type, &b.return_type) {
                    (Some(a), Some(b)) => equivalent_for_dedup(a, b),
                    (None, None) => true,
                    _ => false,
                }
        }
        (TypeKind::Conditional(a), TypeKind::Conditional(b)) => {
            a.param == b.param
                && a.negated == b.negated
                && equivalent_for_dedup(&a.condition, &b.condition)
                && equivalent_for_dedup(&a.then_type, &b.then_type)
                && equivalent_for_dedup(&a.else_type, &b.else_type)
        }
        (TypeKind::ClassString(a), TypeKind::ClassString(b))
        | (TypeKind::InterfaceString(a), TypeKind::InterfaceString(b)) => match (a, b) {
            (Some(a), Some(b)) => equivalent_for_dedup(a, b),
            (None, None) => true,
            _ => false,
        },
        (TypeKind::IndexAccess(a_key, a_value), TypeKind::IndexAccess(b_key, b_value)) => {
            equivalent_for_dedup(a_key, b_key) && equivalent_for_dedup(a_value, b_value)
        }
        (TypeKind::Literal(a), TypeKind::Literal(b)) => literals_equal(a, b),
        _ => false,
    }
}

/// If a union contains both `true` and `false`, replace them with `bool`.
pub(crate) fn simplify_bool_union(types: &mut Vec<PhpType>) {
    let has_true = types
        .iter()
        .any(|t| matches!(t.kind(), TypeKind::Named(s) if s.eq_ignore_ascii_case("true")));
    let has_false = types
        .iter()
        .any(|t| matches!(t.kind(), TypeKind::Named(s) if s.eq_ignore_ascii_case("false")));

    if has_true && has_false {
        types.retain(|t| {
            !matches!(t.kind(), TypeKind::Named(s)
                if matches!(s.to_ascii_lowercase().as_str(), "true" | "false"))
        });
        types.push(PhpType::bool());
    }
}

/// If a union holds `''` beside `non-empty-string`, replace the pair with
/// `string`, the way [`simplify_bool_union`] folds the two booleans.
pub(super) fn simplify_empty_string_union(types: &mut Vec<PhpType>) {
    let is_empty_literal = |t: &PhpType| {
        matches!(t.kind(), TypeKind::Literal(lit)
            if lit.string_content().is_some_and(|c| c.is_empty()))
    };
    let is_non_empty = |t: &PhpType| matches!(t.kind(), TypeKind::Named(s) if s.eq_ignore_ascii_case("non-empty-string"));
    // `''` is lowercase, uppercase and a literal, so beside the non-empty
    // part of one of those string types it makes the whole type again:
    // `''|(lowercase-string&non-empty-string)` is `lowercase-string`.
    let without_non_empty = |t: &PhpType| -> Option<PhpType> {
        if is_non_empty(t) {
            return Some(PhpType::string());
        }
        let TypeKind::Intersection(members) = t.kind() else {
            return None;
        };
        if !members.iter().any(is_non_empty) {
            return None;
        }
        let mut rest: Vec<PhpType> = members
            .iter()
            .filter(|m| !is_non_empty(m))
            .cloned()
            .collect();
        let holds_empty = rest.iter().all(|m| {
            matches!(m.kind(), TypeKind::Named(s) if ["lowercase-string", "uppercase-string", "literal-string"]
                .iter()
                .any(|name| s.eq_ignore_ascii_case(name)))
        });
        if !holds_empty {
            return None;
        }
        Some(match rest.len() {
            1 => rest.pop().expect("one member"),
            _ => PhpType::intersection(rest),
        })
    };

    if !types.iter().any(is_empty_literal) {
        return;
    }
    let mut widened = false;
    for t in types.iter_mut() {
        if let Some(whole) = without_non_empty(t) {
            *t = whole;
            widened = true;
        }
    }
    if widened {
        types.retain(|t| !is_empty_literal(t));
        dedup_types(types);
    }
}

/// How many entry values the array shapes of one join may spell out between
/// them, the shapes kept apart below them included (see
/// [`ShapeValueBudget`]), before they are folded into one general array
/// type. The same limit as PHPStan's
/// `ConstantArrayTypeBuilder::ARRAY_COUNT_LIMIT`.
pub(crate) const SHAPE_JOIN_VALUE_LIMIT: usize = 256;

/// `ty` as an array shape listing at least one entry, sealed or not.
fn listing_shape(ty: &PhpType) -> Option<ShapeParts<'_>> {
    ty.shape_parts().filter(|parts| !parts.entries.is_empty())
}

/// How many of the alternatives of `ty` are array shapes listing entries.
fn listing_alternatives(ty: &PhpType) -> usize {
    match ty.raw_kind() {
        TypeKind::Union(members) => members.iter().map(listing_alternatives).sum(),
        TypeKind::Nullable(inner) | TypeKind::Benevolent(inner) => listing_alternatives(inner),
        _ => usize::from(listing_shape(ty).is_some()),
    }
}

/// What is left of [`SHAPE_JOIN_VALUE_LIMIT`] while the values the shapes
/// of a join spell out are counted.
///
/// A shape counts for its entries where it is one of two or more shapes a
/// union keeps apart, at whatever depth that union sits: the shapes being
/// joined, the shapes one of their entries holds, and so on down. A shape
/// alone in its place, listing only required entries, counts for nothing
/// itself, being one value written out in source however large it is, but
/// what its entries hold is counted the same way.
///
/// Counting every level against the one limit is what keeps a nested array
/// in check. The shapes kept apart under one key are values of the shapes
/// around them, where every combination of what the keys hold is a shape of
/// its own, so levels that each stayed under a limit of their own would
/// still multiply.
///
/// A shape with an optional entry counts for its entries wherever it sits,
/// alone or not. It is what the shapes of a join merge into when they
/// differ only in which keys they have, so it stands for several shapes
/// just as a union keeping them apart does. An array appended to itself
/// under a condition is one such shape at every level, each holding the
/// previous one under every key, and nothing would count it otherwise.
///
/// PHPStan's `TypeCombinator::countConstantArrayValueTypes()` counts every
/// nested shape, alone or not. That folds an array as soon as it has two
/// alternatives holding the same large literal, which no longer says which
/// keys it has, though nothing about it grows.
struct ShapeValueBudget<'a> {
    left: usize,
    /// The types found to keep no shapes apart anywhere inside them, which
    /// are not walked again. The alternatives of a union mostly hold the
    /// same values, each by the same handle, and an array built out of
    /// copies of itself holds one many times over.
    plain: HashSet<&'a PhpType, std::hash::BuildHasherDefault<FxHasher>>,
}

impl<'a> ShapeValueBudget<'a> {
    fn new() -> Self {
        Self {
            left: SHAPE_JOIN_VALUE_LIMIT,
            plain: HashSet::default(),
        }
    }

    /// Count `ty`, one alternative of a union that keeps its shapes `apart`
    /// when it holds two or more, and everything `ty` holds. `false` once
    /// the budget has run out.
    fn spend_alternative(&mut self, ty: &'a PhpType, apart: bool) -> bool {
        if let Some(shape) = listing_shape(ty)
            && (apart || shape.entries.iter().any(|entry| entry.optional))
        {
            match self.left.checked_sub(shape.entries.len()) {
                Some(left) => self.left = left,
                None => return false,
            }
        }
        match ty.raw_kind() {
            TypeKind::ArrayShape(entries, _) => entries
                .iter()
                .all(|entry| self.spend_position(&entry.value_type)),
            TypeKind::ListShape(inner)
            | TypeKind::NonEmptyShape(inner)
            | TypeKind::NextIndexShape(inner, _)
            | TypeKind::KeyedList(inner, _) => self.spend_alternative(inner, false),
            TypeKind::UnsealedShape(unsealed) => {
                self.spend_alternative(&unsealed.shape, false)
                    && self.spend_position(&unsealed.value)
            }
            TypeKind::Array(inner) => self.spend_position(inner),
            TypeKind::Generic(generic) => generic.args.iter().all(|arg| self.spend_position(arg)),
            TypeKind::Intersection(members) => {
                members.iter().all(|member| self.spend_position(member))
            }
            _ => true,
        }
    }

    /// Count what `ty` holds as the type of one place: an entry's value, an
    /// array's elements.
    fn spend_position(&mut self, ty: &'a PhpType) -> bool {
        if !matches!(
            ty.raw_kind(),
            TypeKind::Union(_)
                | TypeKind::Nullable(_)
                | TypeKind::Benevolent(_)
                | TypeKind::Intersection(_)
                | TypeKind::Generic(_)
                | TypeKind::Array(_)
                | TypeKind::ArrayShape(..)
                | TypeKind::ListShape(_)
                | TypeKind::NonEmptyShape(_)
                | TypeKind::NextIndexShape(..)
                | TypeKind::KeyedList(..)
                | TypeKind::UnsealedShape(_)
        ) || self.plain.contains(ty)
        {
            return true;
        }
        let before = self.left;
        let apart = listing_alternatives(ty) >= 2;
        let covered = self.spend_alternatives(ty, apart);
        if covered && self.left == before {
            self.plain.insert(ty);
        }
        covered
    }

    /// [`spend_alternative`](Self::spend_alternative) for each alternative
    /// of `ty`.
    fn spend_alternatives(&mut self, ty: &'a PhpType, apart: bool) -> bool {
        match ty.raw_kind() {
            TypeKind::Union(members) => members
                .iter()
                .all(|member| self.spend_alternatives(member, apart)),
            TypeKind::Nullable(inner) | TypeKind::Benevolent(inner) => {
                self.spend_alternatives(inner, apart)
            }
            _ => self.spend_alternative(ty, apart),
        }
    }
}

/// Whether the array shapes among `types`, the alternatives of one join,
/// spell out more values between them than [`SHAPE_JOIN_VALUE_LIMIT`], so
/// that [`generalize_oversized_shapes`] folds them. A lone shape counts only
/// for the shapes with an optional entry it is or holds.
pub(crate) fn shapes_exceed_join_limit(types: &[PhpType]) -> bool {
    let shapes = || types.iter().filter(|ty| listing_shape(ty).is_some());
    let apart = shapes().nth(1).is_some();
    let mut budget = ShapeValueBudget::new();
    !shapes().all(|ty| budget.spend_alternative(ty, apart))
}

/// Whether `types` holds more array shapes than [`SHAPE_JOIN_VALUE_LIMIT`]
/// allows them values between them.
///
/// Each lists at least one, so [`generalize_oversized_shapes`] folds them
/// unless nearly all of them are first joined into a few. Comparing them
/// pair by pair to find out costs the square of their number, in time and
/// in the bookkeeping the comparison keeps, which a write that lands in
/// each of many alternatives under each of many keys makes very large.
pub(super) fn shapes_outnumber_join_limit(types: &[PhpType]) -> bool {
    types
        .iter()
        .filter(|ty| listing_shape(ty).is_some())
        .nth(SHAPE_JOIN_VALUE_LIMIT)
        .is_some()
}

/// Fold the array shapes of a join into one `non-empty-array<K, V>` (or
/// `non-empty-list<V>`) once they spell out more values between them than
/// [`SHAPE_JOIN_VALUE_LIMIT`].
///
/// A different shape written under the same dynamic key in each of a run of
/// `if`s adds one shape to the array's value type per `if`, and every later
/// join has to compare the new one against all of them. Past the limit no
/// reader can make use of the individual shapes anyway, and the general
/// array their keys and values widen to takes in every further shape of the
/// same kind, so the union stops growing. Literal keys and values are
/// widened the way a write in a loop widens them: keeping `0|1|…|256` as
/// the value type would leave the next shape's `257` outside it.
///
/// The shapes an entry keeps apart count along with the shapes being
/// joined, however deep they sit (see [`ShapeValueBudget`]). The values
/// that fold into the general array are joined the same way, so a level
/// that is still too large folds in turn.
///
/// An unsealed shape folds with the rest, its tail's keys and values going
/// into the general array beside the entries it lists: a write to a literal
/// key of the general array leaves one, and they would otherwise pile up
/// where the sealed shapes did.
///
/// A lone shape listing only required entries, and holding no shapes that
/// count, is left as it is, however large: it is one value spelled out in
/// source, not a union that grows. A lone shape with optional entries is
/// what a join already folded several shapes into, and folds like them.
pub(super) fn generalize_oversized_shapes(types: &mut Vec<PhpType>) {
    if !shapes_exceed_join_limit(types) {
        return;
    }

    let mut keys = Vec::new();
    let mut values = Vec::new();
    let mut list = true;
    let mut non_empty = true;
    for parts in types.iter().filter_map(listing_shape) {
        list &= parts.is_list
            || (parts.tail.is_none() && parts.entries.iter().all(|entry| entry.key.is_none()));
        non_empty &= parts.non_empty || parts.entries.iter().any(|entry| !entry.optional);
        for entry in parts.entries {
            keys.push(match entry.key.as_deref() {
                Some(key) => shape_key_type(key).widen_scalar_literals(),
                None => PhpType::int(),
            });
            values.push(entry.value_type.widen_scalar_literals());
        }
        if let Some((key, value)) = parts.tail {
            keys.push(key.widen_scalar_literals());
            values.push(value.widen_scalar_literals());
        }
    }

    let value = PhpType::join_runtime_value_types(values);
    let general = if list {
        let name = if non_empty { "non-empty-list" } else { "list" };
        PhpType::generic_atom(atom(name), vec![value])
    } else {
        let name = if non_empty {
            "non-empty-array"
        } else {
            "array"
        };
        let key = PhpType::join_runtime_value_types(keys);
        PhpType::generic_atom(atom(name), vec![key, value])
    };

    let first = types
        .iter()
        .position(|ty| listing_shape(ty).is_some())
        .expect("counted a shape");
    let mut index = 0;
    types.retain(|ty| {
        index += 1;
        index - 1 == first || listing_shape(ty).is_none()
    });
    types[first] = general;
}

/// Drop every `non-empty-` refinement whose unrefined base shares the
/// union, reporting whether anything was removed.
///
/// A truthy narrowing contributes `non-empty-list<Item>` where the
/// alternative beside it is the plain `list<Item>` it was refined from
/// (`$items = $this->getItems() ?: $this->getDefaultItems()`), and a
/// union spelling both reads as if they were different types. Unlike
/// [`absorb_scalar_refinements`], which compares plain names, this also
/// pairs the parameterised spellings, whose arguments must match for the
/// wider member to cover the narrower one.
pub(crate) fn absorb_non_empty_refinements(types: &mut Vec<PhpType>) -> bool {
    if types.len() < 2 || !types.iter().any(is_non_empty_refinement) {
        return false;
    }

    let mut changed = absorb_empty_shape_into_non_empty_array(types);
    if types.len() < 2 {
        return true;
    }

    let keep: Vec<bool> = types
        .iter()
        .map(|ty| match unrefined_base(ty) {
            // The refinement itself never matches its own base, so no
            // index bookkeeping is needed to skip it.
            Some(base) => !types.iter().any(|other| equivalent_for_dedup(other, &base)),
            None => true,
        })
        .collect();

    let before = types.len();
    crate::util::retain_by_mask(types, &keep);
    changed |= types.len() != before;
    changed
}

/// Merge the integer ranges of a union with the ranges, integer literals and
/// `int` they overlap or touch: `0|int<1, max>` is `int<0, max>`, the way
/// PHPStan's `TypeCombinator` joins them. A union of literals alone is left
/// as it is, since `1|2` says more than `int<1, 2>` to a reader.
///
/// The merged ranges take the place of the first integer member, so a
/// union with nothing to merge keeps its order. Returns whether anything
/// changed.
pub(crate) fn absorb_int_ranges(types: &mut Vec<PhpType>) -> bool {
    if types.len() < 2
        || !types
            .iter()
            .any(|ty| matches!(ty.kind(), TypeKind::IntRange(..)))
    {
        return false;
    }

    // `None` bounds are unbounded; `i128` keeps `max + 1` from overflowing.
    let interval = |ty: &PhpType| -> Option<(Option<i128>, Option<i128>)> {
        match ty.kind() {
            TypeKind::IntRange(min, max) => Some((
                (!min.eq_ignore_ascii_case("min")).then(|| parse_range_bound(min).into()),
                (!max.eq_ignore_ascii_case("max")).then(|| parse_range_bound(max).into()),
            )),
            TypeKind::Literal(literal) if matches!(**literal, LiteralValue::Int(_)) => {
                let value = i128::from(literal.parse_i64()?);
                Some((Some(value), Some(value)))
            }
            TypeKind::Named(_) if ty.is_int() => Some((None, None)),
            _ => None,
        }
    };

    let mut intervals: Vec<(Option<i128>, Option<i128>)> =
        types.iter().filter_map(interval).collect();
    let count = intervals.len();
    intervals.sort_by(|a, b| match (a.0, b.0) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(x), Some(y)) => x.cmp(&y),
    });
    let mut merged: Vec<(Option<i128>, Option<i128>)> = Vec::with_capacity(count);
    for (min, max) in intervals {
        if let Some(last) = merged.last_mut() {
            let touches = match (last.1, min) {
                (None, _) | (_, None) => true,
                (Some(last_max), Some(min)) => min <= last_max + 1,
            };
            if touches {
                last.1 = match (last.1, max) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    _ => None,
                };
                continue;
            }
        }
        merged.push((min, max));
    }
    if merged.len() == count {
        return false;
    }

    let to_type = |(min, max): (Option<i128>, Option<i128>)| match (min, max) {
        (None, None) => PhpType::int(),
        (Some(min), Some(max)) if min == max => PhpType::literal_int(min.to_string()),
        (min, max) => PhpType::int_range(
            min.map_or_else(|| "min".to_string(), |v| v.to_string()),
            max.map_or_else(|| "max".to_string(), |v| v.to_string()),
        ),
    };
    let first = types
        .iter()
        .position(|ty| interval(ty).is_some())
        .unwrap_or(0);
    types.retain(|ty| interval(ty).is_none());
    types.splice(first..first, merged.into_iter().map(to_type));
    true
}

/// Widen `array{} | non-empty-array<K, V>` back to `array<K, V>`.
///
/// The empty shape supplies the one value the refinement rules out, so
/// between them the two members are exactly the unrefined base. This is
/// the join a conditional element write produces (`$rows = []; if ($c) {
/// $rows[$id] = …; }`), where spelling both halves out would read as two
/// different types and would let a read of any key pick up the empty
/// half's missing-key `null`.
///
/// Only array refinements pair with an empty *array* shape; a
/// `non-empty-string` beside one is an unrelated union member.
fn absorb_empty_shape_into_non_empty_array(types: &mut Vec<PhpType>) -> bool {
    if !types.iter().any(PhpType::is_empty_array_shape)
        || !types.iter().any(is_non_empty_array_refinement)
    {
        return false;
    }
    for ty in types.iter_mut() {
        if is_non_empty_array_refinement(ty)
            && let Some(base) = unrefined_base(ty)
        {
            *ty = base;
        }
    }
    types.retain(|ty| !ty.is_empty_array_shape());
    true
}

/// Whether a type is a `non-empty-` refinement of an array type, as
/// opposed to `non-empty-string` and friends.
fn is_non_empty_array_refinement(ty: &PhpType) -> bool {
    is_non_empty_refinement(ty) && ty.is_array_like()
}

/// The name a `non-empty-` type refines, or `None` for anything else.
fn non_empty_base_name(name: &str) -> Option<&str> {
    const PREFIX: &str = "non-empty-";
    let (prefix, base) = name.split_at_checked(PREFIX.len())?;
    (!base.is_empty() && prefix.eq_ignore_ascii_case(PREFIX)).then_some(base)
}

fn is_non_empty_refinement(ty: &PhpType) -> bool {
    // `kind()` reads an unsealed shape as the `non-empty-array` it widens
    // to, but the entries it lists are more than that refinement says.
    if ty.as_unsealed_shape().is_some() {
        return false;
    }
    if ty.is_non_empty_shape() {
        return true;
    }
    match ty.kind() {
        TypeKind::Named(name) => non_empty_base_name(name).is_some(),
        TypeKind::Generic(generic) => non_empty_base_name(&generic.name).is_some(),
        _ => false,
    }
}

/// The unrefined form of a `non-empty-` type: `non-empty-array<K, V>`
/// widens to `array<K, V>`, `non-empty-array{a?: int}` to `array{a?: int}`,
/// `non-empty-string` to `string`.
fn unrefined_base(ty: &PhpType) -> Option<PhpType> {
    if let TypeKind::NonEmptyShape(shape) = ty.raw_kind() {
        return Some(shape.clone());
    }
    match ty.kind() {
        TypeKind::Named(name) => non_empty_base_name(name).map(|base| PhpType::named(atom(base))),
        TypeKind::Generic(generic) => non_empty_base_name(&generic.name)
            .map(|base| PhpType::generic_atom(atom(base), generic.args.clone())),
        _ => None,
    }
}

/// Drop a union member that is an intersection wholly subsumed by another
/// member: `(A&I)|A` → `A`.
///
/// An intersection's runtime value is a subset of any single one of its
/// conjuncts' (`A&I` is-a `A`), so once another member of the union already
/// names that conjunct, the intersection is a strict narrowing of it and
/// adds nothing. `PhpType::is_subtype_of` already resolves an intersection
/// self-type this way (any member suffices), so this only has to route
/// intersection members through it against their union siblings.
impl PhpType {
    /// This union with every intersection member another member subsumes
    /// dropped (`(A&I)|A` → `A`), or `None` when there is none to drop.
    ///
    /// The cheap, top-level half of [`PhpType::simplified`], for callers
    /// that split a union into one entry per class and would otherwise
    /// let the intersection's classes speak for the wider member.
    pub(crate) fn without_subsumed_intersections(&self) -> Option<PhpType> {
        let TypeKind::Union(members) = self.kind() else {
            return None;
        };
        if !members
            .iter()
            .any(|m| matches!(m.kind(), TypeKind::Intersection(_)))
        {
            return None;
        }
        let mut kept = members.to_vec();
        absorb_subsumed_intersections(&mut kept);
        if kept.len() == members.len() {
            return None;
        }
        Some(if kept.len() == 1 {
            kept.pop().unwrap()
        } else {
            PhpType::union(kept)
        })
    }
}

pub(crate) fn absorb_subsumed_intersections(types: &mut Vec<PhpType>) {
    if types.len() < 2
        || !types
            .iter()
            .any(|t| matches!(t.kind(), TypeKind::Intersection(_)))
    {
        return;
    }

    let keep: Vec<bool> = types
        .iter()
        .enumerate()
        .map(|(index, ty)| {
            if !matches!(ty.kind(), TypeKind::Intersection(_)) {
                return true;
            }
            !types
                .iter()
                .enumerate()
                .any(|(other_index, other)| other_index != index && ty.is_subtype_of(other))
        })
        .collect();

    crate::util::retain_by_mask(types, &keep);
}

/// Drop an intersection member that another member already narrows:
/// `string&lowercase-string` → `lowercase-string`, `string&'foo'` → `'foo'`.
///
/// An intersection holds only the values every member holds, so a member
/// whose values all fall under a sibling's adds no constraint.
pub(crate) fn absorb_intersection_supertypes(types: &mut Vec<PhpType>) {
    retain_by_value_containment(types, false);
}

/// Drop a union member that another member already holds:
/// `non-falsy-string|non-empty-string` → `non-empty-string`.
pub(crate) fn absorb_union_value_subtypes(types: &mut Vec<PhpType>) {
    retain_by_value_containment(types, true);
}

/// Keep, of each two members where one's values all fall under the
/// other's, the wider one (`keep_wider`) or the narrower one.
///
/// Only value containment takes part (see
/// [`is_runtime_value_subtype`](super::runtime_join::is_runtime_value_subtype)):
/// `int` is not dropped beside `float`, and whether one class narrows
/// another needs the class loader.
fn retain_by_value_containment(types: &mut Vec<PhpType>, keep_wider: bool) {
    use super::runtime_join::is_runtime_value_subtype;

    if types.len() < 2 {
        return;
    }
    let contains = |wider: &PhpType, narrower: &PhpType| is_runtime_value_subtype(narrower, wider);
    let keep: Vec<bool> = (0..types.len())
        .map(|index| {
            !(0..types.len()).any(|other| {
                let (wider, narrower) = if keep_wider {
                    (&types[other], &types[index])
                } else {
                    (&types[index], &types[other])
                };
                other != index
                    && contains(wider, narrower)
                    // Of two equivalent spellings, the first one stays.
                    && (other < index || !contains(narrower, wider))
            })
        })
        .collect();
    crate::util::retain_by_mask(types, &keep);
}

/// Drop a union member array shape wholly covered by another shape member:
/// `array{mixed}|array{0: mixed, 1?: string|null}` → the latter alone,
/// since every array `array{mixed}` describes (a single entry at key `0`)
/// is one the wider shape also describes (key `0` required, key `1`
/// optional).
///
/// Unlike [`is_runtime_value_subtype`](super::runtime_join::is_runtime_value_subtype),
/// which a branch join uses to drop a value a sibling branch's type already
/// covers, this requires an *exact* value match at each shared key rather
/// than mere containment. A plain
/// union is not a branch join: `list{'a', bool}|array{string, bool}` names
/// two alternatives on purpose (a literal-tuple form and a widened one),
/// and folding on containment alone would drop the more precise
/// alternative just because its values happen to be subtypes of the
/// other's.
pub(crate) fn absorb_subsumed_shapes(types: &mut Vec<PhpType>) {
    if types.len() < 2
        || !types
            .iter()
            .any(|t| matches!(t.kind(), TypeKind::ArrayShape(..)))
    {
        return;
    }

    let shapes = ShapeKeyIndex::new(types);
    let keep: Vec<bool> = types
        .iter()
        .enumerate()
        .map(|(index, ty)| {
            let TypeKind::ArrayShape(entries, order) = ty.kind() else {
                return true;
            };
            let subsumed_by = |other_index: usize| {
                let other = &types[other_index];
                // What a type that contains itself reads as holds more than
                // the type does.
                if other.as_recursive().is_some() {
                    return other_index != index && ty.is_subtype_of(other);
                }
                other_index != index
                    && matches!(other.kind(), TypeKind::ArrayShape(..))
                    && shape_exactly_contained_in(
                        entries,
                        ty.is_list_shape(),
                        ty.is_non_empty_shape(),
                        *order,
                        other,
                    )
                    && (!shape_exactly_contained_in_reverse(other, ty) || other_index < index)
            };
            match shapes.candidates(ty) {
                Some(candidates) => !candidates.into_iter().any(subsumed_by),
                None => !(0..types.len()).any(subsumed_by),
            }
        })
        .collect();

    crate::util::retain_by_mask(types, &keep);
}

/// Whether the keys two sealed shapes spell out already show that every
/// array `narrower` describes is not one `wider` describes: `narrower` may
/// hold a key `wider` does not list, or lacks one `wider` requires.
///
/// Only answers for small shapes whose keys are all named and plain, so it
/// can compare spellings without numbering positional entries or working
/// out what a class constant holds. Anything else is left to the full
/// comparison, which has to allocate each shape's runtime keys first: a
/// union of hundreds of one-key shapes compares every pair of them, and
/// most pairs differ in the one key they hold.
pub(crate) fn keys_rule_out_nesting(narrower: &[ShapeEntry], wider: &[ShapeEntry]) -> bool {
    const MAX_ENTRIES: usize = 8;
    if narrower.len() > MAX_ENTRIES || wider.len() > MAX_ENTRIES {
        return false;
    }
    // Two shapes compared mostly list the keys they share in the same place.
    let lists = |entries: &[ShapeEntry], at: usize, key: &Option<String>| {
        entries.get(at).is_some_and(|entry| entry.key == *key)
            || entries.iter().any(|entry| entry.key == *key)
    };
    let ruled_out = narrower
        .iter()
        .enumerate()
        .any(|(at, entry)| !lists(wider, at, &entry.key))
        || wider
            .iter()
            .enumerate()
            .any(|(at, entry)| !entry.optional && !lists(narrower, at, &entry.key));
    // Reading every key costs more than comparing the first few, so whether
    // the comparison says anything is only asked once it has.
    ruled_out
        && narrower
            .iter()
            .chain(wider)
            .all(|entry| entry.key.as_deref().is_some_and(is_plain_named_key))
}

/// Whether a shape key written as `key` is the string it spells: neither an
/// integer key nor a class constant (`Foo::BAR`).
///
/// Says no to every key with a colon in it, which leaves the rare one that
/// is a plain string to the callers' slower comparison.
fn is_plain_named_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    let may_be_int = bytes
        .first()
        .is_some_and(|first| first.is_ascii_digit() || *first == b'-');
    !bytes.contains(&b':') && !(may_be_int && is_canonical_int_key(key))
}

/// A sealed shape's entries, when it holds at least one and every key it
/// lists is named and plain: no positional entry, integer key, or class
/// constant whose runtime key would have to be worked out.
fn plain_shape_entries(ty: &PhpType) -> Option<&[ShapeEntry]> {
    let TypeKind::ArrayShape(entries, _) = ty.kind() else {
        return None;
    };
    let plain = !entries.is_empty()
        && entries
            .iter()
            .all(|entry| entry.key.as_deref().is_some_and(is_plain_named_key));
    plain.then_some(&entries[..])
}

/// The members of a union that are plain sealed shapes (see
/// [`plain_shape_entries`]), by the keys they list.
///
/// A shape only nests in a sealed shape that lists every key it may hold,
/// so the members a plain shape could nest in are the plain shapes that
/// list its first key, and whichever members the index does not speak
/// for. Looking only at those keeps a union of hundreds of shapes from
/// comparing every pair of them. Built only for a union long enough for
/// that to add up.
pub(super) struct ShapeKeyIndex<'a> {
    by_key: FxMap<&'a str, Vec<usize>>,
    /// The members that are not plain shapes.
    others: Vec<usize>,
    built: bool,
}

impl<'a> ShapeKeyIndex<'a> {
    const FROM_LEN: usize = 16;

    pub(super) fn new(members: &'a [PhpType]) -> Self {
        let mut index = ShapeKeyIndex {
            by_key: FxMap::default(),
            others: Vec::new(),
            built: members.len() >= Self::FROM_LEN,
        };
        if !index.built {
            return index;
        }
        for (at, member) in members.iter().enumerate() {
            match plain_shape_entries(member) {
                Some(entries) => {
                    for key in entries.iter().filter_map(|entry| entry.key.as_deref()) {
                        index.by_key.entry(key).or_default().push(at);
                    }
                }
                None => index.others.push(at),
            }
        }
        index
    }

    /// The positions of the members `member` could nest in, or `None` when
    /// the index cannot narrow them down and every member has to be asked.
    pub(super) fn candidates(&self, member: &PhpType) -> Option<Vec<usize>> {
        if !self.built {
            return None;
        }
        let first = plain_shape_entries(member)?.first()?.key.as_deref()?;
        let mut candidates = self.others.clone();
        candidates.extend(self.by_key.get(first).into_iter().flatten().copied());
        Some(candidates)
    }
}

/// [`shape_exactly_contained_in`] with the arguments the other way round,
/// for the mutual-containment tie-break in [`absorb_subsumed_shapes`].
fn shape_exactly_contained_in_reverse(narrower: &PhpType, wider: &PhpType) -> bool {
    let TypeKind::ArrayShape(entries, order) = narrower.kind() else {
        return false;
    };
    shape_exactly_contained_in(
        entries,
        narrower.is_list_shape(),
        narrower.is_non_empty_shape(),
        *order,
        wider,
    )
}

/// Whether every array an `array{…}` shape with `entries` describes is also
/// one `supertype` describes, the same structural check
/// [`shape_values_contained_in`](super::runtime_join::shape_values_contained_in)
/// makes, but requiring each shared key's value type to match exactly
/// rather than merely fit by subtype containment. See
/// [`absorb_subsumed_shapes`] for why the weaker containment check is wrong
/// for a plain union.
///
/// `is_list` and `non_empty` are the promises the shape makes beyond its
/// entries (`list{…}`, `non-empty-array{…}`).
fn shape_exactly_contained_in(
    entries: &[ShapeEntry],
    is_list: bool,
    non_empty: bool,
    order: KeyOrder,
    supertype: &PhpType,
) -> bool {
    let TypeKind::ArrayShape(wider, _) = supertype.kind() else {
        return false;
    };
    if supertype.is_list_shape() && !is_list || keys_rule_out_nesting(entries, wider) {
        return false;
    }
    if supertype.is_non_empty_shape() && !non_empty && entries.iter().all(|entry| entry.optional) {
        return false;
    }
    let Some(keys) = runtime_shape_key_spellings(entries) else {
        return false;
    };
    let Some(wider_keys) = runtime_shape_key_spellings(wider) else {
        return false;
    };
    let ordered = (!supertype.has_unknown_key_order()).then_some(order == KeyOrder::Listed);
    let value_fits =
        |value: &PhpType, wider: &PhpType| wider.is_mixed() || equivalent_for_dedup(value, wider);
    super::runtime_join::entry_positions(entries, &keys, wider, &wider_keys, ordered).is_some_and(
        |positions| {
            entries
                .iter()
                .zip(positions)
                .all(|(entry, at)| value_fits(&entry.value_type, &wider[at].value_type))
        },
    )
}

/// Absorb scalar refinements into their parent types.
///
/// When a union contains both a refinement and its parent (e.g.
/// `positive-int | int`), the refinement is redundant and removed.
pub(crate) fn absorb_scalar_refinements(types: &mut Vec<PhpType>) {
    let mut keep = vec![true; types.len()];

    // Preserve the first member of mutually equivalent aliases (`int` and
    // `integer`, `float` and `double`) instead of letting each absorb the
    // other. Proper subtypes are still removed regardless of order.
    //
    // An enum case reads as its enum's name, which would make every two
    // cases of one enum look like aliases of each other; a case is never
    // a scalar refinement, so it takes no part.
    for index in 0..types.len() {
        let TypeKind::Named(subtype) = types[index].kind() else {
            continue;
        };
        if types[index].as_enum_case().is_some() || types[index].as_dql_builder().is_some() {
            continue;
        }
        for (candidate, candidate_type) in types.iter().enumerate() {
            if index == candidate
                || candidate_type.as_enum_case().is_some()
                || candidate_type.as_dql_builder().is_some()
            {
                continue;
            }
            let TypeKind::Named(supertype) = candidate_type.kind() else {
                continue;
            };
            if !is_named_subtype(subtype, supertype) {
                continue;
            }

            // `int` (and its refinements) is a subtype of `float` for
            // compatibility checks (PHP silently widens an int to a
            // float), but the two remain distinct scalar domains rather
            // than one refining the other: `int|float` must stay
            // `int|float`, not collapse to `float`, the way a genuine
            // same-domain refinement (`positive-int|int` → `int`) does.
            if normalize_alias(&supertype.to_ascii_lowercase()) == "float"
                && normalize_alias(&subtype.to_ascii_lowercase()) != "float"
            {
                continue;
            }

            let equivalent = is_named_subtype(supertype, subtype);
            if !equivalent || candidate < index {
                keep[index] = false;
                break;
            }
        }
    }

    let has_kept_name = |names: &[&str]| {
        types.iter().enumerate().any(|(index, ty)| {
            keep[index]
                && matches!(ty.kind(), TypeKind::Named(name)
                    if with_keyword_lowercase(name, |lower| names.contains(&lower)))
        })
    };
    let has_int = has_kept_name(&["int", "integer"]);
    let has_float = has_kept_name(&["float", "double", "real"]);
    let has_string = has_kept_name(&["string"]);
    for (index, ty) in types.iter().enumerate() {
        let TypeKind::Literal(value) = ty.kind() else {
            continue;
        };
        keep[index] = !match &**value {
            LiteralValue::Int(_) => has_int,
            LiteralValue::Float(_) => has_float,
            LiteralValue::String(_) => has_string,
        };
    }

    crate::util::retain_by_mask(types, &keep);
}

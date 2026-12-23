//! Choosing between a docblock type and a native type hint.
//!
//!   - [`should_override_type_typed`]: compatibility check so that a docblock
//!     type only overrides a native type hint when the native hint is broad
//!     enough to be refined.
//!   - [`resolve_effective_type_typed`]: pick the best type between docblock
//!     and native hints.

use std::borrow::Cow;

use crate::php_type::{PhpType, TypeKind};

// ─── Type Override Logic ────────────────────────────────────────────────────

/// Decide whether a docblock type should override a native type hint.
///
/// Returns `true` when the docblock type is likely to carry more
/// information than the native hint (e.g. `Collection<int, User>` vs
/// bare `object`), and `false` when overriding would lose precision
/// (e.g. both are scalars).
pub fn should_override_type_typed(docblock_type: &PhpType, native_type: &PhpType) -> bool {
    // If the docblock type is semantically equivalent to the native type
    // (handles `?X` ↔ `X|null` and reordered unions),
    // there is no value in overriding — the docblock doesn't carry any
    // extra information.
    if docblock_type == native_type
        || (docblock_type.equivalent(native_type)
            && class_names_spelled_alike(docblock_type, native_type))
    {
        return false;
    }

    // Unwrap nullable wrappers for further analysis.  `?Foo` → `Foo`,
    // `Foo|null` → `Foo`.  For non-nullable types, use as-is.
    //
    // `non_null_type()` strips nullability from BOTH representations — the
    // `?Foo` (`Nullable`) form and the `Foo|null` (`Union` with a `null`
    // member) form.  Plain `unwrap_nullable()` only handled the former, so a
    // nullable-union native such as `object|null` reached the union branch
    // below with its `null` member still attached.  Since `object` and `null`
    // are both "scalar names", that branch then judged the whole type
    // unrefinable and discarded a generic docblock return like
    // `@psalm-return ?T`, leaving the bare native (`object|null`).
    let doc_owned = docblock_type.non_null_type();
    let doc_inner = doc_owned.as_ref().unwrap_or(docblock_type);
    let native_owned = native_type.non_null_type();
    let native_inner = native_owned.as_ref().unwrap_or(native_type);

    // If the docblock type is a bare, unparameterised primitive scalar
    // (`int`, `string`, `bool`, etc.), there's no value in overriding.
    // We intentionally exclude:
    //  - PHPDoc pseudo-types (`non-empty-string`, `class-string`,
    //    `positive-int`) — these are valid refinements.
    //  - Parameterised types (`array<int>`, `int<0, max>`) — these
    //    carry type information the native hint doesn't have.
    //  - Shapes, callables, slices — these also carry extra info.
    // `true` and `false` are the exception: each is one half of a native
    // `bool`, so `@param true` on `bool $flag` is a refinement like any other.
    if doc_inner.is_bare_primitive_scalar() && !doc_inner.is_true() && !doc_inner.is_false() {
        return false;
    }

    // A type operator the parser could not evaluate — `key-of<TABLE>`,
    // `value-of<TABLE>`, `TABLE[K]` — reads one value out of a table or a
    // template, which no native hint can express: the declaration can only
    // spell the widest type the operator might produce (`int|string` for a
    // table holding both). It refines that hint however it evaluates, so the
    // docblock wins.  A class constant named as a type (`self::STATUS_*` on a
    // native `int`) is a set of values picked out the same way.
    if doc_inner.contains_unevaluated_operator() {
        return true;
    }

    // Produce a lowercased base name for the native type's inner part
    // `array`, `iterable`, `callable`, and `Closure` are broad types
    // that docblocks commonly refine (e.g. `array` → `list<User>`,
    // `iterable` → `Collection<int, Order>`,
    // `callable` → `callable(Task): void`).
    // `is_callable()` covers both `callable` and `Closure` (including `\Closure`).
    if native_inner.is_bare_array() || native_inner.is_iterable() || native_inner.is_callable() {
        return true;
    }

    // If the native type is a union or intersection, check each component.
    // A member is refinable when it is non-scalar (a class the docblock can
    // parameterise) or a broad type (`array`, `iterable`, `callable`,
    // `object`) that a docblock commonly refines. `is_scalar()` counts bare
    // `array` and `object` as scalar, so without the explicit container and
    // object checks a native union like `array|false` would wrongly reject a
    // `array<int, User>|false` docblock (dropping the element type), and
    // `object|string` would reject a `class-string<T>|T` docblock (as with
    // `new ReflectionClass($classString)`, dropping the template binding).
    match native_inner.kind() {
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            if members.iter().any(|m| {
                !m.is_scalar()
                    || m.is_bare_array()
                    || m.is_iterable()
                    || m.is_callable()
                    || m.is_object()
            }) {
                return true;
            }
            // An all-scalar native union can still be refined member by
            // member: `bool|string` → `false|string` is the same `bool` →
            // `false` refinement a lone native `bool` already accepts
            // below, and without it the literal `false` the `!== false`
            // idiom narrows away never reaches the type at all.
            return refines_native_union(doc_inner, members);
        }
        _ => {}
    }

    // If the native type is a narrow scalar (not a broad container
    // handled above), only allow override when the docblock type is a
    // *compatible refinement*.  For example `string` → `class-string<Foo>`
    // is valid, but `string` → `array<int>` is not.
    if native_inner.is_scalar() {
        return is_compatible_refinement_typed(doc_inner, native_inner);
    }

    // If the docblock type carries generic parameters or shape braces,
    // it is refining the class with extra type info — allow it.
    if has_parameterisation(doc_inner) {
        return true;
    }

    // PHPDoc pseudo-types like `class-string`, `non-empty-string`,
    // `positive-int`, `literal-string`, etc. refine their native
    // scalar counterparts.  These contain hyphens which never appear
    // in native PHP types.
    if extract_base_name_lower(doc_inner).contains('-') {
        return true;
    }

    // Native type is a non-scalar class.  Whether a class the docblock
    // names narrows it takes the class hierarchy, so the docblock wins here
    // and loading the declaration checks it (`docblock_narrowing`).
    true
}

/// Whether `a` and `b` name their classes the same way.
///
/// [`PhpType::equivalent`] reads names as resolved, so it ignores a leading
/// `\`, but the parser reconciles a docblock with its native hint before
/// either is qualified: `ReflectionProperty` may name an imported
/// `Adapter\ReflectionProperty` while the hint spells out the global
/// `\ReflectionProperty`. A docblock
/// that spells a name differently can name a different class, so it is not
/// redundant; when it names the same one, keeping it costs nothing.
fn class_names_spelled_alike(a: &PhpType, b: &PhpType) -> bool {
    let mut a_names = a.extract_class_names();
    let mut b_names = b.extract_class_names();
    if a_names.len() != b_names.len() {
        return false;
    }
    let by_folded_case = |x: &String, y: &String| {
        x.bytes()
            .map(|c| c.to_ascii_lowercase())
            .cmp(y.bytes().map(|c| c.to_ascii_lowercase()))
    };
    a_names.sort_unstable_by(by_folded_case);
    b_names.sort_unstable_by(by_folded_case);
    a_names
        .iter()
        .zip(&b_names)
        .all(|(x, y)| x.eq_ignore_ascii_case(y))
}

/// A declaration docblock with the members removed that its native type can
/// never hold, or `None` when no member survives.
///
/// A native `DateTimeImmutable` return is what PHP enforces, so the `false`
/// in a `@return static|false` written for an older runtime cannot come
/// back, and neither can the `TValue[]` in `IteratorAggregate::getIterator()`'s
/// `@return Traversable<TKey, TValue>|TValue[]` on a native `Traversable`,
/// or the `resource` in phpstorm-stubs' `@return resource|Socket|false` on a
/// native `Socket|false`.  PHPStan discards such a docblock outright;
/// keeping the members the native type does allow preserves the generics it
/// carries.  A `null` the native type does not accept goes the same way, as
/// PHPStan also drops it.
///
/// Only members whose kind is known structurally (keywords, arrays,
/// literals) are judged.  A class or template name is kept: whether a
/// native member holds it takes the class hierarchy or the template's
/// bound.
///
/// With `keep_element_arrays`, a `Foo[]` the docblock pairs with a class
/// the native hint names is kept as well: it may say what that class holds
/// (see [`pairs_element_array_with_class`]), which loading the declaration
/// decides.
fn doc_members_native_can_hold<'a>(
    doc: &'a PhpType,
    native: &PhpType,
    keep_element_arrays: bool,
) -> Option<Cow<'a, PhpType>> {
    let native_owned = native.non_null_type();
    let native_inner = native_owned.as_ref().unwrap_or(native);
    if native_inner.is_mixed() {
        return Some(Cow::Borrowed(doc));
    }
    let native_members: &[PhpType] = match native_inner.kind() {
        TypeKind::Union(members) | TypeKind::Intersection(members) => members,
        _ => std::slice::from_ref(native_inner),
    };
    // A native type that does not accept `null` rules the docblock's `null`
    // out as well: `@return static|null` on `: self` is a `static`.
    let drops_null = !native.accepts_null();
    let keep_element_arrays = keep_element_arrays
        && pairs_element_array_with_class(doc)
        && crate::type_engine::type_ops::docblock_narrowing::hint_names_classes(native_inner);
    let can_hold = |m: &PhpType| {
        if m.is_null() {
            return !drops_null;
        }
        !is_never_an_object(m)
            || (keep_element_arrays && matches!(m.kind(), TypeKind::Array(_)))
            || native_members.iter().any(|n| native_member_holds(n, m))
    };
    match doc.kind() {
        TypeKind::Union(members) => {
            let kept: Vec<PhpType> = members.iter().filter(|m| can_hold(m)).cloned().collect();
            if kept.len() == members.len() {
                Some(Cow::Borrowed(doc))
            } else if kept.iter().all(PhpType::is_null) {
                None
            } else {
                Some(Cow::Owned(PhpType::union(kept)))
            }
        }
        TypeKind::Nullable(inner) => match (can_hold(inner), drops_null) {
            (false, _) => None,
            (true, true) => Some(Cow::Owned(PhpType::clone(inner))),
            (true, false) => Some(Cow::Borrowed(doc)),
        },
        _ if !can_hold(doc) => None,
        _ => Some(Cow::Borrowed(doc)),
    }
}

/// [`doc_members_native_can_hold`] without the `Foo[]` a docblock pairs
/// with a class: what is left of a declaration docblock once its class
/// turned out to hold no elements.
pub(crate) fn members_native_can_hold<'a>(
    doc: &'a PhpType,
    native: &PhpType,
) -> Option<Cow<'a, PhpType>> {
    doc_members_native_can_hold(doc, native, false)
}

/// Whether `doc` is a union pairing a `Foo[]` with a class name
/// (`Foo[]|Collection`).
///
/// Before generics this was how a docblock said "a `Collection` of `Foo`",
/// and PHPStan still reads it that way when the class is `Traversable`:
/// the class intersected with `iterable<Foo>`.  Whether it is takes the
/// class hierarchy, so this only says the docblock may mean it.
pub(crate) fn pairs_element_array_with_class(doc: &PhpType) -> bool {
    let TypeKind::Union(members) = doc.kind() else {
        return false;
    };
    members
        .iter()
        .any(|m| matches!(m.kind(), TypeKind::Array(_)))
        && members.iter().any(|m| {
            matches!(m.kind(), TypeKind::Named(_)) && names_a_class(m) && !m.is_self_like()
        })
}

/// Whether the native member `native` can hold some value of the docblock
/// member `doc`, which [`is_never_an_object`] has said is not an object.
///
/// The two overlap when either is a subtype of the other (`false` in
/// `bool`, `bool` over `false`, `int` in `array-key`) or the docblock
/// refines the native member (`list<Foo>` on `iterable`).
fn native_member_holds(native: &PhpType, doc: &PhpType) -> bool {
    !names_a_class(native)
        && (doc.equivalent(native)
            || doc.is_subtype_of(native)
            || native.is_subtype_of(doc)
            || is_compatible_refinement_typed(doc, native))
}

/// Whether `ty` names one class, interface, or enum: a class name, or the
/// `self` / `static` / `parent` keyword standing for one (not `mixed` or
/// `object`).
fn names_a_class(ty: &PhpType) -> bool {
    let name = match ty.kind() {
        TypeKind::Named(name) => name.as_str(),
        TypeKind::Generic(g) => g.name.as_str(),
        _ => return false,
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "self" | "static" | "parent"
    ) || (crate::php_type::is_class_like_name(name) && !name.eq_ignore_ascii_case("mixed"))
}

/// Whether `ty` is a value that can never be an object (`false`, `int`,
/// `list<Foo>`, `'literal'`, `class-string<Foo>`, …).
///
/// Types that can hold an object (`static`, `$this`, `object`, `callable`,
/// `iterable`, `mixed`, a template or class name) do not count, nor do
/// `null`, `void`, and `never`, which the caller treats separately.
fn is_never_an_object(ty: &PhpType) -> bool {
    fn names_a_non_object(name: &str) -> bool {
        crate::php_type::is_scalar_name_pub(name)
            && !matches!(
                name.to_ascii_lowercase().as_str(),
                "self"
                    | "static"
                    | "parent"
                    | "$this"
                    | "object"
                    | "callable"
                    | "iterable"
                    | "void"
                    | "never"
                    | "null"
            )
    }
    match ty.kind() {
        TypeKind::Named(name) => names_a_non_object(name),
        TypeKind::Generic(g) => names_a_non_object(&g.name),
        TypeKind::Array(_)
        | TypeKind::ArrayShape(..)
        | TypeKind::ClassString(_)
        | TypeKind::InterfaceString(_)
        | TypeKind::IntRange(_, _)
        | TypeKind::Literal(_) => true,
        // `array&callable` is an array however the rest narrows it.
        TypeKind::Intersection(members) => members.iter().any(is_never_an_object),
        _ => false,
    }
}

/// Whether a docblock type refines the members of the native union it is
/// written on.
///
/// Every member the docblock names has to line up with a native member it
/// narrows or restates, which is what separates `bool|string` →
/// `false|string` (each member accounted for) from `bool|string` →
/// `array<int>` (a docblock describing something else entirely, where the
/// native hint is the more trustworthy of the two).
fn refines_native_union(doc_type: &PhpType, native_members: &[PhpType]) -> bool {
    let doc_members: &[PhpType] = match doc_type.kind() {
        TypeKind::Union(members) | TypeKind::Intersection(members) => members,
        _ => std::slice::from_ref(doc_type),
    };
    doc_members.iter().all(|doc| {
        native_members
            .iter()
            .any(|native| doc.equivalent(native) || is_compatible_refinement_typed(doc, native))
    })
}

/// Check whether a `PhpType` has generic parameters or shape braces.
fn has_parameterisation(ty: &PhpType) -> bool {
    matches!(
        ty.kind(),
        TypeKind::Generic(_) | TypeKind::ArrayShape(..) | TypeKind::ObjectShape(_)
    )
}

/// Check whether a docblock type is a compatible refinement of a native
/// type.  Both parameters should be stripped of nullable wrappers before
/// calling.
///
/// A refinement is compatible when the docblock's base type narrows the
/// native type without changing its fundamental kind.  For example:
/// - `string` → `class-string<Foo>` (compatible: refines string)
/// - `string` → `non-empty-string` (compatible: refines string)
/// - `int` → `positive-int` (compatible: refines int)
/// - `array` → `list<User>` (compatible: refines array)
/// - `object` → `callable-object` (compatible: refines object)
/// - `string` → `array<int>` (incompatible: completely different type)
/// - `int` → `Collection<User>` (incompatible: completely different type)
///
/// This is the single source of truth for refinement compatibility and
/// is used by both `should_override_type` and the update-docblock
/// contradiction checker.
///
/// Accepts a pre-parsed [`PhpType`] to avoid a parse-stringify-reparse
/// round-trip.  Extracts the outermost type name from the docblock type,
/// stripping generic parameters, shape braces, and callable signatures.
/// Unlike `base_name()` this includes scalar names (`array`, `int`, ...)
/// which are needed for the refinement checks.
pub(crate) fn is_compatible_refinement_typed(doc_type: &PhpType, native_type: &PhpType) -> bool {
    if native_type.is_string_type() {
        return doc_type.is_string_subtype();
    }
    if native_type.is_int() {
        return doc_type.is_int_subtype();
    }
    if native_type.is_float() {
        return doc_type.is_float_subtype();
    }
    if native_type.is_bool() {
        return doc_type.is_bool() || doc_type.is_true() || doc_type.is_false();
    }
    if native_type.is_bare_array() {
        return doc_type.is_array_like() || doc_type.is_iterable();
    }
    if native_type.is_mixed() {
        return true;
    }
    if native_type.is_object() {
        // `is_scalar()` counts `self`, `static` and `$this` as keywords,
        // but each names an object.
        return !doc_type.is_scalar()
            || doc_type.is_self_like()
            || matches!(doc_type.kind(), TypeKind::ObjectShape(_));
    }
    if native_type.is_self_like() {
        // `static` and `$this` are valid refinements of `self` — they
        // carry late-static-binding semantics the native `self` lacks.
        if doc_type.is_self_like() {
            return true;
        }
        return !doc_type.is_scalar();
    }
    if native_type.is_void()
        || native_type.is_never()
        || native_type.is_null()
        || native_type.is_true()
        || native_type.is_false()
    {
        return false;
    }
    if native_type.is_callable() {
        return true;
    }

    if native_type.is_iterable() {
        return true;
    }
    if native_type.is_closure() {
        return true;
    }
    if native_type.is_resource() {
        return doc_type.is_resource();
    }
    false
}

/// Extract the outermost type name from a `PhpType` as a lowercased string.
///
/// Strips generic parameters, shape braces, callable signatures, and
/// nullable wrappers.  Returns the base identifier lowercased (e.g.
/// `Generic("Collection", _)` → `"collection"`, `Named("int")` → `"int"`).
///
/// For complex types without a simple base name (e.g. unions, callables,
/// shapes), returns an empty string.
///
/// Used by `should_override_type_typed` for its hyphen-based pseudo-type
/// heuristic.
fn extract_base_name_lower(ty: &PhpType) -> String {
    ty.base_name()
        .map(|n| n.to_ascii_lowercase())
        .unwrap_or_default()
}

// ─── Effective Type Resolution ──────────────────────────────────────────────

/// [`resolve_effective_type_typed`] for a declaration that introduces its
/// own `@template` parameters, `bounds` being their `of` bounds.
///
/// A template name says nothing a native hint can be compared against, but
/// its bound does: `@template T of int` with `@param T $a` on `int $a` is
/// the same `int` the native hint promises, narrowed to whichever `int` the
/// call passes, so the template wins (PHPStan's `decideType` compares a
/// template's bound the same way).  Anything the bound cannot vouch for is
/// judged as before.
pub fn resolve_effective_type_with_template_bounds(
    native_type: Option<&PhpType>,
    docblock_type: Option<&PhpType>,
    bounds: &crate::atom::AtomMap<PhpType>,
) -> Option<PhpType> {
    if let (Some(native), Some(doc)) = (native_type, docblock_type)
        && !bounds.is_empty()
    {
        let names: Vec<crate::atom::Atom> = bounds.keys().copied().collect();
        // A native hint that rejects `null` rules out the docblock's `null`
        // first, so `@var T|null` on `string` is judged as `T`.
        let without_null = if native.accepts_null() {
            None
        } else {
            doc.non_null_type()
        };
        let doc = without_null.as_ref().unwrap_or(doc);
        if doc.references_any_name(&names) {
            let subs: std::collections::HashMap<String, PhpType> = bounds
                .iter()
                .map(|(name, bound)| (name.to_string(), bound.clone()))
                .collect();
            // A bound may name another template (`TInner of TOuter`), so
            // substitute until no template is left, at most once per
            // template.
            let mut resolved = doc.substitute(&subs);
            for _ in 0..names.len() {
                if !resolved.references_any_name(&names) {
                    break;
                }
                resolved = resolved.substitute(&subs);
            }
            let resolved_owned = if native.accepts_null() {
                None
            } else {
                resolved.non_null_type()
            };
            let resolved = resolved_owned.unwrap_or(resolved);
            let fits = |resolved: &PhpType, native: &PhpType| {
                (resolved.is_subtype_of(native) || resolved.equivalent(native))
                    && !coerced_to_float(resolved, native)
            };
            // A bound the parser could not evaluate (`key-of<Alias>`) is a
            // refinement however it evaluates, as for the docblock itself
            // in `should_override_type_typed`.  The native `null` is judged
            // apart from the rest, since the docblock may leave it to the
            // nullability kept below.
            if resolved.contains_unevaluated_operator()
                || fits(&resolved, native)
                || fits(
                    &resolved.non_null_type().unwrap_or_else(|| resolved.clone()),
                    &native.non_null_type().unwrap_or_else(|| native.clone()),
                )
            {
                // A bound that takes `null` already says when the value is
                // `null`; the native one would add it to every binding.  An
                // operator not yet evaluated (`Data[value-of<T>]`) has not
                // said either way, as in `resolve_effective_type_typed`.
                return Some(
                    if native.accepts_null()
                        && !native.is_mixed()
                        && !resolved.accepts_null()
                        && !doc.contains_type_operator()
                    {
                        doc.clone().or_null()
                    } else {
                        doc.clone()
                    },
                );
            }
        }
    }
    resolve_effective_type_typed(native_type, docblock_type)
}

/// Whether some `int` that `doc` allows only fits `native` as the `float`
/// PHP converts it to, so a `float` declaration never holds it as an `int`.
fn coerced_to_float(doc: &PhpType, native: &PhpType) -> bool {
    let native_members: &[PhpType] = match native.kind() {
        TypeKind::Union(members) => members,
        _ => std::slice::from_ref(native),
    };
    if !native_members.iter().any(PhpType::is_float) {
        return false;
    }
    let others: Vec<PhpType> = native_members
        .iter()
        .filter(|m| !m.is_float())
        .cloned()
        .collect();
    let without_float = PhpType::union(others);
    let doc_members: &[PhpType] = match doc.kind() {
        TypeKind::Union(members) => members,
        _ => std::slice::from_ref(doc),
    };
    doc_members
        .iter()
        .any(|m| m.is_int_subtype() && !m.is_subtype_of(&without_float))
}

/// Pick the best available type between a native type hint and a docblock
/// annotation, returning a parsed [`PhpType`].
///
/// When both are present, the docblock type is used only if
/// [`should_override_type_typed`] approves (i.e. the native hint is broad
/// enough to refine).
///
/// This function does not perform unclosed-bracket recovery; callers with
/// raw docblock strings should use [`super::sanitise_and_parse_docblock_type`]
/// first.
pub fn resolve_effective_type_typed(
    native_type: Option<&PhpType>,
    docblock_type: Option<&PhpType>,
) -> Option<PhpType> {
    let folded = docblock_type.and_then(|doc| collection_read_of(doc, native_type));
    let docblock_type = folded.as_ref().or(docblock_type);
    match (native_type, docblock_type) {
        // Docblock provided, no native hint → use docblock.
        (None, Some(doc)) => Some(doc.clone()),
        // A declared `never` stands whatever the native hint says: the
        // function does not return, so what it would have returned is moot.
        (Some(_), Some(doc)) if doc.is_never() => Some(doc.clone()),
        // Every value the native hint allows is already `mixed`, so a
        // `mixed` docblock says less than the hint does.
        (Some(native), Some(doc)) if doc.is_mixed() => Some(native.clone()),
        // A template bounded by exactly the native type is that type, with
        // the name of the template the value still is.
        (Some(native), Some(doc))
            if doc
                .as_template_param()
                .is_some_and(|(_, bound)| bound.equivalent(native)) =>
        {
            Some(doc.clone())
        }
        // Both present → override only if compatible.
        (Some(native), Some(doc)) => {
            let Some(doc) = doc_members_native_can_hold(doc, native, true) else {
                return Some(native.clone());
            };
            let doc = doc.as_ref();
            let as_array = iterable_read_as_array(doc, native);
            let doc = as_array.as_ref().unwrap_or(doc);
            if should_override_type_typed(doc, native) {
                // Preserve nullability from the native hint. A `?array`
                // native with a non-nullable `@param Foo[]` docblock still
                // accepts null at runtime, so the effective type is
                // `Foo[]|null`. This mirrors PHPStan's `decideType`.
                //
                // `mixed` is excluded: it accepts null but carries no
                // explicit null member, so narrowing it through a docblock
                // is intentional and must not re-add null.
                let doc = with_native_members_doc_omits(doc, native);
                // An operator the parser could not evaluate
                // (`Data[value-of<T>]`) has not said yet whether its result
                // takes the `null`; joining one now would outlive the
                // evaluation that decides it.
                if native.accepts_null() && !native.is_mixed() && !doc.contains_type_operator() {
                    Some(doc.or_null())
                } else {
                    Some(doc)
                }
            } else {
                Some(native.clone())
            }
        }
        // Native only → keep it.
        (Some(native), None) => Some(native.clone()),
        // Neither → nothing.
        (None, None) => None,
    }
}

/// `doc` with its `T[]` members read as the collections the pre-generics
/// spelling describes, or `None` when there is nothing to read that way.
///
/// `string[]|iterable` is an `iterable<string>`: the `T[]` members say what
/// the `iterable` beside them yields ([`fold_element_arrays_into_iterable`]).
/// Under a native `iterable`, a `T[]` says what the iterable yields too, so
/// `@param Bar[]` on `iterable $bars` is an `iterable<Bar>`, which a
/// `Generator` satisfies as well as an array.  PHPStan reads both the same
/// way (`TypeNodeResolver::resolveUnionTypeNode()`, `decideType()`).
///
/// A `T[]` paired with a class (`Bar[]|Collection`) is left for loading the
/// declaration, which knows whether the class is `Traversable` and so
/// whether the arrays say what it holds instead.
fn collection_read_of(doc: &PhpType, native: Option<&PhpType>) -> Option<PhpType> {
    let folded = fold_element_arrays_into_iterable(doc);
    let doc = folded.as_ref().unwrap_or(doc);
    let under_iterable = native.is_some_and(|native| {
        native
            .non_null_type()
            .as_ref()
            .unwrap_or(native)
            .is_iterable()
    });
    if under_iterable && !pairs_element_array_with_class(doc) {
        return element_arrays_as_iterables(doc).or(folded);
    }
    folded
}

/// `doc` with its `T[]` members folded into an `iterable` member of the
/// same union (`Foo[]|Bar[]|iterable` is an `iterable<Foo|Bar>`), or `None`
/// when it has no such pair.  An `iterable<V>` takes the arrays only when
/// each `T` is a `V`, which leaves `string[]|iterable<int>` alone.  A bare
/// `array` takes them the same way: `array|Foo[]` is an `array<Foo>`.
fn fold_element_arrays_into_iterable(doc: &PhpType) -> Option<PhpType> {
    let TypeKind::Union(members) = doc.kind() else {
        return None;
    };
    let elements: Vec<PhpType> = members
        .iter()
        .filter_map(|member| match member.kind() {
            TypeKind::Array(inner) => Some(PhpType::clone(inner)),
            _ => None,
        })
        .collect();
    if elements.is_empty() {
        return None;
    }
    let element = PhpType::union(elements);
    let takes_elements = |member: &PhpType| match member.kind() {
        TypeKind::Named(_) => member.is_iterable() || member.is_bare_array(),
        TypeKind::Generic(g) if g.name.eq_ignore_ascii_case("iterable") => {
            g.args.last().is_none_or(|value| {
                value.is_mixed() || element.is_subtype_of(value) || element.equivalent(value)
            })
        }
        _ => false,
    };
    if !members.iter().any(takes_elements) {
        return None;
    }
    Some(PhpType::union(
        members
            .iter()
            .filter(|member| !matches!(member.kind(), TypeKind::Array(_)))
            .map(|member| {
                if member.is_bare_array() {
                    PhpType::generic("array", vec![element.clone()])
                } else if takes_elements(member) {
                    iterable_of(&element)
                } else {
                    member.clone()
                }
            })
            .collect(),
    ))
}

/// `ty` with each `T[]` alternative widened to the `iterable<T>` it means
/// under a native `iterable`, or `None` when it has none.
pub(crate) fn element_arrays_as_iterables(ty: &PhpType) -> Option<PhpType> {
    match ty.kind() {
        TypeKind::Array(inner) => Some(iterable_of(inner)),
        TypeKind::Nullable(inner) => element_arrays_as_iterables(inner).map(PhpType::nullable),
        TypeKind::Union(members)
            if members
                .iter()
                .any(|member| matches!(member.kind(), TypeKind::Array(_))) =>
        {
            Some(PhpType::union(
                members
                    .iter()
                    .map(|member| match member.kind() {
                        TypeKind::Array(inner) => iterable_of(inner),
                        _ => member.clone(),
                    })
                    .collect(),
            ))
        }
        _ => None,
    }
}

/// `doc` as the array it describes when it is an `iterable<…>` written on a
/// native `array`, or `None` when it is not.
///
/// PHP only lets an array into the declaration, so `@var iterable<int>` on
/// `array $ids` is an `array<int>`.
fn iterable_read_as_array(doc: &PhpType, native: &PhpType) -> Option<PhpType> {
    let native_owned = native.non_null_type();
    if !native_owned.as_ref().unwrap_or(native).is_bare_array() {
        return None;
    }
    let doc_owned = doc.non_null_type();
    let doc_inner = doc_owned.as_ref().unwrap_or(doc);
    let TypeKind::Generic(g) = doc_inner.kind() else {
        return None;
    };
    if !g.name.eq_ignore_ascii_case("iterable") {
        return None;
    }
    let array = PhpType::generic("array", g.args.to_vec());
    Some(if doc_owned.is_some() {
        array.or_null()
    } else {
        array
    })
}

/// `iterable<element>`, spelled `iterable` when the element says nothing.
fn iterable_of(element: &PhpType) -> PhpType {
    if element.is_mixed() {
        PhpType::named(crate::atom::atom("iterable"))
    } else {
        PhpType::generic("iterable", vec![element.clone()])
    }
}

/// Whether no value of `native` is an object: every alternative but `null`
/// is a scalar, an array, or a literal of one.
pub(crate) fn holds_no_object(native: &PhpType) -> bool {
    let alternatives: &[PhpType] = match native.kind() {
        TypeKind::Union(members) => members,
        TypeKind::Nullable(inner) => std::slice::from_ref(inner),
        _ => std::slice::from_ref(native),
    };
    alternatives
        .iter()
        .all(|alternative| alternative.is_null() || is_never_an_object(alternative))
}

/// `doc` joined with each member of a native union that `doc` says nothing
/// about, the way the native nullability is kept.
///
/// `@param array<int, string>` on `array|false` refines the `array` half
/// and leaves `false` standing, since the value can still be `false` at
/// runtime (PHPStan's `decideType` does the same).  Only keyword types are
/// judged, on both sides: whether a class or a template in the docblock
/// covers a native member takes the class hierarchy or the template's
/// bound, neither of which is known here.
fn with_native_members_doc_omits(doc: &PhpType, native: &PhpType) -> PhpType {
    let TypeKind::Union(native_members) = native.kind() else {
        return doc.clone();
    };
    let doc_members: Vec<PhpType> = match doc.kind() {
        TypeKind::Union(members) => members.to_vec(),
        TypeKind::Nullable(inner) => vec![PhpType::clone(inner), PhpType::null()],
        _ => vec![doc.clone()],
    };
    if !doc_members.iter().all(is_plain_value_type) {
        return doc.clone();
    }
    let omitted: Vec<PhpType> = native_members
        .iter()
        .filter(|member| {
            !member.is_null()
                && !names_a_class(member)
                && !doc_members
                    .iter()
                    .any(|d| d.is_subtype_of(member) || describes_arrays_of(d, member))
        })
        .cloned()
        .collect();
    if omitted.is_empty() {
        return doc.clone();
    }
    let mut members = doc_members.to_vec();
    members.extend(omitted);
    PhpType::union(members)
}

/// Whether `doc` says what the arrays of the native `member` hold: an
/// `iterable<object>` documents the arrays a native `array` lets through.
fn describes_arrays_of(doc: &PhpType, member: &PhpType) -> bool {
    member.is_bare_array()
        && match doc.kind() {
            TypeKind::Generic(g) => g.name.eq_ignore_ascii_case("iterable"),
            _ => doc.is_iterable(),
        }
}

/// Whether `ty` is a keyword, array, or literal type whose relation to a
/// native keyword member can be judged structurally: no class, template,
/// or unevaluated type operator (`CONST[T]`, `key-of<…>`, a conditional)
/// whose meaning depends on something only resolution knows.
fn is_plain_value_type(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Named(_) => !names_a_class(ty),
        TypeKind::Generic(g) => !names_a_class(ty) && g.args.iter().all(is_plain_value_type),
        TypeKind::Array(inner) | TypeKind::ListShape(inner) | TypeKind::Nullable(inner) => {
            is_plain_value_type(inner)
        }
        TypeKind::ArrayShape(entries, _) => {
            entries.iter().all(|e| is_plain_value_type(&e.value_type))
        }
        TypeKind::Literal(_) | TypeKind::IntRange(..) => true,
        _ => false,
    }
}

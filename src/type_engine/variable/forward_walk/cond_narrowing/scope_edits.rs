use super::*;

/// Record that a check ruled out everything a variable could hold.
///
/// Inside the path the check guards the variable holds nothing at all,
/// which is `never`, and the path itself cannot run.  Keeping the last
/// type standing instead would describe a value the check just ruled
/// out, and would let that dead path's end state widen the join below
/// it.
pub(crate) fn mark_exhausted(var_name: &str, scope: &mut ScopeState) {
    scope.set(
        var_name,
        vec![ResolvedType::from_type_string(PhpType::never())],
    );
    // An offset that holds nothing leaves nothing for the array it was read
    // from either: `!array_key_exists('inner', $arr['key'])` on a required
    // `inner` rules out every value of `$arr`, not only of `$arr['key']`.
    // An array that may lack the key is not contradicted, so it and
    // whatever it was read from keep what they hold.
    let mut key = var_name;
    while let Some((base, offset)) = condition_facts::split_trailing_bracket(key) {
        if !container_type(base, scope).is_some_and(|ty| requires_offset(&ty, offset)) {
            break;
        }
        if scope.contains(base) {
            scope.set(base, vec![ResolvedType::from_type_string(PhpType::never())]);
        }
        key = base;
    }
    scope.unreachable = true;
}

/// [`mark_exhausted`] for a check that a `null` passes.
///
/// The types an array declares say what its entries hold, not which keys it
/// has, and reading a missing key gives `null`.  So a check that rules out
/// every value an entry could hold (`!$users[$id]` on an
/// `array<string, User>`) is one a missing key still passes, and the entry
/// is `null` there rather than the path being dead.
///
/// Where one of the arrays says nothing about the entry at all
/// (`array{name: ''}|array`), a read answers with what the others say, and
/// ruling that out leaves the entry unknown rather than missing.
///
/// Returns whether the entry was one that may be missing.
pub(crate) fn mark_exhausted_unless_missing(var_name: &str, scope: &mut ScopeState) -> bool {
    let missing = offset_may_be_missing(var_name, scope);
    if missing {
        let left = if entry_may_be_undescribed(var_name, scope) {
            PhpType::mixed()
        } else {
            PhpType::null()
        };
        scope.set(var_name, vec![ResolvedType::from_type_string(left)]);
    } else {
        mark_exhausted(var_name, scope);
    }
    missing
}

/// Whether `key` is an array offset that some array it is read through may
/// lack: nothing has shown the key is there, and the array's type does not
/// require it.
pub(super) fn offset_may_be_missing(key: &str, scope: &ScopeState) -> bool {
    let mut element = key;
    while let Some((base, offset)) = condition_facts::split_trailing_bracket(element) {
        // An element the scope holds that a check or a write proved is
        // there was read from arrays that are there too.
        let element_key = atom(element);
        if scope.locals.contains_key(&element_key)
            && !scope.unproven_offsets.contains_key(&element_key)
        {
            return false;
        }
        if !container_type(base, scope).is_some_and(|ty| requires_offset(&ty, offset)) {
            return true;
        }
        element = base;
    }
    false
}

/// Whether some array the offset `key` is read from may hold the entry
/// without saying anything about what it is, by not listing it or by
/// listing it as `mixed`.
fn entry_may_be_undescribed(key: &str, scope: &ScopeState) -> bool {
    let Some((base, offset)) = condition_facts::split_trailing_bracket(key) else {
        return false;
    };
    let Some(container) = container_type(base, scope) else {
        return false;
    };
    container.union_members().into_iter().any(|member| {
        if let Some(shape) = member.shape_parts() {
            let listed = literal_offset(offset).and_then(|name| shape_entry_at(member, name));
            return match listed {
                Some(entry) => entry.value_type.is_mixed(),
                None => shape.tail.is_some_and(|(_, value)| value.is_mixed()),
            };
        }
        member.is_array_like()
            && member
                .iterable_element_type()
                .is_none_or(|value| value.is_mixed())
    })
}

/// What the array at `key` holds: its own scope entry, or the entry the
/// shape around it declares.
fn container_type(key: &str, scope: &ScopeState) -> Option<PhpType> {
    let types = scope.get(key);
    if !types.is_empty() {
        return Some(ResolvedType::types_joined(types));
    }
    let (base, offset) = condition_facts::split_trailing_bracket(key)?;
    let name = literal_offset(offset)?;
    let entries: Vec<PhpType> = container_type(base, scope)?
        .union_members()
        .into_iter()
        .map(|shape| shape_entry_at(shape, name).map(|entry| entry.value_type.clone()))
        .collect::<Option<_>>()?;
    Some(PhpType::union(entries))
}

/// Whether every array `ty` describes has the key a subject key spells as
/// `offset`.
fn requires_offset(ty: &PhpType, offset: &str) -> bool {
    literal_offset(offset).is_some_and(|name| {
        ty.union_members()
            .into_iter()
            .all(|shape| shape_entry_at(shape, name).is_some_and(|entry| !entry.optional))
    })
}

/// The key a subject key's bracket segment names, when it is written out
/// rather than read from an expression.
fn literal_offset(offset: &str) -> Option<&str> {
    offset.strip_prefix('"')?.strip_suffix('"')
}

/// Rewrite every type a variable could hold with `refine`, dropping the
/// members it rules out, and write the result back.
///
/// A template-typed entry is refined by what its template stands for, and
/// stays that template around what is left (see
/// [`PhpType::narrowed_template`]): `refine` sees the bound, since the
/// marker reads as the bound everywhere and rebuilding through it drops the
/// template.
///
/// Returns whether anything survived. A variable with no recorded type is
/// left alone and reports `true`: nothing was ruled out, there was just
/// nothing to rule out. A variable `refine` emptied is
/// [exhausted](mark_exhausted), unless it is an array entry that may be
/// missing and `refine` keeps the `null` such an entry reads as, or one
/// that not every array it is read from describes.
///
/// `refine` narrows what PHP guarantees about the variable as well. One that
/// drops `null` or `false` and empties a type only a docblock declares found
/// the docblock wrong (`if ($child)` on a `@return null`), so the variable
/// is what PHP allows there.
pub(super) fn refine_in_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    mut refine: impl FnMut(ResolvedType) -> Option<ResolvedType>,
) -> bool {
    let types = scope.get(var_name).to_vec();
    if types.is_empty() {
        return true;
    }

    let mut refine_all = |types: Vec<ResolvedType>| -> Vec<ResolvedType> {
        types
            .into_iter()
            .filter_map(|mut rt| {
                let Some((name, bound)) = rt.type_string.as_template_param() else {
                    return refine(rt);
                };
                rt.type_string = bound.clone();
                let mut left = refine(rt)?;
                left.type_string = PhpType::narrowed_template(name, left.type_string);
                Some(left)
            })
            .collect()
    };
    let refined = refine_all(types);
    let native = narrow_native_bound(var_name, scope, ctx, |native| {
        *native = refine_all(std::mem::take(native));
    });
    if refined.is_empty() {
        if let Some(native) = native {
            let mut drops =
                |value: PhpType| refine(ResolvedType::from_type_string(value)).is_none();
            if drops(PhpType::null()) || drops(PhpType::false_()) {
                contradict_docblock(var_name, native, scope, ctx);
                if drops(PhpType::null()) {
                    scope.prove_offset(var_name);
                }
                return true;
            }
        }
        if refine(ResolvedType::from_type_string(PhpType::null())).is_some()
            || entry_may_be_undescribed(var_name, scope)
        {
            return mark_exhausted_unless_missing(var_name, scope);
        }
        mark_exhausted(var_name, scope);
        return false;
    }
    scope.set_narrowed(var_name, refined);
    if !scope.unproven_offsets.is_empty()
        && refine(ResolvedType::from_type_string(PhpType::null())).is_none()
    {
        scope.prove_offset(var_name);
    }
    true
}

/// Give `var_name` the types `native`, what PHP allows of a value a check
/// found its docblock wrong about.
///
/// Where PHP allows anything, the check says the docblock is wrong without
/// saying what the value is, so the entry leaves the type of a path that
/// does know it alone at a join: `if ($x === null) { $x = new Foo(); }` on a
/// `@return null` leaves a `Foo`.
pub(crate) fn contradict_docblock(
    var_name: &str,
    native: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let undescribed = describes_nothing(&native);
    scope.set(var_name, native);
    correct_entry_in_shapes(var_name, scope, ctx);
    if undescribed {
        scope.mark_unresolved(var_name);
        let mut key = var_name;
        while let Some((base, offset)) = condition_facts::split_trailing_bracket(key)
            && literal_offset(offset).is_some()
        {
            scope.mark_unresolved(base);
            key = base;
        }
    }
}

/// Replace everything a variable could hold with `value`, provided one of
/// the types it holds could have been that value.
///
/// A template whose bound admits the value is that template still, known
/// to be the value: a `T of int|null` found `null` is a `T of null`.
///
/// A union with nothing `admits` matches says the opposite of what the
/// condition proved, so it is left as it was.
pub(super) fn narrow_to_in_scope(
    var_name: &str,
    scope: &mut ScopeState,
    value: PhpType,
    admits: impl Fn(&PhpType) -> bool,
) {
    let mut narrowed: Vec<PhpType> = Vec::new();
    for rt in scope.get(var_name) {
        if !admits(&rt.type_string) {
            continue;
        }
        let ty = match rt.type_string.as_template_param() {
            Some((name, _)) => PhpType::narrowed_template(name, value.clone()),
            None => value.clone(),
        };
        if !narrowed.contains(&ty) {
            narrowed.push(ty);
        }
    }
    if !narrowed.is_empty() {
        scope.set(
            var_name,
            vec![ResolvedType::from_type_string(PhpType::union(narrowed))],
        );
        pin_native_bound(var_name, scope, &value);
    }
}

/// Whether a type has `false` among the values it could hold.
fn holds_false(ty: &PhpType) -> bool {
    let is_false = |t: &PhpType| matches!(t.kind(), TypeKind::Named(n) if n == "false");
    match ty.kind() {
        TypeKind::Union(members) => members.iter().any(is_false),
        _ => is_false(ty),
    }
}

/// Refine a variable's type to its non-empty counterpart.
///
/// `string` becomes `non-empty-string`, `array<K, V>` becomes
/// `non-empty-array<K, V>`, `list<T>` becomes `non-empty-list<T>`, and the
/// empty literal itself (`''`, `array{}`) drops out of a union. Members
/// outside the compared domain are left alone: `$x !== ''` on a
/// `string|array` says nothing about the array half.
pub(crate) fn refine_non_empty_in_scope(
    var_name: &str,
    empty: EmptyValue,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if scope.get(var_name).is_empty() {
        subtract_from_mixed_in_scope(var_name, &empty.value(), scope);
        return;
    }
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        rt.type_string = refine_non_empty_type(&rt.type_string, empty)?;
        Some(rt)
    });
}

/// Refine a variable's type to its empty counterpart.
///
/// The mirror of [`refine_non_empty_in_scope`]: `array<K, V>` becomes
/// `array{}` and `string` becomes `''`, while a member that promises at
/// least one entry (`non-empty-array`, a shape with a required key) drops
/// out of a union because no empty value could have been it. Members
/// outside the compared domain are left alone, exactly as the non-empty
/// side leaves them: `count($x) === 0` on a `Countable|array` says nothing
/// about the object half.
pub(crate) fn refine_empty_in_scope(
    var_name: &str,
    empty: EmptyValue,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        rt.type_string = refine_empty_type(&rt.type_string, empty)?;
        Some(rt)
    });
}

/// Narrow a variable in scope to `null` only.
///
/// Used when a condition like `$x === null` is true: the variable must
/// be null.  Replaces the variable's type with `null` if it currently
/// contains a nullable type, or sets it to `null` if the variable has
/// any type at all.
pub(crate) fn narrow_to_null_in_scope(var_name: &str, scope: &mut ScopeState) {
    // A `null` among the values the variable could hold is what makes
    // replacing them all with `null` sound.  A union that has none says
    // the opposite — `bool|string` came out of a falsy branch as `null`
    // while `non_null_type()` stood in for this check, because a union
    // with nothing to strip still has a non-null part.  A local that is
    // certainly assigned such a value has nothing left at all, and the
    // check rules the path out, as `$x === 0` does for an `$x` that is `1`.
    if is_assigned_non_null_local(var_name, scope) {
        mark_exhausted(var_name, scope);
        return;
    }
    narrow_to_in_scope(var_name, scope, PhpType::null(), PhpType::accepts_null);
}

/// Whether `var_name` is a plain local variable every path into this point
/// assigned, with none of the types it holds admitting `null`.
///
/// Only such a variable is known not to read as `null`: one some path left
/// unassigned reads as `null` there, a superglobal may not be set at all
/// (`$_SESSION` before a session starts), and a property or an offset may
/// be missing or uninitialized whatever its declared type says.
fn is_assigned_non_null_local(var_name: &str, scope: &ScopeState) -> bool {
    let is_plain = var_name.strip_prefix('$').is_some_and(|name| {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80)
    });
    if !is_plain
        || var_name == "$this"
        || crate::diagnostics::helpers::SUPERGLOBALS.contains(&var_name)
        || scope
            .locals
            .maybe_undefined()
            .contains_key(&crate::atom::atom(var_name))
    {
        return false;
    }
    let types = scope.get(var_name);
    !types.is_empty() && !types.iter().any(|rt| rt.type_string.accepts_null())
}

/// What a failed `isset()` on `var_name` leaves, and what the right side of
/// a `??` on it sees.
///
/// A property or an element the scope already holds a value for that
/// cannot be `null` was proven there by a check or a write (an element's
/// key is only held where something showed it is there, as the array
/// writes read it too), so `isset()` cannot fail and the path is dead.
/// Otherwise the subject is narrowed as [`narrow_unset_to_null_in_scope`]
/// says.
pub(crate) fn narrow_isset_failed(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if condition_facts::is_member_path_key(var_name) {
        let held = scope.get(var_name);
        if !held.is_empty() && held.iter().all(|rt| certainly_not_null(&rt.type_string)) {
            mark_exhausted(var_name, scope);
            return;
        }
    }
    seed_synthetic_key_if_needed(var_name, scope, ctx);
    narrow_unset_to_null_in_scope(var_name, scope);
}

/// Narrow a subject `isset()` rejected to what reading it yields.
///
/// A variable or property `isset()` rejects held `null`, so one whose type
/// has no `null` in it is left alone, as [`narrow_to_null_in_scope`] does.
/// An array element is different: a failed `isset()` is also how a missing
/// key shows, and reading a missing key yields `null` whatever the array's
/// value type.  Leaving the element its value type would let the run where
/// the key is missing widen back whatever a check alongside the `isset()`
/// ruled out: `isset($a[$k]) && !is_array($a[$k])` failing leaves an array
/// or nothing at all.
fn narrow_unset_to_null_in_scope(var_name: &str, scope: &mut ScopeState) {
    if let Some((base, key)) = split_array_access_key(var_name) {
        drop_shapes_settled_by_isset(base, key, false, scope);
        // Every shape needed the key set: nothing reads it here.
        if scope.unreachable {
            mark_exhausted(var_name, scope);
            return;
        }
        drop_shape_key_isset_rejected(base, key, scope);
    }
    if condition_facts::split_trailing_bracket(var_name).is_some()
        && !scope.get(var_name).is_empty()
    {
        scope.set(
            var_name,
            vec![ResolvedType::from_type_string(PhpType::null())],
        );
        pin_native_bound(var_name, scope, &PhpType::null());
        return;
    }
    narrow_to_null_in_scope(var_name, scope);
}

/// Narrow a variable in scope to `false` only.
///
/// Mirrors [`narrow_to_null_in_scope`] but for `false`: used when a
/// condition like `$x !== false` is known to be false, so the variable
/// must be `false`.
pub(crate) fn narrow_to_false_in_scope(var_name: &str, scope: &mut ScopeState) {
    narrow_to_in_scope(var_name, scope, PhpType::false_(), holds_false);
}

/// Keep only what a variable could hold and still be falsy.
///
/// The mirror of [`strip_falsy_from_scope`], which is what the branch a
/// truthy test *enters* applies. Both go through the same rule
/// ([`PhpType::falsy_type`] / [`PhpType::truthy_type`]), so the two halves
/// of one `if` agree about what the condition split.
///
/// A `bool` is the member that matters: keeping it whole on the path that
/// skipped the branch makes the two paths look like they could hold the
/// same value, so a join has nothing to key what the branch filled
/// against and re-testing the flag below recovers nothing:
///
/// ```php
/// $a = null;
/// if ($isI) { $a = makeA(); }
/// if ($isI) { $a->go(); }   // needs the skipped path to say `false`
/// ```
///
/// A variable nothing falsy could have been is exhausted: the branch is
/// dead.
pub(crate) fn narrow_to_falsy_in_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // An untyped subject could have held anything, so what fails is any
    // falsy value, the mirror of [`strip_falsy_from_scope`].
    if scope.get(var_name).is_empty() {
        if is_untyped_subject(var_name, scope)
            && let Some(falsy) = PhpType::mixed().falsy_type()
        {
            scope.set(var_name, vec![ResolvedType::from_type_string(falsy)]);
        }
        return;
    }
    narrow_to_falsy_part_in_scope(var_name, scope, ctx, |ty| {
        condition_facts::falsy_part(ty, ctx.file.class_loader)
    });
}

/// Whether `var_name` is a subject the scope tracks without knowing its
/// type: an untyped parameter, or a member path the seeding could not
/// resolve.  A call key that carries arguments is seeded from its own
/// expression elsewhere, so its absence means nothing.
fn is_untyped_subject(var_name: &str, scope: &ScopeState) -> bool {
    scope.contains(var_name)
        || (condition_facts::is_member_path_key(var_name)
            && !condition_facts::is_call_key_with_arguments(var_name))
}

/// Rule `removed` out of a subject that could hold anything: an untyped one
/// becomes `mixed~removed`, and so does each `mixed` entry it has. Entries
/// of any other type are left for the caller's own narrowing.
///
/// Returns whether the subject was untyped, which leaves the caller nothing
/// else to narrow.
pub(crate) fn subtract_from_mixed_in_scope(
    var_name: &str,
    removed: &PhpType,
    scope: &mut ScopeState,
) -> bool {
    if scope.get(var_name).is_empty() {
        if !is_untyped_subject(var_name, scope) {
            return false;
        }
        scope.set(
            var_name,
            vec![ResolvedType::from_type_string(PhpType::subtracted(
                PhpType::mixed(),
                removed,
            ))],
        );
        return true;
    }
    if scope
        .get(var_name)
        .iter()
        .any(|rt| rt.type_string.is_mixed())
    {
        let types: Vec<ResolvedType> = scope
            .get(var_name)
            .iter()
            .map(|rt| match rt.type_string.mixed_without(removed) {
                Some(left) => ResolvedType::from_type_string(left),
                None => rt.clone(),
            })
            .collect();
        scope.set_narrowed(var_name, types);
    }
    false
}

/// Keep only what a variable could hold and still compare `== null`.
///
/// PHP compares `null` against a string as `''`, so `'0'` is the one falsy
/// value that is not loosely equal to `null`; everything else falsy is.
pub(crate) fn narrow_to_loosely_null_in_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    narrow_to_falsy_part_in_scope(var_name, scope, ctx, |ty| {
        loosely_null_part(ty, ctx.file.class_loader)
    });
}

/// Keep only what a variable could hold and still compare `!= null`.
///
/// PHP holds `null` equal to `false`, `0`, `0.0`, `''` and `[]` as well as
/// to itself, so all of them go; `'0'` stays, since `null` compares with a
/// string as `''`.
pub(crate) fn strip_loosely_null_from_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let null_like = loosely_null_part(&PhpType::mixed(), ctx.file.class_loader);
    if let Some(null_like) = &null_like
        && subtract_from_mixed_in_scope(var_name, null_like, scope)
    {
        return;
    }
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        if let Some(left) = null_like
            .as_ref()
            .and_then(|null_like| rt.type_string.mixed_without(null_like))
        {
            rt.type_string = left;
            return Some(rt);
        }
        let kept = loosely_non_null_type(&rt.type_string)?;
        if kept.unwrap_nullable().class_name() != rt.type_string.unwrap_nullable().class_name() {
            rt.class_info = None;
        }
        rt.type_string = kept;
        Some(rt)
    });
}

/// [`strip_loosely_null_from_scope`] for a subject that may be an array
/// element, which the entry in its array's shape is told about as well.
pub(crate) fn strip_loosely_null_from_subject(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    seed_synthetic_key_if_needed(var_name, scope, ctx);
    strip_loosely_null_from_scope(var_name, scope, ctx);
    write_offset_into_enclosing_shapes(var_name, scope, ctx);
}

fn narrow_to_falsy_part_in_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    falsy_part: impl Fn(&PhpType) -> Option<PhpType>,
) {
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        let falsy = falsy_part(&rt.type_string)?;
        // An object is truthy, so a falsy `?Customer` is a `null` that
        // no longer names a class.  Leaving the resolved class beside
        // it makes the entry read as a `Customer` to everything that
        // consults the class rather than the type, and a join with the
        // branch's own `Customer` then collapses the pair to whichever
        // type string came last.
        let dropped_class =
            falsy.unwrap_nullable().class_name() != rt.type_string.unwrap_nullable().class_name();
        if dropped_class {
            rt.class_info = None;
        }
        rt.type_string = falsy;
        Some(rt)
    });
}

pub(crate) fn strip_null_from_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Everything being `null` exhausts the variable, which keeps the dead
    // path's end state out of the join instead of letting the impossible
    // `null` receiver there erase what the live paths knew. That is what
    // a first-iteration `if ($acc === null)` seed/merge accumulator
    // depends on.
    if subtract_from_mixed_in_scope(var_name, &PhpType::null(), scope) {
        return;
    }
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        if let Some(left) = rt.type_string.mixed_without(&PhpType::null()) {
            rt.type_string = left;
            return Some(rt);
        }
        match rt.type_string.non_null_type() {
            Some(non_null) => {
                rt.type_string = non_null;
                Some(rt)
            }
            None if rt.type_string == PhpType::null() => None,
            None => Some(rt),
        }
    });
}

/// Strip both `null` and `false` from a variable's type in the scope.
///
/// Used after falsy guard clauses (`if (!$var) { throw; }`) where the
/// variable is known to be truthy (non-null and non-false) after the guard.
pub(crate) fn strip_falsy_from_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // A subject with no known type could have held anything, so what
    // passes is any truthy value.
    if scope.get(var_name).is_empty() {
        if is_untyped_subject(var_name, scope) {
            scope.set(
                var_name,
                vec![ResolvedType::from_type_string(PhpType::non_empty_mixed())],
            );
        }
        return;
    }
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        rt.type_string = truthy_part(&rt.type_string)?;
        Some(rt)
    });
}

/// The part of `ty` that is truthy: [`PhpType::truthy_type`], with `0`
/// ruled out of an integer as well, so a truthy `int` is
/// `int<min, -1>|int<1, max>` and a truthy `int<0, max>` is `int<1, max>`.
pub(crate) fn truthy_part(ty: &PhpType) -> Option<PhpType> {
    truthy_without_zero(ty, |m| m.is_int_subtype() && m.as_literal().is_none())
}

/// [`PhpType::truthy_type`] with `0` ruled out of the integer ranges only,
/// so `int<0, 1>` becomes `1` while a bare `int` stays `int`.
pub(crate) fn truthy_part_of_ranges(ty: &PhpType) -> Option<PhpType> {
    truthy_without_zero(ty, |m| matches!(m.kind(), TypeKind::IntRange(..)))
}

fn truthy_without_zero(ty: &PhpType, drops_zero: impl Fn(&PhpType) -> bool) -> Option<PhpType> {
    let truthy = ty.truthy_type()?;
    if !truthy.union_members().iter().any(|m| drops_zero(m)) {
        return Some(truthy);
    }
    let zero = PhpType::literal_int("0");
    let kept: Vec<PhpType> = truthy
        .union_members()
        .into_iter()
        .filter_map(|m| {
            if drops_zero(m) {
                strip_literal_from_type(m, &zero)
            } else {
                Some(m.clone())
            }
        })
        .collect();
    match kept.len() {
        0 => None,
        1 => kept.into_iter().next(),
        _ => Some(PhpType::union(kept)),
    }
}

/// Strip `false` (but not `null`) from a variable's type in the scope.
///
/// Used after a strict-equality guard clause (`if ($var === false) {
/// throw; }`) where only `false` was ruled out — unlike
/// [`strip_falsy_from_scope`], which also strips `null` for the broader
/// `!$var`/`empty($var)` idiom that guards against both.
pub(crate) fn strip_false_from_scope(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let is_false = |t: &PhpType| matches!(t.kind(), TypeKind::Named(n) if n == "false");
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        if let Some(left) = rt.type_string.mixed_without(&PhpType::false_()) {
            rt.type_string = left;
            return Some(rt);
        }
        let ty = &rt.type_string;
        if is_false(ty) {
            return None;
        }
        if let TypeKind::Union(members) = ty.kind() {
            let non_false: Vec<PhpType> =
                members.iter().filter(|m| !is_false(m)).cloned().collect();
            if non_false.is_empty() {
                return None;
            }
            rt.type_string = PhpType::union(non_false);
        }
        Some(rt)
    });
}

/// Split a single-level array access key like `$a["test"]` into base
/// variable and key name.  Returns `None` for non-array-access keys and
/// for multi-level access (`$a["x"]["y"]`), which this single-key
/// narrowing cannot represent and would otherwise mis-split.
pub(crate) fn split_array_access_key(key: &str) -> Option<(&str, &str)> {
    let bracket_pos = key.find("[\"")?;
    let base = &key[..bracket_pos];
    // The base must be a plain expression with no earlier array access.
    if base.contains('[') {
        return None;
    }
    let key_name = key[bracket_pos + 2..].strip_suffix("\"]")?;
    // A nested access leaves bracket characters inside the extracted key
    // (e.g. `x"]["y`); reject it rather than narrowing a bogus key.
    if key_name.contains('[') || key_name.contains(']') {
        return None;
    }
    Some((base, key_name))
}

/// Remove `null` from an array element a check proved non-null.
///
/// A constant shape records each element's type inline, so the refinement
/// belongs on the base variable, where it survives scope merges.  A generic
/// `array<K, V|null>` has no per-key slot to refine — narrowing its value
/// type would wrongly claim every other key is non-null too — so the proof
/// is recorded on the synthetic `$a["k"]` scope key that offset reads
/// consult.
pub(super) fn strip_null_from_array_element(
    access_key: &str,
    base_var: &str,
    key_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // A property holding the array has no entry until something reads
    // it, and the refinement has to land on one or it is lost.
    seed_synthetic_key_if_needed(base_var, scope, ctx);
    strip_null_from_array_shape_key(base_var, key_name, scope);
    seed_synthetic_key_if_needed(access_key, scope, ctx);
    strip_null_from_scope(access_key, scope, ctx);
}

/// Strip `null` from whatever a condition proved non-null, whether that
/// is a plain subject or one element of an array.
pub(crate) fn strip_null_from_subject(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    match split_array_access_key(var_name) {
        Some((base, key)) => strip_null_from_array_element(var_name, base, key, scope, ctx),
        None => {
            seed_synthetic_key_if_needed(var_name, scope, ctx);
            strip_null_from_scope(var_name, scope, ctx);
        }
    }
    mark_accessed_array_non_empty(var_name, scope, ctx);
    write_offset_into_enclosing_shapes(var_name, scope, ctx);
}

/// Mark every array an offset read `var_name` (`$a[$k]`, `$a[$i][$j]`) goes
/// through as non-empty, once a check proved the offset holds a value:
/// `isset($a[$i][$j])` proves `$a` holds an entry at `$i`, and that the
/// entry is not `null` but an array holding one at `$j`.
fn mark_accessed_array_non_empty(var_name: &str, scope: &mut ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let Some(bracket) = var_name.find('[') else {
        return;
    };
    let root = &var_name[..bracket];
    let mut levels: Vec<&str> = Vec::new();
    let mut current = var_name;
    while let Some((level, _)) = condition_facts::split_trailing_bracket(current)
        && level.len() > root.len()
    {
        levels.push(level);
        current = level;
    }
    // An offset of `null` reads `null`, so the root is not `null` either.
    seed_synthetic_key_if_needed(root, scope, ctx);
    strip_null_from_scope(root, scope, ctx);
    mark_array_non_empty(root, scope);
    for level in levels.into_iter().rev() {
        seed_synthetic_key_if_needed(level, scope, ctx);
        strip_null_from_scope(level, scope, ctx);
        mark_array_non_empty(level, scope);
    }
}

/// Mark the array `base` holds as non-empty.
///
/// Only an array spelled by its key and value types takes the promise; a
/// shape tracks its keys one by one, which the key checks narrow instead.
fn mark_array_non_empty(base: &str, scope: &mut ScopeState) {
    use crate::php_type::TypeKind;
    let is_generic_array = |ty: &crate::php_type::PhpType| match ty.raw_kind() {
        TypeKind::Array(_) => true,
        TypeKind::Generic(generic) => matches!(
            generic.name.as_str(),
            "array" | "list" | "non-empty-array" | "non-empty-list"
        ),
        _ => false,
    };
    let types = scope.get(base);
    if !types.iter().any(|rt| {
        rt.type_string
            .union_members()
            .into_iter()
            .any(|member| is_generic_array(member) && !member.is_provably_non_empty())
    }) {
        return;
    }
    let narrowed: Vec<ResolvedType> = types
        .iter()
        .map(|rt| {
            let mut rt = rt.clone();
            rt.type_string = crate::php_type::PhpType::union(
                rt.type_string
                    .union_members()
                    .into_iter()
                    .map(|member| {
                        if is_generic_array(member) {
                            member.non_empty_array_form()
                        } else {
                            member.clone()
                        }
                    })
                    .collect(),
            )
            .with_benevolence_of(&rt.type_string);
            rt
        })
        .collect();
    scope.set(base, narrowed);
}

/// Like [`strip_null_from_subject`], but an array element is narrowed on
/// the base variable's shape only.
///
/// This is what a guard clause leaves behind: the synthetic `$a["k"]`
/// entry belongs to the branch that was taken, while the shape refinement
/// is what the code past the guard reads.
pub(super) fn strip_null_from_subject_shape(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    match split_array_access_key(var_name) {
        Some((base, key)) => {
            seed_synthetic_key_if_needed(base, scope, ctx);
            strip_null_from_array_shape_key(base, key, scope);
        }
        None => {
            seed_synthetic_key_if_needed(var_name, scope, ctx);
            strip_null_from_scope(var_name, scope, ctx);
        }
    }
}

/// Strip `null` from a specific array shape key on a variable.
///
/// Given variable `$a` typed as `array{test: ?int}` and key `"test"`,
/// rewrites the variable's type to `array{test: int}`.  This modifies
/// the base variable's type directly so the narrowed shape survives
/// scope merges (unlike synthetic scope entries which are stripped).
pub(crate) fn strip_null_from_array_shape_key(
    base_var: &str,
    key_name: &str,
    scope: &mut ScopeState,
) {
    drop_shapes_settled_by_isset(base_var, key_name, true, scope);
    // An array that does not list its keys holds this one from here on, the
    // way an `array_key_exists()` check records it, so a branch that wrote
    // the key joins with this one without forgetting every path has it.
    mark_key_present_on_open_arrays(base_var, key_name, scope);
    let types = scope.get(base_var).to_vec();
    if types.is_empty() {
        return;
    }
    let narrowed: Vec<ResolvedType> = types
        .into_iter()
        .map(|mut rt| {
            rt.type_string = strip_null_from_shape_key(&rt.type_string, key_name);
            rt
        })
        .collect();
    scope.set(base_var, narrowed);
}

/// Recursively strip `null` from a specific key in an array shape type.
pub(crate) fn strip_null_from_shape_key(
    ty: &crate::php_type::PhpType,
    key: &str,
) -> crate::php_type::PhpType {
    use crate::php_type::{PhpType, ShapeEntry, TypeKind};
    // `kind()` reads an unsealed shape as the array it widens to, which
    // lists no entries to narrow.
    if let Some(unsealed) = ty.as_unsealed_shape() {
        return PhpType::unsealed_shape(
            strip_null_from_shape_key(&unsealed.shape, key),
            unsealed.key.clone(),
            unsealed.value.clone(),
        );
    }
    match ty.kind() {
        TypeKind::ArrayShape(entries, _) => {
            let new_entries: Vec<ShapeEntry> = entries
                .iter()
                .map(|e| {
                    if e.key.as_deref() == Some(key) {
                        let non_null = e
                            .value_type
                            .non_null_type()
                            .or_else(|| e.value_type.mixed_without(&PhpType::null()))
                            .unwrap_or_else(|| e.value_type.clone());
                        ShapeEntry {
                            key: e.key.clone(),
                            value_type: non_null,
                            optional: false, // known to be present (was checked)
                        }
                    } else {
                        e.clone()
                    }
                })
                .collect();
            if ty.is_list_shape() {
                PhpType::list_shape(new_entries)
            } else {
                PhpType::array_shape(new_entries)
            }
        }
        TypeKind::Nullable(inner) => {
            // `?array{test: ?int}` → `?array{test: int}`
            PhpType::nullable(strip_null_from_shape_key(inner, key))
        }
        TypeKind::Union(members) => {
            // The key is set, so the members that never have that offset
            // set drop out: a string's offsets are integers, and `isset()`
            // on an offset of a scalar of any other kind is always false.
            // A union with nothing left contradicts the check; it stays
            // whole rather than becoming `never`.
            let string_may_hold = crate::php_type::may_be_set_string_offset(key);
            let can_hold_key = |m: &PhpType| {
                !(m.is_null()
                    || m.is_bool()
                    || m.is_true()
                    || m.is_false()
                    || m.is_int_subtype()
                    || m.is_float_subtype()
                    || (!string_may_hold && m.is_string_subtype()))
            };
            let keep_all = !members.iter().any(can_hold_key);
            let new_members: Vec<PhpType> = members
                .iter()
                .filter(|m| keep_all || can_hold_key(m))
                .map(|m| strip_null_from_shape_key(m, key))
                .collect();
            PhpType::union(new_members).with_benevolence_of(ty)
        }
        other => other.clone().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::split_array_access_key;

    #[test]
    fn splits_single_level_string_key() {
        assert_eq!(split_array_access_key("$a[\"test\"]"), Some(("$a", "test")));
    }

    #[test]
    fn rejects_non_array_access() {
        assert_eq!(split_array_access_key("$a"), None);
    }

    #[test]
    fn rejects_nested_array_access() {
        // `$a["x"]["y"]` must not be mis-split into base `$a` and key
        // `x"]["y`; single-key narrowing cannot represent it.
        assert_eq!(split_array_access_key("$a[\"x\"][\"y\"]"), None);
    }

    #[test]
    fn rejects_base_with_earlier_access() {
        assert_eq!(split_array_access_key("$a[0][\"y\"]"), None);
    }
}

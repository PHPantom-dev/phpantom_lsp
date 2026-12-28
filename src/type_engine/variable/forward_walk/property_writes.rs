//! Property writes: what a property path holds once a value is assigned,
//! destructured, or iterated into it.
//!
//! PHP converts the value to the property's native type, a hook or `__set`
//! makes the write opaque, and a write through one name of an object shows
//! through every other name that holds it.

use super::*;

use std::sync::Arc;

use crate::atom::{atom, bytes_to_str};
use crate::class_lookup::Fqn;
use crate::inheritance::AccessedMember;
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::type_ops::condition_facts;
use crate::types::{ClassInfo, ResolvedType};

use super::assignment::adopt_declared_type_args;

/// Record a property assignment, `$var->prop = expr` (also through `?->`,
/// and a static property), once its value has been walked.  `expr_types`
/// holds what the walk recorded for sub-expressions that wrote.
pub(crate) fn process_property_assignment(
    assignment: &Assignment<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    expr_types: Option<&ExprTypes>,
) {
    if property_write_dispatches_to_magic_set(assignment.lhs, scope, ctx) {
        record_property_write(assignment.lhs, Vec::new(), scope, ctx);
        return;
    }
    let mut rhs_types = resolve_rhs_with_types(assignment.rhs, scope, ctx, expr_types);
    adopt_declared_type_args(assignment.lhs, assignment.rhs, &mut rhs_types, scope, ctx);
    let native_bound = native_bound_of_value(assignment.rhs, &rhs_types, scope, ctx);
    record_property_write(assignment.lhs, rhs_types, scope, ctx);
    // The property's own native type is checked on the write, so it bounds
    // the value however little is known of what was written.
    if let Some(native) = native_bound
        && let Some(key) = condition_facts::expr_to_subject_key(assignment.lhs)
        && scope
            .get(&key)
            .iter()
            .any(|rt| !rt.type_string.is_mixed() && !rt.type_string.is_never())
    {
        let bound = written_property_declaration(assignment.lhs, scope, ctx)
            .and_then(|property| property.native_type_hint.clone())
            .filter(|declared| native.is_mixed() && !declared.contains_self_ref())
            .unwrap_or(native);
        scope.set_native_bound(&key, bound);
    }
}

/// Record that the property `target` (`$this->foo`, `$o?->bar`,
/// `self::$baz`) now holds `types`, whatever wrote it: an assignment, a
/// destructuring, or a `foreach` binding it to each element in turn.
///
/// A later read of the path resolves through what was written rather than
/// through the declaring class's declared type.  An empty `types` means the
/// written value is unknown, which leaves the path to its declared type.
pub(crate) fn record_property_write(
    target: &Expression<'_>,
    types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Some(key) = condition_facts::expr_to_subject_key(target) else {
        return;
    };
    record_property_write_at(&key, target, types, scope, ctx);
    propagate_property_write(&key, scope, ctx);
}

/// Carry the write just recorded under the property path `key` to the
/// same property read through every other name holding the object.
///
/// `$c = $a; $c->v = null;` leaves `$a->v` null too.  A name that only
/// may hold the object (`$c = $x ? $a : new C()`) may or may not see the
/// write, so its property goes back to what its declaration promises.
pub(super) fn propagate_property_write(
    key: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if scope.object_aliases.is_none() {
        return;
    }
    let aliases = scope.object_aliases_of(key);
    if aliases.is_empty() {
        return;
    }
    let written = scope.contains(key).then(|| scope.get(key).to_vec());
    for (alias, certain) in aliases {
        scope.invalidate_dependent_keys(&alias);
        scope.invalidate_proofs(&alias);
        let types = match &written {
            Some(types) if certain => types.clone(),
            _ => super::cond_narrowing::declared_key_type(&alias, scope, ctx),
        };
        if types.is_empty() {
            scope.remove(&alias);
        } else {
            scope.set(&alias, types);
        }
    }
}

/// [`record_property_write`] for the path `key` that `target` spells.
fn record_property_write_at(
    key: &str,
    target: &Expression<'_>,
    types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let key = key.to_string();
    // A write that dispatches to `__set` is opaque: the magic setter may
    // transform, reroute, or drop the value, and a later read goes through
    // `__get`, which decides what comes back.  Drop whatever was known
    // about the path instead of recording the written type.
    if property_write_dispatches_to_magic_set(target, scope, ctx) {
        scope.remove(&key);
        scope.invalidate_dependent_keys(&key);
        return;
    }
    let declaration = written_property_declaration(target, scope, ctx);
    // A hook runs on every read, so what was written says nothing about
    // what the next read returns.
    if declaration.as_ref().is_some_and(|p| p.has_hooks) {
        scope.remove(&key);
        scope.invalidate_dependent_keys(&key);
        return;
    }
    // A `@property` the class answers through `__set` and `__get` reads as
    // its declared type whatever was written, when what was written is not
    // a value of that type (`@property-write array|string $foo` beside
    // `@property-read string $foo`, written `[]`): the setter converted it.
    let read_declaration = declaration
        .as_ref()
        .filter(|p| p.is_virtual && p.native_type_hint.is_none())
        .and_then(|p| {
            if p.is_write_only {
                readable_virtual_property(target, &p.name, scope, ctx)
            } else {
                Some(Arc::clone(p))
            }
        });
    if let Some(read) = read_declaration.as_ref().and_then(|p| p.type_hint.as_ref())
        && types.iter().any(|written| {
            crate::type_engine::type_ops::conditional::condition_holds_for_type(
                &written.type_string,
                read,
                ctx.file.class_loader,
            ) == Some(false)
        })
    {
        scope.remove(&key);
        scope.invalidate_dependent_keys(&key);
        return;
    }
    let native = declaration
        .as_ref()
        .and_then(|p| p.native_type_hint.clone());
    let types = match native {
        Some(native) if !types.is_empty() && !native.contains_self_ref() => {
            match stored_property_types(types, &native, ctx) {
                Some(stored) => stored,
                // PHP rejects the value, so no read follows the write.  The
                // rest of the scope stays reachable: only the property
                // holds nothing.
                None => {
                    scope.invalidate_proofs(&key);
                    scope.set(&key, vec![ResolvedType::from_type_string(PhpType::never())]);
                    return;
                }
            }
        }
        _ => types,
    };
    let types = match declaration.as_ref().and_then(|p| p.type_hint.as_ref()) {
        Some(declared) => crate::mock_methods::with_declared_mocked_class(
            types,
            declared,
            ctx.file.all_classes,
            ctx.file.class_loader,
        ),
        None => types,
    };
    if types.is_empty() {
        // Unlike a plain variable (`set_unknown`), a property's correct
        // fallback is its *declared* type, not "unknown", so drop the key
        // entirely rather than blanking it — a blank entry would leave the
        // pre-write `instanceof` narrowing looking current instead of
        // falling through to the declared type.
        scope.remove(&key);
    } else {
        scope.invalidate_proofs(&key);
        scope.set(&key, types);
    }
}

/// The readable `@property` / `@property-read` declaration of `name` on
/// the class `target` is written on, beside the `@property-write` one.
fn readable_virtual_property(
    target: &Expression<'_>,
    name: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Arc<crate::types::PropertyInfo>> {
    let object = match target {
        Expression::Access(Access::Property(PropertyAccess { object, .. }))
        | Expression::Access(Access::NullSafeProperty(NullSafePropertyAccess { object, .. })) => {
            object
        }
        _ => return None,
    };
    ResolvedType::into_arced_classes(resolve_rhs_with_scope(object, scope, ctx))
        .iter()
        .find_map(|owner| {
            let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
                owner,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            );
            merged
                .properties
                .iter()
                .find(|p| p.name == name && p.is_virtual && !p.is_write_only)
                .map(Arc::clone)
        })
}

/// The declaration of the property `target` writes, when the class it is
/// written on can be found.
fn written_property_declaration(
    target: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Arc<crate::types::PropertyInfo>> {
    let (owners, member, name) = match target {
        Expression::Access(Access::Property(PropertyAccess {
            object, property, ..
        }))
        | Expression::Access(Access::NullSafeProperty(NullSafePropertyAccess {
            object,
            property,
            ..
        })) => {
            let ClassLikeMemberSelector::Identifier(ident) = property else {
                return None;
            };
            let owners = match object {
                Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
                    (ctx.file.class_loader)(Fqn::new(&ctx.current_class.fqn()))
                        .into_iter()
                        .collect()
                }
                _ => ResolvedType::into_arced_classes(resolve_rhs_with_scope(object, scope, ctx)),
            };
            let name = bytes_to_str(ident.value);
            (owners, AccessedMember::property(name, false), name)
        }
        Expression::Access(Access::StaticProperty(sp)) => {
            let Variable::Direct(dv) = &sp.property else {
                return None;
            };
            let owner = ctx.written_names().static_receiver_class(sp.class)?;
            let name = bytes_to_str(dv.name).trim_start_matches('$');
            (vec![owner], AccessedMember::property(name, true), name)
        }
        _ => return None,
    };
    owners.iter().find_map(|owner| {
        let private_owner = ctx
            .private_member_owner(owner, member, scope.bound_scope.as_deref())
            .and_then(|private| private.class_info);
        let owner = private_owner.as_ref().unwrap_or(owner);
        if let Some(found) = owner.properties.iter().find(|p| p.name == name) {
            return Some(Arc::clone(found));
        }
        let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
            owner,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        merged
            .properties
            .iter()
            .find(|p| p.name == name)
            .map(Arc::clone)
    })
}

/// What a property natively typed `native` holds once `types` are written
/// to it.
///
/// PHP converts the value to the property's type the way it converts an
/// argument: an `int` written to a `float` property is stored as a float,
/// and without `strict_types` a scalar becomes whichever scalar the
/// property declares (a numeric string an `int`, a `bool` `0` or `1`, a
/// `Stringable` object its string).  What the native type holds of the
/// converted values is what a later read sees.  A value it cannot hold
/// makes the write throw, so it is not stored at all, and `None` means no
/// value of `types` can be stored.
fn stored_property_types(
    types: Vec<ResolvedType>,
    native: &PhpType,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if native.is_mixed() || types.iter().all(|rt| holds_value(native, &rt.type_string)) {
        return Some(types);
    }
    let strict = crate::text_scan::declares_strict_types(ctx.file.content);
    let admits = |name: &str| {
        native.union_members().into_iter().any(|m| match m.kind() {
            TypeKind::Nullable(inner) => inner.is_named(name),
            _ => m.is_named(name),
        })
    };
    let mut stored: Vec<ResolvedType> = Vec::with_capacity(types.len());
    // Whether every value left out was one PHP certainly refuses, rather
    // than one this could not judge.
    let mut certainly_refused = true;
    for rt in types {
        if holds_value(native, &rt.type_string) {
            stored.push(rt);
            continue;
        }
        if let Some(cls) = &rt.class_info {
            // An object is not converted, except to the string a
            // `Stringable` one gives without `strict_types`.  One the
            // native type names a class for is left to the class
            // hierarchy, which the type alone cannot see.
            let holds_objects = native
                .union_members()
                .iter()
                .flat_map(|m| m.unwrap_nullable().intersection_members())
                .any(|m| m.is_object_like() || m.is_named("object"));
            if holds_objects {
                stored.push(rt);
            } else if !strict && admits("string") && cls.get_method("__toString").is_some() {
                use crate::type_engine::variable::rhs_resolution::{CastKind, cast_result_type};
                let converted = cast_result_type(
                    CastKind::String,
                    vec![rt],
                    ctx.file.class_loader,
                    ctx.resolved_class_cache,
                );
                stored.push(ResolvedType::from_type_string(converted));
            }
            continue;
        }
        if rt.type_string.is_mixed() {
            certainly_refused = false;
        }
        let members: Vec<PhpType> = rt
            .type_string
            .union_members()
            .into_iter()
            .flat_map(|member| match member.kind() {
                TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
                _ => vec![member.clone()],
            })
            .collect();
        certainly_refused &= members.iter().all(|member| {
            member.is_int_subtype()
                || member.is_float_subtype()
                || member.is_string_subtype()
                || member.is_bool()
                || member.is_true()
                || member.is_false()
                || member.is_null()
                || member.is_array_like()
        });
        let kept: Vec<PhpType> = members
            .iter()
            .flat_map(|member| stored_values(member, native, strict, ctx))
            .collect();
        if !kept.is_empty() {
            stored.push(ResolvedType::from_type_string(
                PhpType::join_runtime_value_types(kept),
            ));
        }
    }
    if stored.is_empty() && certainly_refused {
        return None;
    }
    Some(stored)
}

/// What a property natively typed `native` holds when `member`, one
/// alternative of the written value, is written to it.
fn stored_values(
    member: &PhpType,
    native: &PhpType,
    strict: bool,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    use crate::type_engine::variable::rhs_resolution::{CastKind, cast_result_type};

    if holds_value(native, member) {
        return vec![member.clone()];
    }
    // A `mixed` that rules values out leaves the native alternatives that
    // are not among them: `mixed~null` written to a `?array` is an `array`.
    if let Some(removed) = member.subtracted_part() {
        return native
            .union_members()
            .into_iter()
            .flat_map(|m| match m.kind() {
                TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
                _ => vec![m.clone()],
            })
            .filter(|m| !m.is_subtype_of(removed))
            .collect();
    }
    if member.is_mixed() || native.is_subtype_of(member) {
        return vec![native.clone()];
    }
    // A type the native type names a class for may still hold it; only the
    // class hierarchy can tell.
    if member.is_object_like() && !member.is_named("object") {
        return vec![member.clone()];
    }
    if member.is_callable() {
        let mut parts = Vec::new();
        if native.union_members().iter().any(|m| m.is_string_subtype()) {
            parts.push(PhpType::named(atom("callable-string")));
        }
        if native.union_members().iter().any(|m| m.is_array_like()) {
            parts.push(PhpType::array());
        }
        return parts;
    }
    let is_int = member.is_int_subtype();
    let is_float = member.is_float_subtype();
    let is_string = member.is_string_subtype();
    let is_bool = member.is_bool() || member.is_true() || member.is_false();
    let mut targets: Vec<CastKind> = Vec::new();
    if is_int {
        targets.push(CastKind::Float);
    }
    if !strict {
        // A string becomes a number only when it is numeric, and a
        // literal says whether it is.
        let numeric = member
            .as_literal()
            .is_none_or(|literal| literal.is_numeric_string() || !is_string);
        if is_float || (is_string && numeric) || is_bool {
            targets.push(CastKind::Int);
        }
        if (is_string && numeric) || is_bool {
            targets.push(CastKind::Float);
        }
        if is_int || is_float || is_bool {
            targets.push(CastKind::String);
        }
        if is_int || is_float || is_string {
            targets.push(CastKind::Bool);
        }
    }
    let mut stored = Vec::new();
    for kind in targets {
        let converted = cast_result_type(
            kind,
            vec![ResolvedType::from_type_string(member.clone())],
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        for value in converted.union_members() {
            if holds_value(native, value) && !stored.contains(value) {
                stored.push(value.clone());
            }
        }
    }
    stored
}

/// Whether every value of `ty` is one a property natively typed `native`
/// stores as it is.
///
/// A scalar has to be one of the native type's values: PHP accepts an
/// `int` where a `float` is declared, but stores it converted.  Anything
/// else is judged by the subtype rules.
fn holds_value(native: &PhpType, ty: &PhpType) -> bool {
    let natives: Vec<PhpType> = native
        .union_members()
        .into_iter()
        .flat_map(|n| match n.kind() {
            TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
            _ => vec![n.clone()],
        })
        .collect();
    ty.union_members().into_iter().all(|member| {
        let scalar = member.is_int_subtype()
            || member.is_float_subtype()
            || member.is_string_subtype()
            || member.is_bool()
            || member.is_true()
            || member.is_false()
            || member.is_null();
        if scalar {
            natives.iter().any(|n| {
                n.is_mixed()
                    || (member.is_null() && n.is_null())
                    || crate::php_type::is_runtime_value_subtype(member, n)
            })
        } else {
            member.is_subtype_of(native)
        }
    })
}

/// Whether `expr` writes a property: `$o->p`, `$o?->p` or `C::$p`.
pub(crate) fn is_property_target(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_)
        )
    )
}

/// Whether writing `prop_name` on a `cls` from where the walk is reaches
/// `__set` because the property is not visible there: a private property
/// written from outside its class, or a protected one from outside its
/// hierarchy.
fn writes_hidden_property_through_set(
    cls: &ClassInfo,
    prop_name: &str,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        cls,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let Some(property) = merged
        .properties
        .iter()
        .find(|p| p.name == prop_name && !p.is_virtual)
    else {
        return false;
    };
    let here = ctx.current_class.fqn();
    let owner = cls.fqn();
    let visible = match property.visibility {
        crate::types::Visibility::Public => true,
        crate::types::Visibility::Private => here.eq_ignore_ascii_case(&owner),
        crate::types::Visibility::Protected => {
            here.eq_ignore_ascii_case(&owner)
                || crate::class_lookup::is_subclass_of(&here, &owner, ctx.file.class_loader)
                || crate::class_lookup::is_subclass_of(&owner, &here, ctx.file.class_loader)
        }
    };
    !visible && merged.has_method("__set")
}

/// Whether `$obj->prop = …` writes through the subject class's `__set`
/// magic method instead of storing the value in a real property.
///
/// Returns `false` whenever no subject class resolves: without a class
/// there is no evidence of a magic setter, and the write is recorded as
/// before.
pub(super) fn property_write_dispatches_to_magic_set(
    lhs: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let (object, selector) = match lhs {
        Expression::Access(Access::Property(pa)) => (pa.object, &pa.property),
        Expression::Access(Access::NullSafeProperty(pa)) => (pa.object, &pa.property),
        _ => return false,
    };
    let ClassLikeMemberSelector::Identifier(ident) = selector else {
        return false;
    };
    let prop_name = bytes_to_str(ident.value);
    let is_magic = |cls: &ClassInfo| {
        // A parent class writes its own private property on a subclass.
        let member = AccessedMember::property(prop_name, false);
        if ctx
            .private_member_owner(cls, member, scope.bound_scope.as_deref())
            .is_some()
        {
            return false;
        }
        crate::virtual_members::property_write_is_magic(
            cls,
            prop_name,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        ) || writes_hidden_property_through_set(cls, prop_name, ctx)
    };

    // `$this` and plain variables are answered from the walker's own
    // state, so the common write shapes cost no resolution: `$this` is
    // the class the walk is inside unless a callee bound the closure
    // being walked to another object.  A union subject is magic as soon
    // as one member routes the write through `__set`: the recorded type
    // would have no authority over what that member's `__get` returns.
    let object = crate::parser::unwrap_parens(object);
    if let Expression::Variable(Variable::Direct(dv)) = object {
        let var_name = bytes_to_str(dv.name);
        if var_name == "$this" && !scope.rebound_this {
            return is_magic(ctx.current_class);
        }
        return scope
            .get(var_name)
            .iter()
            .filter_map(|rt| rt.class_info.as_deref())
            .any(is_magic);
    }
    resolve_rhs_with_scope(object, scope, ctx)
        .iter()
        .filter_map(|rt| rt.class_info.as_deref())
        .any(is_magic)
}

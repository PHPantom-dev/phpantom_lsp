//! What a call writes into the variables it passes by reference, once its
//! callee is known: the type each by-reference parameter leaves behind,
//! the shape `preg_match()` and its relatives fill `$matches` with, and
//! the locals `extract()` defines for the keys of its array.  A write
//! through a variable variable (`$$name = …`) widens the locals it may
//! replace the same way.

use std::collections::HashMap;

use mago_syntax::cst::argument::Argument;

use crate::atom::{atom, bytes_to_str};
use crate::php_type::{PhpType, ShapeEntry, TypeKind};
use crate::type_engine::call_resolution::{
    OutParamCall, OutParamCallee, effective_out_type, resolve_out_type_for_call,
};
use crate::types::ResolvedType;

use super::*;

/// Whether `expr` is a call to `extract()`.
pub(super) fn is_extract_call(expr: &Expression<'_>) -> bool {
    let Expression::Call(Call::Function(call)) = expr else {
        return false;
    };
    let Expression::Identifier(ident) = call.function else {
        return false;
    };
    bytes_to_str(ident.value())
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("extract")
}

/// How `extract()` treats a key, from its `flags` argument (with the
/// `EXTR_REFS` bit, which changes no types, masked off).
#[derive(Clone, Copy, PartialEq)]
enum ExtractMode {
    Overwrite,
    Skip,
    PrefixSame,
    PrefixAll,
    PrefixInvalid,
    PrefixIfExists,
    IfExists,
}

impl ExtractMode {
    fn from_flags(flags: i64) -> Option<Self> {
        Some(match flags & !256 {
            0 => Self::Overwrite,
            1 => Self::Skip,
            2 => Self::PrefixSame,
            3 => Self::PrefixAll,
            4 => Self::PrefixInvalid,
            5 => Self::PrefixIfExists,
            6 => Self::IfExists,
            _ => return None,
        })
    }

    fn is_prefixed(self) -> bool {
        matches!(
            self,
            Self::PrefixSame | Self::PrefixAll | Self::PrefixInvalid | Self::PrefixIfExists
        )
    }

    /// The local a key is written to, if any.  `exists` says whether a
    /// local of that name is in scope, which is what the conditional
    /// modes test.
    fn target(self, key: &str, prefix: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
        let prefixed = || format!("{prefix}_{key}");
        let name = match self {
            Self::Overwrite => key.to_string(),
            Self::Skip if exists(key) => return None,
            Self::Skip => key.to_string(),
            Self::PrefixSame if is_extractable_variable_name(key) && exists(key) => prefixed(),
            Self::PrefixSame => key.to_string(),
            Self::PrefixAll => prefixed(),
            Self::PrefixInvalid if is_extractable_variable_name(key) => key.to_string(),
            Self::PrefixInvalid => prefixed(),
            Self::PrefixIfExists if exists(key) => prefixed(),
            Self::IfExists if exists(key) => key.to_string(),
            Self::PrefixIfExists | Self::IfExists => return None,
        };
        is_extractable_variable_name(&name).then_some(name)
    }

    /// Whether a call whose keys are not known may write the local `name`.
    fn may_write_any(self, name: &str, prefix: &str) -> bool {
        match self {
            Self::Skip => false,
            // A key that collides is written under the prefix, and one that
            // does not names a variable that is not there yet.
            Self::PrefixSame | Self::PrefixAll | Self::PrefixIfExists => name
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('_')),
            Self::Overwrite | Self::PrefixInvalid | Self::IfExists => true,
        }
    }
}

/// The value of an `extract()` flags argument: `EXTR_*` constants and
/// integer literals, combined with `|`.
fn extract_flags_value(expr: &Expression<'_>) -> Option<i64> {
    match expr {
        Expression::Parenthesized(inner) => extract_flags_value(inner.expression),
        Expression::Binary(binary) if matches!(binary.operator, BinaryOperator::BitwiseOr(_)) => {
            Some(extract_flags_value(binary.lhs)? | extract_flags_value(binary.rhs)?)
        }
        Expression::Literal(Literal::Integer(int)) => int.value.map(|v| v as i64),
        Expression::ConstantAccess(access) => {
            let name = bytes_to_str(access.name.value());
            Some(match name.rsplit('\\').next().unwrap_or(name) {
                "EXTR_OVERWRITE" => 0,
                "EXTR_SKIP" => 1,
                "EXTR_PREFIX_SAME" => 2,
                "EXTR_PREFIX_ALL" => 3,
                "EXTR_PREFIX_INVALID" => 4,
                "EXTR_PREFIX_IF_EXISTS" => 5,
                "EXTR_IF_EXISTS" => 6,
                "EXTR_REFS" => 256,
                _ => return None,
            })
        }
        _ => None,
    }
}

/// Define the locals an `extract()` call writes.
///
/// An array shape writes one local per key, under the name and on the
/// condition its flags say, so a required key replaces whatever the
/// variable held and an optional one may.  An array whose keys are not
/// known may write any local the flags allow with anything, so each of
/// those widens to `mixed`.  Returns whether the call was an `extract()`.
pub(super) fn process_extract_call<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    if !is_extract_call(expr) {
        return false;
    }
    let Expression::Call(Call::Function(call)) = expr else {
        return false;
    };
    let mut array_arg = None;
    let mut flags_arg = None;
    let mut prefix_arg = None;
    let mut unpacked = false;
    let mut next_positional = 0;
    for arg in call.argument_list.arguments.iter() {
        if let Argument::Positional(pos) = arg
            && pos.ellipsis.is_some()
        {
            unpacked = true;
        }
        let (value, selector) = arg_expr_and_selector(arg, &mut next_positional);
        let slot = match selector {
            ArgSelector::Position(0) => &mut array_arg,
            ArgSelector::Position(1) => &mut flags_arg,
            ArgSelector::Position(2) => &mut prefix_arg,
            ArgSelector::Name(name) if name == "array" => &mut array_arg,
            ArgSelector::Name(name) if name == "flags" => &mut flags_arg,
            ArgSelector::Name(name) if name == "prefix" => &mut prefix_arg,
            _ => continue,
        };
        *slot = Some(value);
    }
    let Some(array_arg) = array_arg else {
        return true;
    };
    let mode = match flags_arg {
        None => Some(ExtractMode::Overwrite),
        Some(flags) => extract_flags_value(flags).and_then(ExtractMode::from_flags),
    };
    let prefix =
        prefix_arg.and_then(crate::type_engine::type_ops::condition_facts::string_literal_value);
    let mode = match mode {
        Some(mode) if !unpacked && (prefix.is_some() || !mode.is_prefixed()) => mode,
        _ => {
            widen_extractable_locals(scope, |_| true);
            return true;
        }
    };
    let prefix = prefix.as_deref().unwrap_or("");

    let types = super::assignment::resolve_rhs_with_scope(array_arg, scope, ctx);
    let array = ResolvedType::types_joined(&types);
    // Each alternative of a union of shapes writes its own keys, so a key
    // the others lack is only possibly written.
    let shapes: Option<Vec<&[ShapeEntry]>> = match array.kind() {
        _ if types.is_empty() => None,
        TypeKind::ArrayShape(entries, _) => Some(vec![&entries[..]]),
        TypeKind::Union(members) => members
            .iter()
            .map(|m| match m.kind() {
                TypeKind::ArrayShape(entries, _) => Some(&entries[..]),
                _ => None,
            })
            .collect(),
        _ => None,
    };
    let Some(shapes) = shapes else {
        widen_extractable_locals(scope, |name| mode.may_write_any(name, prefix));
        return true;
    };
    let exists = |name: &str| scope.contains(&format!("${name}"));
    // (name, value, optional, alternatives writing it), in key order.
    let mut written: Vec<(String, Vec<PhpType>, bool, usize)> = Vec::new();
    for entries in &shapes {
        for (position, entry) in entries.iter().enumerate() {
            let key = match entry.key.as_deref() {
                Some(key) => key.trim_matches(|c| c == '\'' || c == '"').to_string(),
                None => position.to_string(),
            };
            let Some(name) = mode.target(&key, prefix, exists) else {
                continue;
            };
            match written.iter_mut().find(|(n, ..)| *n == name) {
                Some((_, values, optional, count)) => {
                    values.push(entry.value_type.clone());
                    *optional |= entry.optional;
                    *count += 1;
                }
                None => written.push((name, vec![entry.value_type.clone()], entry.optional, 1)),
            }
        }
    }
    for (name, mut values, optional, count) in written {
        let var_name = format!("${name}");
        if optional || count < shapes.len() {
            let existing = scope.get(&var_name);
            if !existing.is_empty() {
                values.insert(0, ResolvedType::types_joined(existing));
            }
        }
        scope.invalidate_dependent_keys(&var_name);
        scope.invalidate_proofs(&var_name);
        scope.set(
            &var_name,
            vec![ResolvedType::from_type_string(PhpType::union(values))],
        );
    }
    true
}

/// Which local an assignment to `target` writes when it goes through a
/// variable variable (`$$name = …`, `${$name}[] = …`, `[$$name] = …`).
///
/// `None` for a write to a named variable (or to no variable at all),
/// `Some(Some(name))` for `${'name'}`, and `Some(None)` when the name is
/// computed and the write may land in any local.
pub(super) fn variable_variable_write_target(target: &Expression<'_>) -> Option<Option<String>> {
    match target {
        Expression::Variable(Variable::Direct(_)) => None,
        Expression::Variable(Variable::Indirect(indirect)) => Some(
            crate::type_engine::type_ops::condition_facts::string_literal_value(
                indirect.expression,
            )
            .filter(|name| is_extractable_variable_name(name)),
        ),
        Expression::Variable(Variable::Nested(_)) => Some(None),
        Expression::Parenthesized(inner) => variable_variable_write_target(inner.expression),
        Expression::ArrayAccess(access) => variable_variable_write_target(access.array),
        Expression::ArrayAppend(append) => variable_variable_write_target(append.array),
        Expression::List(_) | Expression::Array(_) | Expression::LegacyArray(_) => {
            let mut found: Option<Option<String>> = None;
            for element in destructuring_targets(target) {
                match variable_variable_write_target(element) {
                    Some(None) => return Some(None),
                    Some(Some(name)) => match &found {
                        Some(Some(other)) if *other != name => return Some(None),
                        _ => found = Some(Some(name)),
                    },
                    None => {}
                }
            }
            found
        }
        _ => None,
    }
}

/// The targets a destructuring assignment writes, one level deep.
fn destructuring_targets<'a, 'b>(
    target: &'a Expression<'b>,
) -> impl Iterator<Item = &'a Expression<'b>> {
    let elements = match target {
        Expression::List(list) => Some(&list.elements),
        Expression::Array(array) => Some(&array.elements),
        Expression::LegacyArray(array) => Some(&array.elements),
        _ => None,
    };
    elements.into_iter().flat_map(|elements| {
        elements.iter().filter_map(|element| match element {
            ArrayElement::KeyValue(kv) => Some(kv.value),
            ArrayElement::Value(v) => Some(v.value),
            _ => None,
        })
    })
}

/// Forget what is known about the local a write through a variable
/// variable names.  A computed name leaves the scope alone, as PHPStan
/// does: widening every local to `mixed` on `$$name = …` would erase
/// everything the function knew for a write that rarely lands on a typed
/// local.
pub(super) fn widen_variable_variable_write(name: Option<String>, scope: &mut ScopeState) {
    if let Some(name) = name {
        widen_extractable_locals(scope, |local| local == name);
    }
}

/// Forget what is known about every local, for code that may assign any
/// of them (an include that cannot be followed).
pub(super) fn widen_every_local(scope: &mut ScopeState) {
    widen_extractable_locals(scope, |_| true);
}

/// Widen to `mixed` every local an `extract()` of unknown keys may have
/// written, as `may_write` (given the name without its `$`) allows.
fn widen_extractable_locals(scope: &mut ScopeState, may_write: impl Fn(&str) -> bool) {
    let names: Vec<String> = scope
        .locals
        .keys()
        .filter_map(|key| key.strip_prefix('$'))
        .filter(|name| is_extractable_variable_name(name) && may_write(name))
        .map(|name| format!("${name}"))
        .collect();
    for var_name in names {
        scope.invalidate_dependent_keys(&var_name);
        scope.invalidate_proofs(&var_name);
        scope.set(
            &var_name,
            vec![ResolvedType::from_type_string(PhpType::mixed())],
        );
    }
}

/// Whether `extract()` turns an array key into a local: a valid PHP
/// variable name other than `this`, which it refuses to overwrite.
fn is_extractable_variable_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first == b'_' || first.is_ascii_alphabetic() || first >= 0x80)
        && bytes.all(|b| b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80)
        && name != "this"
}

/// The variable an instance method call is made on (`$x` in `$x->get()`).
fn method_call_receiver<'b>(expr: &'b Expression<'b>) -> Option<&'b str> {
    let object = match crate::parser::unwrap_parens(expr) {
        Expression::Call(Call::Method(call)) => call.object,
        Expression::Call(Call::NullSafeMethod(call)) => call.object,
        _ => return None,
    };
    match object {
        Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
        _ => None,
    }
}

/// Whether `value_expr` is passed to the call via `...value_expr` (argument
/// unpacking), rather than as a direct positional or named argument.
fn arg_is_unpacked<'b>(arg_list: &ArgumentList<'b>, value_expr: &Expression<'b>) -> bool {
    arg_list.arguments.iter().any(|arg| {
        matches!(arg, Argument::Positional(pos) if pos.ellipsis.is_some() && std::ptr::eq(pos.value, value_expr))
    })
}

/// Give each variable `call` passes to a by-reference parameter the type
/// the call leaves in it: the classes the parameter's out type names, or
/// else the out type itself where it is a primitive one (`array &$matches`),
/// or `array` for a new variable handed to an untyped parameter. Existing
/// exact values must be invalidated because the callee may assign any value
/// allowed by the parameter type.
pub(super) fn seed_by_ref_parameters<'b>(
    expr: &'b Expression<'b>,
    call: &ByRefCall<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Most callees take nothing by reference, and so write nothing back.
    // Moving the internal pointer leaves the array's value as it was, so
    // the `array|object` hint describes nothing the call wrote.
    if !call.parameters.iter().any(|param| param.is_reference)
        || super::array_assignment::is_array_pointer_call(expr)
    {
        return;
    }

    let ByRefCall {
        arguments: arg_list,
        parameters,
        callee: template_owner,
    } = call;

    // Bind arguments to parameters following PHP's rules so a named argument
    // seeds the parameter it actually targets, not the one at its ordinal
    // position in the call.
    let bound = crate::call_args::bind_args_to_params(parameters, arg_list);

    // A conditional out type is decided by the arguments as the call
    // receives them, before it writes any of them.
    let pre_call = scope.snapshot_resolver();

    let callee_templates = template_owner.template_params();
    let callee_is_builtin = ctx
        .file
        .backend
        .is_none_or(|backend| template_owner.is_builtin(backend));
    // A `@param-out` is what the call writes, and so is a user callee's
    // parameter type, with its `@template` params bound at the call. A
    // built-in's plain hint written in its own templates (`usort`'s
    // `array<TKey, TValue> &$array`) only says what the argument has to be,
    // and binding it would read that argument's type back looser than it
    // was, so the variable is left as it was instead.
    let binds_out_type =
        |param: &crate::types::ParameterInfo| param.param_out_type.is_some() || !callee_is_builtin;
    let out_bindings = parameters
        .iter()
        .filter(|param| param.is_reference && binds_out_type(param))
        .filter_map(crate::types::ParameterInfo::out_type)
        .any(|out| template_owner.out_type_needs_call(&out))
        .then(|| out_type_bindings(expr, call, scope, ctx));

    // The variables the callee could write, whose remembered facts describe
    // the values it was handed, and how much of them a write can change.
    let mut written: Vec<(String, ArrayRewrite)> = Vec::new();
    // The offsets passed by reference (`$rows['tags']`), each written under
    // its scope key like a variable, and then into the array holding it.
    let mut offsets: Vec<(&'b Expression<'b>, String)> = Vec::new();

    for (param_index, (param, arg_expr)) in parameters.iter().zip(bound.iter()).enumerate() {
        let arg_expr = match arg_expr {
            Some(expr) => *expr,
            None => continue,
        };

        // Only handle direct variable arguments, and the offsets of a
        // variable or a property.
        let var_name = match arg_expr {
            Expression::Variable(Variable::Direct(dv)) => bytes_to_str(dv.name).to_string(),
            Expression::ArrayAccess(_) if param.is_reference => {
                let Some(key) = super::array_assignment::by_ref_offset_target(arg_expr, scope, ctx)
                else {
                    continue;
                };
                offsets.push((arg_expr, key.clone()));
                key
            }
            _ => continue,
        };

        // Check if the corresponding parameter is pass-by-reference.
        if !param.is_reference {
            continue;
        }
        // `array_walk()` hands its callback each value by reference, which
        // leaves the keys where they were.
        let rewrite = match template_owner {
            OutParamCallee::Function(function)
                if callee_is_builtin
                    && param_index == 0
                    && function.namespace.is_none()
                    && (function.name.eq_ignore_ascii_case("array_walk")
                        || function.name.eq_ignore_ascii_case("array_walk_recursive")) =>
            {
                ArrayRewrite::Revalued
            }
            _ => ArrayRewrite::Replaced,
        };
        if !written.iter().any(|(name, _)| *name == var_name) {
            written.push((var_name.clone(), rewrite));
        }

        // `example(...$z)` unpacks each element of `$z` into a separate
        // by-ref argument; the callee writes through the *elements*, not
        // through `$z` itself, so `$z` stays an array whose values take
        // the parameter's type rather than becoming that type directly.
        let is_spread = param.is_variadic && arg_is_unpacked(arg_list, arg_expr);

        let already_in_scope = !scope.get(&var_name).is_empty();
        // An explicit `@param-out` states what the callee writes, so the
        // argument's type from before the call has no say in the result.
        // Neither has it after a user callee: its declared type, sharpened
        // by what its body writes, is the contract. Only a built-in's plain
        // hint is a loose bound that precision it does not contradict
        // survives (`array_shift(array &$array)` on a `Node[]`).
        let keep_existing = param.param_out_type.is_none() && callee_is_builtin;
        let mut seeded = false;
        if let Some(out_hint) =
            effective_out_type(param, param_index, template_owner, ctx.file.backend)
        {
            // A PHPStan conditional out type (`@param-out ($arg is null ?
            // A&I : A) $arg`) is call-site-agnostic up to this point; only
            // this call's own arguments say which branch it actually takes.
            let out_hint = if !matches!(out_hint.kind(), TypeKind::Conditional(_)) {
                out_hint
            } else {
                let var_ctx = ctx.var_ctx_for_with_scope(
                    "",
                    ctx.cursor_offset,
                    &pre_call,
                    Some(scope.proofs()),
                );
                let call_var_resolver =
                    super::super::resolution::build_var_resolver_from_ctx(&var_ctx);
                // A `($this is self::A ? …)` out type is decided by the
                // receiver as the call found it.
                let receiver_type = method_call_receiver(expr).and_then(|name| {
                    let types = pre_call(name);
                    (!types.is_empty()).then(|| ResolvedType::types_joined(&types))
                });
                resolve_out_type_for_call(
                    out_hint,
                    parameters,
                    template_owner,
                    OutParamCall {
                        argument_list: arg_list,
                        content: ctx.file.content,
                        this_type: receiver_type.as_ref(),
                    },
                    &var_ctx.as_resolution_ctx(),
                    Some(&call_var_resolver),
                )
            };
            let out_hint = match &out_bindings {
                Some((subs, called)) if binds_out_type(param) => {
                    template_owner.bind_out_type(&out_hint, subs, called.as_ref())
                }
                _ => out_hint,
            };
            // Checked once the call has picked a branch, since the branch it
            // takes (`array` in `$x is array ? array : T`) may name none.
            if out_hint.references_any_name(callee_templates) {
                continue;
            }
            // A variadic parameter's stored PHPDoc type may describe the
            // collected argument array (`string[] &$values`), while each
            // call-site variable is one element of that collection. Native
            // element hints such as `string &...$values` are already scalar
            // and therefore pass through unchanged.
            let effective_hint = if param.is_variadic {
                out_hint
                    .iterable_element_type()
                    .unwrap_or_else(|| out_hint.clone())
            } else {
                out_hint
            };
            let primitive_hint = match effective_hint.kind() {
                TypeKind::Union(members) | TypeKind::Intersection(members) => {
                    !members.is_empty() && members.iter().all(PhpType::is_scalar)
                }
                _ => effective_hint.is_scalar(),
            };
            let classes = if primitive_hint {
                Vec::new()
            } else {
                crate::type_engine::type_resolution::type_hint_to_classes_typed(
                    &effective_hint,
                    &ctx.current_class.fqn(),
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                )
            };
            if is_spread && (primitive_hint || !classes.is_empty()) {
                // The existing array's own element type plays the same role
                // here that the whole variable's type plays below: kept
                // when it already agrees with the hint (minus literal
                // precision), replaced by the hint when it disagrees or is
                // unknown. The array's keys are untouched either way.
                let existing = scope.get(&var_name);
                let existing_joined =
                    (!existing.is_empty()).then(|| ResolvedType::types_joined(existing));
                let key_type = existing_joined
                    .as_ref()
                    .and_then(PhpType::iterable_key_type)
                    .unwrap_or_else(PhpType::int);
                let value_type = existing_joined
                    .as_ref()
                    .filter(|_| keep_existing)
                    .and_then(PhpType::iterable_element_type)
                    .filter(|value| !value.is_null())
                    .filter(|value| value.is_subtype_of(&effective_hint))
                    .map(|value| value.widen_scalar_literals())
                    .unwrap_or(effective_hint);
                scope.set(
                    &var_name,
                    vec![ResolvedType::from_type_string(PhpType::generic_array(
                        key_type, value_type,
                    ))],
                );
                seeded = true;
            } else if !classes.is_empty() {
                // `function fill(Foo &$out)`: the variable holds a `Foo`
                // after the call, whatever it held before.
                let written = ResolvedType::from_classes_with_hint(classes, effective_hint);
                if resolved_types_differ(&written, scope.get(&var_name)) {
                    scope.set(&var_name, written);
                }
                seeded = true;
            } else if primitive_hint {
                // The callee may assign any value the parameter type allows,
                // so an exact value observed before the call is stale. What
                // the call cannot invalidate is precision the hint does not
                // contradict: `array_shift(array &$array)` says nothing about
                // the element type of a `Node[]` argument. Keep a value the
                // hint already covers, minus its literal precision, and fall
                // back to the hint only when the two genuinely disagree.
                let existing = scope.get(&var_name);
                let refined = (keep_existing && !existing.is_empty())
                    .then(|| ResolvedType::types_joined(existing))
                    // An empty array shape (`$matches = [];` before
                    // `preg_match_all(…, $matches)`) records no element
                    // precision, only that nothing had been written yet —
                    // which is exactly what the call invalidates. It is a
                    // subtype of every array hint, so without this it would
                    // survive the call and claim the result is still empty.
                    // A bare `null` (`$key = null;` before the call) says the
                    // same thing about a nullable out type, and keeping it
                    // would claim the callee wrote nothing at all.
                    .filter(|existing| !existing.shape_entries().is_some_and(<[_]>::is_empty))
                    .filter(|existing| !existing.is_null())
                    .filter(|existing| existing.is_subtype_of(&effective_hint))
                    .map(|existing| existing.widen_scalar_literals())
                    .unwrap_or(effective_hint);
                scope.set(&var_name, vec![ResolvedType::from_type_string(refined)]);
                seeded = true;
            } else if param.param_out_type.is_some() {
                // `@param-out mixed`, or a template of the enclosing class:
                // no class to look up, but still what the variable holds.
                scope.set(
                    &var_name,
                    vec![ResolvedType::from_type_string(effective_hint)],
                );
                seeded = true;
            }
        }
        if !seeded && !already_in_scope && param.type_hint.is_none() {
            // Untyped pass-by-reference parameters (e.g. `&$matches`
            // in `preg_match`, `&$result` in `parse_str`) are most
            // commonly arrays. Seed only new variables as `array`; an
            // existing value has no sounder replacement without a hint,
            // and neither has one the callee's body did not give up.
            scope.set(
                &var_name,
                vec![ResolvedType::from_type_string(PhpType::named(atom(
                    "array",
                )))],
            );
        }
    }

    for (var_name, rewrite) in &written {
        // PHP checks a by-reference parameter's type only on the way in, so
        // what a user callee declares it leaves behind is not enforced.  A
        // built-in keeps its word, but rewriting a value it was handed says
        // nothing new about one only a docblock described.
        let bound = if callee_is_builtin {
            scope.native_bound(var_name).cloned()
        } else {
            Some(PhpType::mixed())
        };
        forget_overwritten_variable(var_name, *rewrite, scope);
        if !scope
            .get(var_name)
            .iter()
            .all(|rt| rt.type_string.is_mixed())
        {
            scope.replace_native_bound(var_name, bound);
        }
    }
    for (target, key) in &offsets {
        super::array_assignment::write_offset_back(target, key, scope, ctx);
    }
}

/// What `call`, made by `expr`, binds the templates a `@param-out` of its
/// callee may name to, and the type its `static` stands for.
fn out_type_bindings(
    expr: &Expression<'_>,
    call: &ByRefCall<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> (HashMap<String, PhpType>, Option<PhpType>) {
    use crate::type_engine::variable::rhs_resolution::{
        build_function_template_subs, walker_arg_types,
    };

    let scope_resolver = scope.snapshot_resolver();
    let var_ctx =
        ctx.var_ctx_for_with_scope("", ctx.cursor_offset, &scope_resolver, Some(scope.proofs()));
    let rctx = var_ctx.as_resolution_ctx();
    let arg_texts = crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast(
        call.arguments,
        ctx.file.content,
    );
    let walker_types = walker_arg_types(call.arguments, &var_ctx);
    let (owner, method_name) = match &call.callee {
        OutParamCallee::Function(function) => {
            let subs =
                build_function_template_subs(function, &arg_texts, Some(&walker_types), &rctx);
            return (subs, None);
        }
        OutParamCallee::Method(owner, name) => (owner, name),
    };

    // `bound_by` carries the class's type arguments, `called` is what late
    // static binding lands on. The two part where a call is forwarded:
    // `parent::` reads the arguments `@extends` gives the parent.
    let current = ctx.current_class;
    let forwarded = || PhpType::static_type(current.fqn());
    let of_owner = |object: &Expression<'_>| {
        let types = resolve_rhs_with_scope(object, scope, ctx);
        let found = types.iter().find(|rt| {
            rt.class_info
                .as_ref()
                .is_some_and(|class| class.fqn() == owner.fqn())
        })?;
        let ty = &found.type_string;
        Some(ty.non_null_type().unwrap_or_else(|| ty.clone()))
    };
    let on_object = |object: &Expression<'_>| match of_owner(object) {
        Some(ty) if !ty.is_self_like() => (Some(ty.clone()), ty),
        // `$this`, whose class is whichever one the call is made from.
        Some(ty) => (Some(ty), forwarded()),
        None => (None, PhpType::named(owner.fqn())),
    };
    let (bound_by, called) = match expr {
        Expression::Call(Call::Method(call)) => on_object(call.object),
        Expression::Call(Call::NullSafeMethod(call)) => on_object(call.object),
        Expression::Call(Call::Function(call)) => on_object(call.function),
        Expression::Call(Call::StaticMethod(call)) => match call.class {
            Expression::Static(_) | Expression::Self_(_) => (None, forwarded()),
            Expression::Parent(_) => (
                crate::inheritance::extends_type_args(current, owner)
                    .map(|args| PhpType::generic_atom(owner.fqn(), args)),
                forwarded(),
            ),
            _ => (None, PhpType::named(owner.fqn())),
        },
        _ => (None, PhpType::named(owner.fqn())),
    };

    let arg_refs: Vec<&str> = arg_texts.iter().map(String::as_str).collect();
    let mut subs = crate::type_engine::call_resolution::build_call_template_subs(
        owner,
        method_name,
        &arg_refs,
        bound_by.as_ref(),
        Some(&walker_types),
        &rctx,
    );
    // Inside the class its templates are the ones the instance at hand was
    // created with. Anywhere else one nothing bound has no value to name.
    if owner.fqn() == current.fqn() {
        for (name, marker) in super::super::resolution::class_template_markers(owner) {
            subs.entry(name).or_insert(marker);
        }
    } else {
        crate::inheritance::fill_template_bounds(owner, &mut subs);
    }
    (subs, Some(called))
}

/// Drop what was remembered about the value `var_name` held before a call
/// wrote into it through a reference: the proofs about it, and the reads
/// through it (`$m[1]`) and calls it was passed to (`count($m)`) that
/// `rewrite` can change. A replaced value keeps none of them, the way an
/// assignment to it does.
fn forget_overwritten_variable(var_name: &str, rewrite: ArrayRewrite, scope: &mut ScopeState) {
    scope.invalidate_proofs(var_name);
    scope.forget_array_reads(var_name, rewrite);
}

/// `proc_open()` opens a pipe for each descriptor it is handed, under the
/// descriptor's own key, so a descriptor array of known keys gives `$pipes`
/// exactly those keys. Runs after [`seed_by_ref_parameters`] has written
/// the stub's `array<int, resource>`, which stands for any other argument.
pub(super) fn refine_proc_open_pipes<'b>(
    call: &ByRefCall<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let OutParamCallee::Function(function) = &call.callee else {
        return;
    };
    if function.namespace.is_some() || !function.name.eq_ignore_ascii_case("proc_open") {
        return;
    }
    let bound = crate::call_args::bind_args_to_params(&call.parameters, call.arguments);
    let position = |name: &str| call.parameters.iter().position(|p| p.name == name);
    let (Some(spec_at), Some(pipes_at)) = (position("$descriptor_spec"), position("$pipes")) else {
        return;
    };
    let (Some(Some(spec)), Some(Some(Expression::Variable(Variable::Direct(pipes))))) =
        (bound.get(spec_at), bound.get(pipes_at))
    else {
        return;
    };
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx =
        ctx.var_ctx_for_with_scope("", ctx.cursor_offset, &scope_resolver, Some(scope.proofs()));
    let Some(spec_type) =
        crate::type_engine::variable::iterable_elements::resolve_expression_type(spec, &var_ctx)
    else {
        return;
    };
    let Some(entries) = spec_type.shape_entries() else {
        return;
    };
    let mut keys: Vec<PhpType> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let key = match entry.key.as_deref() {
            None => PhpType::literal_int(index.to_string()),
            Some(key) => match crate::php_type::shape_key_literal(key) {
                Some(key) => key,
                None => return,
            },
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    if keys.is_empty() {
        return;
    }
    let pipes_type = PhpType::generic_array(PhpType::union(keys), PhpType::named(atom("resource")));
    scope.set(
        bytes_to_str(pipes.name),
        vec![ResolvedType::from_type_string(pipes_type)],
    );
}

/// The HTTP stream wrapper puts the response headers of the request a
/// `fopen()` or `file_get_contents()` call makes into the calling scope's
/// `$http_response_header`, one line per entry.
pub(super) fn seed_http_response_header<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Expression::Call(Call::Function(call)) = expr else {
        return;
    };
    let Expression::Identifier(ident) = call.function else {
        return;
    };
    let name = bytes_to_str(ident.value());
    let short = name.rsplit('\\').next().unwrap_or(name);
    if !short.eq_ignore_ascii_case("file_get_contents") && !short.eq_ignore_ascii_case("fopen") {
        return;
    }
    let Some(function_loader) = ctx.loaders.function_loader else {
        return;
    };
    let Some(function) = function_loader(name, call.function.span().start.offset) else {
        return;
    };
    if function.namespace.is_some() {
        return;
    }
    scope.set(
        "$http_response_header",
        vec![ResolvedType::from_type_string(PhpType::list(
            PhpType::string(),
        ))],
    );
}

/// `settype($var, 'int')` converts `$var` in place the way the matching
/// cast would, so `$var` holds what `(int) $var` gives. A type name that is
/// not one literal may be any of the names `settype()` accepts, and the
/// variable holds one of their conversions.
///
/// `false` when `expr` is not a `settype()` call on a variable, an array
/// element or a property.
pub(super) fn apply_settype<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    use crate::type_engine::variable::rhs_resolution::{
        CastKind, cast_result_type, operator_value,
    };
    let Expression::Call(Call::Function(call)) = expr else {
        return false;
    };
    let Expression::Identifier(ident) = call.function else {
        return false;
    };
    if !bytes_to_str(ident.value())
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("settype")
    {
        return false;
    }
    let mut args = call.argument_list.arguments.iter();
    let (Some(Argument::Positional(var_arg)), Some(Argument::Positional(type_arg)), None) =
        (args.next(), args.next(), args.next())
    else {
        return false;
    };
    let target = crate::parser::unwrap_parens(var_arg.value);
    let var_name = match target {
        Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
        Expression::ArrayAccess(_)
        | Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
        ) => None,
        _ => return false,
    };
    let type_name = super::assignment::resolve_rhs_with_scope(type_arg.value, scope, ctx);
    let type_name = (!type_name.is_empty()).then(|| ResolvedType::types_joined(&type_name));
    let kinds: Vec<CastKind> = type_name
        .as_ref()
        .and_then(|ty| {
            ty.union_members()
                .into_iter()
                .map(|member| CastKind::of_settype_name(&member.as_literal()?.string_content()?))
                .collect::<Option<Vec<_>>>()
        })
        .unwrap_or_else(|| CastKind::ALL.to_vec());
    let current = match var_name {
        Some(name) => scope.get(name).to_vec(),
        None => super::assignment::resolve_rhs_with_scope(target, scope, ctx),
    };
    let mut results: Vec<PhpType> = Vec::new();
    for kind in kinds {
        let ty = cast_result_type(
            kind,
            current.clone(),
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        if !results.contains(&ty) {
            results.push(ty);
        }
    }
    let converted = PhpType::union(results);
    let Some(var_name) = var_name else {
        return super::assignment::write_back_element_or_member(
            target, converted, scope, ctx, None,
        );
    };
    scope.set(
        var_name,
        operator_value(converted, ctx.current_class, &ctx.file),
    );
    forget_overwritten_variable(var_name, ArrayRewrite::Replaced, scope);
    true
}

/// Type `$matches` from the capture groups of the pattern a
/// `preg_match`/`preg_match_all` call passes.
///
/// The parameter is declared `?array &$matches`, and a bare `array` is all
/// the generic by-reference seeding above can offer. A literal pattern says
/// more: which keys the array has, and which of them a successful match may
/// leave out.
///
/// The call site is not the place that knows whether the match succeeded, so
/// what lands in the scope here is what the call leaves either way. A branch
/// guarded on the outcome narrows it down (see
/// [`apply_preg_match_narrowing`]).
///
/// Returns whether the variable was typed. A pattern the group walk refuses,
/// or a `$flags` argument that does not resolve to a constant, leaves the
/// call to the generic path.
pub(super) fn seed_preg_matches<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let Some(call) = crate::type_engine::regex_shape::preg_call(expr) else {
        return false;
    };
    let Some(matched) = preg_matched_type(&call, scope, ctx) else {
        return false;
    };
    scope.set(
        call.matches_var,
        vec![ResolvedType::from_type_string(
            crate::type_engine::regex_shape::or_no_match(matched, call.matches_all),
        )],
    );
    forget_overwritten_variable(call.matches_var, ArrayRewrite::Replaced, scope);
    true
}

/// The type a *successful* match leaves in the out-parameter of `call`.
///
/// `None` when the analysis refuses the call: a pattern whose group list the
/// walk cannot read, or a `$flags` argument that does not resolve to a
/// constant whose bits the shape analysis models.
pub(crate) fn preg_matched_type<'b>(
    call: &crate::type_engine::regex_shape::PregCall<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let flags = match call.flags {
        None => 0,
        Some(flags) => match preg_flag_bits(flags, scope, ctx) {
            PregFlags::Known(bits) => bits,
            PregFlags::Unmodelled => return None,
            PregFlags::Unknown => {
                return (!call.matches_all)
                    .then(crate::type_engine::regex_shape::any_flags_matches_type);
            }
        },
    };
    call.pattern
        .and_then(|pattern| {
            // Only a pattern that is not a plain literal needs the resolver.
            let resolve = |expr: &Expression<'_>| {
                let scope_resolver = scope.snapshot_resolver();
                let var_ctx = ctx.var_ctx_for_with_scope(
                    "",
                    ctx.cursor_offset,
                    &scope_resolver,
                    Some(scope.proofs()),
                );
                crate::type_engine::variable::iterable_elements::resolve_expression_type(
                    expr, &var_ctx,
                )
            };
            let texts = crate::type_engine::regex_shape::pattern_texts(pattern, &resolve)?;
            crate::type_engine::regex_shape::matches_type_of_any(&texts, flags, call.matches_all)
        })
        .or_else(|| crate::type_engine::regex_shape::opaque_matches_type(flags, call.matches_all))
}

/// What a `preg_match` `$flags` argument says about the result's shape.
enum PregFlags {
    /// A constant mask whose every bit the shape analysis models.
    Known(i64),
    /// A constant mask with a bit the analysis does not model.
    Unmodelled,
    /// Not a constant: any combination of flags may be in play.
    Unknown,
}

/// The flag mask a `preg_match` `$flags` argument holds.
///
/// Resolved through the shared pipeline so a named constant, a class
/// constant, and a variable holding one all read the same.
fn preg_flag_bits<'b>(
    expr: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> PregFlags {
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx =
        ctx.var_ctx_for_with_scope("", ctx.cursor_offset, &scope_resolver, Some(scope.proofs()));
    let flags =
        crate::type_engine::variable::iterable_elements::resolve_expression_type(expr, &var_ctx)
            .as_ref()
            .and_then(crate::type_engine::type_ops::const_fold::literal_int_value);
    match flags {
        Some(flags) if crate::type_engine::regex_shape::flags_are_modelled(flags) => {
            PregFlags::Known(flags)
        }
        Some(_) => PregFlags::Unmodelled,
        None => PregFlags::Unknown,
    }
}

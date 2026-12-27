use std::borrow::Cow;

use super::*;
use crate::class_lookup::{Fqn, ResolvedClassLoader};

/// What a member path's declaration promises, ignoring anything the walk
/// has recorded about the path itself: the type a property goes back to
/// once a call may have written it.
pub(crate) fn declared_key_type(
    key: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    resolve_synthetic_key_type(key, scope, ctx)
}

/// Resolve what a synthetic scope key promises, reading the scope but not
/// writing to it.
///
/// Dispatches on the key's *trailing* segment, because that is the access
/// that produces the key's type: `$a->items["0"]` is an array access whose
/// base is a property path, while `$a["0"]->items` is a property access
/// whose base is an array access.  Testing for `->` anywhere in the key
/// would route the former down the member path, which splits at the last
/// `->` and would look up a member literally named `items["0"]` — a name no
/// class declares, so a model with a magic `__get` answers it with `mixed`
/// and that bogus `mixed` becomes the authoritative type for the key.
pub(super) fn resolve_synthetic_key_type(
    key: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    if key.ends_with(']') {
        resolve_array_key_type(key, scope, ctx)
    } else if key.contains("->") {
        resolve_member_key_type(key, scope, ctx)
    } else if let Some((class_key, prop_name)) = split_static_property_key(key) {
        resolve_static_property_key_type(class_key, prop_name, ctx)
    } else {
        match scope.get(key) {
            [] if key.starts_with('\\') => resolve_constant_key_type(key, ctx),
            from_scope => from_scope.to_vec(),
        }
    }
}

/// Resolve what the global constant a `\NAME` key stands for holds.
///
/// The key drops whether the source wrote the leading `\`, so the name is
/// read as an unqualified or relative one first.
fn resolve_constant_key_type(key: &str, ctx: &ForwardWalkCtx<'_>) -> Vec<ResolvedType> {
    let rctx = ctx.as_resolution_ctx();
    crate::Backend::resolve_constant_name_text(crate::util::strip_fqn_prefix(key), &rctx)
        .or_else(|| crate::Backend::resolve_constant_name_text(key, &rctx))
        .map(|ty| ctx.resolved_types_for(ty))
        .unwrap_or_default()
}

/// Split `self::$repo` into the class side (`self`) and the property name
/// (`repo`), or `None` when the key is not a static property path.
///
/// Only the trailing segment counts, so `self::$repo->name` (a property
/// read *through* a static property) is not one: it is a member path whose
/// base happens to be static, and `resolve_member_key_type` splits it.
fn split_static_property_key(key: &str) -> Option<(&str, &str)> {
    let pos = key.rfind("::$")?;
    let prop = &key[pos + 3..];
    if prop.is_empty() || prop.contains(|c: char| !(c.is_alphanumeric() || c == '_')) {
        return None;
    }
    Some((&key[..pos], prop))
}

/// Resolve what a static property's declaration promises.
///
/// `self`/`static` name the class the walk is inside; anything else is a
/// written class name resolved through the same path a type hint takes,
/// so an imported short name resolves like it does everywhere else.
fn resolve_static_property_key_type(
    class_key: &str,
    prop_name: &str,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    // `self`/`static` name the class the walk is already inside, so its
    // own `ClassInfo` is the owner. Looking the name up in the index
    // instead would miss a class the index does not carry — the document
    // being edited is exactly that case.
    if matches!(class_key, "self" | "static") {
        let own = static_property_hint_of(ctx.current_class, prop_name, ctx);
        if !own.is_empty() {
            return own;
        }
        // A trait reads the properties of the class using it, and a closure
        // those of the class it is bound to.
        return crate::type_engine::resolver::resolve_static_owner_classes(
            class_key,
            &ctx.as_resolution_ctx(),
        )
        .iter()
        .map(|owner| static_property_hint_of(owner, prop_name, ctx))
        .find(|resolved| !resolved.is_empty())
        .unwrap_or_default();
    }

    let class_name = match class_key {
        "parent" => match ctx.current_class.parent_class {
            Some(parent) => parent.to_string(),
            None => return Vec::new(),
        },
        other => ctx.written_names().resolve_class(other),
    };
    let owners = crate::type_engine::type_resolution::type_hint_to_classes_typed(
        &PhpType::named(crate::atom::atom(&class_name)),
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    );
    for owner in &owners {
        let resolved = static_property_hint_of(owner, prop_name, ctx);
        if !resolved.is_empty() {
            return resolved;
        }
    }
    Vec::new()
}

/// What `owner`'s declaration of `prop_name` promises.
fn static_property_hint_of(
    owner: &crate::types::ClassInfo,
    prop_name: &str,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    let Some(hint) = crate::inheritance::resolve_static_property_read_type(
        owner,
        prop_name,
        Some(ctx.current_class),
        ctx.file.class_loader,
    ) else {
        return Vec::new();
    };
    ctx.resolved_types_for(hint)
}

/// Resolve the element type an array-access key promises (`$a["k"]`,
/// `$a->items["0"]`, `$a["x"]["y"]`, `$a["x"][$i]`).
fn resolve_array_key_type(
    key: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    // Split off the *last* bracket segment so a nested access resolves its
    // base (`$a["x"]` of `$a["x"]["y"]`) through the same dispatcher.
    let Some((base_var, segment)) = condition_facts::split_trailing_bracket(key) else {
        return Vec::new();
    };
    // A variable index names no shape entry, so only the container's
    // element type describes it.
    let key_name = condition_facts::bracket_segment_literal(segment);

    // Only the leading variable of a path is ever assigned in the scope, so
    // a compound base has to be resolved the same way this key is.  Each
    // step drops one segment, so the recursion is bounded by the number of
    // segments in the key.
    // A static property is one of those bases: nothing ever assigns
    // `self::$cache` a scope entry, so without this the whole key comes
    // back unresolved and `isset(self::$cache[$k])` proves nothing about
    // the read it guards.
    let resolved_base;
    let base_types: &[ResolvedType] = match scope.get(base_var) {
        [] if base_var.contains("->")
            || base_var.ends_with(']')
            || base_var.starts_with('\\')
            || split_static_property_key(base_var).is_some() =>
        {
            resolved_base = resolve_synthetic_key_type(base_var, scope, ctx);
            &resolved_base
        }
        from_scope => from_scope,
    };
    if base_types.is_empty() {
        return Vec::new();
    }
    // The key starts out as whatever reading it gives, so a narrowing
    // check on `$a['k']` refines the same type `$a['k']` resolves to.
    // Each alternative of a union answers for itself: the `'a'` entry of
    // `array{a: array{}}|array<string, list<Foo>>` is `list<Foo>`, not just
    // the shape's `array{}`.
    let resolution_ctx = ctx.as_resolution_ctx();
    // A variable index that holds one of a few literal keys reads one of
    // their entries, the way `$parts[$part]` resolves without the check.
    let literal_index = match (key_name, scope.get(segment)) {
        (None, [only]) if segment.starts_with('$') => Some(&only.type_string),
        _ => None,
    };
    let mut key_results: Vec<ResolvedType> = Vec::new();
    for rt in base_types {
        let listed = literal_index.and_then(|index| {
            crate::type_engine::variable::rhs_resolution::listed_entries_read(
                &rt.type_string,
                index,
            )
        });
        let Some(element_type) = listed.or_else(|| {
            crate::type_engine::variable::rhs_resolution::offset_read_type(
                &rt.type_string,
                key_name,
                &resolution_ctx,
            )
        }) else {
            continue;
        };
        ResolvedType::extend_unique(&mut key_results, ctx.resolved_types_for(element_type));
    }
    key_results
}

/// The type of the receiver a member key reads through.
///
/// Only the leading variable of a path is ever assigned in the scope, so a
/// deeper path (`$this->holder` in `$this->holder->service`, or `$rows["0"]`
/// in `$rows["0"]->name`) has to be resolved the same way the key is. Each
/// step drops one segment, so the recursion is bounded by the number of
/// segments in the key.
fn receiver_types<'s>(
    obj_var: &str,
    scope: &'s ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Cow<'s, [ResolvedType]> {
    match scope.get(obj_var) {
        [] if condition_facts::is_member_path_key(obj_var) || obj_var.starts_with('\\') => {
            Cow::Owned(resolve_synthetic_key_type(obj_var, scope, ctx))
        }
        from_scope => Cow::Borrowed(from_scope),
    }
}

/// Whether `key` is an argument-less call on a receiver whose method
/// decides its return type with a conditional.
///
/// Such a call is seeded from the expression it was written as: the
/// declared return type [`resolve_synthetic_key_type`] answers with is only
/// the union of the branches, while the call resolver decides the branch
/// from the receiver, its class templates and the parameter defaults.
pub(super) fn is_conditional_call_key(
    key: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let Some((obj_var, method_name)) = key
        .strip_suffix("()")
        .and_then(|head| head.rsplit_once("->"))
    else {
        return false;
    };
    receiver_types(obj_var, scope, ctx)
        .iter()
        .filter_map(|rt| rt.class_info.as_ref())
        .any(|cls| {
            crate::inheritance::method_return_is_conditional(
                cls,
                method_name,
                ctx.file.class_loader,
            )
        })
}

/// Resolve what a member key's declaration promises, reading the scope
/// but not writing to it.
fn resolve_member_key_type(
    key: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    let (head, is_call) = match key.strip_suffix("()") {
        Some(head) => (head, true),
        None => (key, false),
    };
    let Some(arrow_pos) = head.rfind("->") else {
        return Vec::new();
    };
    let obj_var = &head[..arrow_pos];
    let member_name = &head[arrow_pos + 2..];

    let obj_types = receiver_types(obj_var, scope, ctx);
    if obj_types.is_empty() {
        return Vec::new();
    }

    // Look up the member's type on the resolved class(es).
    let mut owners: Vec<&Arc<crate::types::ClassInfo>> = obj_types
        .iter()
        .filter_map(|rt| rt.class_info.as_ref())
        .collect();
    // Inside a trait, a property neither the trait nor what its users are
    // all guaranteed to be declares is what each user declares on its own.
    let hosts = if is_call {
        Vec::new()
    } else {
        crate::type_engine::trait_context::trait_hosts_declaring_property(
            ctx.current_class,
            owners.iter().map(|cls| cls.as_ref()),
            member_name,
            ctx.file.all_classes,
            ctx.file.class_loader,
            ctx.file.backend,
        )
    };
    owners.extend(&hosts);
    let mut member_results: Vec<ResolvedType> = Vec::new();
    for cls in owners {
        let type_hint = if is_call {
            let member = crate::inheritance::AccessedMember::method(member_name, false);
            let private_owner = crate::inheritance::private_member_owner(
                cls,
                member,
                Some(ctx.current_class),
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            )
            .and_then(|owner| owner.class_info);
            crate::inheritance::resolve_method_return_type(
                private_owner.as_ref().unwrap_or(cls),
                member_name,
                ctx.file.class_loader,
            )
        } else {
            crate::inheritance::resolve_property_read_type(
                cls,
                member_name,
                Some(ctx.current_class),
                ctx.file.class_loader,
            )
        };
        let Some(hint) = type_hint else {
            continue;
        };
        // `$this` holds the templates the instance at hand was created with,
        // as for a read of the member itself.
        let hint = if obj_var == "$this" {
            let templates = crate::type_engine::variable::resolution::class_template_markers(cls);
            if templates.is_empty() {
                hint
            } else {
                hint.substitute(&templates)
            }
        } else {
            hint
        };
        // `self` / `static` / `$this` in the member's declared type name
        // the class the member was read off, not the class the reading
        // code happens to sit in.  `Scope::getParentScope(): ?self` seeded
        // against the enclosing class made a member lookup on the result
        // report a method missing from a class the code never mentions.
        let hint = if hint.contains_self_ref() {
            hint.resolve_self_refs(&cls.fqn(), cls.parent_class.as_ref().map(|p| p.as_str()))
        } else {
            hint
        };
        let resolved_classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
            &hint,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        if resolved_classes.is_empty() {
            if is_call && !hint_says_what_it_says(&hint, ctx.file.class_loader) {
                continue;
            }
            ResolvedType::extend_unique(
                &mut member_results,
                vec![ResolvedType::from_type_string(hint)],
            );
        } else {
            ResolvedType::extend_unique(
                &mut member_results,
                ResolvedType::from_classes_with_hint(resolved_classes, hint),
            );
        }
    }

    member_results
}

/// Whether a declared type that resolved to no class still means exactly
/// what it is written as, so seeding it as a call key's type is safe.
///
/// Two very different things resolve to no class.  One is a name standing
/// in for a type the declaration cannot resolve on its own — a `@template`
/// parameter, or an alias imported from elsewhere.  The call resolver at
/// the use site answers those properly by substituting from the receiver,
/// so seeding the unsubstituted name here would shadow a better answer
/// with a type no class stands behind.  The other is a type that is not a
/// name at all (`string|false`, `list<int>`, `array{a: int}`,
/// `int<0, max>`): nothing substitutes into it, so seeding it is what lets
/// a guard on a call key narrow the same way one on a property key
/// already does.
///
/// The test that separates them is whether every name the type mentions is
/// one we can account for: a keyword, or a class the loader knows.
/// `array<string, Foo>` passes, `T[]` does not.  An unevaluated type
/// operator (`key-of<X>`, `X[K]`) is excluded whatever it names, since its
/// meaning is still waiting on the operand.
fn hint_says_what_it_says(hint: &PhpType, class_loader: &ResolvedClassLoader<'_>) -> bool {
    !hint.contains_unevaluated_operator() && every_name_is_known(hint, class_loader)
}

/// Whether every class-like name in `hint` is a keyword or loads.
fn every_name_is_known(hint: &PhpType, class_loader: &ResolvedClassLoader<'_>) -> bool {
    let known = |name: &str| {
        crate::php_type::is_keyword_type(name) || class_loader(Fqn::new(name)).is_some()
    };
    match hint.kind() {
        TypeKind::Named(name) | TypeKind::StaticType(name, _) | TypeKind::ThisType(name, _) => {
            known(name)
        }
        TypeKind::Nullable(inner)
        | TypeKind::Array(inner)
        | TypeKind::ClassString(Some(inner))
        | TypeKind::InterfaceString(Some(inner)) => every_name_is_known(inner, class_loader),
        TypeKind::Union(members) | TypeKind::Intersection(members) => members
            .iter()
            .all(|member| every_name_is_known(member, class_loader)),
        TypeKind::Generic(generic) => {
            known(&generic.name)
                && generic
                    .args
                    .iter()
                    .all(|arg| every_name_is_known(arg, class_loader))
        }
        TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => entries
            .iter()
            .all(|entry| every_name_is_known(&entry.value_type, class_loader)),
        TypeKind::Callable(callable) => {
            known(&callable.kind)
                && callable
                    .params
                    .iter()
                    .all(|param| every_name_is_known(&param.type_hint, class_loader))
                && callable
                    .return_type
                    .as_ref()
                    .is_none_or(|ret| every_name_is_known(ret, class_loader))
        }
        TypeKind::Literal(_)
        | TypeKind::IntRange(..)
        | TypeKind::ClassString(None)
        | TypeKind::InterfaceString(None) => true,
        // A conditional return type is decided by the arguments, and a
        // `Raw` node is text we could not parse; neither says anything a
        // scope key can hold.
        _ => false,
    }
}

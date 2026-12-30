//! Type resolution for completion subjects.
//!
//! This module contains the core entry points for resolving a completion
//! subject (e.g. `$this`, `self`, `static`, `$var`, `$this->prop`,
//! `ClassName`) to a concrete `ClassInfo` so that the correct completion
//! items can be offered.
//!
//! The resolution logic is split across several sibling modules:
//!
//! - [`super::call_resolution`]: Call expression and callable target
//!   resolution (method calls, static calls, function calls, constructor
//!   calls, signature help, named-argument completion).
//! - [`super::type_resolution`]: Type-hint string to `ClassInfo` mapping
//!   (unions, intersections, generics, type aliases, object shapes).
//! - [`crate::completion::source::helpers`]: Source-text scanning helpers
//!   (closure return types, first-class callable resolution, `new`
//!   expression parsing, array access segment walking).
//! - [`super::variable::resolution`]: Variable type resolution via
//!   assignment scanning and parameter type hints.
//! - [`super::type_ops::condition_facts`]: what instanceof / assert / custom
//!   type guard conditions say about a variable.
//! - [`super::variable::closure_resolution`]: Closure and arrow-function
//!   parameter resolution.
//! - [`crate::inheritance`]: Class inheritance merging (traits, mixins,
//!   parent chain).
//! - [`super::conditional_resolution`]: PHPStan conditional return type
//!   resolution at call sites.
//!
//! Within this module, context types ([`ResolutionCtx`], [`VarResolutionCtx`],
//! [`Loaders`]) and the thread-local chain resolution cache live in
//! [`context`], how the contexts read a class name written in the file in
//! [`written_names`], the keys a subject chain is cached and narrowed under
//! in [`chain_keys`], subjects found again by where their text lies rather
//! than by reading it in [`shared_subjects`], array access subjects in
//! [`array_access`], `$this` and `$var` subjects in [`variable_subjects`],
//! and the diagnostic classification of a subject that resolved to no
//! class in [`subject_outcome`].

mod array_access_subject;
mod chain_keys;
mod context;
mod shared_subjects;
mod subject_outcome;
mod variable_subjects;
mod written_names;

pub(crate) use chain_keys::is_narrowable_call;
pub(crate) use context::{
    ChainCacheGuard, CtxLoaders, FileCtx, FunctionLoaderFn, LendsLoaders, Loaders, OwnedLoaders,
    ResolutionCtx, ScopeVarResolverFn, SourceImports, VarResolutionCtx,
    with_chain_resolution_cache, with_isolated_chain_cache,
};
pub(crate) use shared_subjects::{HeldText, parse_held_subject};
pub(crate) use subject_outcome::{
    SubjectOutcome, UnionBranch, UnionBranches, resolve_subject_outcome,
};
pub(crate) use variable_subjects::resolve_dynamic_member_names;
pub(in crate::type_engine) use written_names::WrittenNames;

use std::sync::Arc;

use crate::Backend;
use crate::atom::Atom;
use crate::class_lookup::{Fqn, find_class_by_name, is_self_or_static};
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::subject_expr::{SubjectExpr, names_class_at_runtime};
use crate::type_engine::variable::closure_resolution::{
    property_read_type_at, static_property_read_type_at,
};
use crate::types::*;

use crate::type_engine::variable::class_string_resolution::classes_named_by_type;
pub(in crate::type_engine) use chain_keys::lookup_scope_for_subject;
use chain_keys::{SpineKeys, lookup_chain_cache};
use context::{CHAIN_CACHE, ChainKey, resolved_to_arcs};
use variable_subjects::{resolve_this_subject, resolve_variable_fallback};

/// Resolve a completion subject to all candidate types, preserving
/// both class info and type strings.
///
/// This is the primary entry point for subject resolution.  It returns
/// `Vec<ResolvedType>` which carries both the structured type string
/// (e.g. `PhpType::named("Collection")`) and the optional `ClassInfo`.
/// Callers that only need classes can call
/// `ResolvedType::into_arced_classes()` on the result.
pub(crate) fn resolve_target_classes(
    subject: &str,
    access_kind: AccessKind,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    if let Some(resolved) = shared_subjects::resolve_held_subject(subject, access_kind, ctx) {
        return resolved;
    }
    let expr = SubjectExpr::parse(subject);
    resolve_target_classes_expr(&expr, access_kind, ctx)
}

/// Core dispatch for [`resolve_target_classes`], operating on a
/// pre-parsed [`SubjectExpr`].
pub(crate) fn resolve_target_classes_expr(
    expr: &SubjectExpr,
    access_kind: AccessKind,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    read_as_accessed(
        expr,
        resolve_spine(expr, access_kind, ctx),
        access_kind,
        ctx,
    )
}

/// What a member access of `access_kind` reads its member off, given the
/// types `held` that `expr` holds: before `::`, a property or an operator's
/// value holding a class name (`self::$cls::make()`) stands for that class.
///
/// This is applied to the finished result, as the chain cache and the scope
/// hold what the property itself is, whichever operator follows it.
fn read_as_accessed(
    expr: &SubjectExpr,
    held: Vec<ResolvedType>,
    access_kind: AccessKind,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    if access_kind == AccessKind::DoubleColon
        && (matches!(
            expr,
            SubjectExpr::PropertyChain { .. } | SubjectExpr::Operator(_)
        ) || expr.is_static_property())
    {
        let owning_class = ctx.current_class.map(|cc| cc.fqn());
        let named = classes_held_as_names(
            &held,
            owning_class.as_ref().map_or("", |fqn| fqn.as_str()),
            ctx,
        );
        if !named.is_empty() {
            return named;
        }
    }
    held
}

/// The classes the values of type `held` name, for a member read off them
/// with `::`.  Empty when none of them holds a class name.
fn classes_held_as_names(
    held: &[ResolvedType],
    owning_class: &str,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let mut results: Vec<ResolvedType> = Vec::new();
    for rt in held {
        let classes = classes_named_by_type(
            &rt.type_string,
            owning_class,
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        for cls in classes {
            // `static::class` names whichever class the code runs in.
            let named = rt
                .type_string
                .union_members()
                .into_iter()
                .filter_map(PhpType::unwrap_class_string_inner)
                .find(|inner| inner.late_bound_form_of(&cls.fqn()).is_some());
            ResolvedType::push_unique(&mut results, resolved_as_held_by(cls, named));
        }
    }
    results
}

/// Resolve the receiver spine of `expr` outward from its base.
///
/// A method or property chain nests one node per link, and each link's
/// child is the link before it — a chain, not a tree.  Resolving the
/// outermost link and recursing into its base would therefore cost a stack
/// frame per link, and a generated fluent chain has no length bound, so the
/// spine is collected into a `Vec` and resolved outward from its base
/// instead.
fn resolve_spine(
    expr: &SubjectExpr,
    access_kind: AccessKind,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // `spine[0]` is the expression itself, `spine[len - 1]` its base.  Each
    // entry carries the access kind its parent link resolves it with: a
    // method call always reads its receiver through `->`, while a property
    // chain passes its own access kind down.
    let mut spine: Vec<(&SubjectExpr, AccessKind)> = vec![(expr, access_kind)];
    loop {
        let &(node, node_access) = spine.last().expect("spine is seeded with `expr`");
        let next = match node {
            SubjectExpr::CallExpr { callee, .. } => match callee.as_ref() {
                SubjectExpr::MethodCall { base, .. } => Some((base.as_ref(), AccessKind::Arrow)),
                _ => None,
            },
            SubjectExpr::PropertyChain { base, .. } => Some((base.as_ref(), node_access)),
            _ => None,
        };
        match next {
            Some(entry) => spine.push(entry),
            None => break,
        }
    }

    let keys = SpineKeys::new(&spine, ctx);

    // Probe the outermost link inward for an answer that does not depend on
    // the receiver: a cached result, or a type the forward walker narrowed
    // the link's path to.  The first hit is a finished result for that
    // link, so nothing below it needs resolving at all.
    let mut receiver: Option<Vec<ResolvedType>> = None;
    let mut unresolved = spine.len();
    for index in 0..spine.len() {
        let hit = keys
            .cache_key(index)
            .and_then(lookup_chain_cache)
            .or_else(|| {
                keys.scope_key(index)
                    .and_then(|key| lookup_scope_for_subject(key, ctx))
            });
        let Some(hit) = hit else { continue };
        if index == 0 {
            return hit;
        }
        receiver = Some(hit);
        unresolved = index;
        break;
    }

    for index in (0..unresolved).rev() {
        let (node, node_access) = spine[index];
        receiver = Some(resolve_chain_link(
            node,
            node_access,
            keys.cache_key(index),
            receiver.take(),
            ctx,
        ));
    }
    receiver.unwrap_or_default()
}

/// Resolve one link of a receiver spine, reading from and writing to the
/// chain cache under `cache_key` when the link is cacheable.
fn resolve_chain_link(
    expr: &SubjectExpr,
    access_kind: AccessKind,
    cache_key: Option<&ChainKey>,
    receiver: Option<Vec<ResolvedType>>,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let Some(cache_key) = cache_key else {
        return resolve_target_classes_expr_inner(expr, access_kind, receiver, ctx);
    };
    if let Some(hit) = lookup_chain_cache(cache_key) {
        return hit;
    }
    let result = resolve_target_classes_expr_inner(expr, access_kind, receiver, ctx);
    CHAIN_CACHE.with(|cell| {
        if let Some(ref mut cache) = *cell.borrow_mut() {
            cache.entries.insert(cache_key.clone(), result.clone());
        }
    });
    result
}

/// Whether `var_name` is a plain `$variable` name rather than a complex
/// expression (a property/static chain, array access, a comparison or
/// boolean operator) that a scope entry could never match.
///
/// The scope-reading fast path is built for bare variables; anything
/// else falls through to it wastefully, so callers guard on this before
/// taking that path.
fn is_bare_variable(var_name: &str) -> bool {
    let bytes = var_name.as_bytes();
    !bytes.iter().enumerate().any(|(at, byte)| match byte {
        b'[' => true,
        b'-' => bytes.get(at + 1) == Some(&b'>'),
        b':' | b'&' | b'?' | b'|' => bytes.get(at + 1) == Some(byte),
        b'=' => bytes[at + 1..].starts_with(b"=="),
        _ => false,
    })
}

/// Inner implementation of [`resolve_target_classes_expr`] without
/// chain caching.  The outer function handles cache lookup/store and the
/// spine walk, so `receiver` arrives already resolved for every link but
/// the base.
///
/// Recursion here follows the finite structure of the subject
/// expression plus variable resolution, which carries its own keyed
/// re-entry guards; class resolution cannot re-enter it (cycles are
/// broken inside `resolve_class_fully`), so no depth cap is needed.
fn resolve_target_classes_expr_inner(
    expr: &SubjectExpr,
    access_kind: AccessKind,
    receiver: Option<Vec<ResolvedType>>,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let current_class = ctx.current_class;
    let all_classes = ctx.file.all_classes;
    let class_loader = ctx.file.class_loader;

    match expr {
        // ── Keywords that always mean "current class" ────────────
        SubjectExpr::This => resolve_this_subject(ctx),
        // `static` before `->` is a `new static`, which builds whichever
        // class the code runs in.
        SubjectExpr::StaticKw if access_kind == AccessKind::Arrow => {
            let mut built = resolve_self_static_types(ctx);
            for rt in &mut built {
                rt.type_string = PhpType::static_of(&rt.type_string);
            }
            built
        }
        SubjectExpr::SelfKw | SubjectExpr::StaticKw => resolve_self_static_types(ctx),

        // ── `parent::` — resolve to the current class's parent ──
        SubjectExpr::Parent => {
            if let Some(cc) = current_class
                && let Some(ref parent_name) = cc.parent_class
            {
                return crate::class_lookup::find_or_load_resolved(
                    parent_name,
                    all_classes,
                    class_loader,
                )
                .map(ResolvedType::from_arc)
                .into_iter()
                .collect();
            }
            vec![]
        }

        // ── Inline array literal with index access ──────────────
        SubjectExpr::InlineArray { elements, .. } => {
            let mut element_types = Vec::new();
            for elem_text in elements {
                let elem = elem_text.trim();
                if elem.is_empty() {
                    continue;
                }
                let elem_expr = SubjectExpr::parse(elem);
                let resolved = resolve_target_classes_expr(&elem_expr, AccessKind::Arrow, ctx);
                ResolvedType::extend_unique(&mut element_types, resolved);
            }
            element_types
        }

        // ── Enum case / static member access ────────────────────
        SubjectExpr::StaticAccess { class, member } => {
            resolve_static_access_subject(class, member, ctx)
        }

        // ── `new $class` and `new (expr)` build the class the value
        //    names ───────────────────────────────────────────────
        SubjectExpr::NewExpr { class_name } if names_class_at_runtime(class_name) => {
            let operand = match class_name
                .strip_prefix('(')
                .and_then(|text| text.strip_suffix(')'))
            {
                Some(text) => Backend::resolve_arg_text_to_type(text, ctx)
                    .map(ResolvedType::from_type_string)
                    .into_iter()
                    .collect(),
                None => resolve_variable_fallback(class_name, AccessKind::Arrow, ctx),
            };
            let owning_class = current_class.map(|cc| cc.fqn());
            crate::type_engine::variable::class_string_resolution::instances_built_by_new(
                &operand,
                owning_class.as_ref().map_or("", |fqn| fqn.as_str()),
                all_classes,
                class_loader,
            )
        }

        // ── A bare name before `->` is a global constant ────────
        SubjectExpr::ClassName(name)
            if access_kind == AccessKind::Arrow
                && let Some(ty) = Backend::resolve_constant_name_text(name, ctx) =>
        {
            super::type_resolution::resolved_types_for_hint(ty, "", all_classes, class_loader)
        }

        // ── A bare class name, and `new ClassName` without trailing
        //    call parens, are the same reference written two ways ──
        SubjectExpr::ClassName(name) | SubjectExpr::NewExpr { class_name: name } => {
            // Both are source-level references: PHP resolves an
            // unqualified name through the imports, else the current
            // namespace, never a global class of the same short name.
            let class = class_loader(Fqn::new(&ctx.written_names().resolve_class(name)));
            // `new static` builds whichever class the code runs in.
            let builds_static =
                matches!(expr, SubjectExpr::NewExpr { .. }) && name.eq_ignore_ascii_case("static");
            class
                .map(|class| {
                    if builds_static {
                        ResolvedType::from_both_arc(PhpType::static_type(class.fqn()), class)
                    } else {
                        ResolvedType::from_arc(class)
                    }
                })
                .into_iter()
                .collect()
        }

        // ── Closure literal: a `Closure` with its own signature ─
        SubjectExpr::Closure(text) => {
            let Some(ty) = Backend::resolve_arg_text_to_type(text, ctx) else {
                return vec![];
            };
            match class_loader(Fqn::new("Closure")) {
                Some(closure) => vec![ResolvedType::from_both_arc(ty, closure)],
                None => vec![ResolvedType::from_type_string(ty)],
            }
        }

        // ── What an operator or a cast produces ─────────────────
        SubjectExpr::Operator(text) => Backend::resolve_operator_receiver(text, ctx)
            .map(|ty| {
                let owning_class = current_class.map(|cc| cc.fqn());
                super::type_resolution::resolved_types_for_hint(
                    ty,
                    owning_class.as_ref().map_or("", |fqn| fqn.as_str()),
                    all_classes,
                    class_loader,
                )
            })
            .unwrap_or_default(),

        // ── Call expression ─────────────────────────────────────
        SubjectExpr::CallExpr { callee, args_text } => {
            resolve_call_subject(callee, args_text, receiver, ctx)
        }

        // ── Property chain ──────────────────────────────────────
        SubjectExpr::PropertyChain { base, property } => {
            resolve_property_chain_subject(base, property, access_kind, receiver, ctx)
        }

        // ── Array access on variable or call expression ─────────
        SubjectExpr::ArrayAccess { base, segments } => {
            array_access_subject::resolve_array_access_subject(
                expr,
                base,
                segments,
                access_kind,
                ctx,
            )
        }

        // ── Bare variable ───────────────────────────────────────
        SubjectExpr::Variable(var_name) => resolve_variable_fallback(var_name, access_kind, ctx),

        // ── The entity a DQL variable joined through an association
        //    stands for ─────────────────────────────────────────────
        SubjectExpr::DqlAssociation { base, association } => {
            let owners = ResolvedType::into_arced_classes(resolve_target_classes_expr(
                base,
                AccessKind::Arrow,
                ctx,
            ));
            crate::doctrine::association_targets(
                owners,
                association,
                class_loader,
                ctx.resolved_class_cache,
            )
            .into_iter()
            .map(ResolvedType::from_arc)
            .collect()
        }

        // ── The entity a query builder's DQL variable stands for ──
        SubjectExpr::DqlBuilderAlias { base, alias } => {
            let builders = resolve_target_classes_expr(base, AccessKind::Arrow, ctx);
            let mut out: Vec<Arc<ClassInfo>> = Vec::new();
            for builder in &builders {
                for member in builder.type_string.union_members() {
                    let Some((_, state)) = member.as_dql_builder() else {
                        continue;
                    };
                    for class in crate::doctrine::dql_builder_alias_entities(state, alias, ctx) {
                        if !out.iter().any(|known| known.fqn() == class.fqn()) {
                            out.push(class);
                        }
                    }
                }
            }
            out.into_iter().map(ResolvedType::from_arc).collect()
        }

        // ── Callee-only variants (MethodCall, StaticMethodCall,
        //    FunctionCall) should not appear as top-level subjects;
        //    they are wrapped in CallExpr.  If they do appear
        //    (e.g. from a partial parse), treat as class name. ────
        SubjectExpr::MethodCall { .. }
        | SubjectExpr::StaticMethodCall { .. }
        | SubjectExpr::FunctionCall(_) => {
            let text = expr.to_subject_text();
            if let Some(cls) = find_class_by_name(all_classes, &text) {
                return vec![ResolvedType::from_arc(Arc::clone(cls))];
            }
            class_loader(Fqn::new(&text))
                .map(ResolvedType::from_arc)
                .into_iter()
                .collect()
        }
    }
}

/// Resolve `Foo::MEMBER` / `Foo::$prop`: the type a static property or a
/// class constant holds, an enum case, or else the class itself.
fn resolve_static_access_subject(
    class: &str,
    member: &str,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let current_class = ctx.current_class;
    let all_classes = ctx.file.all_classes;
    let class_loader = ctx.file.class_loader;

    // Handle self/static/parent keywords — SubjectExpr::parse
    // produces StaticAccess for "self::MONTH", "static::FOO",
    // etc., but "self"/"static"/"parent" are keywords, not
    // class names, so find_class_by_name / class_loader won't
    // find them.
    let owner_classes: Vec<Arc<ClassInfo>> = if is_self_or_static(class) {
        resolve_self_static_classes(ctx)
    } else if let Some(parent_name) = ctx.file.resolve_class_keyword(class, current_class) {
        // `parent`, whose name the parser already resolved.
        crate::class_lookup::find_or_load_resolved(&parent_name, all_classes, class_loader)
            .into_iter()
            .collect()
    } else if class.contains("::") || class.contains('(') {
        // An expression rather than a name: `self::$cls::LIMIT`.
        ResolvedType::into_arced_classes(resolve_target_classes(
            class,
            AccessKind::DoubleColon,
            ctx,
        ))
    } else {
        // `Foo::` is a source-level reference: PHP resolves an
        // unqualified name through the imports, else the current
        // namespace, never a global class of the same short name.
        class_loader(Fqn::new(&ctx.written_names().resolve_class(class)))
            .into_iter()
            .collect()
    };

    // When the member is a static property (starts with `$`),
    // resolve to the property's declared type instead of the
    // owning class.  This makes `self::$instance->method()`
    // resolve `method()` on the property's type, not on the
    // class that declares the static property.  A property whose
    // type names no class (`string[]`) still is that type, never
    // the class declaring it.
    if let Some(prop_name) = member.strip_prefix('$') {
        let forwards_static = is_self_or_static(class) || class.eq_ignore_ascii_case("parent");
        let mut results: Vec<ResolvedType> = Vec::new();
        for cls in &owner_classes {
            let Some(hint) = static_property_read_type_at(cls, prop_name, ctx) else {
                continue;
            };
            // Only the class keywords forward late static binding; a class
            // written out is what `static` stands for.
            let open =
                forwards_static && !cls.is_final_for_types() && cls.kind != ClassLikeKind::Enum;
            let hint = if open { hint } else { fix_static(hint, cls) };
            let resolved = super::type_resolution::type_hint_to_classes_typed(
                &hint,
                &cls.fqn(),
                all_classes,
                class_loader,
            );
            let resolved = if resolved.is_empty() {
                vec![ResolvedType::from_type_string(hint)]
            } else {
                let mut resolved = ResolvedType::from_classes(resolved);
                restore_hint_spelling(&mut resolved, std::slice::from_ref(&hint));
                resolved
            };
            ResolvedType::extend_unique(&mut results, resolved);
        }
        return results;
    } else {
        // Otherwise the member is an enum case or class constant.
        // Resolve it through the same constant-type path the call
        // resolver uses (`resolve_static_access_type`) instead of
        // returning the owning class outright: a typed or
        // inferred class constant holds whatever type its value
        // is (e.g. an enum case held in a `const Kind TYPED`),
        // not the type of the class that declares the constant.
        // An enum case's own class already resolves to itself
        // through this same path, so no separate case is needed.
        let mut const_results: Vec<ResolvedType> = Vec::new();
        for owner in &owner_classes {
            let text = format!("\\{}::{member}", owner.fqn());
            if let Some(ty) = super::call_resolution::resolve_static_access_type(&text, ctx) {
                let owning_class_name = owner.fqn().to_string();
                let resolved = super::type_resolution::type_hint_to_classes_typed(
                    &ty,
                    &owning_class_name,
                    all_classes,
                    class_loader,
                );
                ResolvedType::extend_unique(
                    &mut const_results,
                    resolved.into_iter().map(ResolvedType::from_arc).collect(),
                );
            }
        }
        if !const_results.is_empty() {
            return const_results;
        }
    }

    owner_classes
        .into_iter()
        .map(ResolvedType::from_arc)
        .collect()
}

/// The class late static binding is still open over when a member of `class`
/// is reached through `base`, `class` being one of the classes `base`
/// resolved to and `receiver` the type it has there.
///
/// `$this` forwards the class the code runs in, and so does a value that is
/// itself a `static(C)` or `$this(C)`.  Any other receiver fixes `static` to
/// its class, and so does a class nothing can extend.
pub(in crate::type_engine) fn open_static_class(
    base: &SubjectExpr,
    receiver: &PhpType,
    class: &ClassInfo,
    ctx: &ResolutionCtx<'_>,
) -> Option<Atom> {
    if class.is_final_for_types() || class.kind == ClassLikeKind::Enum {
        return None;
    }
    let non_null = receiver.non_null_type();
    match non_null.as_ref().unwrap_or(receiver).raw_kind() {
        TypeKind::StaticType(bound, _) | TypeKind::ThisType(bound, _) => Some(*bound),
        // A `$this` outside any class (a closure bound to a test case) has
        // no class of its own to forward.
        _ => (matches!(base, SubjectExpr::This)
            && ctx.current_class.is_some_and(|cc| !cc.name.is_empty()))
        .then(|| class.fqn()),
    }
}

/// `hint`, the type of a property of `class` read through a receiver that
/// fixes its class, with every `static` in it settled on that class.
fn fix_static(hint: PhpType, class: &ClassInfo) -> PhpType {
    // A plain name has nothing to settle, and a synthetic class
    // (`__object_shape`) is never what a keyword stands for.
    if matches!(hint.raw_kind(), TypeKind::Named(_)) || class.name.starts_with("__") {
        return hint;
    }
    hint.replace_self_bound(&class.fqn(), None)
}

/// `class` typed as the late-bound `static(C)` / `$this(C)` that `ty` holds
/// it as, or as the plain class when `ty` does not.
fn resolved_as_held_by(class: Arc<ClassInfo>, ty: Option<&PhpType>) -> ResolvedType {
    let fqn = class.fqn();
    let late_bound = ty.and_then(|ty| {
        ty.unwrap_nullable()
            .union_members()
            .into_iter()
            .find_map(|member| member.late_bound_form_of(&fqn))
    });
    match late_bound {
        Some(late_bound) => ResolvedType::from_both_arc(late_bound.clone(), class),
        None => ResolvedType::from_arc(class),
    }
}

/// Resolve a call subject (`$obj->make()`, `Foo::create()`, `helper()`) to
/// the classes it returns, keeping its return type where that says more.
fn resolve_call_subject(
    callee: &SubjectExpr,
    args_text: &str,
    receiver: Option<Vec<ResolvedType>>,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // Narrowing on the call itself (`if ($h->get() instanceof
    // Foo) { $h->get()->m(); }`) has already been consulted by the
    // spine walk in `resolve_target_classes_expr`, which reads it
    // before resolving anything below the call.
    let mut hint: Option<PhpType> = None;
    let classes = Backend::resolve_call_return_types_on_receiver(
        callee,
        args_text,
        receiver,
        ctx,
        Some(&mut hint),
    );

    // Use the raw return type hint only when it actually carries
    // generic args a resolved class can benefit from: either the
    // class declares its own `@template` params, or (a class that
    // only stands in for a generic ancestor, such as a custom
    // Eloquent builder) the hint's generic base names one of the
    // resolved classes directly, so the args are its own rebind
    // rather than a leftover from an unrelated wrapper type.  An
    // intersection hint (e.g. a conditional return type's winning
    // branch, `Foo&MockInterface`) is used unconditionally: without
    // it, `classes` is a flat, untagged list of the intersection's
    // members, which `types_joined` cannot tell apart from a union
    // of alternatives.  The same holds for an intersection inside a
    // union (`(A&I)|B`).
    if let Some(h) = &hint {
        let generic_names_a_class = |t: &PhpType| {
            matches!(t.kind(), TypeKind::Generic(g) if classes
                .iter()
                .any(|c| g.name.as_str() == c.fqn().as_str() || g.name.as_str() == c.name.as_str()))
        };
        // A union of such generics (`Config<'a'>|ImmutableConfig<'a'>`)
        // carries them for each of its classes.
        let hint_names_a_class = match h.kind() {
            TypeKind::Union(members) => members.iter().any(generic_names_a_class),
            _ => generic_names_a_class(h),
        };
        let is_intersection = match h.kind() {
            TypeKind::Intersection(_) => true,
            TypeKind::Union(members) => members
                .iter()
                .any(|m| matches!(m.kind(), TypeKind::Intersection(_))),
            _ => false,
        };
        // A closure signature resolves to the `Closure` class, which
        // cannot say what calling it returns; the hint can.
        let is_closure_signature = |t: &PhpType| match t.kind() {
            TypeKind::Callable(c) => c.is_closure(),
            _ => false,
        };
        let carries_closure_signature = match h.kind() {
            TypeKind::Nullable(inner) => is_closure_signature(inner),
            TypeKind::Union(members) => members.iter().any(is_closure_signature),
            _ => is_closure_signature(h),
        };
        // A Doctrine query builder carries the DQL it has built, which the
        // class alone has lost.
        let carries_dql = h.has_dql_builder();
        if is_intersection
            || classes.iter().any(|c| !c.template_params.is_empty())
            || hint_names_a_class
            || carries_closure_signature
            || carries_dql
        {
            return ResolvedType::from_classes_with_hint(classes, h.clone());
        }
        // A scalar conditional branch (and the `object`/`?object`
        // escape hatch) has no concrete class to carry it. Surface
        // it as a type-string-only candidate instead of dropping it,
        // so every consumer sees the branch selected at this call
        // site rather than re-reading the callable's broader union.
        if classes.is_empty() && (h.is_object() || h.all_members_never_object()) {
            return vec![ResolvedType::from_type_string(h.clone())];
        }
    }

    classes
        .into_iter()
        .map(|class| resolved_as_held_by(class, hint.as_ref()))
        .collect()
}

/// Resolve `$base->property` to the classes its declared type names,
/// each spelled with the generic arguments the type gives it.
fn resolve_property_chain_subject(
    base: &SubjectExpr,
    property: &str,
    access_kind: AccessKind,
    receiver: Option<Vec<ResolvedType>>,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let all_classes = ctx.file.all_classes;
    let class_loader = ctx.file.class_loader;

    // A type the forward walker narrowed this exact property path
    // to has already been consulted by the spine walk in
    // `resolve_target_classes_expr`, which reads it before
    // resolving anything below the property.
    let names = variable_subjects::resolve_dynamic_member_names(property, ctx);
    if names.is_empty() {
        return Vec::new();
    }
    let receiver = receiver.unwrap_or_else(|| resolve_target_classes_expr(base, access_kind, ctx));
    // The classes a property typed `static` stays late bound on.
    let open_on: Vec<Atom> = receiver
        .iter()
        .filter_map(|rt| {
            let class = rt.class_info.as_ref()?;
            open_static_class(base, &rt.type_string, class, ctx).map(|_| class.fqn())
        })
        .collect();
    let mut base_arcs = resolved_to_arcs(receiver);
    // Inside a trait, a property neither the trait nor what its users are
    // all guaranteed to be declares is what each user declares on its own.
    if let Some(current) = ctx.current_class {
        let mut hosts: Vec<Arc<ClassInfo>> = Vec::new();
        for name in &names {
            ClassInfo::extend_unique_arc(
                &mut hosts,
                crate::type_engine::trait_context::trait_hosts_declaring_property(
                    current,
                    base_arcs.iter().map(Arc::as_ref),
                    name,
                    all_classes,
                    class_loader,
                    ctx.file.backend,
                ),
            );
        }
        ClassInfo::extend_unique_arc(&mut base_arcs, hosts);
    }
    // Every property the name can pick, on every class the base can be.
    let property_hints = || {
        base_arcs.iter().flat_map(|cls| {
            names.iter().filter_map(move |property| {
                property_read_type_at(cls, property, ctx).map(|hint| (cls, hint))
            })
        })
    };
    let mut arc_results: Vec<Arc<ClassInfo>> = Vec::new();
    let mut hints: Vec<PhpType> = Vec::new();
    for cls in &base_arcs {
        for property in &names {
            let hint = property_read_type_at(cls, property, ctx);
            let resolved = match &hint {
                Some(hint) => super::type_resolution::type_hint_to_classes_typed(
                    hint,
                    &cls.fqn(),
                    all_classes,
                    class_loader,
                ),
                None => Vec::new(),
            };
            if resolved.is_empty() {
                let assigned =
                    crate::type_engine::variable::forward_walk::assigned_classes_of_vague_property(
                        ctx.file.backend,
                        cls,
                        property,
                        hint.as_ref(),
                        class_loader,
                    );
                ClassInfo::extend_unique_arc(
                    &mut arc_results,
                    ResolvedType::into_arced_classes(assigned),
                );
            }
            hints.extend(hint.map(|hint| {
                if open_on.contains(&cls.fqn()) {
                    hint
                } else {
                    fix_static(hint, cls)
                }
            }));
            ClassInfo::extend_unique_arc(&mut arc_results, resolved);
        }
    }

    // ── `class-string<T>` unwrapping for `prop::` access ────
    // A property typed `class-string<T>` holds a class name at
    // runtime, not an instance of its own declared type, so
    // resolving its type finds no class.  When the chain is
    // followed by `::`, resolve static members against `T`
    // instead of leaving `arc_results` empty.
    if arc_results.is_empty() && access_kind == AccessKind::DoubleColon {
        for (cls, raw_type) in property_hints() {
            let classes = classes_named_by_type(&raw_type, &cls.fqn(), all_classes, class_loader);
            ClassInfo::extend_unique_arc(&mut arc_results, classes);
        }
    }

    let mut resolved = ResolvedType::from_classes(arc_results);
    restore_hint_spelling(&mut resolved, &hints);
    resolved
}

/// Give each class resolved from a property's declared type the spelling
/// that type has for it, since the class alone carries only its base name.
///
/// That is a generic's arguments (`Collection<int, Post>`), a closure's
/// signature (`Closure(string): int`), the late binding of a `static`
/// (`static(Post)`), or the whole intersection the class is part of
/// (`Foo&MockObject`), whose members would otherwise read as the
/// alternatives `Foo|MockObject`.
fn restore_hint_spelling(resolved: &mut [ResolvedType], hints: &[PhpType]) {
    let members: Vec<&PhpType> = hints
        .iter()
        .flat_map(|hint| hint.unwrap_nullable().union_members())
        .collect();
    for rt in resolved {
        let Some(class) = &rt.class_info else {
            continue;
        };
        let fqn = class.fqn();
        let names_class = |ty: &PhpType| {
            ty.base_name()
                .is_some_and(|base| base == fqn.as_str() || crate::util::short_name(&fqn) == base)
        };
        let intersection = members.iter().find(|member| {
            matches!(member.kind(), TypeKind::Intersection(parts) if parts.iter().any(names_class))
        });
        let spelled = intersection.or_else(|| {
            members.iter().find(|member| match member.kind() {
                TypeKind::Generic(_) => names_class(member),
                TypeKind::Callable(signature) => signature.is_closure() && fqn == "Closure",
                TypeKind::StaticType(..) | TypeKind::ThisType(..) => {
                    member.late_bound_form_of(&fqn).is_some()
                }
                _ => false,
            })
        });
        if let Some(&spelled) = spelled {
            rt.type_string = spelled.clone();
        }
    }
}

// ── Static owner class resolution ───────────────────────────────────

/// Resolve the classes that a bare `self`/`static` keyword refers to at
/// the cursor position.
///
/// Normally this is the lexically enclosing class, but inside a
/// closure whose enclosing call site declares `@param-closure-this`
/// (e.g. a Laravel `Macroable` or Carbon `macro()` registration), the
/// runtime binds the closure with the target class as its scope
/// (`Closure::bind`), so `self::` and `static::` refer to the bound
/// target rather than the class that lexically encloses the closure.
/// A union binding names one class per alternative.
fn resolve_self_static_types(ctx: &ResolutionCtx<'_>) -> Vec<ResolvedType> {
    if let Some(bound) = super::variable::closure_resolution::find_closure_scope_types(ctx)
        && bound.iter().any(|rt| rt.class_info.is_some())
    {
        return bound;
    }
    let Some(current) = ctx.current_class else {
        return Vec::new();
    };
    // The enclosing class is normally one of the file's own, already
    // behind an `Arc`.
    let mut types = vec![ResolvedType::from_arc(
        ctx.file
            .all_classes
            .iter()
            .find(|cls| std::ptr::eq(cls.as_ref(), current))
            .cloned()
            .unwrap_or_else(|| Arc::new(current.clone())),
    )];
    // Inside a trait, the class using it, or what its users are all
    // guaranteed to be, as for `$this`.
    crate::type_engine::trait_context::settle_this_on_trait_users(
        &mut types,
        current,
        ctx.file.all_classes,
        ctx.file.class_loader,
        ctx.file.backend,
    );
    types
}

fn resolve_self_static_classes(ctx: &ResolutionCtx<'_>) -> Vec<Arc<ClassInfo>> {
    ResolvedType::into_arced_classes(resolve_self_static_types(ctx))
}

/// Resolve a static class reference (`self`, `static`, `parent`, or a
/// class name) to the classes it names.
///
/// Handles the `self`/`static`/`parent` keywords and falls back to
/// `class_loader` then `resolve_target_classes` for named classes.
/// Only `self`/`static` inside a closure bound to a union or an
/// intersection name more than one class.
pub(in crate::type_engine) fn resolve_static_owner_classes(
    class: &str,
    rctx: &ResolutionCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    if is_self_or_static(class) {
        resolve_self_static_classes(rctx)
    } else if let Some(resolved_name) = rctx.file.resolve_class_keyword(class, rctx.current_class) {
        // parent — load via class_loader so we get the full parent ClassInfo
        (rctx.file.class_loader)(Fqn::new(&resolved_name))
            .into_iter()
            .collect()
    } else {
        let fqn = rctx.written_names().resolve_class(class);
        (rctx.file.class_loader)(Fqn::new(&fqn))
            .or_else(|| {
                resolved_to_arcs(resolve_target_classes(
                    class,
                    crate::AccessKind::DoubleColon,
                    rctx,
                ))
                .into_iter()
                .next()
            })
            .into_iter()
            .collect()
    }
}

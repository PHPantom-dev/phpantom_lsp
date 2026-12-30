//! Custom assertion narrowing: `@phpstan-assert` / `@psalm-assert`
//! method and function type guards, not-null assertions, and the
//! machinery that resolves assertion template types.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::atom::{Atom, AtomMap, atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader, is_subtype_of_typed};
use crate::php_type::{LiteralValue, PhpType, TypeKind};
use crate::types::{
    AssertionKind, ClassInfo, ParameterInfo, ResolvedType, SharedVec, TypeAssertion,
};

use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::super::conditional::extract_class_string_from_expr;
use crate::type_engine::call_resolution::{TemplateCallee, bind_template_args};
use crate::type_engine::resolver::VarResolutionCtx;

use super::*;

/// Resolved assertion metadata extracted from a function call or static
/// method call expression.
///
/// Produced by [`extract_call_assertions`] so that callers can apply
/// narrowing logic uniformly regardless of whether the call is
/// `myFunc($x)` or `Assert::check($x)`.
///
/// The callee metadata is owned rather than borrowed: the callee is a
/// clone produced by the loader (or by the trait/parent chain walk), so
/// there is nothing outliving the call to borrow from. Moving the fields
/// out of that clone keeps the cost to an `Arc` bump plus a few moves,
/// and lets the rest of the clone drop immediately.
pub(in crate::type_engine) struct CallAssertionInfo<'a> {
    /// The `@phpstan-assert` / `@psalm-assert` annotations on the callee.
    pub(in crate::type_engine) assertions: Vec<TypeAssertion>,
    /// The callee's parameter list (used to map assertion `$param` names
    /// to positional argument indices).
    pub(in crate::type_engine) parameters: SharedVec<ParameterInfo>,
    /// The call-site argument list.
    pub(in crate::type_engine) argument_list: &'a ArgumentList<'a>,
    /// The subject key of the object the call was made on (`"$this"`,
    /// `"$reflection"`, …), for a method call whose receiver is a plain
    /// variable.
    ///
    /// An assertion tag may name a path through the receiver rather than
    /// an argument — `@phpstan-assert bool $this->resolved` on a method
    /// promises something about the object it was called on. Reading the
    /// tag at the call site means substituting this for its `$this`.
    pub(in crate::type_engine) receiver_key: Option<String>,
    /// Template parameter names from the callee's `@template` tags.
    template_params: Vec<Atom>,
    /// Template parameter → parameter name bindings (e.g. `("T", "$class")`).
    template_bindings: Vec<(Atom, Atom)>,
    /// The `of …` bounds of the callee's templates.
    template_param_bounds: AtomMap<PhpType>,
    /// The namespace the callee's parameter defaults were written in.
    default_namespace: Option<Atom>,
    /// For a method, the class that declares it and the class it was
    /// called on, which `self` and `static` in its tags name.
    self_refs: Option<(Atom, Atom)>,
    /// Whether `static` is exactly the class the method was called on,
    /// rather than that class or one below it.
    static_is_exact: bool,
    /// The receiver's class templates, filled from its generic arguments:
    /// `@phpstan-assert T $arg` called on a `Bar<stdClass>` asserts a
    /// `stdClass`.
    receiver_subs: HashMap<String, PhpType>,
}

/// Try to extract assertion metadata from a call expression.
///
/// Handles two call forms:
///   - `Call::Function(func_call)` — standalone function call, resolved
///     through `ctx.function_loader`.
///   - `Call::StaticMethod(static_call)` — static method call like
///     `Assert::instanceOf(…)`, resolved through `ctx.class_loader`.
///
/// Returns `None` when the call is not one of these forms, or when the
/// callee cannot be resolved.
pub(in crate::type_engine) fn extract_call_assertions<'a>(
    call: &'a Call<'a>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<CallAssertionInfo<'a>> {
    match call {
        Call::Function(func_call) => {
            let func_info = called_function(func_call, ctx)?;
            if func_info.type_assertions.is_empty() {
                return None;
            }
            Some(CallAssertionInfo {
                assertions: func_info.type_assertions,
                parameters: func_info.parameters,
                argument_list: &func_call.argument_list,
                receiver_key: None,
                template_params: func_info.template_params,
                template_bindings: func_info.template_bindings,
                template_param_bounds: func_info.template_param_bounds,
                default_namespace: func_info.namespace.as_deref().map(atom),
                self_refs: None,
                static_is_exact: true,
                receiver_subs: HashMap::new(),
            })
        }
        Call::StaticMethod(static_call) => {
            let method_name = match &static_call.method {
                ClassLikeMemberSelector::Identifier(ident) => bytes_to_str(ident.value),
                _ => return None,
            };
            let class_info = resolve_static_receiver_class(static_call.class, ctx)?;
            let mut info = build_method_assertion_info(
                &class_info,
                method_name,
                &static_call.argument_list,
                None,
                &[],
                ctx,
            )?;
            info.static_is_exact = static_call_names_called_class(static_call.class, &class_info);
            Some(info)
        }
        // `->` and `?->` reach the same method; only the receiver's
        // nullability differs, which says nothing about its assertions.
        Call::Method(MethodCall {
            object,
            method,
            argument_list,
            ..
        })
        | Call::NullSafeMethod(NullSafeMethodCall {
            object,
            method,
            argument_list,
            ..
        }) => instance_method_assertion_info(object, method, argument_list, ctx),
    }
}

/// The function `func_call` calls.
///
/// Besides a name written as the callee, a variable can hold the function:
/// a first-class callable of it (`$f = is_positive_int(...)`) or a string
/// naming it (`$f = 'App\is_positive_int'`), and calling the variable makes
/// the promises a direct call does.  A variable that may hold more than one
/// callable names no function.
///
/// A closure literal, called on the spot or through the variable it was
/// assigned to, answers when its body makes an assertion.
pub(in crate::type_engine) fn called_function(
    func_call: &FunctionCall<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<crate::types::FunctionInfo> {
    let function_loader = ctx.function_loader()?;
    let callee = crate::parser::unwrap_parens(func_call.function);
    match callee {
        Expression::Identifier(ident) => function_loader(
            bytes_to_str(ident.value()),
            func_call.function.span().start.offset,
        ),
        Expression::Variable(Variable::Direct(dv)) => {
            function_held_by(bytes_to_str(dv.name), func_call.span().start.offset, ctx)
        }
        _ => {
            let closure = crate::parser::invoked_closure_literal(callee)?;
            let (parameters, assertion) = closure_assertion(closure)?;
            let parameters = crate::parser::extract_parameters(parameters, None, None, None);
            Some(closure_function(parameters, assertion, ctx))
        }
    }
}

/// A closure making `assertion`, as the function calling it calls.  Only
/// what an assertion is read with is filled in.
fn closure_function(
    parameters: Vec<ParameterInfo>,
    mut assertion: TypeAssertion,
    ctx: &VarResolutionCtx<'_>,
) -> crate::types::FunctionInfo {
    assertion.asserted_type = ctx.written_names().resolve_hint(&assertion.asserted_type);
    crate::types::FunctionInfo {
        parameters: parameters.into(),
        type_assertions: vec![assertion],
        ..Default::default()
    }
}

/// The function the variable `var_name` holds at `offset`; see
/// [`called_function`].
fn function_held_by(
    var_name: &str,
    offset: u32,
    ctx: &VarResolutionCtx<'_>,
) -> Option<crate::types::FunctionInfo> {
    let function_loader = ctx.function_loader()?;
    let held = ctx.scope_var_resolver?(var_name);
    let mut members = held.iter().flat_map(|rt| rt.type_string.union_members());
    let first = members.next()?;
    if let TypeKind::Literal(literal) = first.kind() {
        let name = literal.string_content()?;
        let same_name = |other: &PhpType| matches!(other.kind(), TypeKind::Literal(l) if l.string_content().as_deref() == Some(&*name));
        if !members.all(same_name) || name.contains("::") {
            return None;
        }
        // A string names its function fully qualified.
        return function_loader(&format!("\\{}", name.trim_start_matches('\\')), 0);
    }
    if !first.is_closure() || members.next().is_some() {
        return None;
    }
    if let Some((parameters, assertion)) =
        crate::Backend::closure_guard_held_by(var_name, ctx.file.content, offset)
    {
        return Some(closure_function(parameters, assertion, ctx));
    }
    let assigned =
        crate::Backend::extract_callable_target_from_variable(var_name, ctx.file.content, offset)?;
    // A partial application with placeholders moves the arguments, so
    // only a plain first-class callable of a named function qualifies.
    let is_name = |c: char| c.is_alphanumeric() || c == '_' || c == '\\';
    if assigned.bound.is_some() || !assigned.target.chars().all(is_name) {
        return None;
    }
    function_loader(&assigned.target, assigned.offset)
}

/// Resolve the receiver class of a static method call (the `X` in
/// `X::method()`) to a loaded [`ClassInfo`].
///
/// Handles class-name identifiers (including subclass names), `self`,
/// `static`, and `parent`.  The returned class is the raw parsed class;
/// callers resolve inheritance separately so that methods declared on an
/// ancestor (e.g. PHPUnit's `Assert::assertInstanceOf`) are found.
pub(super) fn resolve_static_receiver_class(
    class_expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Arc<ClassInfo>> {
    ctx.written_names().static_receiver_class(class_expr)
}

/// Whether `static` in a method called as `class_expr::method()` is exactly
/// `class`, the class `class_expr` resolves to.
///
/// A class written by name is the called class.  `self`, `static` and
/// `parent` forward the caller's own, which may be any class below.
pub(in crate::type_engine) fn static_call_names_called_class(
    class_expr: &Expression<'_>,
    class: &ClassInfo,
) -> bool {
    matches!(class_expr.unparenthesized(), Expression::Identifier(_)) || class.is_final_for_types()
}

/// Resolve the receiver class of an instance method call (the `$x` in
/// `$x->method()`) to a loaded [`ClassInfo`].
///
/// `$this` resolves to the enclosing class.  Other variables are resolved
/// through the forward walker's scope so that, for example,
/// `$test->assertInstanceOf(...)` narrows correctly.
pub(super) fn resolve_instance_receiver_class(
    object_expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Arc<ClassInfo>> {
    let Expression::Variable(Variable::Direct(dv)) = object_expr else {
        return None;
    };
    // Variable names carry the leading `$` (e.g. `$this`, `$obj`).
    let name = bytes_to_str(dv.name);
    if name == "$this" {
        return (ctx.file.class_loader)(Fqn::new(&ctx.current_class.fqn()));
    }
    let resolver = ctx.scope_var_resolver?;
    let first = resolver(name).into_iter().next()?;
    (ctx.file.class_loader)(Fqn::new(first.type_string.base_name()?))
}

/// The assertions an instance method call carries, for either arrow.
fn instance_method_assertion_info<'a>(
    object: &Expression<'_>,
    selector: &ClassLikeMemberSelector<'_>,
    argument_list: &'a ArgumentList<'a>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<CallAssertionInfo<'a>> {
    let ClassLikeMemberSelector::Identifier(ident) = selector else {
        return None;
    };
    let type_args = instance_receiver_type_args(object, ctx);
    let build = |class_info: &ClassInfo| {
        let mut info = build_method_assertion_info(
            class_info,
            bytes_to_str(ident.value),
            argument_list,
            expr_to_subject_key(object),
            &type_args,
            ctx,
        )?;
        // A receiver that names no type arguments (`Bag $bag`) leaves the
        // templates open, except inside the class that declares them.
        if type_args.is_empty() && class_info.fqn() != ctx.current_class.fqn() {
            let open: Vec<Atom> = open_templates(class_info, &info.receiver_subs)
                .filter(|param| !info.template_params.contains(param))
                .collect();
            if names_any_template(&info.assertions, &open) {
                settle_open_templates(class_info, &open, &info.receiver_subs, &mut info.assertions);
            }
        }
        Some(info)
    };
    // A receiver that is every member of an intersection keeps every
    // member's promises: one object answers all of them.
    if let Some(members) = intersection_receiver_classes(object, ctx) {
        let mut infos = members.iter().filter_map(|member| build(member));
        let mut merged = infos.next()?;
        for info in infos {
            merged.assertions.extend(info.assertions);
        }
        return Some(merged);
    }
    let class_info = resolve_instance_receiver_class(object, ctx)?;
    build(&class_info)
}

/// The classes of an intersection-typed receiver variable, one per member,
/// or `None` when the receiver is not one.
fn intersection_receiver_classes(
    object_expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<Arc<ClassInfo>>> {
    let Expression::Variable(Variable::Direct(dv)) = object_expr else {
        return None;
    };
    let entries = ctx.scope_var_resolver?(bytes_to_str(dv.name));
    let first = entries.first()?;
    let TypeKind::Intersection(members) = first.type_string.kind() else {
        return None;
    };
    let classes: Vec<Arc<ClassInfo>> = members
        .iter()
        .filter_map(|member| (ctx.file.class_loader)(Fqn::new(member.base_name()?)))
        .collect();
    (classes.len() > 1).then_some(classes)
}

/// The generic arguments of the receiver of an instance method call, read
/// the way [`resolve_instance_receiver_class`] reads its class: `[stdClass]`
/// for a `$bar` typed `Bar<stdClass>`.  Empty for `$this`, whose templates
/// are still open inside the class.
fn instance_receiver_type_args(
    object_expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<PhpType> {
    let Expression::Variable(Variable::Direct(dv)) = object_expr else {
        return Vec::new();
    };
    let name = bytes_to_str(dv.name);
    if name == "$this" {
        return Vec::new();
    }
    let Some(resolver) = ctx.scope_var_resolver else {
        return Vec::new();
    };
    match resolver(name).into_iter().next() {
        Some(first) => match first.type_string.kind() {
            TypeKind::Generic(g) => g.args.to_vec(),
            _ => Vec::new(),
        },
        None => Vec::new(),
    }
}

/// Build [`CallAssertionInfo`] for a method call once the receiver class
/// has been resolved.
///
/// Walks the receiver's trait and parent chain (using raw class loads) so
/// that assertion annotations declared on an ancestor are found — e.g.
/// PHPUnit's `assertInstanceOf`, declared on the base `Assert` class and
/// called through a `TestCase` subclass.  Returns `None` when no
/// reachable definition of the method carries assertions.
///
/// A full inheritance merge is deliberately avoided here: this runs inside
/// the forward walker while the enclosing class may itself be mid-resolution,
/// and `resolve_class_fully` would write a partial result into the shared
/// resolved-class cache, corrupting later member lookups.
fn build_method_assertion_info<'a>(
    class: &ClassInfo,
    method_name: &str,
    argument_list: &'a ArgumentList<'a>,
    receiver_key: Option<String>,
    receiver_type_args: &[PhpType],
    ctx: &VarResolutionCtx<'_>,
) -> Option<CallAssertionInfo<'a>> {
    let (method, declaring) = find_assertion_method_in_chain(
        class,
        method_name,
        ctx.file.class_loader,
        &mut Vec::new(),
        0,
    )?;
    let extras = method.extras.as_deref();
    Some(CallAssertionInfo {
        assertions: extras
            .map(|e| e.type_assertions.clone())
            .unwrap_or_default(),
        parameters: method.parameters.clone(),
        argument_list,
        receiver_key,
        template_params: extras
            .map(|e| e.template_params.clone())
            .unwrap_or_default(),
        template_bindings: extras
            .map(|e| e.template_bindings.clone())
            .unwrap_or_default(),
        template_param_bounds: extras
            .map(|e| e.template_param_bounds.clone())
            .unwrap_or_default(),
        default_namespace: extras.and_then(|e| e.default_namespace),
        self_refs: Some((declaring, class.fqn())),
        static_is_exact: class.is_final_for_types(),
        receiver_subs: receiver_template_subs(class, &method, receiver_type_args),
    })
}

/// `class`'s templates bound to `type_args`, leaving out any a template of
/// `method`'s own shadows.
fn receiver_template_subs(
    class: &ClassInfo,
    method: &crate::types::MethodInfo,
    type_args: &[PhpType],
) -> HashMap<String, PhpType> {
    if type_args.is_empty() || class.template_params.is_empty() {
        return HashMap::new();
    }
    let mut subs = crate::inheritance::build_generic_subs(class, type_args);
    for own in method.template_params() {
        subs.remove(own.as_str());
    }
    subs
}

/// Find the definition of `method_name` that carries `@phpstan-assert`
/// metadata, searching the class's own methods, its traits, and its parent
/// chain (in PHP resolution order).  Uses raw class loads only, so it never
/// mutates the shared resolved-class cache.
///
/// Returns the first matching method that has non-empty `type_assertions`,
/// paired with the FQN of the class that declared it.
/// The declaring class is what an unqualified name in the tag resolves
/// against, which is not necessarily the receiver's own class.  A
/// `visited` set and `depth` bound guard against cyclic hierarchies.
///
/// Tags come first, wherever in the hierarchy they are declared.  Without
/// any, the definition a call runs may still assert something by its body,
/// which says nothing about the definitions it overrides.
pub(in crate::type_engine) fn find_assertion_method_in_chain(
    class: &ClassInfo,
    method_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
    visited: &mut Vec<Atom>,
    depth: usize,
) -> Option<(Arc<crate::types::MethodInfo>, Atom)> {
    // Whether the first definition met, the one a call runs, has a guard for
    // a body.
    let runs_body_guard = Cell::new(None);
    let declared = find_method_in_chain_where(
        class,
        method_name,
        class_loader,
        &|m| {
            let declares = !m.declared_type_assertions().is_empty();
            if runs_body_guard.get().is_none() && !m.is_abstract {
                runs_body_guard.set(Some(!declares && !m.type_assertions().is_empty()));
            }
            declares
        },
        visited,
        depth,
    );
    if declared.is_some() || runs_body_guard.get() != Some(true) {
        return declared;
    }
    find_method_in_chain_where(
        class,
        method_name,
        class_loader,
        &|m| !m.is_abstract,
        &mut Vec::new(),
        depth,
    )
}

/// Rewrite a definition found on `ancestor` in terms of `class`, which
/// binds the ancestor's templates through `@extends` / `@implements` /
/// `@use`.
///
/// The walk loads classes raw, so a tag written against the ancestor's own
/// template (`@phpstan-assert-if-true T $id` on `Fetcher<T>`) reaches the
/// call site still naming `T`; `PostFetcher`'s `@implements
/// Fetcher<PostId>` is what says it means `PostId` there.  Tags naming a
/// template no such clause binds are read by [`settle_open_templates`].
fn bind_ancestor_templates(
    class: &ClassInfo,
    ancestor: &ClassInfo,
    (method, declaring): (Arc<crate::types::MethodInfo>, Atom),
) -> (Arc<crate::types::MethodInfo>, Atom) {
    if ancestor.template_params.is_empty() {
        return (method, declaring);
    }
    let subs = ancestor_bindings(class, ancestor);
    let open: Vec<Atom> = open_templates(ancestor, &subs)
        .filter(|param| !method.template_params().contains(param))
        .collect();
    let names_open = names_any_template(method.type_assertions(), &open);
    if subs.is_empty() && !names_open {
        return (method, declaring);
    }
    let mut method = Arc::unwrap_or_clone(method);
    if names_open {
        settle_open_templates(
            ancestor,
            &open,
            &subs,
            &mut method.extras_mut().type_assertions,
        );
    }
    if !subs.is_empty() {
        crate::inheritance::apply_substitution_to_method(&mut method, &subs);
    }
    (Arc::new(method), declaring)
}

/// What `class`'s `@extends`, `@implements` or `@use` tag for `ancestor`
/// binds the ancestor's templates to.
fn ancestor_bindings(class: &ClassInfo, ancestor: &ClassInfo) -> HashMap<String, PhpType> {
    let generics = class
        .extends_generics
        .iter()
        .chain(&class.implements_generics)
        .chain(&class.use_generics);
    crate::inheritance::bind_template_args(ancestor, generics, &Default::default())
        .unwrap_or_default()
}

/// The templates of `ancestor` that `subs`, its [`ancestor_bindings`], says
/// nothing of.
fn open_templates<'a>(
    ancestor: &'a ClassInfo,
    subs: &'a HashMap<String, PhpType>,
) -> impl Iterator<Item = Atom> + 'a {
    ancestor
        .template_params
        .iter()
        .filter(|param| !subs.contains_key(param.as_str()))
        .copied()
}

fn names_any_template(assertions: &[TypeAssertion], templates: &[Atom]) -> bool {
    !templates.is_empty()
        && assertions
            .iter()
            .any(|assertion| assertion.asserted_type.references_any_name(templates))
}

/// Read the tags of `ancestor` that name one of its `open` templates for a
/// class that never says what the template is (`class Orders extends
/// Collection`, with no `@extends`).
///
/// Such a tag promises the template's default or bound and no more.  A value
/// that fails the check may still be one, so the tag holds in its own branch
/// only, as the `=` form does.  A tag left with `mixed`, or one that rules
/// the template out, promises nothing and is dropped.
///
/// The other tags for the same outcome hold in their own branch only as
/// well: the call having the other outcome may be down to the template.
fn settle_open_templates(
    ancestor: &ClassInfo,
    open: &[Atom],
    subs: &HashMap<String, PhpType>,
    assertions: &mut Vec<TypeAssertion>,
) {
    let mut settled = subs.clone();
    crate::inheritance::fill_template_bounds(ancestor, &mut settled);
    // A template of the method's own that hides the ancestor's is neither
    // open nor bound here.
    settled.retain(|name, _| {
        subs.contains_key(name) || open.iter().any(|param| param.as_str() == name)
    });
    let mut one_way = Vec::new();
    assertions.retain_mut(|assertion| {
        if !assertion.asserted_type.references_any_name(open) {
            return true;
        }
        one_way.push(assertion.kind);
        let promised = assertion.asserted_type.substitute(&settled);
        if assertion.negated || promised.contains_mixed() {
            return false;
        }
        assertion.asserted_type = promised;
        true
    });
    for assertion in assertions.iter_mut() {
        assertion.is_equality |= one_way.contains(&assertion.kind);
    }
}

/// [`find_assertion_method_in_chain`] generalised over what makes a
/// definition the interesting one: assertion tags for the assert
/// narrowing, a conditional return type for the `never`-branch one.
///
/// The second element of the result is the FQN of the class the returned
/// definition was found on.
pub(crate) fn find_method_in_chain_where(
    class: &ClassInfo,
    method_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
    carries_metadata: &dyn Fn(&crate::types::MethodInfo) -> bool,
    visited: &mut Vec<Atom>,
    depth: usize,
) -> Option<(Arc<crate::types::MethodInfo>, Atom)> {
    if depth > 15 {
        return None;
    }
    let fqn = class.fqn();
    if visited.contains(&fqn) {
        return None;
    }
    visited.push(fqn);

    // Own methods first: the most-derived definition wins.  A derived
    // override with its own metadata takes precedence; an override with
    // no docblock falls through so an ancestor's can apply (matching how
    // inheritance propagates this metadata).
    if let Some(method) = class
        .methods
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(method_name))
        && carries_metadata(method)
    {
        return Some((Arc::clone(method), fqn));
    }

    // Traits mixed into this class.
    for trait_name in &class.used_traits {
        if let Some(trait_class) = class_loader(Fqn::new(trait_name))
            && let Some(found) = find_method_in_chain_where(
                &trait_class,
                method_name,
                class_loader,
                carries_metadata,
                visited,
                depth + 1,
            )
        {
            return Some(bind_ancestor_templates(class, &trait_class, found));
        }
    }

    // Parent class chain.
    if let Some(parent) = class.parent_class.as_ref()
        && let Some(parent_class) = class_loader(Fqn::new(parent))
        && let Some(found) = find_method_in_chain_where(
            &parent_class,
            method_name,
            class_loader,
            carries_metadata,
            visited,
            depth + 1,
        )
    {
        return Some(bind_ancestor_templates(class, &parent_class, found));
    }

    // Implemented interfaces, last: a class that redeclares the method
    // without a docblock inherits the contract's, which is where a
    // predicate's `@phpstan-assert` tags normally live (`Scope` declares
    // them and `MutatingScope` implements them).
    for interface_name in &class.interfaces {
        if let Some(interface) = class_loader(Fqn::new(interface_name))
            && let Some(found) = find_method_in_chain_where(
                &interface,
                method_name,
                class_loader,
                carries_metadata,
                visited,
                depth + 1,
            )
        {
            return Some(bind_ancestor_templates(class, &interface, found));
        }
    }

    None
}

/// The `@phpstan-assert` tags of the `get` hook of `property_name`, found
/// the way [`find_assertion_method_in_chain`] finds a method's: the class's
/// own declaration, then its traits, parent chain and interfaces, so that a
/// class implementing an interface's hooked property without tags of its own
/// keeps the interface's.  Templates an ancestor's tags name are bound
/// through `class`'s `@extends` / `@implements`.
pub(in crate::type_engine) fn find_property_assertions_in_chain(
    class: &ClassInfo,
    property_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
    visited: &mut Vec<Atom>,
    depth: usize,
) -> Option<Box<[TypeAssertion]>> {
    if depth > 15 {
        return None;
    }
    let fqn = class.fqn();
    if visited.contains(&fqn) {
        return None;
    }
    visited.push(fqn);

    if let Some(property) = class.properties.iter().find(|p| p.name == property_name)
        && !property.get_assertions.is_empty()
    {
        return Some(property.get_assertions.clone());
    }
    for trait_name in &class.used_traits {
        if let Some(trait_class) = class_loader(Fqn::new(trait_name))
            && let Some(found) = find_property_assertions_in_chain(
                &trait_class,
                property_name,
                class_loader,
                visited,
                depth + 1,
            )
        {
            return Some(bind_property_templates(class, &trait_class, found));
        }
    }
    let ancestors = class.parent_class.iter().chain(class.interfaces.iter());
    for ancestor_name in ancestors {
        let Some(ancestor) = class_loader(Fqn::new(ancestor_name)) else {
            continue;
        };
        let Some(found) = find_property_assertions_in_chain(
            &ancestor,
            property_name,
            class_loader,
            visited,
            depth + 1,
        ) else {
            continue;
        };
        return Some(bind_property_templates(class, &ancestor, found));
    }
    None
}

/// [`bind_ancestor_templates`] for the tags of a property's `get` hook.
fn bind_property_templates(
    class: &ClassInfo,
    ancestor: &ClassInfo,
    mut found: Box<[TypeAssertion]>,
) -> Box<[TypeAssertion]> {
    let subs = ancestor_bindings(class, ancestor);
    let open: Vec<Atom> = open_templates(ancestor, &subs).collect();
    if names_any_template(&found, &open) {
        let mut tags = found.into_vec();
        settle_open_templates(ancestor, &open, &subs, &mut tags);
        found = tags.into_boxed_slice();
    }
    if !subs.is_empty() {
        for assertion in found.iter_mut() {
            assertion.asserted_type = assertion.asserted_type.substitute(&subs);
        }
    }
    found
}

/// Map a bare scalar / pseudo-type to the type-guard kind that narrows it.
///
/// So `@phpstan-assert string $x` (PHPUnit's `assertIsString`) narrows like
/// `is_string($x)`, and its negation excludes `string`.  Returns `None` for
/// class names, so those fall through to the class-based narrowing.
pub(in crate::type_engine) fn scalar_assert_guard_kind(ty: &PhpType) -> Option<TypeGuardKind> {
    match ty.kind() {
        TypeKind::Array(_) | TypeKind::ArrayShape(..) => Some(TypeGuardKind::Array),
        TypeKind::Generic(g) if crate::php_type::is_array_like_name(&g.name) => {
            // `iterable<T>` is array-like by name but admits a `Traversable`
            // too, so it takes the wider guard.
            Some(if g.name.eq_ignore_ascii_case("iterable") {
                TypeGuardKind::Iterable
            } else {
                TypeGuardKind::Array
            })
        }
        TypeKind::Named(n) => match n.to_ascii_lowercase().as_str() {
            "array" | "list" | "non-empty-array" | "non-empty-list" => Some(TypeGuardKind::Array),
            "iterable" => Some(TypeGuardKind::Iterable),
            "string" => Some(TypeGuardKind::String),
            "int" | "integer" => Some(TypeGuardKind::Int),
            "float" | "double" => Some(TypeGuardKind::Float),
            "bool" | "boolean" => Some(TypeGuardKind::Bool),
            "object" => Some(TypeGuardKind::Object),
            "numeric" => Some(TypeGuardKind::Numeric),
            "callable" => Some(TypeGuardKind::Callable),
            "scalar" => Some(TypeGuardKind::Scalar),
            // `assertIsResource`, and the two states PHP's own stubs
            // spell a handle in once it has been opened or closed.
            "resource" | "open-resource" | "closed-resource" => Some(TypeGuardKind::Resource),
            "null" => Some(TypeGuardKind::Null),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `ty` is an array type narrower than "any array" (`list`,
/// `non-empty-array`, `list<string>`, a shape), or an `iterable<…>` that
/// says what it holds, which an assertion cannot apply as the blanket
/// `is_array()` or `is_iterable()` guard: a value that is not a
/// `list<string>` may well still be an array, and one that is an
/// `iterable<string>` holds strings.
pub(in crate::type_engine) fn is_array_refinement(ty: &PhpType) -> bool {
    match scalar_assert_guard_kind(ty) {
        Some(TypeGuardKind::Array) => !PhpType::array().is_subtype_of(ty),
        Some(TypeGuardKind::Iterable) => {
            matches!(ty.kind(), TypeKind::Generic(g) if g.args.iter().any(|arg| !arg.is_mixed()))
        }
        _ => false,
    }
}

/// [`scalar_assert_guard_kind`] for an assertion that the subject *is* `ty`.
///
/// A single value of a scalar type is first of all a value of that type,
/// so a template bound from a literal argument (`assertSame(4, $x)`) or a
/// `Foo::class` keeps only the subject's ints or strings.  Only inclusion
/// reads it that way: ruling out `''` (Laravel's `filled()`) says nothing
/// about every other string.
pub(in crate::type_engine) fn scalar_inclusion_guard_kind(ty: &PhpType) -> Option<TypeGuardKind> {
    match ty.kind() {
        TypeKind::Literal(value) => Some(match **value {
            LiteralValue::Int(_) => TypeGuardKind::Int,
            LiteralValue::Float(_) => TypeGuardKind::Float,
            LiteralValue::String(_) => TypeGuardKind::String,
        }),
        TypeKind::ClassString(_) | TypeKind::InterfaceString(_) => Some(TypeGuardKind::String),
        TypeKind::Named(_) if is_bool_value(ty) => Some(TypeGuardKind::Bool),
        _ => scalar_assert_guard_kind(ty),
    }
}

/// Whether `ty` is the `empty` an `@phpstan-assert empty $x` tag names.
fn is_empty_keyword(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Named(n) => n.eq_ignore_ascii_case("empty"),
        TypeKind::Raw(raw) => raw.eq_ignore_ascii_case("empty"),
        _ => false,
    }
}

/// Whether `ty` is exactly `true` or `false`, the two single values a
/// `bool` holds.
fn is_bool_value(ty: &PhpType) -> bool {
    matches!(ty.kind(), TypeKind::Named(n) if n.eq_ignore_ascii_case("true") || n.eq_ignore_ascii_case("false"))
}

/// The alternatives a positive assertion of `ty` accepts: the members of a
/// union, with a `?T` spelled out as `T` and `null`.
pub(in crate::type_engine) fn asserted_alternatives(ty: &PhpType) -> Vec<PhpType> {
    let mut alternatives = Vec::new();
    for member in ty.union_members() {
        match member.kind() {
            TypeKind::Nullable(inner) => {
                alternatives.extend(inner.union_members().into_iter().cloned());
                alternatives.push(PhpType::null());
            }
            _ => alternatives.push(member.clone()),
        }
    }
    alternatives
}

/// Narrow `results` to the one value a positive assertion pinned them to.
///
/// [`scalar_inclusion_guard_kind`] keeps only the subject's members of a
/// literal's category; this tightens what survived to the value itself,
/// the way `$x === 4` does, so `assertSame(4, $x)` leaves `$x` as `4`.  A
/// subject that could not have held the value keeps what the guard left.
pub(in crate::type_engine) fn narrow_to_asserted_value(
    asserted: &PhpType,
    results: &mut Vec<ResolvedType>,
) {
    let exact = asserted.as_literal().is_some()
        || is_bool_value(asserted)
        || matches!(
            asserted.kind(),
            TypeKind::ClassString(Some(_)) | TypeKind::InterfaceString(Some(_))
        );
    if !exact {
        return;
    }
    let admits = results.iter().any(|rt| {
        rt.type_string
            .union_members()
            .iter()
            .any(|member| asserted.is_subtype_of(member))
    });
    if admits {
        *results = vec![ResolvedType::from_type_string(asserted.clone())];
    }
}

/// What [`try_apply_custom_assert_narrowing`] found beside the class-level
/// narrowing it applied, for the caller to apply on the full resolved types.
#[derive(Default)]
pub(in crate::type_engine) struct CustomAssertOutcome {
    pub type_guard: Option<(TypeGuardKind, bool)>,
    pub asserted_value: Option<PhpType>,
    /// Each assertion to narrow the full resolved types by as a whole,
    /// paired with whether it rules its type out.
    pub asserted_whole: Vec<(PhpType, bool)>,
    pub intersected: bool,
    /// Every class a positive assertion named, so the caller can tell when
    /// nothing the subject holds could have passed it.
    pub asserted_classes: Vec<PhpType>,
}

/// Scalar and pseudo-type assertions (PHPUnit's `assertIsString`,
/// `assertIsObject`, `assertIsArray`, and their negations) name no class, so
/// they cannot be narrowed through `apply_instanceof_*`.  When one is
/// detected, `type_guard` is set to `(kind, exclude)` and the caller applies
/// [`apply_type_guard_inclusion`] / [`apply_type_guard_exclusion`] on the full
/// resolved types instead, matching how the corresponding `is_*()` guard
/// narrows.  The same channel carries a template assertion the call's
/// arguments left unbound, narrowed to the template's declared bound
/// (`object` for `assertInstanceOf($variableClass, $x)`).  When the guard
/// came from a single value (`assertSame(4, $x)`), `asserted_value` holds
/// it for [`narrow_to_asserted_value`] to apply after the guard.
///
/// A positive assertion of a union (`?Dog`, `int|string`) can be met by any
/// of its alternatives, and an array type narrower than `array`
/// (`string[]`, `non-empty-list`) says what the array holds, which the
/// `is_array()` guard would drop.  Neither channel above expresses those,
/// so they are handed back whole in `asserted_whole` for the caller to
/// narrow the full resolved types by.
///
/// `intersected` is set when the assertion proved a class the subject
/// does not nominally implement — PHPUnit's `assertInstanceOf(Node::class,
/// $mock)` on a `MockObject`, where the value really is both at once. The
/// caller has to tag the surviving entries as an intersection; left as a
/// plain list they read as a union, which says the value is one *or* the
/// other and satisfies neither half's declared type.
///
/// Returns `true` when a definite (inclusion-style) narrowing was
/// applied to `results` — see [`ResolvedType::apply_narrowing`]. The
/// scalar/pseudo-type and template-deferral branches signal through
/// `type_guard` instead and do not affect `results` here, so they
/// contribute `false`.
pub(in crate::type_engine) fn try_apply_custom_assert_narrowing(
    expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
    results: &mut Vec<Arc<ClassInfo>>,
    outcome: &mut CustomAssertOutcome,
) -> bool {
    let expr = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    let call = match expr {
        Expression::Call(c) => c,
        _ => return false,
    };
    let info = match extract_call_assertions(call, ctx) {
        Some(info) => info,
        None => return false,
    };
    let mut definite = false;
    for assertion in &info.assertions {
        if assertion.kind != AssertionKind::Always {
            continue;
        }
        if let Some(arg_var) = assertion_subject_key(&assertion.param_name, &info)
            && arg_var == ctx.var_name
        {
            // Not being a `static` that may be a subclass of what is known
            // rules out nothing that is known.
            if assertion.negated
                && !info.static_is_exact
                && assertion.asserted_type.contains_late_bound()
            {
                continue;
            }

            // Resolve the asserted type.  When the type is a template
            // parameter (e.g. `ExpectedType` from `@phpstan-assert
            // ExpectedType $actual`), substitute what the call-site
            // arguments bind it to.
            let mut effective_type =
                resolve_assertion_template_type(&assertion.asserted_type, &info, ctx);

            // `empty` names no type; it is read as the falsy condition
            // [`collect_assert_reexport_conditions`] narrows by.
            if is_empty_keyword(&effective_type) {
                continue;
            }

            // The substitution failed when the effective type is still a
            // template parameter: no argument told the call what it stands
            // for (a `class-string` variable whose class could not be
            // determined, an argument nothing resolves, or a template no
            // parameter names).  All the tag then promises is the
            // template's declared bound — `object` for PHPUnit's
            // `assertInstanceOf($variableClass, $x)` — and a template
            // without one, or a negated tag, promises nothing at all, so
            // the subject keeps the type it had.
            if let TypeKind::Named(n) = effective_type.kind()
                && info.template_params.iter().any(|t| t == n)
            {
                match info.template_param_bounds.get(n) {
                    Some(bound) if !assertion.negated => effective_type = bound.clone(),
                    _ => continue,
                }
            }

            // A class that cannot be loaded has only its name to narrow by,
            // which a list of loaded classes cannot hold.
            if (!assertion.negated && asserted_alternatives(&effective_type).len() > 1)
                || is_array_refinement(&effective_type)
                || super::unloadable_check_target(
                    &effective_type,
                    &super::resolve_narrowing_target(&effective_type, ctx),
                )
                .is_some()
            {
                outcome
                    .asserted_whole
                    .push((effective_type, assertion.negated));
                continue;
            }

            // Scalar / pseudo-type assertions (`assertIsString`,
            // `assertIsObject`, `assertIsArray`, and their `assertIsNot*`
            // negations) are type guards, not class narrowings.  The named
            // pseudo-type resolves to no class, so `apply_instanceof_inclusion`
            // would clear the subject and `apply_instanceof_exclusion` would
            // exclude nothing.  Route them through the type-guard machinery.
            let guard_kind = if assertion.negated {
                scalar_assert_guard_kind(&effective_type)
            } else {
                scalar_inclusion_guard_kind(&effective_type)
            };
            if let Some(kind) = guard_kind {
                outcome.type_guard = Some((kind, assertion.negated));
                if !assertion.negated {
                    outcome.asserted_value = Some(effective_type);
                }
                continue;
            }

            if assertion.negated {
                apply_instanceof_exclusion(&effective_type, ctx, results);
            } else {
                // `apply_instanceof_inclusion` only *grows* a single
                // starting class into two entries through its "keep both"
                // branch — every other path clears and replaces — so
                // growth is the signal that the merge was an
                // intersection.
                let before = results.len();
                outcome.asserted_classes.push(effective_type.clone());
                definite |= apply_instanceof_inclusion(&effective_type, false, ctx, results);
                outcome.intersected |= before <= 1 && results.len() > before;
            }
        }
    }
    definite
}

/// Collect argument expressions that an assert-style call proves to be
/// `true` or `false` by re-exporting an inner condition.
///
/// PHPUnit's `assertTrue()` carries `@phpstan-assert true $condition` and
/// `assertFalse()` carries `@phpstan-assert false $condition` (the
/// `@psalm-assert` spelling is treated identically).  When the matching
/// argument is itself a boolean condition expression (e.g.
/// `property_exists($model, 'value')`), asserting that it is `true` /
/// `false` is equivalent to entering an `if` guarded by that condition.
///
/// Returns each such argument expression paired with the polarity the
/// assertion proves: `true` means the expression is proven true (apply
/// truthy condition narrowing), `false` means proven false (apply the
/// inverse).  The caller feeds each expression into the standard
/// condition-narrowing pipeline so every guard form (`instanceof`,
/// `is_*`, `property_exists`, null checks, …) is honoured uniformly.
pub(in crate::type_engine) fn collect_assert_reexport_conditions<'a>(
    expr: &'a Expression<'a>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<(&'a Expression<'a>, bool)> {
    let expr = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    let Expression::Call(call) = expr else {
        return Vec::new();
    };
    let Some(info) = extract_call_assertions(call, ctx) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for assertion in &info.assertions {
        if assertion.kind != AssertionKind::Always {
            continue;
        }
        // Only a bare `true` / `false` literal assertion re-exports a
        // condition.  `@phpstan-assert true $c` (negated `!true` ⇒ false)
        // proves the argument true; `@phpstan-assert false $c` proves it
        // false.  `@phpstan-assert empty $c` proves it falsy, which is
        // what the condition `$c` being false narrows it to.
        let asserted = resolve_assertion_template_type(&assertion.asserted_type, &info, ctx);
        let asserts_true = if asserted.is_true() {
            !assertion.negated
        } else if asserted.is_false() || is_empty_keyword(&asserted) {
            assertion.negated
        } else {
            continue;
        };
        if let Some(arg_expr) =
            assertion_arg_expression(info.argument_list, &assertion.param_name, &info.parameters)
        {
            out.push((arg_expr, asserts_true));
        }
    }
    out
}

/// The class PHPUnit declares its assertions on.
const PHPUNIT_ASSERT_FQN: &str = "PHPUnit\\Framework\\Assert";

/// The check a PHPUnit assertion without `@phpstan-assert` proves.
///
/// PHPUnit declares no `@phpstan-assert` on these, so the name of a method
/// declared on `PHPUnit\Framework\Assert` is the only signal.  PHPStan's
/// PHPUnit extension reads them the same way, as the check each assertion
/// stands for.
pub(in crate::type_engine) enum PhpunitAssertion<'a> {
    /// `assertSame()` / `assertNotSame()`: `$expected === $actual`, or
    /// `!==` when not `identical`.
    Same {
        expected: &'a Expression<'a>,
        actual: &'a Expression<'a>,
        identical: bool,
    },
    /// `assertCount()` / `assertNotCount()`:
    /// `count($haystack) === $expected`, or `!==` when not `equal`.
    Count {
        expected: &'a Expression<'a>,
        haystack: &'a Expression<'a>,
        equal: bool,
    },
    /// `assertArrayHasKey()` / `assertArrayNotHasKey()`:
    /// `array_key_exists($key, $array)`, negated when not `present`.
    HasKey {
        key: &'a Expression<'a>,
        array: &'a Expression<'a>,
        present: bool,
    },
    /// `assertNotEmpty()` / `assertEmpty()`: `!empty($actual)`, which is
    /// `$actual` being truthy, or falsy when `empty`.
    Truthy {
        actual: &'a Expression<'a>,
        empty: bool,
    },
}

/// Recognise a call to one of the PHPUnit assertions in
/// [`PhpunitAssertion`].
pub(in crate::type_engine) fn phpunit_assertion<'a>(
    call: &'a Call<'a>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpunitAssertion<'a>> {
    let (selector, argument_list) = match call {
        Call::StaticMethod(static_call) => (&static_call.method, &static_call.argument_list),
        Call::Method(method_call) => (&method_call.method, &method_call.argument_list),
        _ => return None,
    };
    let ClassLikeMemberSelector::Identifier(ident) = selector else {
        return None;
    };
    let method_name = bytes_to_str(ident.value);
    let lower = method_name.to_ascii_lowercase();
    if !matches!(
        lower.as_str(),
        "assertsame"
            | "assertnotsame"
            | "assertcount"
            | "assertnotcount"
            | "assertarrayhaskey"
            | "assertarraynothaskey"
            | "assertempty"
            | "assertnotempty"
    ) {
        return None;
    }
    let class_info = match call {
        Call::StaticMethod(static_call) => resolve_static_receiver_class(static_call.class, ctx)?,
        Call::Method(method_call) => resolve_instance_receiver_class(method_call.object, ctx)?,
        _ => return None,
    };
    let (method, declaring) = find_method_in_chain_where(
        &class_info,
        method_name,
        ctx.file.class_loader,
        &|_| true,
        &mut Vec::new(),
        0,
    )?;
    if declaring != PHPUNIT_ASSERT_FQN {
        return None;
    }
    let arg = |name: &str| assertion_arg_expression(argument_list, name, &method.parameters);
    Some(match lower.as_str() {
        "assertsame" | "assertnotsame" => PhpunitAssertion::Same {
            expected: arg("$expected")?,
            actual: arg("$actual")?,
            identical: lower == "assertsame",
        },
        "assertcount" | "assertnotcount" => PhpunitAssertion::Count {
            expected: arg("$expectedCount")?,
            haystack: arg("$haystack")?,
            equal: lower == "assertcount",
        },
        "assertempty" | "assertnotempty" => PhpunitAssertion::Truthy {
            actual: arg("$actual")?,
            empty: lower == "assertempty",
        },
        _ => PhpunitAssertion::HasKey {
            key: arg("$key")?,
            array: arg("$array")?,
            present: lower == "assertarrayhaskey",
        },
    })
}

/// Return the call-site argument expression bound to `param_name`.
///
/// Unlike [`find_assertion_arg_variable`], which reduces the argument to a
/// subject key (and so discards non-subject expressions like nested
/// calls), this returns the raw expression so the caller can treat it as a
/// re-exported condition.
fn assertion_arg_expression<'a>(
    argument_list: &'a ArgumentList<'a>,
    param_name: &str,
    parameters: &[crate::types::ParameterInfo],
) -> Option<&'a Expression<'a>> {
    let param_idx = parameters.iter().position(|p| p.name == param_name)?;
    argument_for_parameter(argument_list, param_idx, param_name)
}

/// The argument expression a call passes to the parameter at `param_idx`
/// named `param_name` (with its `$`).
///
/// A named argument binds by name wherever it sits in the list; a
/// positional one only reaches the parameter at its own index, and only
/// before the first named argument.
fn argument_for_parameter<'a>(
    argument_list: &'a ArgumentList<'a>,
    param_idx: usize,
    param_name: &str,
) -> Option<&'a Expression<'a>> {
    let bare = param_name.strip_prefix('$').unwrap_or(param_name);
    let mut positional = None;
    for (index, arg) in argument_list.arguments.iter().enumerate() {
        match arg {
            Argument::Named(named) if bytes_to_str(named.name.value) == bare => {
                return Some(named.value);
            }
            Argument::Positional(pos) if index == param_idx => positional = Some(pos.value),
            _ => {}
        }
    }
    positional
}

/// Report whether a call expression carries an unconditional not-null
/// assertion (`@phpstan-assert !null $param`, e.g. PHPUnit's
/// `assertNotNull`) whose argument resolves to `ctx.var_name`.
///
/// The class-based [`apply_instanceof_exclusion`] cannot remove the `null`
/// pseudo-type (it isn't a class), so callers use this to strip `null` from
/// a subject's [`ResolvedType`] list directly.  Returns `true` when such an
/// assertion applies to the current subject.
pub(in crate::type_engine) fn call_asserts_not_null(
    expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> bool {
    let expr = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    let Expression::Call(call) = expr else {
        return false;
    };
    let Some(info) = extract_call_assertions(call, ctx) else {
        return false;
    };
    info.assertions.iter().any(|assertion| {
        assertion.kind == AssertionKind::Always
            && assertion.negated
            && assertion.asserted_type.is_null()
            && find_assertion_arg_variable(
                info.argument_list,
                &assertion.param_name,
                &info.parameters,
            )
            .as_deref()
                == Some(ctx.var_name)
    })
}

/// If `asserted_type` is a template parameter name, resolve it to a
/// concrete type using the call-site arguments and template bindings.
///
/// For example, given:
///   `@template ExpectedType of object`
///   `@param class-string<ExpectedType> $expected`
///   `@phpstan-assert ExpectedType $actual`
///   Call: `Assert::assertFoobar(Foobar::class, $obj)`
///
/// The asserted type `ExpectedType` is resolved to `Foobar` by:
///   1. Finding `ExpectedType` in `template_params`
///   2. Looking up its binding: `("ExpectedType", "$expected")`
///   3. Finding positional index of `$expected` in `parameters`
///   4. Reading the call-site argument at that index: `Foobar::class`
///   5. Extracting the class name `Foobar`
///
/// A conditional tag (`($allow_null is true ? string|null : string)`) is
/// first decided against the call's arguments, falling back to the
/// parameters' defaults, the way a conditional return type is.
///
/// Returns the original type unchanged when it is not a template param
/// or when the concrete type cannot be determined.
fn resolve_assertion_template_type(
    asserted_type: &PhpType,
    info: &CallAssertionInfo<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> PhpType {
    let bound;
    let asserted_type = match &info.self_refs {
        Some((declaring, called)) if asserted_type.contains_self_ref() => {
            bound = asserted_type.replace_self_exact(declaring, &PhpType::named(*called));
            &bound
        }
        _ => asserted_type,
    };
    let receiver_bound;
    let asserted_type = if info.receiver_subs.is_empty() {
        asserted_type
    } else {
        receiver_bound = asserted_type.substitute(&info.receiver_subs);
        &receiver_bound
    };
    // `key-of<self::KEYS>` is the union of the constant's keys.
    let evaluated;
    let asserted_type = match asserted_type
        .contains_unevaluated_operator()
        .then(|| {
            crate::type_engine::call_resolution::evaluate_constant_operands(
                asserted_type,
                &ctx.as_resolution_ctx(),
            )
        })
        .flatten()
    {
        Some(ty) => {
            evaluated = ty;
            &evaluated
        }
        None => asserted_type,
    };
    if let TypeKind::Conditional(_) = asserted_type.kind() {
        return match decide_assertion_conditional(asserted_type, info, ctx) {
            Some(decided) if !matches!(decided.kind(), TypeKind::Conditional(_)) => {
                resolve_assertion_template_type(&decided, info, ctx)
            }
            _ => asserted_type.clone(),
        };
    }
    let callee = TemplateCallee {
        parameters: &info.parameters,
        template_bindings: &info.template_bindings,
        template_param_bounds: &info.template_param_bounds,
        namespace: info.default_namespace.as_deref(),
        self_class: None,
        this_type: None,
    };
    match asserted_type.kind() {
        TypeKind::Named(n) if info.template_params.iter().any(|t| t == n) => {
            template_argument_at_call(n, &callee, info.argument_list, ctx, &mut None)
                .unwrap_or_else(|| asserted_type.clone())
        }
        // A template named inside another type (`iterable<T>`) binds the
        // same way, leaving any the call does not bind as written.
        _ => bind_call_templates(
            asserted_type,
            &info.template_params,
            &callee,
            info.argument_list,
            ctx,
        ),
    }
}

/// The branch of a conditional assertion type the call's arguments select.
fn decide_assertion_conditional(
    conditional: &PhpType,
    info: &CallAssertionInfo<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    use crate::type_engine::conditional_resolution::{
        ConditionalClassContext, TemplateContext, resolve_conditional_with_text_args_and_defaults,
    };
    let arg_texts = crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast(
        info.argument_list,
        ctx.file.content,
    );
    let text_args = arg_texts.join(", ");
    let rctx = ctx.as_resolution_ctx();
    let arg_ty_resolver = |t: &str| crate::Backend::resolve_arg_text_to_type(t, &rctx);
    let default_ty_resolver = |t: &str, namespace: Option<&str>| {
        crate::Backend::resolve_arg_text_to_type(t, &rctx.written_in(namespace))
    };
    let var_resolver = crate::type_engine::variable::resolution::build_var_resolver_from_ctx(ctx);
    let current_class = ctx.current_class.fqn();
    let tpl = TemplateContext {
        defaults: None,
        params: &info.template_params,
        bindings: &info.template_bindings,
        arg_type_resolver: Some(&arg_ty_resolver),
        default_type_resolver: Some(&default_ty_resolver),
        this_type: None,
        subs: None,
    };
    resolve_conditional_with_text_args_and_defaults(
        conditional,
        &info.parameters,
        &text_args,
        Some(&var_resolver),
        ConditionalClassContext {
            calling: Some(&current_class),
            declaring: None,
            written_class: Some(&|name: &str| ctx.written_names().resolve_class(name)),
            namespace: info.default_namespace.as_deref(),
        },
        ctx.file.class_loader,
        &tpl,
    )
}

/// `asserted` with each of the callee's own `@template` parameters replaced
/// by the type the call's arguments bind it to.
///
/// [`resolve_assertion_template_type`] answers the case where the tag names
/// the template bare; a tag can also name it inside another type
/// (`@phpstan-assert-if-true ReflectionClass<T> $this`), and the argument
/// binds it just the same.  A template the call leaves unbound stays as
/// written.  `template_params` are the callee's own templates.
pub(in crate::type_engine) fn bind_call_templates(
    asserted: &PhpType,
    template_params: &[Atom],
    callee: &TemplateCallee<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> PhpType {
    if template_params.is_empty() {
        return asserted.clone();
    }
    let mut argument_bindings = None;
    let mut subs = std::collections::HashMap::new();
    for tpl in template_params {
        if !asserted.references_any_template_param(&[tpl.to_string()]) {
            continue;
        }
        if let Some(bound) =
            template_argument_at_call(tpl, callee, argument_list, ctx, &mut argument_bindings)
        {
            subs.insert(tpl.to_string(), bound);
        }
    }
    if subs.is_empty() {
        asserted.clone()
    } else {
        asserted.substitute(&subs)
    }
}

/// The type a call binds the template `tpl_name` to.
///
/// A `class-string<T>` argument names the class directly and is read off
/// here, including a variable the walker's scope holds a class-string in.
/// Every other binding site (`@param T $expected` taking `4`, an array of
/// `T`, a generic wrapper) goes through the binder every call-site
/// template substitution shares, which runs once per call and is kept in
/// `argument_bindings` for the call's other templates.
fn template_argument_at_call(
    tpl_name: &str,
    callee: &TemplateCallee<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
    argument_bindings: &mut Option<std::collections::HashMap<String, PhpType>>,
) -> Option<PhpType> {
    if let Some(class) = class_string_template_argument(tpl_name, callee, argument_list, ctx) {
        return Some(class);
    }
    argument_bindings
        .get_or_insert_with(|| {
            let arg_texts =
                crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast(
                    argument_list,
                    ctx.file.content,
                );
            let arg_refs: Vec<&str> = arg_texts.iter().map(String::as_str).collect();
            let walker_types =
                crate::type_engine::variable::rhs_resolution::walker_arg_types(argument_list, ctx);
            bind_template_args(
                callee,
                &arg_refs,
                Some(&walker_types),
                &ctx.as_resolution_ctx(),
            )
        })
        .get(tpl_name)
        .cloned()
}

/// The class a call binds the template `tpl_name` to, read off the
/// `class-string<T>` argument its binding names.
fn class_string_template_argument(
    tpl_name: &str,
    callee: &TemplateCallee<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    // Find the parameter name that binds this template param.
    let bound_param = callee
        .template_bindings
        .iter()
        .find(|(tpl, _)| tpl == tpl_name)
        .map(|(_, param)| param.as_str())?;

    // Find the positional index of that parameter.
    let param_idx = callee
        .parameters
        .iter()
        .position(|p| p.name == bound_param)?;

    // A parameter that takes the template's value itself (`@param T
    // $expected`) binds `T` to whatever the argument is, so `Foo::class`
    // there binds the class-string, not the class it names.
    let takes_the_value = callee.parameters[param_idx]
        .type_hint
        .as_ref()
        .is_some_and(|hint| {
            let hint = hint.non_null_type().unwrap_or_else(|| hint.clone());
            hint.union_members()
                .iter()
                .any(|member| matches!(member.kind(), TypeKind::Named(n) if n == tpl_name))
        });
    if takes_the_value {
        return None;
    }

    let arg_expr = argument_for_parameter(argument_list, param_idx, bound_param)?;

    // Try to extract a class name from the argument expression.
    if let Some(class_name) = extract_class_string_from_expr(arg_expr) {
        let fqn = ctx.written_names().resolve_class(&class_name);
        return Some(PhpType::named(atom(&fqn)));
    }

    // A variable holding a class name, read like any other variable: from
    // the walker's scope while the walker drives this narrowing, else
    // walked to at the argument itself, so a later reassignment of the
    // variable does not fold back into the assertion.
    if let Expression::Variable(Variable::Direct(dv)) = arg_expr {
        let targets =
            crate::type_engine::variable::class_string_resolution::resolve_class_string_targets(
                bytes_to_str(dv.name),
                arg_expr.span().start.offset,
                ctx,
            );
        if let Some(first) = targets.first() {
            return Some(PhpType::named(first.fqn()));
        }
    }

    None
}

/// Unwrap parentheses and a single `!` prefix from a condition,
/// returning `(inner_expr, negated)`.
pub(in crate::type_engine) fn unwrap_condition_negation<'b>(
    expr: &'b Expression<'b>,
) -> (&'b Expression<'b>, bool) {
    match expr {
        Expression::Parenthesized(inner) => unwrap_condition_negation(inner.expression),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            let (inner, already_negated) = unwrap_condition_negation(prefix.operand);
            (inner, !already_negated)
        }
        _ => (expr, false),
    }
}

/// Cancel pairs of `!` off a condition, returning the equivalent
/// expression the AST already holds.
///
/// `!(!$user)` is `$user` and `!(!(!$user))` is `!$user`, so folding the
/// chain leaves each spelling in the polarity its extractor recognises.
/// Without it the outer `!` is a node no guard extractor matches, and a
/// condition that says exactly what `if ($user)` says narrows nothing.
/// Blade's `@unless (!$user)` compiles to the doubly negated form, so this
/// is a shape people write without meaning to.
///
/// Parentheses are transparent, since they change no meaning here.
pub(in crate::type_engine) fn fold_negation_pairs<'b>(
    expr: &'b Expression<'b>,
) -> &'b Expression<'b> {
    /// The operand of `expr` when it is a logical `!`.
    fn not_operand<'b>(expr: &'b Expression<'b>) -> Option<&'b Expression<'b>> {
        match expr {
            Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
                Some(crate::parser::unwrap_parens(prefix.operand))
            }
            _ => None,
        }
    }

    let mut current = crate::parser::unwrap_parens(expr);
    while let Some(once) = not_operand(current) {
        match not_operand(once) {
            Some(twice) => current = twice,
            None => break,
        }
    }
    current
}

/// The subject key an assertion tag names at the call site.
///
/// Most tags name a parameter (`@phpstan-assert Foo $value`), so the
/// subject is whichever argument was bound to it — that is
/// [`find_assertion_arg_variable`]. A tag can instead reach through a
/// member: `@phpstan-assert bool $this->resolved` promises something
/// about the object the call was made on, and `@phpstan-assert Foo
/// $value->inner` about a path below an argument. Both are written from
/// inside the callee, so the leading variable is rewritten to whatever
/// stands in its place at the call site and the rest of the path is
/// carried over unchanged.
///
/// Returns `None` when the leading variable has no counterpart here (a
/// `$this->…` tag on a static call, a receiver that is not a plain
/// variable, an argument that was not written).
pub(in crate::type_engine) fn assertion_subject_key(
    param_name: &str,
    info: &CallAssertionInfo<'_>,
) -> Option<String> {
    let Some(split) = param_name.find(['-', '[', ':']) else {
        if param_name == "$this" {
            return info.receiver_key.clone();
        }
        return find_assertion_arg_variable(info.argument_list, param_name, &info.parameters);
    };
    let (root, rest) = param_name.split_at(split);
    let base = match root {
        "$this" => info.receiver_key.clone()?,
        param => find_assertion_arg_variable(info.argument_list, param, &info.parameters)?,
    };
    Some(format!("{base}{rest}"))
}

/// Given a function's argument list and a parameter name (with `$`
/// prefix), find the subject key passed at that parameter's position.
///
/// Returns the subject key for a direct variable (`$var`), a property
/// path (`$arg->value`), or an array access (`$stmts["0"]`) so that
/// assertion narrowing applies to non-variable subjects, not just plain
/// variables.
pub(in crate::type_engine) fn find_assertion_arg_variable(
    argument_list: &ArgumentList<'_>,
    param_name: &str,
    parameters: &[crate::types::ParameterInfo],
) -> Option<String> {
    let param_idx = parameters.iter().position(|p| p.name == param_name)?;
    expr_to_subject_key(argument_for_parameter(
        argument_list,
        param_idx,
        param_name,
    )?)
}

/// The subject `$x` of a `$x ?? null` passed for `param_name`, for a tag
/// whose type rules `null` out ([`assertion_rules_out_null`]): where the
/// tag holds, the fallback was not taken, so the value checked was `$x`.
pub(in crate::type_engine) fn null_fallback_assertion_arg(
    argument_list: &ArgumentList<'_>,
    param_name: &str,
    parameters: &[crate::types::ParameterInfo],
) -> Option<String> {
    let param_idx = parameters.iter().position(|p| p.name == param_name)?;
    let arg = argument_for_parameter(argument_list, param_idx, param_name)?;
    let subject = super::builtin_checks::strip_null_fallback(arg);
    if std::ptr::eq(subject, arg) {
        return None;
    }
    expr_to_subject_key(subject)
}

/// Whether a tag asserting `asserted` (ruled out when `exclude`) proves the
/// value is not `null`.  Ruling a union out rules each member out, `null`
/// among them for the `!=null|''` of Laravel's `filled()`.
pub(in crate::type_engine) fn assertion_rules_out_null(asserted: &PhpType, exclude: bool) -> bool {
    if exclude {
        asserted.has_null_member()
    } else {
        !asserted.accepts_null() && !asserted.is_mixed()
    }
}

/// Every subject key a tag on `param_name` names at the call site.
///
/// A variadic parameter collects every positional argument from its
/// position on, so an assertion about it is an assertion about each of
/// them. Anything else names at most the one argument
/// [`find_assertion_arg_variable`] finds.
pub(in crate::type_engine) fn find_assertion_arg_variables(
    argument_list: &ArgumentList<'_>,
    param_name: &str,
    parameters: &[crate::types::ParameterInfo],
) -> Vec<String> {
    // A tag about a path read off a parameter (`$a->foo`) is about the same
    // path read off whatever was passed for it.
    if let Some(split) = param_name.find(['-', '[', ':']) {
        let (root, rest) = param_name.split_at(split);
        return find_assertion_arg_variable(argument_list, root, parameters)
            .map(|base| format!("{base}{rest}"))
            .into_iter()
            .collect();
    }
    let Some(param_idx) = parameters.iter().position(|p| p.name == param_name) else {
        return Vec::new();
    };
    if !parameters[param_idx].is_variadic {
        return find_assertion_arg_variable(argument_list, param_name, parameters)
            .into_iter()
            .collect();
    }
    // An unpacked `...$rest` hands over a whole array, not one value the
    // tag could speak for.
    argument_list
        .arguments
        .iter()
        .skip(param_idx)
        .filter_map(|arg| match arg {
            Argument::Positional(pos) if pos.ellipsis.is_none() => expr_to_subject_key(pos.value),
            _ => None,
        })
        .collect()
}

/// The `@phpstan-assert-if-true` / `-if-false` tags (a `($p is T ? true :
/// false)` return among them) of the named callable `callback` hands over,
/// with its parameter list: a callable string (`'is_foo'`), a first-class
/// callable (`isFoo(...)`, `$checker->isFoo(...)`, `Checker::isFoo(...)`),
/// a variable holding one of those or a closure, or an object whose class
/// declares `__invoke()`.
///
/// `None` for anything else, for a callable that asserts nothing, and for
/// one with templates of its own, which only a call's arguments bind.
pub(in crate::type_engine) fn callable_assertions(
    callback: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<(Vec<TypeAssertion>, SharedVec<ParameterInfo>)> {
    let from_function = |name: &str, offset: u32| {
        let func = ctx.function_loader()?(name, offset)?;
        func.template_params.is_empty().then_some(())?;
        Some((func.type_assertions, func.parameters))
    };
    let from_method = |class: &ClassInfo, method_name: &str| {
        let (method, _) = find_assertion_method_in_chain(
            class,
            method_name,
            ctx.file.class_loader,
            &mut Vec::new(),
            0,
        )?;
        method.template_params().is_empty().then_some(())?;
        Some((method.type_assertions().to_vec(), method.parameters.clone()))
    };
    let selector_name = |selector: &ClassLikeMemberSelector<'_>| match selector {
        ClassLikeMemberSelector::Identifier(ident) => Some(bytes_to_str(ident.value).to_string()),
        _ => None,
    };
    let found = match crate::parser::unwrap_parens(callback) {
        Expression::Literal(Literal::String(s)) => {
            let name = crate::atom::literal_bytes_to_str(s.value?)?;
            if name.contains("::") {
                return None;
            }
            from_function(name.trim_start_matches('\\'), callback.span().start.offset)
        }
        Expression::Variable(Variable::Direct(dv)) => {
            let func = function_held_by(bytes_to_str(dv.name), callback.span().start.offset, ctx)?;
            func.template_params.is_empty().then_some(())?;
            Some((func.type_assertions, func.parameters))
        }
        Expression::PartialApplication(PartialApplication::Function(fa)) => {
            let Expression::Identifier(ident) = fa.function else {
                return None;
            };
            from_function(bytes_to_str(ident.value()), fa.function.span().start.offset)
        }
        Expression::PartialApplication(PartialApplication::StaticMethod(sma)) => {
            let class = resolve_static_receiver_class(sma.class, ctx)?;
            from_method(&class, &selector_name(&sma.method)?)
        }
        Expression::PartialApplication(PartialApplication::Method(ma)) => {
            let class = resolve_instance_receiver_class(ma.object, ctx)?;
            from_method(&class, &selector_name(&ma.method)?)
        }
        Expression::Instantiation(new) => {
            let class = resolve_static_receiver_class(new.class, ctx)?;
            from_method(&class, "__invoke")
        }
        _ => None,
    }?;
    (!found.0.is_empty()).then_some(found)
}

/// Split `subject`, handed to the parameter `param_name` of a callable
/// carrying `assertions`, into the part a `true` result keeps (`None` when
/// it can never return `true`) and whether it can return `false`.
///
/// Each runtime member is judged on its own. An `-if-true T` tag rules out
/// `true` for a member with nothing in common with `T`, and, unless it is
/// the one-way `=T` form, rules out `false` for a member that is all `T`;
/// `-if-false` mirrors it.
/// `None` when no `-if-true` / `-if-false` tag names the parameter.
pub(in crate::type_engine) fn split_by_assertions(
    assertions: &[TypeAssertion],
    param_name: &str,
    subject: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<(Option<PhpType>, bool)> {
    let relevant: Vec<&TypeAssertion> = assertions
        .iter()
        .filter(|a| a.param_name == param_name && a.kind != AssertionKind::Always)
        .collect();
    if relevant.is_empty() {
        return None;
    }
    let mut kept: Vec<PhpType> = Vec::new();
    let mut may_reject = false;
    for member in split_into_runtime_members(subject) {
        let mut can_be_true = true;
        let mut can_be_false = true;
        let mut true_part = member.clone();
        for assertion in &relevant {
            let (inside, outside) =
                split_member_by_type(&member, &assertion.asserted_type, class_loader);
            let (holds, fails) = if assertion.negated {
                (outside.then(|| member.clone()), inside.is_some())
            } else {
                (inside, outside)
            };
            // An `=T` tag says nothing about the opposite outcome.
            let fails = fails || assertion.is_equality;
            match assertion.kind {
                AssertionKind::IfTrue => match holds {
                    Some(holds) => {
                        true_part = holds;
                        can_be_false &= fails;
                    }
                    None => can_be_true = false,
                },
                AssertionKind::IfFalse => match holds {
                    Some(_) => can_be_true &= fails,
                    None => can_be_false = false,
                },
                AssertionKind::Always => {}
            }
        }
        may_reject |= can_be_false || !can_be_true;
        if can_be_true && !kept.contains(&true_part) {
            kept.push(true_part);
        }
    }
    let kept = match kept.len() {
        0 => None,
        1 => kept.pop(),
        _ => Some(PhpType::join_runtime_value_types(kept)),
    };
    Some((kept, may_reject))
}

/// The part of the single runtime type `member` that is also `asserted`
/// (`None` when they share nothing), and whether any of `member` lies
/// outside it.  Two types neither of which contains the other are kept
/// whole on both sides unless they plainly share no value (an `int` and a
/// `string`, a class and a scalar).
fn split_member_by_type(
    member: &PhpType,
    asserted: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> (Option<PhpType>, bool) {
    let mut inside: Vec<PhpType> = Vec::new();
    for alternative in asserted_alternatives(asserted) {
        if is_subtype_of_typed(member, &alternative, class_loader) {
            return (Some(member.clone()), false);
        }
        if is_subtype_of_typed(&alternative, member, class_loader) {
            inside.push(alternative);
        } else if !plainly_disjoint(member, &alternative)
            && !unrelated_classes(member, &alternative, class_loader)
        {
            inside.push(member.clone());
        }
    }
    // No alternative holds all of `member`, so some of it lies outside.
    if inside.contains(member) {
        return (Some(member.clone()), true);
    }
    let inside = match inside.len() {
        0 => None,
        1 => inside.pop(),
        _ => Some(PhpType::join_runtime_value_types(inside)),
    };
    (inside, true)
}

/// Whether `a` and `b` name classes no object can be an instance of both.
fn unrelated_classes(a: &PhpType, b: &PhpType, class_loader: &ResolvedClassLoader<'_>) -> bool {
    let load = |ty: &PhpType| {
        let name = ty
            .base_name()
            .filter(|n| crate::php_type::is_class_like_name(n))?;
        class_loader(Fqn::new(name))
    };
    matches!((load(a), load(b)), (Some(a), Some(b)) if !can_share_instance(&a, &b))
}

/// Whether no value is both an `a` and a `b`, judged by kind alone: two
/// different scalar kinds, or a scalar and an object.
fn plainly_disjoint(a: &PhpType, b: &PhpType) -> bool {
    fn kind_of(ty: &PhpType) -> Option<u8> {
        if ty.is_mixed() {
            None
        } else if ty.is_null() {
            Some(0)
        } else if ty.is_bool() || ty.is_true() || ty.is_false() {
            Some(1)
        } else if ty.is_int_subtype() {
            Some(2)
        } else if ty.is_float_subtype() {
            Some(3)
        } else if ty.is_string_subtype() {
            Some(4)
        } else if ty.is_array_like() {
            Some(5)
        } else if ty.is_object_like() {
            Some(6)
        } else {
            None
        }
    }
    matches!((kind_of(a), kind_of(b)), (Some(x), Some(y)) if x != y)
}

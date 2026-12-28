//! Resolving a method call's return type against one fully determined
//! owner class, shared by instance and static calls: template
//! substitution, conditional return types, and reading the method body
//! when its declaration says too little.

use std::collections::HashMap;

use mago_syntax::cst::*;

use crate::Backend;
use crate::class_lookup::ResolvedClassLoader;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, MethodInfo, ResolvedType};

use crate::type_engine::call_resolution::{
    CallScope, CalledMethod, MethodReturnCtx, UNKNOWN_ARGS, typed_magic_call_handler,
};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::variable::resolution::build_var_resolver_from_ctx;

use super::calls::resolve_return_type;
use super::{resolve_rhs_expression, resolved_type_with_lookup};

/// Resolve a method's PHPStan conditional return type against the call-site
/// arguments, returning the winning branch's type when it is definite and
/// informative.
///
/// The returned type has template substitutions applied, `self`/`static`/
/// `$this` replaced (via the `replace_self` closure, which differs between the
/// instance and static call paths), and any conditionals nested inside the
/// winning branch collapsed.  Returns `None` when the method has no
/// conditional return type or the condition cannot be decided from the
/// arguments, in which case the caller falls back to the native return
/// type so the full union (including scalar/`array` members) is preserved.
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_conditional_return_for_call(
    method_ref: Option<&crate::types::MethodInfo>,
    text_args: &str,
    var_resolver: crate::type_engine::conditional_resolution::VarClassStringResolver<'_>,
    call_site: crate::type_engine::conditional_resolution::ConditionalClassContext<'_>,
    owner: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    template_subs: &HashMap<String, PhpType>,
    arg_type_resolver: crate::type_engine::conditional_resolution::ArgTypeResolver<'_>,
    default_type_resolver: crate::type_engine::conditional_resolution::DefaultTypeResolver<'_>,
    replace_self: impl Fn(&PhpType) -> PhpType,
    receiver_type: Option<&PhpType>,
) -> Option<PhpType> {
    let method = method_ref?;
    let cond = method.conditional_return()?;
    // `(T is static ? T : static)` tests against the class the call binds
    // `static` to, so the keywords are bound before the condition is read.
    let self_bound = cond.contains_self_ref().then(|| replace_self(cond));
    let cond = self_bound.as_ref().unwrap_or(cond);
    let site = CallConditionSite {
        text_args,
        var_resolver,
        call_site,
        owner,
        class_loader,
        template_subs,
        arg_type_resolver,
        default_type_resolver,
        receiver_type,
    };
    let resolved = site.decide(method, cond)?;
    let params = method.parameters.as_slice();
    let class_ctx = site.class_ctx(method);
    let class_values = site.class_values(method);
    let this_type = site.this_type();
    let substituted = if template_subs.is_empty() {
        resolved
    } else {
        resolved.substitute(template_subs)
    };
    let substituted = if substituted.contains_self_ref() {
        replace_self(&substituted)
    } else {
        substituted
    };
    // Collapse any conditionals nested inside the winning branch.
    let collapsed = if substituted.contains_conditional() {
        let tpl2 = crate::type_engine::conditional_resolution::TemplateContext {
            defaults: Some(class_values.as_ref()),
            params: method.template_params(),
            bindings: method.template_bindings(),
            arg_type_resolver,
            default_type_resolver,
            this_type: Some(&this_type),
            subs: None,
        };
        crate::type_engine::conditional_resolution::evaluate_nested_conditionals_text(
            &substituted,
            params,
            text_args,
            var_resolver,
            class_ctx,
            class_loader,
            &tpl2,
        )
    } else {
        substituted
    };
    Some(collapsed)
}

/// What a call site offers for deciding a conditional type the called
/// method declares: its arguments, the owner it was resolved against, and
/// the template bindings the call made.
struct CallConditionSite<'a> {
    text_args: &'a str,
    var_resolver: crate::type_engine::conditional_resolution::VarClassStringResolver<'a>,
    call_site: crate::type_engine::conditional_resolution::ConditionalClassContext<'a>,
    owner: &'a ClassInfo,
    class_loader: &'a ResolvedClassLoader<'a>,
    template_subs: &'a HashMap<String, PhpType>,
    arg_type_resolver: crate::type_engine::conditional_resolution::ArgTypeResolver<'a>,
    default_type_resolver: crate::type_engine::conditional_resolution::DefaultTypeResolver<'a>,
    receiver_type: Option<&'a PhpType>,
}

impl<'a> CallConditionSite<'a> {
    fn class_ctx(
        &self,
        method: &'a MethodInfo,
    ) -> crate::type_engine::conditional_resolution::ConditionalClassContext<'a> {
        crate::type_engine::conditional_resolution::ConditionalClassContext {
            declaring: Some(self.owner.fqn().as_str()),
            namespace: method.default_namespace(),
            ..self.call_site
        }
    }

    fn class_values(&self, method: &MethodInfo) -> std::borrow::Cow<'a, HashMap<String, PhpType>> {
        crate::inheritance::class_scoped_template_values(
            self.template_subs,
            method.template_params(),
        )
    }

    /// A receiver narrowed below its class (an enum down to some of its
    /// cases) decides a `$this is self::A` condition by what it narrowed to.
    fn this_type(&self) -> PhpType {
        self.receiver_type.cloned().unwrap_or_else(|| {
            crate::type_engine::conditional_resolution::receiver_type_for_condition(
                self.owner.fqn().as_str(),
                &self.owner.template_params,
                self.template_subs,
            )
        })
    }

    /// The branch of `cond`, a conditional `method` declares, that the
    /// call's arguments select (an omitted one by its default), before the
    /// call's template bindings are substituted into it.  `None` when they
    /// settle neither branch.
    fn decide(&self, method: &'a MethodInfo, cond: &PhpType) -> Option<PhpType> {
        let bound_cond =
            crate::type_engine::conditional_resolution::bind_callable_condition_templates(
                cond,
                self.template_subs,
            );
        let cond = bound_cond.as_ref().unwrap_or(cond);
        let class_values = self.class_values(method);
        let this_type = self.this_type();
        // A template the call's own arguments bound is judged by that
        // binding, which splits an argument the condition leaves open
        // between the branches.  One whose argument was left out is decided
        // by the parameter's default instead, so it is not handed over.
        let argument_subs =
            argument_bound_template_subs(method, self.text_args, self.template_subs);
        let tpl = crate::type_engine::conditional_resolution::TemplateContext {
            defaults: Some(class_values.as_ref()),
            params: method.template_params(),
            bindings: method.template_bindings(),
            arg_type_resolver: self.arg_type_resolver,
            default_type_resolver: self.default_type_resolver,
            this_type: Some(&this_type),
            subs: argument_subs.as_ref(),
        };
        crate::type_engine::conditional_resolution::resolve_conditional_with_text_args_and_defaults(
            cond,
            &method.parameters,
            self.text_args,
            self.var_resolver,
            self.class_ctx(method),
            self.class_loader,
            &tpl,
        )
    }

    /// `ty` with every conditional in it replaced by the branch the call
    /// selects, or by the union of both branches where it selects neither.
    fn decide_all(&self, method: &'a MethodInfo, ty: &PhpType) -> PhpType {
        if !ty.contains_conditional() {
            return ty.clone();
        }
        match ty.raw_kind() {
            TypeKind::Conditional(_) => match self.decide(method, ty) {
                Some(branch) if branch != *ty => self.decide_all(method, &branch),
                _ => ty.conditionals_as_branch_unions(),
            },
            _ => ty.map_children(&|inner| self.decide_all(method, inner)),
        }
    }
}

/// The type `method`'s `@phpstan-self-out` / `@psalm-this-out` leaves the
/// object it is called on with after this call, made on `owner` with
/// `argument_list`: a conditional in it is decided against the arguments
/// the way a conditional return type is, then the call's template bindings
/// are substituted in (see [`substituted_self_out`]).  A `self` / `static`
/// in it is left for the caller to bind to the receiver.
///
/// [`substituted_self_out`]: crate::type_engine::call_resolution::substituted_self_out
pub(in crate::type_engine) fn self_out_for_call(
    owner: &ClassInfo,
    method: &MethodInfo,
    text_args: &str,
    template_subs: &HashMap<String, PhpType>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let self_out = method.self_out()?;
    if !self_out.contains_conditional() {
        return Some(crate::type_engine::call_resolution::substituted_self_out(
            method,
            self_out,
            template_subs,
        ));
    }
    let rctx = ctx.as_resolution_ctx();
    let var_resolver = build_var_resolver_from_ctx(ctx);
    let written = |name: &str| ctx.written_names().resolve_class(name);
    let arg_ty_resolver = |t: &str| Backend::resolve_arg_text_to_type(t, &rctx);
    let default_ty_resolver = |t: &str, namespace: Option<&str>| {
        Backend::resolve_arg_text_to_type(t, &rctx.written_in(namespace))
    };
    let current_class_fqn = ctx.current_class.fqn();
    let site = CallConditionSite {
        text_args,
        var_resolver: Some(&var_resolver),
        call_site: crate::type_engine::conditional_resolution::ConditionalClassContext {
            calling: Some(current_class_fqn.as_str()),
            declaring: None,
            written_class: Some(&written),
            namespace: None,
        },
        owner,
        class_loader: ctx.file.class_loader,
        template_subs,
        arg_type_resolver: Some(&arg_ty_resolver),
        default_type_resolver: Some(&default_ty_resolver),
        receiver_type: None,
    };
    let decided = site.decide_all(method, self_out);
    Some(crate::type_engine::call_resolution::substituted_self_out(
        method,
        &decided,
        template_subs,
    ))
}

/// What a call knows about the object it was made on, for
/// [`resolve_owner_method_call`].
#[derive(Clone, Copy)]
pub(super) struct OwnerReceiver<'a> {
    /// Maps `static`/`self`/`$this` in a resolved return type to the
    /// owner's concrete type: generic-aware (via
    /// [`receiver_type_for_owner`](super::method_calls::receiver_type_for_owner))
    /// for instance calls, a plain FQN swap for static calls, which have no
    /// receiver expression to carry generics.
    pub(super) self_replace: &'a dyn Fn(&PhpType) -> PhpType,
    /// The receiver's own type where it is narrower than its class (an
    /// enum narrowed to some of its cases), which a `$this`-keyed
    /// conditional return is decided by.
    pub(super) receiver_type: Option<&'a PhpType>,
    /// The class whose own `$this` the call is made on, which a
    /// `@phpstan-self-out` method leaves that same instance beside its new
    /// type (see [`this_after_self_out`]).
    ///
    /// [`this_after_self_out`]: crate::type_engine::variable::resolution::this_after_self_out
    pub(super) this_class: Option<&'a ClassInfo>,
    /// Whether the receiver is written `$this`, `self` or `static` (see
    /// [`CallScope::receiver_binds_scope`]).
    pub(super) binds_scope: bool,
}

/// The method-level entries of `template_subs` whose binding parameter the
/// call supplied an argument for, or `None` when there are none.
fn argument_bound_template_subs(
    method: &MethodInfo,
    text_args: &str,
    template_subs: &HashMap<String, PhpType>,
) -> Option<HashMap<String, PhpType>> {
    if template_subs.is_empty() || method.template_bindings().is_empty() {
        return None;
    }
    let args = crate::text_scan::split_top_level_commas(text_args);
    let bound = crate::call_args::bind_text_args_to_params(&method.parameters, &args);
    let subs: HashMap<String, PhpType> = method
        .template_bindings()
        .iter()
        .filter(|(_, param)| {
            method
                .parameters
                .iter()
                .position(|p| p.name == *param)
                .is_some_and(|idx| bound.get(idx).is_some_and(Option::is_some))
        })
        .filter_map(|(tpl, _)| Some((tpl.to_string(), template_subs.get(tpl.as_str())?.clone())))
        .collect();
    (!subs.is_empty()).then_some(subs)
}

/// The types the call site's arguments resolve to, indexed by the
/// parameter each one binds to.
///
/// A parameter no argument supplies, or whose argument resolves to
/// nothing, reads back as `mixed`: uninformative, so the body falls back
/// to what its own signature says about it.
///
/// Resolving an argument costs as much as resolving any other
/// expression, and the great majority of calls never need this, so the
/// result is cached in `cell` for the several fallbacks that may each ask
/// for it while resolving one call.
fn resolve_call_site_arg_types<'c>(
    method: Option<&MethodInfo>,
    argument_list: Option<&ArgumentList<'_>>,
    ctx: &VarResolutionCtx<'_>,
    cell: &'c std::cell::OnceCell<Vec<PhpType>>,
) -> &'c [PhpType] {
    cell.get_or_init(|| {
        let (Some(method), Some(argument_list)) = (method, argument_list) else {
            return Vec::new();
        };
        if argument_list.arguments.is_empty() || method.parameters.is_empty() {
            return Vec::new();
        }
        let types: Vec<PhpType> =
            crate::call_args::bind_args_to_params(&method.parameters, argument_list)
                .into_iter()
                .map(|bound| {
                    let Some(expr) = bound else {
                        return PhpType::mixed();
                    };
                    let resolved = resolve_rhs_expression(expr, ctx);
                    if resolved.is_empty() {
                        PhpType::mixed()
                    } else {
                        ResolvedType::types_joined(&resolved)
                    }
                })
                .collect();
        // A call that decided nothing asks the same question as no call
        // site at all, so answer it under the same memo key rather than
        // walking the body again for every such site.
        if types.iter().any(PhpType::is_informative) {
            types
        } else {
            Vec::new()
        }
    })
}

/// A declared return type replaced by the one the arguments decide, when
/// they decide something strictly more specific.
///
/// `getProperty(\ReflectionClass $r, string $name): \ReflectionProperty`
/// really returns a `ReflectionProperty<Configuration, 'shell'>` once the
/// call site has fixed both arguments, but the declaration erases that
/// and every caller further along the chain loses it. Reading the body
/// recovers it, and the result is only accepted when it is the declared
/// class with type arguments added — a strict subtype, so it can narrow
/// the declaration but never contradict it.
///
/// Reading a body where a return type is already declared is the
/// expensive case, so this only runs while an outer body-return
/// inference is already walking a body: that is the only place a
/// refinement still has a caller to reach.
fn refine_declared_return(
    declared: PhpType,
    method: Option<&MethodInfo>,
    owner: &ClassInfo,
    ctx: &VarResolutionCtx<'_>,
    call_args: &dyn Fn() -> Vec<PhpType>,
) -> PhpType {
    if !crate::type_engine::call_resolution::body_inference_in_progress() {
        return declared;
    }
    let (Some(method), Some(backend)) = (method, ctx.file.backend) else {
        return declared;
    };
    // Only a bare class name can gain type arguments, and only a real
    // method has a body to read them out of.
    if method.name_offset == 0
        || method.is_virtual
        || method.parameters.is_empty()
        || !matches!(declared.kind(), TypeKind::Named(_))
    {
        return declared;
    }
    let Some(declared_name) = declared.base_name() else {
        return declared;
    };
    // Nothing the call decided means nothing the declaration doesn't
    // already say, so there is no refinement to go looking for.
    let args = call_args();
    if args.is_empty() {
        return declared;
    }
    let Some(inferred) = crate::type_engine::call_resolution::try_infer_body_return_type(
        backend,
        &owner.fqn(),
        method,
        &args,
    ) else {
        return declared;
    };
    let refines = matches!(inferred.kind(), TypeKind::Generic(g) if !g.args.is_empty())
        && inferred
            .base_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(declared_name));
    if refines { inferred } else { declared }
}

/// Resolve a method call's return type against a single, fully determined
/// owner class: template substitution, `@psalm-if-this-is` narrowing (via
/// the caller-supplied `template_subs`), PHPStan conditional return types,
/// and body-return-type inference, in that order.
///
/// Shared by instance method calls (called once per union-receiver branch)
/// and static method calls (a single owner, no receiver-derived generics).
/// See [`OwnerReceiver`] for what `receiver` carries.
///
/// `argument_list` is `None` for a first-class callable (`$obj->m(...)`),
/// whose return type is the method's own, decided by no arguments.
pub(super) fn resolve_owner_method_call(
    owner: &ClassInfo,
    method_name: &str,
    argument_list: Option<&ArgumentList<'_>>,
    ctx: &VarResolutionCtx<'_>,
    is_static: bool,
    template_subs: &HashMap<String, PhpType>,
    receiver: OwnerReceiver<'_>,
) -> Vec<ResolvedType> {
    let OwnerReceiver {
        self_replace,
        receiver_type,
        this_class,
        binds_scope,
    } = receiver;
    let current_class_fqn = ctx.current_class.fqn();
    let current_class_name: &str = &current_class_fqn;
    let arg_texts = argument_list
        .map(|list| {
            crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast(
                list,
                ctx.file.content,
            )
        })
        .unwrap_or_default();
    let text_args = arg_texts.join(", ");
    let rctx = ctx.as_resolution_ctx();
    let var_resolver = build_var_resolver_from_ctx(ctx);
    let written = |name: &str| ctx.written_names().resolve_class(name);

    // Try the owner directly first — it may already be fully resolved with
    // generic substitutions applied.  The cache is keyed by bare FQN and
    // returns the un-substituted base class, so prefer the owner's own
    // method to preserve template substitutions.
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        owner,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    if let Some((date_class, date_return_type)) =
        Backend::configured_laravel_date_return(&merged, method_name, ctx.file.class_loader)
    {
        return ResolvedType::from_classes_with_hint(vec![date_class], date_return_type);
    }

    // A method the call site cannot see is not the one PHP runs, so the
    // type is the magic call handler's where that declares one.
    let handler = merged.get_method_ci(method_name).and_then(|method| {
        typed_magic_call_handler(
            method,
            &merged,
            method_name,
            is_static,
            CallScope {
                ctx: &rctx,
                receiver_binds_scope: binds_scope,
            },
        )
    });
    let called = handler.map_or(CalledMethod::Named(method_name), |answer| {
        CalledMethod::answered_by(answer, method_name)
    });
    let method_name = called.name();
    let owner_method = called.on(owner);
    let merged_method = called.on(&merged);
    // A Magento data object's `__call` answers a setter with the object
    // and `has*()` with a `bool`, which its declaration cannot say.
    let magic_accessor = if owner_method.is_none() && merged_method.is_none() && !is_static {
        crate::magento::data_object::magic_accessor_return_type(
            owner,
            method_name,
            ctx.file.class_loader,
        )
        .map(|ret| MethodInfo::virtual_method_typed(method_name, Some(&ret)))
    } else {
        None
    };
    // A method not found is answered by the magic call handler.
    let run = if magic_accessor.is_none() {
        called.or_handler(&merged, is_static)
    } else {
        called
    };
    // A handler receives other arguments than the call is written with.
    let answered_by_handler = matches!(run, CalledMethod::Handler { .. });
    let args_unknown = answered_by_handler && argument_list.is_none();
    // The caller bound the templates of the method the name finds, not the
    // ones of the tag or handler that answers in its place.
    let answer_subs = run
        .on(&merged)
        .filter(|answer| {
            !matches!(run, CalledMethod::Named(_)) && !answer.template_params().is_empty()
        })
        .map(|_| {
            let arg_refs: Vec<&str> = if args_unknown {
                vec![UNKNOWN_ARGS]
            } else {
                arg_texts.iter().map(String::as_str).collect()
            };
            let walker_types = argument_list.map(|list| super::walker_arg_types(list, ctx));
            let mut subs = template_subs.clone();
            subs.extend(Backend::build_method_template_subs_walked(
                owner,
                run,
                &arg_refs,
                walker_types
                    .as_ref()
                    .map(|lookup| lookup as super::ArgWalkerTypes<'_>),
                receiver_type,
                &rctx,
            ));
            subs
        });
    let template_subs = answer_subs.as_ref().unwrap_or(template_subs);
    // Prefer the merged method when the owner's own declaration only
    // restates what it inherits (e.g. `V|null` → `User|null` from
    // `@implements Collection<string, User>`), and when the call's
    // template values would be substituted into a copy of the method that
    // already holds them.
    let method_ref = match (owner_method, merged_method) {
        (Some(om), Some(mm))
            if crate::type_engine::call_resolution::answers_with_merged_method(om, mm)
                || crate::type_engine::call_resolution::template_values_name_own_templates(
                    owner,
                    template_subs,
                ) =>
        {
            Some(mm)
        }
        (Some(om), _) => Some(om),
        (None, Some(mm)) => Some(mm),
        // Method not found — fall back to the magic method's return type.
        (None, None) => magic_accessor.as_ref().or_else(|| run.on(&merged)),
    };
    let call_text_args = if args_unknown {
        UNKNOWN_ARGS
    } else {
        &text_args
    };
    let text_args = match method_ref {
        Some(method) => run.handed_args(method, call_text_args),
        None => call_text_args.into(),
    };
    // A method that returns `$this` hands back the object as the call left
    // it, which is what its `@phpstan-self-out` type says.
    if let Some(method) = method_ref
        && method
            .return_type
            .as_ref()
            .is_some_and(|ret| ret.is_named("$this"))
        && let Some(self_out) = self_out_for_call(owner, method, &text_args, template_subs, ctx)
    {
        let self_out = if self_out.contains_self_ref() {
            self_replace(&self_out)
        } else {
            self_out
        };
        let self_out = match this_class {
            Some(class) => {
                crate::type_engine::variable::resolution::this_after_self_out(class, self_out)
            }
            None => self_out,
        };
        return resolve_return_type(self_out, ctx);
    }
    // Recover the effective return type string from the method and replace
    // `static`/`self`/`$this` with the owner's concrete type so that e.g.
    // `static[]` becomes `Country[]`.
    let native_ret_type_string = method_ref
        .and_then(|m| Some((m, m.return_type.as_ref()?)))
        .map(|(m, ret)| {
            let substituted = if !template_subs.is_empty() {
                crate::inheritance::substituted_return_or_native(
                    ret,
                    crate::type_engine::call_resolution::substitute_call_return(
                        ret,
                        template_subs,
                        m.template_params(),
                        m.template_param_bounds(),
                    )
                    .simplified(),
                    m.native_return_type.as_ref(),
                )
            } else {
                ret.clone()
            };
            // Resolve `parent` to the concrete parent class name before any
            // self/static replacement so that downstream consumers see a real
            // FQN instead of the keyword.
            let substituted = if substituted.is_parent_ref() {
                owner
                    .parent_class
                    .as_ref()
                    .map(|p| substituted.replace_bare_parent(p.as_ref()))
                    .unwrap_or(substituted)
            } else {
                substituted
            };
            let resolved = if substituted.contains_self_ref() {
                self_replace(&substituted)
            } else {
                substituted
            };
            // Eloquent's own `get()`/`all()`/relation accessors are annotated
            // with the base `Collection<int, TModel>`; once TModel is concrete
            // we know which collection subclass the model really builds.
            crate::laravel::replace_eloquent_collections_in_type(&resolved, ctx.file.class_loader)
                .unwrap_or(resolved)
        });

    // Resolver from an argument's source text to its type, used to evaluate
    // `is <Type>` conditions whose argument is an expression (a method-call
    // chain, property access, …) rather than a literal.
    let arg_ty_resolver = |t: &str| Backend::resolve_arg_text_to_type(t, &rctx);
    let default_ty_resolver = |t: &str, namespace: Option<&str>| {
        Backend::resolve_arg_text_to_type(t, &rctx.written_in(namespace))
    };

    // Resolve the PHPStan conditional return type against the call-site
    // arguments, if the method declares one.  When it yields an informative
    // type it is *authoritative*: the branch it selects (e.g.
    // `list<\stdClass>` from `PDOStatement::fetchAll`, or `array<TKey,
    // static>` for a literal-array argument) supersedes the method's broad
    // native union return type.  Resolving classes from the native union
    // instead would both ignore the call-site narrowing and silently drop
    // scalar or `array` members the union carries.
    let conditional_ret = resolve_conditional_return_for_call(
        method_ref,
        &text_args,
        Some(&var_resolver),
        crate::type_engine::conditional_resolution::ConditionalClassContext {
            calling: Some(current_class_name),
            declaring: None,
            written_class: Some(&written),
            namespace: None,
        },
        owner,
        ctx.file.class_loader,
        template_subs,
        Some(&arg_ty_resolver),
        Some(&default_ty_resolver),
        self_replace,
        receiver_type,
    );

    // Collapse any conditionals nested inside the (template-substituted)
    // native return type against the call arguments, so a generic wrapper
    // like `Collection<($groupBy is array|string ? array-key : …), …>`
    // yields a concrete key type instead of carrying a raw conditional that
    // later gets compared against — and printed in — an argument-type
    // diagnostic.
    let native_ret_type_string = native_ret_type_string.map(|ty| {
        if ty.contains_conditional() {
            let params = method_ref.map(|m| m.parameters.as_slice()).unwrap_or(&[]);
            let tpl = crate::type_engine::conditional_resolution::TemplateContext {
                defaults: Some(template_subs),
                params: method_ref.map(|m| m.template_params()).unwrap_or(&[]),
                bindings: method_ref.map(|m| m.template_bindings()).unwrap_or(&[]),
                arg_type_resolver: Some(&arg_ty_resolver),
                default_type_resolver: Some(&default_ty_resolver),
                this_type: None,
                subs: None,
            };
            crate::type_engine::conditional_resolution::evaluate_nested_conditionals_text(
                &ty,
                params,
                &text_args,
                Some(&var_resolver),
                crate::type_engine::conditional_resolution::ConditionalClassContext {
                    calling: Some(current_class_name),
                    declaring: Some(owner.fqn().as_str()),
                    written_class: Some(&written),
                    namespace: method_ref.and_then(|m| m.default_namespace()),
                },
                ctx.file.class_loader,
                &tpl,
            )
        } else {
            ty
        }
    });

    // A `static<…>` re-based onto a subclass without templates names it with
    // its `@extends` binding replaced, which the call may decide is the
    // binding it already has.
    let rebound = method_ref.is_some_and(crate::inheritance::method_has_late_bound_generic);
    let unrebound = |ty: PhpType| {
        if rebound {
            crate::inheritance::without_restated_bindings(&ty, ctx.file.class_loader)
        } else {
            ty
        }
    };
    let native_ret_type_string = native_ret_type_string.map(unrebound);
    let conditional_ret = conditional_ret.map(unrebound);

    // When the conditional resolved to a definite, informative type, it
    // wins — resolve the result classes from it directly.
    if let Some(cond_ty) = conditional_ret {
        return resolve_return_type(cond_ty, ctx);
    }

    // The argument types, resolved at most once however many of the
    // fallbacks below end up asking for them.
    let resolved_args = std::cell::OnceCell::new();
    let own_arguments = argument_list.filter(|_| !answered_by_handler);
    let call_args =
        || resolve_call_site_arg_types(method_ref, own_arguments, ctx, &resolved_args).to_vec();

    let ret_type_string = native_ret_type_string
        .map(|d| refine_declared_return(d, method_ref, owner, ctx, &call_args))
        // A method that returns a Doctrine query builder it set up hands
        // over the DQL the builder carries.
        .map(|declared| {
            method_ref
                .and_then(|method| {
                    crate::doctrine::builder_returned_by(owner, method, &declared, &rctx)
                })
                .unwrap_or(declared)
        });

    let mr_ctx = MethodReturnCtx {
        all_classes: ctx.file.all_classes,
        class_loader: ctx.file.class_loader,
        backend: ctx.file.backend,
        template_subs,
        var_resolver: Some(&var_resolver),
        arg_type_resolver: Some(&arg_ty_resolver),
        default_type_resolver: Some(&default_ty_resolver),
        cache: ctx.resolved_class_cache,
        calling_class_name: Some(ctx.current_class.fqn().as_str()),
        written_class: Some(&written),
        is_static,
        call_args: Some(&call_args),
    };

    // A late-bound return on an intersection receiver is every member of
    // it, not only the class that declares the method, which is all the
    // class lookup below can answer with.
    if let Some(ret) = &ret_type_string
        && matches!(ret.kind(), TypeKind::Intersection(_))
        && method_ref
            .and_then(|m| m.return_type.as_ref())
            .is_some_and(PhpType::contains_self_ref)
    {
        return resolve_return_type(ret.clone(), ctx);
    }

    let results =
        Backend::resolve_method_return_types_with_args(owner, called, call_text_args, &mr_ctx);
    if !results.is_empty() {
        // A `mixed` hint carries no information. `results` being non-empty
        // despite it means `resolve_method_return_types_with_args` reached
        // its own body-inference fallback and resolved real classes —
        // attaching the stale `mixed` hint on top would make the resolved
        // type display as `mixed` instead of the inferred class.
        //
        // Those classes are only the class part of what the body returns,
        // so a body returning `?Foo` would come back as `Foo` without the
        // inferred type as the hint.  The inference is memoized, so asking
        // again costs a lookup.  A late-bound type (`$this`, `static`, bound
        // or not) was already mapped to the receiver in `results` and stays
        // out.
        let hint = ret_type_string.filter(|t| !t.is_mixed()).or_else(|| {
            let method = method_ref?;
            let backend = ctx.file.backend?;
            if method.name_offset == 0 || method.is_virtual {
                return None;
            }
            crate::type_engine::call_resolution::try_infer_body_return_type(
                backend,
                &owner.fqn(),
                method,
                &call_args(),
            )
            .filter(|t| {
                t.union_members().iter().all(|m| {
                    !m.is_self_like()
                        && !matches!(m.kind(), TypeKind::StaticType(..) | TypeKind::ThisType(..))
                })
            })
        });
        return match hint {
            Some(hint) => ResolvedType::from_classes_with_hint(results, hint),
            None => ResolvedType::from_classes(results),
        };
    }

    // Body return type inference fallback: when the method has no declared
    // return type, or its only declared type is `mixed` (native or
    // docblock — carries no information, so reading the body can only
    // narrow it, never contradict it), try to infer the return type from
    // the method body.  This handles non-class types (list<Foo>, int,
    // array shapes) that resolve_method_return_types_with_args cannot
    // represent.  Tried before the type-string-only fallback below so
    // that a `mixed` hint doesn't win by default when inference has
    // something better to offer.
    if method_ref.is_some_and(|m| {
        m.return_type.as_ref().is_none_or(|t| t.is_mixed()) && m.name_offset != 0 && !m.is_virtual
    }) && let Some(backend) = ctx.file.backend
        && let Some(inferred) = crate::type_engine::call_resolution::try_infer_body_return_type(
            backend,
            &owner.fqn(),
            method_ref.unwrap(),
            &call_args(),
        )
        && !inferred.is_void()
        && !inferred.is_mixed()
    {
        return vec![resolved_type_with_lookup(
            inferred,
            ctx.file.all_classes,
            ctx.file.class_loader,
        )];
    }

    // The method has a return type string but `type_hint_to_classes_typed`
    // found no matching class (e.g. `list<Widget>`, `int`, `array{name:
    // string}`), or inference above produced nothing useful.  Return a
    // type-string-only entry so that consumers reading `.type_string`
    // (hover, foreach resolution, null-coalesce stripping) still get the
    // information.
    //
    // Return the type string even for non-informative types like `array` or
    // `mixed` — a correct-but-vague type is better than keeping the
    // previous (wrong) type after reassignment.  Also expand type aliases
    // before returning so that `@phpstan-type UserList array<int, User>`
    // with `@return UserList` is expanded to its concrete type.
    if let Some(hint) = ret_type_string {
        let expanded = crate::type_engine::type_ops::aliases::resolve_type_alias_typed(
            &hint,
            &owner.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        let parsed_effective = expanded.unwrap_or(hint);
        return vec![resolved_type_with_lookup(
            parsed_effective,
            ctx.file.all_classes,
            ctx.file.class_loader,
        )];
    }

    vec![]
}

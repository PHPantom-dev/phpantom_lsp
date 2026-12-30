//! Call expression and callable target resolution.
//!
//! ## Callable target cache
//!
//! During diagnostic passes, `resolve_instance_method_callable` is
//! called for every call site in the file.  Many different chain
//! expressions resolve to the same (class, method) pair — e.g.
//! `$q->where(...)`, `$query->where(...)`, and
//! `Product::query()->where(...)` all end up looking for `where` on
//! `Builder<Product>`.  The per-file callable-target cache
//! (`CALLABLE_TARGET_CACHE`) stores `Option<ResolvedCallableTarget>`
//! keyed by `(class_fqn, method_name_lower)` so these redundant
//! resolutions are free after the first hit.
//!
//! This module contains the logic for resolving call expressions (method
//! calls, static calls, function calls, constructor calls) to their
//! return types, as well as resolving callable targets for signature help
//! and named-argument completion.
//!
//! Split from [`super::resolver`] for navigability. The entry points are:
//!
//! - [`Backend::resolve_callable_target`]: resolves a call expression
//!   string to a [`ResolvedCallableTarget`] with label, parameters, and
//!   return type (used by signature help and named-argument completion).
//! - [`Backend::resolve_call_return_types_expr_with_hint`]: resolves the return
//!   type of a structured [`SubjectExpr`] callee + argument text to
//!   zero or more `ClassInfo` values (used by the completion chain).
//! - [`Backend::resolve_method_return_types_with_args`]: resolves a
//!   method's return type on a specific class, handling conditional
//!   return types and template substitutions.
//! - [`Backend::build_method_template_subs`]: builds a template
//!   substitution map for method-level `@template` parameters from
//!   pre-split call-site argument texts.
//!
//! The logic is spread across sibling files:
//!
//! - [`target_cache`]: the request-scoped memos (callable target cache,
//!   body-return-type inference memo) and the body-return-type inference
//!   they serve.  The memos are activated as a unit by
//!   `activate_type_engine_caches`; the project-wide facilities the type
//!   engine consults (body-return inference, auth guard models,
//!   validation rules) come off the `Backend` carried on the resolution
//!   context, so every feature resolves an expression with the same
//!   facilities available.
//! - [`callable_target`]: resolving a call expression to a
//!   [`ResolvedCallableTarget`] (signature help, named-argument completion).
//! - [`return_types`]: the primary call return-type resolution entry
//!   point, plus the auth/date facade helpers and literal/expression-to-type
//!   conversions it depends on.
//! - [`template_binding`]: binding a function's, method's, or
//!   constructor's `@template` parameters from call-site argument texts.
//! - [`template_subs`]: building a method-level `@template` substitution
//!   map, and the helpers binding and finishing one relies on.
//! - [`closure_returns`]: what a closure argument returns, for binding the
//!   templates of the callable parameter it is passed to.
//! - [`arg_text_types`]: typing a call argument from its source text.
//! - [`if_this_is`]: binding a method's templates from its
//!   `@psalm-if-this-is` pattern and the receiver's type.
//! - [`arg_type_resolution`]: resolving inline argument expressions to
//!   their raw `PhpType`.
//! - [`array_callable`]: what invoking an `[$object, 'method']` array
//!   callable returns.
//! - [`facade_owner`]: picking the concrete container class that types a
//!   static call made through a Laravel facade.
//! - [`called_method`]: which of two methods of one name a call runs.
//! - [`callee_body`]: handing the body of a callee to the forward walker,
//!   for the readings below.
//! - [`out_param`]: what a callee leaves in a by-reference parameter,
//!   read out of its body when the declaration is wider than what the
//!   body assigns.
//! - [`static_writes`]: which static properties a call writes, read out
//!   of the bodies it runs.
//! - [`reflection`]: typing a property read through the Reflection API,
//!   whose result depends on the property name passed at the call site.
//! - [`closure_invoke`]: what `->__invoke()` and `->call()` return on a
//!   value typed with a closure signature.
//! - [`mockery`]: the classes a Mockery mock is of, from the arguments of
//!   the factory call that creates it.
mod arg_text_types;
mod arg_type_resolution;
mod array_callable;
mod callable_target;
mod called_method;
mod callee_body;
mod closure_invoke;
mod closure_returns;
mod constant_operands;
mod facade_owner;
mod if_this_is;
pub(crate) mod mockery;
mod named_arguments;
mod out_param;
mod reflection;
mod return_types;
pub(crate) mod static_write_store;
pub(crate) mod static_writes;
mod target_cache;
pub(in crate::type_engine) use return_types::branch_expression_type;
#[cfg(feature = "magento")]
pub(crate) use return_types::first_literal_text_arg;
pub(crate) use target_cache::declaration_param_types;
#[cfg(feature = "tempest")]
pub(crate) use target_cache::with_declaration_arguments;
mod template_binding;
mod template_subs;

pub(crate) use named_arguments::NamedArgumentDeclaration;
pub(crate) use out_param::{
    OutParamCall, OutParamCallee, effective_out_type, resolve_out_type_for_call,
};

pub(crate) use arg_text_types::array_literal_shape_type_with;
pub(crate) use array_callable::{
    array_callable_return_type, named_callees, string_callable_return_type,
    with_array_callable_method, with_callable_method,
};
pub(crate) use callable_target::{
    CallScope, described_magic_call, invoked_value_types, typed_magic_call_handler,
};
pub(crate) use called_method::{CalledMethod, UNKNOWN_ARGS};
pub(crate) use closure_invoke::{closure_invoke_return, is_closure_invoke_call};
pub(crate) use closure_returns::{ArgPassing, HandedArg};
pub(crate) use constant_operands::evaluate_constant_operands;
pub(crate) use facade_owner::facade_concrete_owner;
pub(crate) use reflection::{
    is_reflected_property_call, is_reflected_property_class, resolve_reflected_property_at_call,
    resolve_reflected_property_at_new,
};
pub(crate) use return_types::{
    MethodReturnCtx, answers_with_merged_method, claim_global_constant_initializer,
    class_constant_type, enum_case_property_literal, global_constant_object_type,
    global_constant_value_type, is_operator_text, literal_arg_type, method_run_by_call,
    resolve_static_access_type, returns_late_static_bound,
};
#[cfg(feature = "laravel")]
pub(crate) use target_cache::activate_body_infer_memo;
#[cfg(feature = "symfony")]
pub(crate) use target_cache::isolated_type_engine_caches;
#[cfg(test)]
pub(crate) use target_cache::test_body_inferences;
pub(crate) use target_cache::{
    TypeEngineCaches, activate_type_engine_caches, body_inference_context,
    body_inference_in_progress, call_site_param_types, infer_afresh_over, isolated_body_memos,
    try_infer_body_return_type, try_infer_function_body_return_type,
};
pub(crate) use template_binding::{
    TemplateCallee, bind_empty_variadic_templates, bind_template_args, instantiate_class,
};
pub(crate) use template_subs::{
    build_call_template_subs, erase_unbound_class_templates, finish_template_subs,
    substitute_call_return, substituted_self_out, template_values_name_own_templates,
};
pub(crate) use template_subs::{
    callable_template_markers, callable_templates, instantiate_callable_templates,
};

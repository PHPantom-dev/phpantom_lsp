//! Static method call return-type resolution: `ClassName::method()`,
//! `self::`/`static::`/`parent::` calls, and `$var::method()` on a
//! class-string or an object.

use std::sync::Arc;

use mago_syntax::cst::*;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::class_lookup::Fqn;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ResolvedType};

use crate::type_engine::call_resolution::returns_late_static_bound;
use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast;

use super::method_calls::{resolve_named_member_call, selected_member_names};
use super::owner_method_call::resolve_owner_method_call;
use super::{resolve_rhs_expression, resolve_var_types};
use crate::laravel::{
    try_resolve_config_method_type, try_resolve_container_make_type, try_resolve_trans_method_type,
};

/// The parts of a static method call its resolution reads: what names the
/// class, the method, and the arguments when there are any.  A first-class
/// callable (`Foo::bar(...)`) has none, and what its closure returns is
/// what the method declares.
pub(super) struct StaticCallParts<'b> {
    pub(super) class: &'b Expression<'b>,
    pub(super) method: &'b ClassLikeMemberSelector<'b>,
    pub(super) argument_list: Option<&'b ArgumentList<'b>>,
}

impl<'b> StaticCallParts<'b> {
    pub(super) fn of_call(call: &'b StaticMethodCall<'b>) -> Self {
        Self {
            class: call.class,
            method: &call.method,
            argument_list: Some(&call.argument_list),
        }
    }
}

/// Resolve a static method call: `ClassName::method()`, `self::method()`,
/// `static::method()`.
pub(super) fn resolve_rhs_static_call(
    static_call: StaticCallParts<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // `Cls::{$expr}()`, or `Cls::$name()` with a `$name` that holds no
    // known strings — see `runtime_named_member_type`.  A name that is one
    // of several calls whichever method it holds.
    let names = selected_member_names(static_call.method, ctx);
    if names.is_empty() {
        return super::runtime_named_member_type();
    }
    let mut results: Vec<ResolvedType> = Vec::new();
    for name in &names {
        for rt in resolve_named_static_call(&static_call, name, ctx) {
            ResolvedType::push_union_member(&mut results, rt);
        }
    }
    results
}

/// [`resolve_rhs_static_call`] for a call to the method `method_name`.
fn resolve_named_static_call(
    static_call: &StaticCallParts<'_>,
    method_name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // Inside a closure a `@param-closure-this` call binds, `self::` and
    // `static::` name the bound classes rather than the lexical one.
    if matches!(
        static_call.class,
        Expression::Self_(_) | Expression::Static(_)
    ) && let Some(bound) =
        crate::type_engine::variable::closure_resolution::find_closure_scope_types(
            &ctx.as_resolution_ctx(),
        )
    {
        let targets = ResolvedType::into_arced_classes(bound);
        match targets.as_slice() {
            [] => {}
            // The call is made from the bound class, so late static binding
            // and `@extends` arguments come from it, not the lexical class.
            [only] => {
                return static_call_on_class(only, only, None, method_name, static_call, ctx);
            }
            _ => {
                return static_call_on_class_strings(&targets, method_name, static_call, ctx, true);
            }
        }
    }

    let class_name = match static_call.class {
        Expression::Self_(_)
        | Expression::Static(_)
        | Expression::Parent(_)
        | Expression::Identifier(_) => ctx
            .written_names()
            .static_receiver_class_name(static_call.class),
        // `$var::method()`, `$this->prop::method()`, `getFoo()::method()`:
        // the classes the value names (a class-string, a string naming a
        // class, or a union of them, whose results are unioned), or else
        // the class of the object it holds.  A variable is read directly,
        // since the RHS resolver's self-assignment guard would leave
        // `$cls = $cls::next()` without a class.
        class_expr => {
            let resolved = match class_expr {
                Expression::Variable(Variable::Direct(dv)) => {
                    resolve_var_types(bytes_to_str(dv.name), ctx, ctx.cursor_offset)
                }
                _ => resolve_rhs_expression(class_expr, ctx),
            };
            let targets = crate::type_engine::variable::class_string_resolution::classes_named_by(
                &resolved, ctx,
            );
            return match targets.as_slice() {
                [] => static_call_on_object(static_call, method_name, resolved, ctx),
                [only] => {
                    // `$class::make()` on a `class-string<T>` is called on
                    // whichever class `T` stands for, so `static` is `T`.
                    let called = match resolved.as_slice() {
                        [rt] => match rt.type_string.kind() {
                            TypeKind::ClassString(Some(inner))
                                if inner.as_template_param().is_some() =>
                            {
                                Some(inner)
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    static_call_on_class(
                        only,
                        ctx.current_class,
                        called,
                        method_name,
                        static_call,
                        ctx,
                    )
                }
                _ => static_call_on_class_strings(&targets, method_name, static_call, ctx, false),
            };
        }
    };
    let Some(cls_name) = class_name else {
        return vec![];
    };
    let Some(owner) = (ctx.file.class_loader)(Fqn::new(&cls_name)).or_else(|| {
        crate::class_lookup::find_class_by_fqn(ctx.file.all_classes, &cls_name).map(Arc::clone)
    }) else {
        return vec![];
    };
    // Inside a trait the call is made from the class using it.
    let host = ctx.file.trait_host(ctx.current_class);
    let caller = host.as_deref().unwrap_or(ctx.current_class);
    static_call_on_class(&owner, caller, None, method_name, static_call, ctx)
}

/// `ClassName::method()` once the class the call names is known.
/// `caller` is the class the call is made from: the enclosing class, or
/// the class a closure's `$this` is bound to.
///
/// `called` is the type the call is made on when that is not a class the
/// lookup can name, such as the template a `class-string<T>` holds; late
/// static binding then makes `static` exactly that type.
fn static_call_on_class(
    owner: &ClassInfo,
    caller: &ClassInfo,
    called: Option<&PhpType>,
    method_name: &str,
    static_call: &StaticCallParts<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let concrete_owner = crate::type_engine::call_resolution::facade_concrete_owner(
        owner,
        method_name,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
        ctx.file.backend,
    );
    let owner = concrete_owner.as_deref().unwrap_or(owner);
    // `Child::make()` written in a parent class calls the parent's own
    // private method, with `static` standing for `Child`.
    let private_owner = crate::type_engine::variable::closure_resolution::private_member_owner_at(
        owner,
        crate::inheritance::AccessedMember::method(method_name, true),
        &ctx.as_resolution_ctx(),
    )
    .and_then(|private| private.class_info);
    if let Some(private_owner) = private_owner {
        let receiver = PhpType::named(owner.fqn());
        let mut results = static_call_on_class(
            &private_owner,
            caller,
            Some(called.unwrap_or(&receiver)),
            method_name,
            static_call,
            ctx,
        );
        if returns_late_static_bound(&private_owner, method_name) {
            let receiver = Arc::new(owner.clone());
            for class in results.iter_mut().filter_map(|rt| rt.class_info.as_mut()) {
                if class.fqn() == private_owner.fqn() {
                    *class = Arc::clone(&receiver);
                }
            }
        }
        return results;
    }
    // `parent::get()` (or `Foo::get()` written out) from inside a
    // class that `@extends Foo<Dog>` reads the parent's `T` as the
    // `Dog` the child bound it to, just as `$this->get()` does.
    let bound_owner = (!owner.template_params.is_empty())
        .then(|| crate::inheritance::extends_type_args(caller, owner))
        .flatten()
        .map(|args| {
            crate::virtual_members::resolve_class_fully_with_type_args(
                owner,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
                &args,
            )
        });
    let owner = bound_owner.as_deref().unwrap_or(owner);

    // `Closure::getCurrent()` is the closure the call is written in, and
    // throws anywhere else.
    if method_name.eq_ignore_ascii_case("getCurrent")
        && owner.fqn() == "Closure"
        && static_call.argument_list.is_some()
    {
        let offset = mago_span::HasSpan::span(static_call.class).start.offset;
        let current =
            super::defined_vars::with_enclosing_function(ctx.file.content, offset, |found| {
                match found.and_then(|function| function.closure) {
                    Some(closure) => current_closure_type(closure, ctx),
                    None => Some(PhpType::never()),
                }
            });
        if let Some(current) = current {
            return super::closure_value(current, ctx);
        }
    }

    if let Some(argument_list) = static_call.argument_list {
        // The stub can only say `Closure`; the closure it makes has the
        // signature of the callable it is handed, as `$callable(...)` does.
        if method_name.eq_ignore_ascii_case("fromCallable")
            && owner.fqn() == "Closure"
            && let Some(callable) = crate::call_args::first_param_arg(argument_list, "callback")
        {
            return super::closure_value(
                super::calls::closure_from_callable(callable.value(), ctx),
                ctx,
            );
        }
        // `Closure::bind()` rebinds the closure it is handed, keeping its
        // signature.
        if method_name.eq_ignore_ascii_case("bind")
            && owner.fqn() == "Closure"
            && let Some(closure) = crate::call_args::first_param_arg(argument_list, "closure")
            && let Some(ty) =
                crate::type_engine::variable::resolution::resolve_arg_raw_type(closure.value(), ctx)
            && ty.closure_signature_return().is_some()
        {
            return super::method_calls::closure_bind_result(
                ty,
                crate::call_args::argument_at(argument_list, 1, b"newThis"),
                crate::call_args::argument_at(argument_list, 2, b"newScope").is_some(),
                ctx,
            );
        }
        if let Some(ty) = pdo_connect_type(owner, method_name, argument_list, ctx) {
            return crate::type_engine::type_ops::resolution::resolved_types_for_hint(
                ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
        }
        if let Some(ty) = date_from_format_type(owner, method_name, argument_list, ctx) {
            return crate::type_engine::type_ops::resolution::resolved_types_for_hint(
                ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
        }
        if let Some(case) = enum_from_type(owner, method_name, argument_list, ctx) {
            return crate::type_engine::type_ops::resolution::resolved_types_for_hint(
                case,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
        }
        if let Some(result) = super::key_path_calls::try_resolve_array_helper_type(
            &owner.fqn(),
            method_name,
            argument_list,
            ctx,
        ) {
            return result;
        }
        if let Some(result) =
            try_resolve_config_method_type(&owner.fqn(), method_name, argument_list, ctx)
        {
            return result;
        }
        if let Some(result) =
            try_resolve_trans_method_type(&owner.fqn(), method_name, argument_list, ctx)
        {
            return result;
        }
        if let Some(result) =
            try_resolve_container_make_type(owner, method_name, argument_list, ctx)
        {
            return result;
        }
        if let Some(result) = crate::drupal::try_resolve_drupal_service_type(
            &owner.fqn(),
            method_name,
            argument_list,
            ctx,
        ) {
            return result;
        }
        if let Some(result) = crate::drupal::try_resolve_entity_query_type(
            &owner.fqn(),
            method_name,
            argument_list,
            ctx,
        ) {
            return result;
        }
        if let Some(result) =
            crate::drupal::try_resolve_config_object_type(owner, method_name, argument_list, ctx)
        {
            return result;
        }
    }

    let arg_texts = static_arg_texts(static_call, ctx);
    let arg_refs: Vec<&str> = arg_texts.iter().map(|s| s.as_str()).collect();
    let rctx = ctx.as_resolution_ctx();
    let walker_types = static_call
        .argument_list
        .map(|list| super::walker_arg_types(list, ctx));
    let mut template_subs = Backend::build_method_template_subs_walked(
        owner,
        method_name.into(),
        &arg_refs,
        walker_types
            .as_ref()
            .map(|lookup| lookup as super::ArgWalkerTypes<'_>),
        None,
        &rctx,
    );
    let owner_key = owner.fqn();
    // `self::`, `static::`, and `parent::` all forward late static binding, so
    // `@return static` on the target stays bound to the class the call is made
    // *from* — including `parent::`, which reads the annotation off the parent
    // but still resolves `static` to the current class.
    let forwards_lsb = matches!(
        static_call.class,
        Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_)
    );
    // An explicit `A::` on a non-static method is PHP's pre-8
    // instance-forwarding form, which keeps `$this` (and with it late
    // static binding) bound, so only a `static` method written out
    // fixes the class. That forwarding needs a `$this` to forward
    // from, so it does not apply outside any class (global-scope
    // code has no enclosing class to bind `static` open over).
    let target_is_static = method_is_static(owner, method_name, ctx);
    let lsb_class =
        (called.is_none() && !caller.name.is_empty() && (forwards_lsb || !target_is_static))
            .then(|| caller.fqn());
    // `static` is the class with the templates the call's arguments bound,
    // as `new Box(42)` is a `Box<int>`.
    let bound_called = (called.is_none()
        && lsb_class.is_none()
        && owner
            .template_params
            .iter()
            .any(|name| template_subs.contains_key(name.as_str())))
    .then(|| {
        let mut values = template_subs.clone();
        crate::inheritance::fill_template_bounds(owner, &mut values);
        crate::inheritance::declared_self_type(owner, &values)
    });
    if bound_owner.is_none()
        && matches!(
            static_call.class,
            Expression::Identifier(_) | Expression::Parent(_)
        )
    {
        crate::type_engine::call_resolution::erase_unbound_class_templates(
            owner,
            Some(caller),
            &mut template_subs,
        );
    }
    let self_replace = |ty: &PhpType| match called.or(bound_called.as_ref()) {
        Some(called) => ty.replace_self_exact(&owner_key, called),
        None => ty.replace_self_bound(&owner_key, lsb_class.as_deref()),
    };

    let mut results = resolve_owner_method_call(
        owner,
        method_name,
        static_call.argument_list,
        ctx,
        true,
        &template_subs,
        super::owner_method_call::OwnerReceiver {
            self_replace: &self_replace,
            receiver_type: None,
            this_class: None,
            binds_scope: matches!(
                static_call.class,
                Expression::Self_(_) | Expression::Static(_)
            ),
        },
    );
    // The return-type lookup answers a `static` return with the class it
    // was declared on, but `parent::create()` from a subclass binds
    // `static` to the calling class: member access on the result must see
    // the caller's members, as the `static(Caller)` type already says.
    // Only a subclass inherits the call: PHP 8 refuses an explicit
    // `Foo::nonStatic()` from an unrelated class.
    if let Some(lsb) = lsb_class.as_deref()
        && lsb != owner_key.as_str()
        && crate::class_lookup::is_subtype_of(caller, &owner_key, ctx.file.class_loader)
    {
        bind_static_results_to_caller(&mut results, &owner_key, lsb, caller, ctx);
    }
    // `Model::factory(…)`, `UserFactory::times(3)` and
    // `UserFactory::new()` open a factory chain, and what they
    // were opened with is what the `create()` at the far end of
    // it builds.  `factory($count)` only settles that once its
    // argument is resolved, which is why the type is fetched
    // lazily rather than for every static call in the file.
    let first_arg_type = || {
        let arg = static_call.argument_list?.arguments.first()?;
        let resolved = resolve_rhs_expression(arg.value(), ctx);
        (!resolved.is_empty()).then(|| ResolvedType::types_joined(&resolved))
    };
    crate::laravel::tag_static_factory_call(
        &mut results,
        method_name,
        arg_refs.first().copied(),
        &first_arg_type,
        &rctx,
    );
    results
}

thread_local! {
    /// The closures whose signature `Closure::getCurrent()` is being worked
    /// out for, by the offset they start at.
    static CURRENT_CLOSURES: std::cell::RefCell<Vec<u32>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The signature of `closure`, for a `Closure::getCurrent()` inside it.
///
/// Working out its return type walks its body, which reaches the same call
/// again; that inner call is left to the declared `Closure`.
fn current_closure_type(closure: &Expression<'_>, ctx: &VarResolutionCtx<'_>) -> Option<PhpType> {
    let start = mago_span::HasSpan::span(closure).start.offset;
    if CURRENT_CLOSURES.with_borrow(|active| active.contains(&start)) {
        return None;
    }
    /// Takes the closure off the active list however the walk ends.
    struct Active(u32);
    impl Drop for Active {
        fn drop(&mut self) {
            CURRENT_CLOSURES.with_borrow_mut(|active| active.retain(|&offset| offset != self.0));
        }
    }
    CURRENT_CLOSURES.with_borrow_mut(|active| active.push(start));
    let _active = Active(start);
    Some(super::calls::closure_from_callable(closure, ctx))
}

/// `PDO::connect()` with a DSN of known literals: the driver subclass each
/// DSN's prefix names. A DSN for any other driver leaves the declared
/// `static`.
fn pdo_connect_type(
    owner: &ClassInfo,
    method_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    const DRIVERS: &[(&str, &str)] = &[
        ("mysql:", "Pdo\\Mysql"),
        ("firebird:", "Pdo\\Firebird"),
        ("dblib:", "Pdo\\Dblib"),
        ("odbc:", "Pdo\\Odbc"),
        ("pgsql:", "Pdo\\Pgsql"),
        ("sqlite:", "Pdo\\Sqlite"),
    ];
    if !method_name.eq_ignore_ascii_case("connect") || owner.fqn() != "PDO" {
        return None;
    }
    let arg = crate::call_args::first_param_arg(argument_list, "dsn")?;
    let dsn = crate::type_engine::variable::resolution::resolve_arg_raw_type(arg.value(), ctx)?;
    let mut classes: Vec<PhpType> = Vec::new();
    for member in dsn.union_members() {
        let text = member.as_literal()?.string_content()?;
        let (_, class) = DRIVERS
            .iter()
            .find(|(prefix, _)| text.starts_with(prefix))?;
        let class = (ctx.file.class_loader)(crate::class_lookup::Fqn::new(class))?;
        let ty = PhpType::named(class.fqn());
        if !classes.contains(&ty) {
            classes.push(ty);
        }
    }
    (!classes.is_empty()).then(|| PhpType::union(classes))
}

/// `DateTime::createFromFormat()` and `DateTimeImmutable::createFromFormat()`
/// over literal arguments: the date when PHP accepts the string, `false`
/// when it does not. A subclass may override the method, so only the two
/// classes themselves are read.
fn date_from_format_type(
    owner: &ClassInfo,
    method_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let fqn = owner.fqn();
    if !method_name.eq_ignore_ascii_case("createFromFormat")
        || !matches!(fqn.as_str(), "DateTime" | "DateTimeImmutable")
    {
        return None;
    }
    // The argument at `position`, or the one labelled `name`.
    let resolve = |position: usize, name: &str| {
        let args = &argument_list.arguments;
        let arg = args
            .iter()
            .find(|arg| matches!(arg, Argument::Named(named) if bytes_to_str(named.name.value) == name))
            .or_else(|| {
                args.iter()
                    .take(position + 1)
                    .all(|arg| matches!(arg, Argument::Positional(p) if p.ellipsis.is_none()))
                    .then(|| args.get(position))
                    .flatten()
            })?;
        crate::type_engine::variable::resolution::resolve_arg_raw_type(arg.value(), ctx)
    };
    crate::type_engine::type_ops::call_site_returns::date_create::created(
        PhpType::named(fqn),
        Some(&resolve(0, "format")?),
        &resolve(1, "datetime")?,
    )
}

/// `BackedEnum::from($value)` and `tryFrom($value)` with a value of known
/// literals: the cases whose backing value they are. `tryFrom()` adds
/// `null` when a literal matches no case; `from()` throws for one, so it
/// only contributes the cases found (and, finding none, leaves the declared
/// type).
///
/// `None` unless every alternative is a literal of the enum's backing type:
/// another scalar is coerced or rejected depending on `strict_types`.
fn enum_from_type(
    owner: &ClassInfo,
    method_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    if owner.kind != crate::types::ClassLikeKind::Enum {
        return None;
    }
    let try_from = method_name.eq_ignore_ascii_case("tryFrom");
    if !try_from && !method_name.eq_ignore_ascii_case("from") {
        return None;
    }
    let cases: Vec<(crate::atom::Atom, PhpType)> = owner
        .constants
        .iter()
        .filter(|c| c.is_enum_case)
        .map(|c| {
            crate::type_engine::call_resolution::enum_case_property_literal(owner, &c.name, "value")
                .map(|value| (c.name, value))
        })
        .collect::<Option<_>>()?;
    let backing = std::mem::discriminant(cases.first()?.1.as_literal()?);
    let arg = crate::call_args::first_param_arg(argument_list, "value")?;
    let arg_ty = crate::type_engine::variable::resolution::resolve_arg_raw_type(arg.value(), ctx)?;
    let mut found: Vec<PhpType> = Vec::new();
    let mut missed = false;
    for member in arg_ty.union_members() {
        let literal = member.as_literal()?;
        if std::mem::discriminant(literal) != backing {
            return None;
        }
        let mut matched = false;
        for (case, value) in &cases {
            if literal.identical_to(value.as_literal()?)? {
                let case_ty = PhpType::enum_case(owner.fqn(), *case);
                if !found.contains(&case_ty) {
                    found.push(case_ty);
                }
                matched = true;
            }
        }
        missed |= !matched;
    }
    if try_from {
        if missed {
            found.push(PhpType::null());
        }
    } else if found.is_empty() {
        return None;
    }
    Some(PhpType::union(found))
}

/// Re-point results typed `static(lsb)` / `$this(lsb)` (optionally
/// nullable) whose class is still the declaring `owner` at the `caller`.
fn bind_static_results_to_caller(
    results: &mut [ResolvedType],
    owner_key: &str,
    lsb: &str,
    caller: &ClassInfo,
    ctx: &VarResolutionCtx<'_>,
) {
    let mut caller_arc: Option<Arc<ClassInfo>> = None;
    for rt in results.iter_mut() {
        let Some(class) = rt.class_info.as_ref() else {
            continue;
        };
        if class.fqn().as_str() != owner_key {
            continue;
        }
        let non_null = rt.type_string.non_null_type();
        let ty = non_null.as_ref().unwrap_or(&rt.type_string);
        let is_late_bound = matches!(
            ty.kind(),
            crate::php_type::TypeKind::StaticType(..) | crate::php_type::TypeKind::ThisType(..)
        );
        if !is_late_bound || ty.base_name() != Some(lsb.strip_prefix('\\').unwrap_or(lsb)) {
            continue;
        }
        let bound = caller_arc.get_or_insert_with(|| {
            (ctx.file.class_loader)(Fqn::new(lsb)).unwrap_or_else(|| Arc::new(caller.clone()))
        });
        rt.class_info = Some(Arc::clone(bound));
    }
}

/// `$var::method()` where `$var` may hold any of several class-strings:
/// the call resolved on each class, as [`static_call_on_class`] resolves
/// it, joined. `bound` says the targets are the classes a closure's
/// `$this` is bound to, so each is also the class the call is made from.
fn static_call_on_class_strings(
    targets: &[Arc<ClassInfo>],
    method_name: &str,
    static_call: &StaticCallParts<'_>,
    ctx: &VarResolutionCtx<'_>,
    bound: bool,
) -> Vec<ResolvedType> {
    let mut results: Vec<ResolvedType> = Vec::new();
    for target in targets {
        let caller = if bound { target } else { ctx.current_class };
        for rt in static_call_on_class(target, caller, None, method_name, static_call, ctx) {
            ResolvedType::push_union_member(&mut results, rt);
        }
    }
    results
}

/// `$obj::method()` where `$obj` holds an object rather than a class-string.
///
/// PHP calls the method on the object's own class, so this resolves exactly
/// like `$obj->method()` would: a union receiver unions the results, an
/// intersection intersects them, and `static` binds to the receiver.
fn static_call_on_object(
    static_call: &StaticCallParts<'_>,
    method_name: &str,
    resolved: Vec<ResolvedType>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let classes = ResolvedType::into_arced_classes(resolved.clone());
    if classes.is_empty() {
        return vec![];
    }
    resolve_named_member_call(
        static_call.class,
        method_name,
        static_call.argument_list,
        Some((classes, resolved)),
        true,
        ctx,
    )
}

/// The source text of each of the call's arguments.
fn static_arg_texts(static_call: &StaticCallParts<'_>, ctx: &VarResolutionCtx<'_>) -> Vec<String> {
    static_call
        .argument_list
        .map(|list| extract_arg_texts_from_ast(list, ctx.file.content))
        .unwrap_or_default()
}

/// Whether `method_name` on `class_info` is declared `static`, looking through
/// the inheritance merge so an inherited or `@method static` member counts.
///
/// A method the merge cannot find is treated as static: an unknown target
/// reached through `ClassName::` is a static call as far as anything we can
/// still say about it goes.
fn method_is_static(class_info: &ClassInfo, method_name: &str, ctx: &VarResolutionCtx<'_>) -> bool {
    if let Some(method) = class_info.get_method_ci(method_name) {
        return method.is_static;
    }
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        class_info,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    merged
        .get_method_ci(method_name)
        .is_none_or(|method| method.is_static)
}

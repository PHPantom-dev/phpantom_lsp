//! The entry points the core extraction calls for each expression shape,
//! so the Laravel families it emits stay out of the walk itself.

use super::*;

/// The Laravel names a `new Foo(…)` argument list holds.
pub(crate) fn emit_laravel_instantiation_spans<'a>(
    class: &'a Expression<'a>,
    class_text: &str,
    args: &'a ArgumentList<'a>,
    ctx: &mut ExtractionCtx<'a>,
) {
    // A mailable's `content()` returns
    // `new Content(view: 'emails.shipped', with: [...])`, whose `view:`,
    // `html:`, `text:`, and `markdown:` arguments each name a template.
    // `Content` is too plain a class name to key on alone, so the short
    // spelling is only read inside a mailable.
    let clean_class = strip_fqn_prefix(class_text);
    if clean_class.eq_ignore_ascii_case("Illuminate\\Mail\\Mailables\\Content")
        || (ctx.in_mailable && clean_class.eq_ignore_ascii_case("Content"))
    {
        try_emit_mailable_content_view_spans(args, ctx.content, &mut ctx.spans);
    }
    // A controller's static `middleware()` returns
    // `new Middleware('auth', only: [...])`.
    if let Expression::Identifier(ident) = class
        && is_laravel_controller_middleware_class(
            ctx.resolved_name_at(ident.span().start.offset)
                .unwrap_or(class_text),
        )
    {
        try_emit_middleware_spans(args, ctx.content, MiddlewareSpans::Known(&mut ctx.spans));
    }
    if let Expression::Identifier(ident) = class
        && crate::laravel::virtual_members::rate_limiters::is_rate_limited_class(
            ctx.resolved_name_at(ident.span().start.offset)
                .unwrap_or(class_text),
        )
        && let Some(name) = argument_expr_for_parameter(args, "limiterName")
    {
        push_string_key_span(
            crate::symbol_map::StringKeyKind::RateLimiter,
            false,
            false,
            name,
            ctx.content,
            &mut ctx.spans,
        );
    }
}

/// The Laravel names the arguments of a call to the function `name_clean`
/// hold: the helpers (`config()`, `route()`, `view()`, …) and the markers
/// Blade directives lower to.
pub(crate) fn emit_laravel_function_call_spans<'a>(
    name_clean: &str,
    name_offset: u32,
    argument_list: &'a ArgumentList<'a>,
    ctx: &mut ExtractionCtx<'a>,
) {
    // `@yield`/`@section`/`@stack`/`@push` and their
    // helpers lower to markers of their own, so the
    // section or stack they name is extracted here.
    try_emit_blade_block_span(name_clean, argument_list, ctx.content, &mut ctx.spans);
    // `@includeWhen` and `@includeUnless` name their view after
    // the condition.
    if name_clean.eq_ignore_ascii_case(crate::blade::markers::VIEW_WHEN) {
        try_emit_laravel_view_span_at(1, false, argument_list, ctx.content, &mut ctx.spans);
    }
    match helper_function_first_arg_kind(name_clean) {
        // The `config()` helper both reads and writes.
        Some(crate::symbol_map::StringKeyKind::Config) => {
            try_emit_laravel_config_helper_spans(argument_list, ctx.content, &mut ctx.spans);
        }
        // `@can`, `@cannot` and `@canany` check the ability
        // against the arguments that follow it.
        Some(crate::symbol_map::StringKeyKind::GateAbility) => {
            try_emit_gate_ability_spans(
                argument_list,
                0,
                Some(1),
                AbilityRole::Check,
                ctx.content,
                &mut ctx.spans,
                &mut ctx.gate_subjects,
            );
        }
        // `@includeFirst` and its `@componentFirst` /
        // `@extendsFirst` siblings put their candidates in an
        // array literal, so the compiled directive names several
        // templates at once.
        // `@includeIf` renders nothing when its view does not
        // exist, so a name with no template is not reported.
        Some(crate::symbol_map::StringKeyKind::View)
            if name_clean.eq_ignore_ascii_case(crate::blade::markers::VIEW_IF) =>
        {
            try_emit_laravel_view_span_at(0, true, argument_list, ctx.content, &mut ctx.spans);
        }
        Some(crate::symbol_map::StringKeyKind::View)
            if helper_function_accepts_name_list(name_clean) =>
        {
            try_emit_laravel_view_span_at(0, false, argument_list, ctx.content, &mut ctx.spans);
        }
        Some(crate::symbol_map::StringKeyKind::Env) if !ctx.laravel => {}
        // `@vite(['resources/css/app.css', 'resources/js/app.js'])`
        // names every entry point it loads.
        Some(kind @ crate::symbol_map::StringKeyKind::ViteAsset) => {
            try_emit_string_key_spans_listed(kind, argument_list, ctx.content, &mut ctx.spans);
        }
        // A second argument points `mix()` at the manifest of
        // another build directory, which is not the one read.
        Some(crate::symbol_map::StringKeyKind::MixAsset) if argument_list.arguments.len() > 1 => {}
        Some(kind) => {
            try_emit_string_key_span(kind, argument_list, ctx.content, &mut ctx.spans);
        }
        None => {}
    }
    if let Some(trigger) = crate::laravel::symbol_map::resources::auth_helper_trigger(
        ctx.content,
        name_clean,
        name_offset,
        ctx.resolved_names,
        None,
    ) {
        let span_start = ctx.spans.len();
        try_emit_laravel_config_resource_span_for_parameter(
            trigger.kind,
            trigger.shape,
            trigger.access,
            argument_list,
            trigger.argument,
            ctx.content,
            &mut ctx.spans,
        );
        if let Some(dependency) = ctx
            .resolved_name_at(name_offset)
            .and_then(crate::symbol_map::StringKeyDependency::namespaced_auth)
        {
            ctx.defer_string_key_spans_since(span_start, dependency);
        }
    }
}

/// The route actions a `->controller(X::class)->group(…)` closure names.
pub(crate) fn emit_laravel_route_group_spans<'a>(
    object: &'a Expression<'a>,
    member_name: &str,
    argument_list: &'a ArgumentList<'a>,
    ctx: &mut ExtractionCtx<'a>,
) {
    // Laravel: if this is a ->group() call, check for
    // ->controller(X::class) in the chain and emit MemberAccess
    // spans for route method-name strings inside the closure.
    if member_name.eq_ignore_ascii_case("group")
        && let Some(controller) = laravel_route_find_controller_in_chain(object)
    {
        for arg in argument_list.arguments.iter() {
            laravel_route_scan_group_body(arg.value(), &controller, ctx.content, &mut ctx.spans);
        }
    }
}

/// The Laravel names an attribute's arguments hold: the container
/// attributes (`#[Config('key')]`, `#[Database('conn')]`, …),
/// `#[Middleware]` and `#[RedirectToRoute]`.
///
/// `class_name` is the attribute as written, `semantic_class_name` the
/// class it resolves to.
pub(crate) fn emit_laravel_attribute_spans(
    class_name: &str,
    semantic_class_name: &str,
    arg_list: &PartialArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if let Some(attribute) = resolve_laravel_container_attr(
        semantic_class_name,
        ctx.resolved_names.is_none(),
        &mut ctx.has_laravel_container_attrs,
        ctx.content,
    ) {
        match attribute {
            LaravelContainerAttribute::Resource(trigger) => {
                try_emit_laravel_config_resource_span_partial_for_parameter(
                    trigger.kind,
                    trigger.access,
                    arg_list,
                    trigger.argument,
                    ctx.content,
                    &mut ctx.spans,
                );
            }
            LaravelContainerAttribute::Config => {
                try_emit_string_key_span_partial_for_parameter(
                    crate::symbol_map::StringKeyKind::Config,
                    arg_list,
                    "key",
                    ctx.content,
                    &mut ctx.spans,
                );
            }
        }
    }

    // `#[Middleware('auth')]` on a controller or an action names
    // the middleware it runs, `#[WithoutMiddleware]` the
    // middleware it leaves out.
    if is_laravel_middleware_attr(semantic_class_name)
        && let Some(middleware) = partial_argument_expr_for_parameter(arg_list, "middleware")
    {
        emit_middleware_value_spans(
            middleware,
            ctx.content,
            MiddlewareSpans::Known(&mut ctx.spans),
        );
    }

    // `#[RedirectToRoute('login')]` on a form request names the
    // route a failed validation bounces back to.
    if is_laravel_redirect_route_attr(class_name, &mut ctx.has_laravel_http_attrs, ctx.content) {
        try_emit_string_key_span_partial_for_parameter(
            crate::symbol_map::StringKeyKind::Route,
            arg_list,
            "route",
            ctx.content,
            &mut ctx.spans,
        );
    }
}

/// The Laravel names an assignment holds: `$this->connection = 'name'` in a
/// model names a database connection.
pub(crate) fn emit_laravel_assignment_spans<'a>(
    assign: &'a Assignment<'a>,
    ctx: &mut ExtractionCtx<'a>,
) {
    if connection_assignment_receiver(assign).is_some() {
        record_typed_string_site(ReceiverClass::LaravelConnectionProperty, assign.rhs, ctx);
    }
}

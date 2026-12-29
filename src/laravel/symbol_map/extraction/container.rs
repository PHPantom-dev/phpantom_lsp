//! Service container binding keys: `app()->make('payments')` asks for one
//! and `$this->app->singleton('payments', …)` registers it.

use super::*;

/// Whether `object` names the service container the way source spells it:
/// `$this->app` inside a service provider, the `$app` a container factory
/// receives, or a bare `app()` / `\app()` call.
///
/// A receiver whose containerness is only knowable from its type (an injected
/// `Container $container`) is left out: the spelling has to say so, the same
/// bar every other string kind extracted here is held to.
pub(crate) fn is_laravel_container_expr(object: &Expression<'_>) -> bool {
    match object {
        Expression::Variable(Variable::Direct(var)) => var.name == b"$app",
        Expression::Access(Access::Property(access)) => {
            matches!(access.object, Expression::Variable(Variable::Direct(var)) if var.name == b"$this")
                && matches!(
                    &access.property,
                    ClassLikeMemberSelector::Identifier(ident)
                        if ident.value.eq_ignore_ascii_case(b"app")
                )
        }
        Expression::Call(Call::Function(func_call)) => {
            matches!(func_call.function, Expression::Identifier(ident)
                if strip_fqn_prefix(bytes_to_str(ident.value())).eq_ignore_ascii_case("app"))
                && func_call.argument_list.arguments.is_empty()
        }
        _ => false,
    }
}

/// The key `expr` takes an entry out of the container by:
/// `app('config')`, `resolve('config')`, `$app->make('config')`, or
/// `$this->app['config']`.
pub(crate) fn container_entry_key<'e, 'arena>(
    expr: &'e Expression<'arena>,
) -> Option<&'e Expression<'arena>> {
    let arguments = match expr {
        Expression::ArrayAccess(access) => {
            return is_laravel_container_expr(access.array).then_some(access.index);
        }
        Expression::Call(Call::Function(call)) => {
            let Expression::Identifier(function) = call.function else {
                return None;
            };
            let name = strip_fqn_prefix(bytes_to_str(function.value()));
            if !name.eq_ignore_ascii_case("app") && !name.eq_ignore_ascii_case("resolve") {
                return None;
            }
            &call.argument_list.arguments
        }
        Expression::Call(Call::Method(call)) => {
            let ClassLikeMemberSelector::Identifier(method) = &call.method else {
                return None;
            };
            let makes = method.value.eq_ignore_ascii_case(b"make")
                || method.value.eq_ignore_ascii_case(b"makeWith");
            if !makes || !is_laravel_container_expr(call.object) {
                return None;
            }
            &call.argument_list.arguments
        }
        _ => return None,
    };
    arguments.first().map(|argument| argument.value())
}

/// Where a container method names its binding key, and whether the call
/// *registers* the key rather than asking for it.
///
/// `extend()` decorates whatever the key already holds, so it needs the key
/// to exist rather than introducing it.  `alias()` is the odd one out the
/// other way: it names the key it introduces second, after the binding that
/// key stands for.
pub(crate) fn container_key_argument(member_name: &str) -> Option<(usize, bool)> {
    match member_name.to_ascii_lowercase().as_str() {
        "make" | "makewith" | "resolve" | "bound" | "resolved" | "extend" => Some((0, false)),
        "bind" | "bindif" | "singleton" | "singletonif" | "scoped" | "scopedif" | "instance" => {
            Some((0, true))
        }
        "alias" => Some((1, true)),
        _ => None,
    }
}

/// Emit the container-key span of a call that names one, whichever argument
/// holds it.
pub(crate) fn try_emit_container_key_span(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let Some((index, is_write)) = container_key_argument(member_name) else {
        return;
    };
    emit_string_key_span(
        crate::symbol_map::StringKeyKind::ContainerBinding,
        is_write,
        index,
        argument_list,
        content,
        spans,
    );
}

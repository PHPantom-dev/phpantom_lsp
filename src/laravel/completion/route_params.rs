//! Completion for route parameter names.
//!
//! The parameters array of `route('users.show', ['|' => 1])` is keyed by the
//! URI parameters of the named route, so the URI recorded alongside each route
//! name (`/users/{user}`) drives array-key completion.  The same applies to
//! `to_route()`, `URL::signedRoute()`, and `URL::temporarySignedRoute()`.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::completion::route_params::route_parameter_completion;
use crate::completion::source::code_context::CodeContext;
use crate::completion::source::helpers::enclosing_array_key_call;
use crate::laravel::virtual_members::route_uri_parameters;
use crate::text_position::position_to_offset;
use crate::types::FileContext;

/// The route name whose parameters the cursor is completing, and where the
/// key being typed starts.
struct RouteParamContext {
    /// Name of the route the parameters array belongs to.
    route_name: String,
    /// Byte offset just after the opening quote of the key being typed.
    content_start_offset: usize,
}

impl Backend {
    /// Detect the cursor inside a key of a route parameters array.
    fn route_param_context(
        &self,
        content: &str,
        cursor: usize,
        code: &CodeContext<'_>,
        file_ctx: &FileContext,
    ) -> Option<RouteParamContext> {
        let (quote_pos, _) = code.open_string?;

        // The character before the key is `[` for the first key and `,` for the
        // ones after it.
        if !matches!(code.last_code_byte(), Some(b'[') | Some(b',')) {
            return None;
        }

        let call = enclosing_array_key_call(content, code)?;
        let receiver_is_call =
            call.before_callee.ends_with("::") || call.before_callee.ends_with("->");
        let names_a_route = match call.callee.as_str() {
            // `signedRoute()` / `temporarySignedRoute()` only exist on the `URL`
            // facade and the URL generator, so the name alone identifies them.
            "signedroute" | "temporarysignedroute" => true,
            // `route()` is the helper as well as a method on the `URL`, `Redirect`
            // and `Response` facades and on the `redirect()`/`url()` helpers, all
            // of which take the same `(name, parameters)` pair.
            "route" => true,
            // `to_route()` is a helper function only.
            "to_route" => !receiver_is_call,
            _ => false,
        };
        if !names_a_route {
            return None;
        }

        Some(RouteParamContext {
            route_name: self
                .argument_literal(content, cursor, call.paren, 0, file_ctx)?
                .to_string(),
            content_start_offset: quote_pos + 1,
        })
    }

    /// Try completing a route parameter name.
    ///
    /// Returns `None` when the cursor is not inside the parameters array of a
    /// route-URL call, or when the route's URI takes no parameters.
    pub(crate) fn try_route_param_completion(
        &self,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
        file_ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let cursor = position_to_offset(content, position) as usize;
        let ctx = self.route_param_context(content, cursor, code, file_ctx)?;

        let discovery = self.cached_routes();
        let route = discovery
            .routes
            .iter()
            .find(|route| route.name == ctx.route_name)?;
        route_parameter_completion(
            content,
            ctx.content_start_offset,
            position,
            std::slice::from_ref(&route.uri),
            route_uri_parameters,
        )
    }
}

#[cfg(test)]
#[path = "route_params_tests.rs"]
mod tests;

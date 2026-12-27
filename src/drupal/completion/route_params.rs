//! Completion for the parameters a Drupal route's path declares.
//!
//! The parameters array of `Url::fromRoute('entity.node.canonical', ['|' =>
//! …])`, and of the other calls that take a route name and then its
//! parameters, is keyed by the placeholders of the named route's path,
//! which the route side tables keep beside each name (see
//! [`crate::drupal::sites::DrupalRouteSite`]).  A static call or a `new Url()`
//! is recognised by its class, and a method call by its receiver, as its
//! route name is.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::completion::framework_string_keys::{is_instantiation, trailing_name};
use crate::completion::route_params::route_parameter_completion;
use crate::completion::source::code_context::{CodeContext, OpenBracket};
use crate::symbol_map::StringKeyKind;
use crate::text_position::position_to_offset;
use crate::types::FileContext;

impl Backend {
    /// Complete a key of the parameters array of a call that takes a Drupal
    /// route name.
    ///
    /// `None` when the cursor is not on such a key, or when the route's
    /// path declares no parameters.
    pub(crate) fn try_drupal_route_parameter_completion(
        &self,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let cursor = position_to_offset(content, position) as usize;
        let (quote, _) = code.open_string?;
        // A key starts the array or follows a comma in it.
        if !matches!(code.last_code_byte(), Some(b'[' | b',')) {
            return None;
        }
        // The array is an argument of the call, right inside it.
        let [.., call, array] = &code.open_brackets[..] else {
            return None;
        };
        if call.byte != b'(' || array.byte != b'[' {
            return None;
        }
        let route_index = self.drupal_route_argument(content, cursor, call, code, ctx)?;
        if self.argument_index(content, cursor, call, ctx)? != route_index + 1 {
            return None;
        }
        let route = self.argument_literal(content, cursor, call, route_index, ctx)?;

        route_parameter_completion(
            content,
            quote + 1,
            position,
            &self.drupal_route_paths(route),
            |path| crate::drupal::routing::path_parameter_names(path).collect(),
        )
    }

    /// The argument the call whose `(` is `call` takes a Drupal route name
    /// in: `Url::fromRoute()`, `new Url()`, `Link::createFromRoute()`, or a
    /// method call whose receiver the type engine confirms takes one.
    fn drupal_route_argument(
        &self,
        content: &str,
        cursor: usize,
        call: &OpenBracket,
        code: &CodeContext<'_>,
        ctx: &FileContext,
    ) -> Option<usize> {
        let Some(operator) = &call.callee_operator else {
            let written = trailing_name(&content[..call.code_before]);
            let offset = call.code_before - written.len();
            let class = ctx.resolve_name_at(written, offset as u32);
            return (is_instantiation(&content[..offset]) && crate::drupal::is_url_class(&class))
                .then_some(0);
        };
        let found = self.string_call_at(content, cursor, code, ctx)?;
        let subject = found.subject.as_deref()?;
        if operator.is_static {
            let class = ctx.resolve_name_at(subject, cursor as u32);
            return crate::drupal::static_route_argument(&class, &found.method_name);
        }
        crate::drupal::route_parameter_call(&found.method_name)?;
        (self.receiver_call_key(subject, &found.method_name, 0, content, cursor, ctx)
            == Some(StringKeyKind::DrupalRoute))
        .then_some(0)
    }
}

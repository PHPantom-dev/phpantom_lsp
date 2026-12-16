//! Discarded `#[\NoDiscard]` result diagnostics.
//!
//! PHP 8.5 warns when a function or method marked `#[\NoDiscard]` is
//! called as a statement of its own, throwing its result away:
//!
//! ```php
//! #[\NoDiscard]
//! function mintId(): int { return 1; }
//!
//! mintId();        // warning: the return value is discarded
//! (void) mintId(); // fine: the documented opt-out
//! ```
//!
//! Only the resolved callee's own attribute counts, as PHP does not
//! inherit it onto an override.  A call whose callee lacks the attribute
//! is never reported, so this is not a generic unused-result lint.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;

use super::helpers::{FileDiagnosticContext, make_diagnostic, matching_call_results};

/// Diagnostic code used for a discarded `#[\NoDiscard]` result.
pub(crate) const DISCARDED_RETURN_VALUE_CODE: &str = "discarded_return_value";

impl Backend {
    /// Collect discarded `#[\NoDiscard]` result diagnostics for a single
    /// file.
    ///
    /// Appends diagnostics to `out`.  The caller is responsible for
    /// publishing them via `textDocument/publishDiagnostics`.
    pub fn collect_discarded_result_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let ctx = FileDiagnosticContext::gather(self, uri);
        self.collect_discarded_result_diagnostics_with_context(&ctx, uri, content, out);
    }

    /// [`Self::collect_discarded_result_diagnostics`] over an
    /// already-gathered [`FileDiagnosticContext`].
    pub(crate) fn collect_discarded_result_diagnostics_with_context(
        &self,
        ctx: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let calls = matching_call_results(
            self,
            ctx,
            uri,
            content,
            &ctx.symbol_map.discarded_calls,
            |target| target.no_discard,
        );
        out.extend(calls.into_iter().map(|(range, callee)| {
            make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                DISCARDED_RETURN_VALUE_CODE,
                format!("Result of {callee} must be used; cast the call to (void) to discard it"),
            )
        }));
    }
}

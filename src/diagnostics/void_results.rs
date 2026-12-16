//! Diagnostics for using the result of a `void` call.
//!
//! A function or method whose native return type is `void` returns
//! nothing, so a caller that reads its result gets `null`:
//!
//! ```php
//! function flush(): void {}
//!
//! flush();             // fine
//! $flushed = flush();  // warning: always null
//! if (flush()) {}      // warning: never true
//! ```
//!
//! Only the native return type counts: a `@return void` over an untyped
//! signature does not stop the body returning a value.  A call whose
//! value goes nowhere (see [`crate::symbol_map::SymbolMap::used_result_calls`])
//! is never reported.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;

use super::helpers::{FileDiagnosticContext, make_diagnostic, matching_call_results};

/// Diagnostic code used for a used `void` result.
pub(crate) const VOID_RESULT_USED_CODE: &str = "used_void_result";

impl Backend {
    /// Collect used `void` result diagnostics for a single file.
    ///
    /// Appends diagnostics to `out`.  The caller is responsible for
    /// publishing them via `textDocument/publishDiagnostics`.
    pub fn collect_void_result_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let ctx = FileDiagnosticContext::gather(self, uri);
        self.collect_void_result_diagnostics_with_context(&ctx, uri, content, out);
    }

    /// [`Self::collect_void_result_diagnostics`] over an already-gathered
    /// [`FileDiagnosticContext`].
    pub(crate) fn collect_void_result_diagnostics_with_context(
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
            &ctx.symbol_map.used_result_calls,
            |target| target.native_void,
        );
        out.extend(calls.into_iter().map(|(range, callee)| {
            make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                VOID_RESULT_USED_CODE,
                format!("Result of {callee} is used, but it returns void"),
            )
        }));
    }
}

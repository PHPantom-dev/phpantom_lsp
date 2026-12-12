//! Diagnostics — collect and deliver LSP diagnostics for PHP files.
//!
//! This module collects diagnostics from multiple providers and delivers
//! them to the editor.
//!
//! ## Diagnostic code naming convention
//!
//! Every diagnostic has a `code` string that identifies the rule. Users
//! write codes into ignore rules and inline comments, so a code is a
//! public interface: renaming one means adding its old spelling to
//! [`identifiers`] so those keep matching. When adding a new diagnostic,
//! follow these rules:
//!
//! 1. **All `snake_case`, no dots or other separators.**
//! 2. **Codes read as noun phrases describing the problem**, not bare
//!    categories. Prefer `argument_count_mismatch` over `argument_count`.
//!    The word for the kind of problem comes first
//!    (`used_void_result`, `discarded_return_value`).
//! 3. **`unknown_*`** — a PHP symbol could not be resolved (class,
//!    function, member, variable).
//! 4. **`unused_*`** — symbol is defined/imported but never referenced.
//! 5. **`type_mismatch_*`** — a value's type doesn't satisfy a constraint
//!    (`type_mismatch_argument`, `type_mismatch_return`,
//!    `type_mismatch_property`).
//! 6. **`missing_*`** — a required declaration is absent (e.g.
//!    `missing_implementation` for unimplemented interface methods).
//! 7. **`invalid_*`** — a structural/syntactic violation (e.g.
//!    `invalid_class_kind`), and a framework name that is not declared
//!    (`invalid_laravel_route`, `invalid_symfony_form_option`).
//! 8. **`deprecated_usage`** — usage of a deprecated symbol.
//! 9. **`syntax_error`** — parser-level errors.
//! 10. **`unresolved_*`** — the analyser couldn't determine the type of an
//!     expression (opt-in coverage hints).
//! 11. **A framework or template language follows the kind of problem**:
//!     `invalid_laravel_route`, `unclosed_blade_directive`,
//!     `missing_phpunit_parent_call`.  Name the narrowest one the rule
//!     belongs to (`blade`, `livewire`, `inertia`, `twig`, `dql`, before
//!     `laravel`, `symfony`, `doctrine`).  A code without one is about
//!     PHP itself.
//!
//! Two native delivery models are supported:
//!
//! - **Pull model** (`textDocument/diagnostic`, LSP 3.17) — the editor
//!   requests diagnostics when it needs them.  Only visible files are
//!   diagnosed.  Cross-file invalidation uses `workspace/diagnostic/refresh`.
//!   This is the preferred model when the client supports it.
//!
//! - **Push model** (`textDocument/publishDiagnostics`) — the server
//!   pushes diagnostics after every edit.  Used as a fallback for clients
//!   that do not advertise pull-diagnostic support.
//!
//! Native diagnostics are intentionally sent through exactly one of these
//! channels per client.  When pull is available, PHPantom uses pull only;
//! push is reserved for clients that do not support pull.  Mixing both for
//! the same native diagnostics makes client-side merge behavior ambiguous and
//! can surface duplicates or flicker.
//!
//! Providers are grouped into three phases so that cheap results appear
//! immediately and expensive external tools never block native feedback:
//!
//! ## Phase 1 — fast (no type resolution)
//!
//! - **Syntax error diagnostics** — surface parse errors from the Mago
//!   parser as Error-severity diagnostics.  The most fundamental
//!   diagnostic: without it, a user with a typo gets no feedback until
//!   they try to run the code.
//! - **Unused `use` dimming** — dim `use` declarations that are not
//!   referenced anywhere in the file with `DiagnosticTag::Unnecessary`.
//! - **Unused variable diagnostics** — dim variables that are assigned
//!   or bound as a parameter but never read in the same scope.
//! - **Namespace mismatch diagnostics** — report a single-class file
//!   whose declared namespace disagrees with the PSR-4 mapping derived
//!   from its path.
//! - **Class name mismatch diagnostics** — report a single-class file
//!   whose class name disagrees with the name PSR-4 expects for its path.
//! - **Unreachable code diagnostics** — dim the statements that follow one
//!   which always leaves the block (`return`, `throw`, `exit`, `die`,
//!   `continue`, `break`, or an `if` whose every branch does).  Reads the
//!   shape of the statement list only, so it needs no type resolution.
//!
//! ## Phase 2 — slow (require type resolution)
//!
//! - **Unknown class diagnostics** — report `ClassReference` spans that
//!   cannot be resolved through any resolution phase (use-map, local
//!   classes, same-namespace, fqn_uri_index, PSR-4, stubs).
//! - **Unknown member diagnostics** — report `MemberAccess` spans where
//!   the member does not exist on the resolved class after full
//!   resolution (inheritance + virtual member providers).  Suppressed
//!   when the class has `__call` / `__callStatic` / `__get` magic methods.
//! - **Unknown function diagnostics** — report function calls that
//!   cannot be resolved to any known function definition.
//! - **Undefined variable diagnostics** — report variable reads that
//!   have no prior definition (assignment, parameter, foreach binding,
//!   catch variable, `global`, `static`, `use()` clause, or `list()`
//!   destructuring) in the same scope.  Uses a conservative Phase 1
//!   approach: any assignment anywhere in the function counts as a
//!   definition.  Suppressed for superglobals, `isset()` / `empty()`
//!   guards, `compact()` references, `extract()` calls, variable
//!   variables (`$$`), `@` error suppression, and `@var` annotations.
//! - **Unresolved member access diagnostics** (opt-in) — report
//!   `MemberAccess` spans where the **subject type** cannot be resolved
//!   at all.  Off by default; enable via `[diagnostics]
//!   unresolved-member-access = true` in `.phpantom.toml`.  Uses
//!   `Severity::HINT` to surface type-coverage gaps without drowning
//!   the editor in warnings.
//! - **Unhandled exception diagnostics** (opt-in) — report a `throw`, or
//!   a call whose callee declares `@throws`, whose checked exception no
//!   enclosing `try` catches and the function's own `@throws` does not
//!   cover.  Off by default; enable via `[diagnostics]
//!   unhandled-exceptions = true`.
//! - **Unused parameter diagnostics** (opt-in) — dim trailing
//!   parameters a function, closure, or method never reads.  Off by
//!   default; enable via `[diagnostics] unused-parameters = true`.
//! - **Argument count diagnostics** — report calls where the number of
//!   arguments does not match the function/method signature.
//! - **Implementation error diagnostics** — report concrete classes that
//!   fail to implement all required methods from their interfaces or
//!   abstract parents.  Reuses the same missing-method detection as the
//!   "Implement missing methods" code action.
//! - **Incompatible trait property diagnostics** — report a class or
//!   trait that picks up the same property from two traits (or a trait
//!   and its own body) with declarations PHP rejects as incompatible.
//! - **`@deprecated` usage diagnostics** — report references to symbols
//!   marked `@deprecated` with `DiagnosticTag::Deprecated` (renders as
//!   strikethrough in most editors).  Requires resolving the reference
//!   to its declaration, so this runs here rather than in Phase 1.
//! - **Class case mismatch diagnostics** — report a class reference
//!   whose spelling differs only in case from its PSR-4 declaration,
//!   which loads fine on case-insensitive filesystems but fatals on
//!   Linux.
//! - **Type mismatch diagnostics** — report argument, return, and
//!   property-assignment values whose type does not satisfy the
//!   declared/inferred type.
//! - **String conversion diagnostics** — report an object used as a
//!   string (`echo`, concatenation, interpolation, a `(string)` cast)
//!   whose class has no `__toString()`.
//! - **Member visibility diagnostics** — report a `private` or
//!   `protected` property, method, or class constant reached from a
//!   scope PHP does not let see it.  Emitted from the unknown-member
//!   walk, which has already resolved the subject.  Suppressed when the
//!   class declares a magic handler that would answer for the member.
//! - **Readonly write diagnostics** — report writes to a `readonly`
//!   property from outside the class that declares it, and second
//!   writes from inside it once the constructor has initialized the
//!   property.
//! - **Uninitialized property diagnostics** — report a typed property
//!   with no default that only its own class may write and that nothing
//!   in the class ever writes, so reading it throws, and a read of a
//!   fresh object's property before anything writes it.
//! - **Invalid class kind diagnostics** — report a class-like name used
//!   in a syntactic position (`new`, `implements`, `instanceof`, …) that
//!   its kind (class/interface/trait/enum) cannot satisfy.
//! - **Laravel string key / command parameter diagnostics** (Laravel
//!   projects only) — report route/config/view/translation/command
//!   names and morph aliases that don't resolve to a known declaration,
//!   and `$this->argument()` / `$this->option()` calls that aren't in
//!   the enclosing command's `$signature`.
//!
//! ## Phase 3 — heavy (external process, dedicated workers)
//!
//! - **PHPStan proxy diagnostics** — run PHPStan in editor mode
//!   (`--tmp-file` / `--instead-of`) and surface its errors as LSP
//!   diagnostics.  Auto-detected via `vendor/bin/phpstan` or `$PATH`;
//!   configurable in `.phpantom.toml` under `[phpstan]`.
//!
//!   PHPStan runs in a **dedicated worker task**, separate from the
//!   main diagnostic worker, because it is extremely slow and
//!   resource-intensive.  At most one PHPStan process runs at a time.
//!   If edits arrive while PHPStan is running, the pending URI is
//!   updated and the worker picks it up after the current run finishes.
//!   Native diagnostics (phases 1 and 2) are never blocked.
//!
//! - **PHPCS proxy diagnostics** — run PHP_CodeSniffer via
//!   `phpcs --report=json` and surface coding standard violations as
//!   LSP diagnostics.  Auto-detected via `vendor/bin/phpcs` or `$PATH`,
//!   independent of what `composer.json` declares; configurable under
//!   `[phpcs]`.
//!
//!   PHPCS runs in its own **dedicated worker task**, following the
//!   same pattern as the PHPStan worker.  At most one PHPCS process
//!   runs at a time, with the same debounce and pending-URI slot
//!   design.
//!
//! - **PHPMD proxy diagnostics** — run PHP Mess Detector 3 via
//!   `phpmd analyze --format=json -` and surface its findings as LSP
//!   diagnostics.  Auto-detected via `vendor/bin/phpmd` or `$PATH` when
//!   the project has a PHPMD config file; configurable under `[phpmd]`.
//!   Runs in its own **dedicated worker task**, like PHPCS.
//!
//! - **Mago lint proxy diagnostics** — run `mago lint --reporting-format
//!   json --stdin-input` and surface AST-level lint issues (style,
//!   naming, code smells) as LSP diagnostics.  Auto-detected when
//!   `mago.toml` exists at the workspace root and `vendor/bin/mago` or
//!   `mago` on `$PATH` is available; configurable under `[mago]`.
//!
//!   Mago lint runs in its own **dedicated worker task**, following the
//!   same pattern as the PHPCS worker.  Source: `"mago-lint"`.
//!
//! - **Mago analyze proxy diagnostics** — run `mago analyze
//!   --reporting-format json --stdin-input` and surface type-aware
//!   analysis issues (type mismatches, unreachable code, unused
//!   definitions) as LSP diagnostics.  Same auto-detection as Mago lint.
//!
//!   Mago analyze runs in its own **dedicated worker task**, following
//!   the same pattern as the PHPStan worker.  Source: `"mago-analyze"`.
//!
//! ## Publishing strategy
//!
//! Each diagnostic source has its own per-URI cache:
//!
//! | Cache                    | Source             |
//! | ------------------------ | ------------------ |
//! | `diag_last_fast`           | Phase 1 (fast)     |
//! | `diag_last_slow`           | type resolution    |
//! | `phpstan_tool.last_diags`  | PHPStan            |
//! | `phpcs_tool.last_diags`    | PHPCS              |
//! | `phpmd_tool.last_diags`    | PHPMD              |
//! | `mago_lint_tool.last_diags`| Mago lint          |
//! | `mago_analyze_tool.last_diags` | Mago analyze  |
//!
//! When any source finishes, [`Backend::assemble_and_push`] reads all
//! per-source caches for the URI, merges them into a single set,
//! deduplicates, and filters suppressions.
//!
//! **Push mode:** The merged set is published via
//! `textDocument/publishDiagnostics`.  As each source finishes, its
//! cache is updated and the full assembled set is pushed.  The user
//! sees results incrementally: fast diagnostics first, then slow,
//! then PHPStan/PHPCS/Mago as each completes.  The pushed set is also
//! cached with a `resultId` as in pull mode, since pull support is
//! advertised to every client and a push client may pull anyway.
//!
//! **Pull mode:** Nothing is pushed via `publishDiagnostics`.  The
//! merged set is cached in `diag_last_full` with a bumped `resultId`
//! and the editor is asked to re-pull via `workspace/diagnostic/refresh`.
//! A source run that reproduces the cached set exactly leaves both the
//! cache and the `resultId` alone and sends no refresh: LSP has no
//! per-document refresh, so each one costs a workspace-wide re-pull and
//! is worth sending only for a real change.
//! The pull handler (`textDocument/diagnostic`) returns this cached set
//! once it reflects the document's current text.  It never computes
//! inline (a synchronous compute on the request path can wedge the
//! transport under a typing burst, see [`trigger_diagnostics_for_pull`]);
//! instead it queues a background pass when nothing is cached and holds
//! the request until the worker has delivered the fast phase of the pass
//! the document is owed, or the whole pass in Neovim (see
//! `Backend::await_fresh_diagnostics` in `pull.rs`).  The
//! worker's completion still requests a `workspace/diagnostic/refresh`
//! for the editor's other views of the result.  A pull-capable client already has a
//! canonical native diagnostic stream, so pushing the same native
//! diagnostics as well would create two competing streams that clients
//! may merge differently.
//!
//! External tool workers (PHPStan, PHPCS, Mago) use their own
//! debounce timers in both modes because they are expensive.
//!
//! ## Edits inside function bodies
//!
//! The slow phase keeps what its last pass found: when the edit since
//! then only touched some function and method bodies, it diagnoses
//! those again and moves the rest of the file's slow diagnostics to
//! their new positions.  See [`incremental`] for when that is sound.
//!
//! ## Files that are not open
//!
//! Everything above covers the files the user has open.  Diagnostics
//! for the rest of the workspace are computed by a separate background
//! pass described in [`workspace`].

mod argument_count;
mod blade_call_site;
pub(crate) mod blade_component_tags;
mod blade_directives;
mod blade_imbalance;
mod blade_sections;
mod blade_signature;
pub(crate) mod class_case_mismatch;
mod class_init_facts;
pub(crate) mod class_name_mismatch;
mod collect;
pub(crate) mod cross_file;
pub(crate) mod data_providers;
mod dead_catches;
mod delivery;
mod deprecated;
mod destructuring_offsets;
mod discarded_results;
mod docblock_native_mismatch;
pub(crate) mod dql_syntax;
mod drupal_callbacks;
mod drupal_route_parameters;
mod dynamic_member_names;
mod eloquent_queries;
mod enum_errors;
pub(crate) mod existence_guards;
mod external;
pub(crate) mod helpers;
pub(crate) mod identifiers;
pub(crate) mod ignore_rules;
mod implementation_errors;
pub(crate) mod incompatible_method_tags;
mod incompatible_override;
pub(crate) mod incremental;
mod invalid_class_kind;
mod laravel_string_keys;
mod mass_assignment;
mod match_type_errors;
pub(crate) mod member_lookup;
pub(crate) mod member_visibility;
mod missing_return;
pub(crate) mod namespace_mismatch;
mod newer_builtins;
mod override_attribute;
pub(crate) mod parent_calls;
pub(crate) mod phpstan_equivalents;
mod property_type_errors;
mod pull;
mod readonly_writes;
mod return_type_errors;
mod stale;
pub(crate) mod state;
mod string_conversions;
mod subject_cache;
pub(crate) mod suppression;
mod symfony_constraint_options;
mod symfony_form_options;
mod syntax_errors;
mod trait_property_conflicts;
mod type_errors;
pub(crate) mod undefined_variables;
pub(crate) mod unhandled_exceptions;
mod uninitialized_properties;
mod uninitialized_reads;
pub(crate) mod unknown_classes;
pub(crate) mod unknown_functions;
pub(crate) mod unknown_members;
pub(crate) mod unreachable_code;
pub(crate) mod unresolved_member_access;
mod unused_imports;
pub(crate) mod unused_parameters;
pub(crate) mod unused_private_members;
pub(crate) mod unused_variables;
pub(crate) mod use_statements;
mod validation_strings;
mod void_results;
pub(crate) mod workspace;
pub(crate) mod yii_definitions;
pub(crate) mod yii_queries;
pub(crate) mod yii_relations;
pub(crate) mod yii_view_parameters;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;

// ── Helpers ─────────────────────────────────────────────────────────────────

impl Backend {
    /// Convert a byte range from the preprocessed (virtual) content back to
    /// an LSP range in the original source file.
    ///
    /// For standard PHP files, this is a straight conversion.  For Blade
    /// files, it converts the bytes to positions in the virtual PHP, then
    /// translates those positions back to original Blade coordinates using
    /// the source map.
    pub(crate) fn offset_range_to_lsp_range(
        &self,
        uri: &str,
        content: &str,
        start_byte: usize,
        end_byte: usize,
    ) -> Option<Range> {
        let blade = self
            .files
            .read()
            .get(uri)
            .and_then(|state| state.template.clone());
        if let Some(crate::file_state::TemplateFileState {
            virtual_php,
            source_map: map,
        }) = &blade
        {
            if start_byte > virtual_php.len() || end_byte > virtual_php.len() {
                return None;
            }

            let mut range =
                crate::text_position::byte_range_to_lsp_range(virtual_php, start_byte, end_byte);

            // A diagnostic originating in the prologue (injected headers)
            // is skipped rather than reported on line 1 of the Blade file.
            range.start = map.try_php_to_blade(range.start)?;
            range.end = map.try_php_to_blade(range.end)?;

            return Some(range);
        }

        // Fallback for standard PHP or if map is missing
        if start_byte > content.len() || end_byte > content.len() {
            return None;
        }

        Some(crate::text_position::byte_range_to_lsp_range(
            content, start_byte, end_byte,
        ))
    }
}

/// Build a diagnostic range from byte offsets, returning `None` if either
/// offset is past the end of `content`.
///
/// This thin wrapper around [`crate::text_position::byte_range_to_lsp_range`] adds
/// a bounds check so that stale byte offsets (e.g. from a previous AST
/// after an edit) are rejected instead of silently clamped to EOF.
///
/// The range stays in the coordinates of `content`: for a Blade template
/// that is the virtual PHP, not the template. A diagnostic range the
/// editor shows must go through [`Backend::offset_range_to_lsp_range`].
pub(crate) fn checked_byte_range_to_lsp_range(
    content: &str,
    start_byte: usize,
    end_byte: usize,
) -> Option<Range> {
    if start_byte > content.len() || end_byte > content.len() {
        return None;
    }
    Some(crate::text_position::byte_range_to_lsp_range(
        content, start_byte, end_byte,
    ))
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use super::*;

    #[test]
    fn test_offset_range_to_lsp_range_ignores_prologue() {
        let backend = Backend::new_test();
        let uri = "file:///test.blade.php";
        let content = "Hello World";
        backend.update_ast(uri, content);

        // The prologue (including the wrapper function declaration) comes first.
        let prologue = crate::blade::PROLOGUE_LINES;
        let virtual_php = backend
            .template_virtual_php_arc(uri)
            .expect("Virtual content should exist");

        // Find the start of the prologue's last line.
        let mut offset = 0;
        let mut lines_seen = 0;
        for (i, ch) in virtual_php.char_indices() {
            if lines_seen == prologue - 1 {
                offset = i;
                break;
            }
            if ch == '\n' {
                lines_seen += 1;
            }
        }

        // byte range in prologue
        let range = backend.offset_range_to_lsp_range(uri, content, offset, offset + 5);
        assert!(range.is_none(), "Diagnostic in prologue should be ignored");

        // byte range after prologue
        let mut after_offset = 0;
        let mut lines_seen = 0;
        for (i, ch) in virtual_php.char_indices() {
            if lines_seen == prologue {
                after_offset = i;
                break;
            }
            if ch == '\n' {
                lines_seen += 1;
            }
        }

        let range_after =
            backend.offset_range_to_lsp_range(uri, content, after_offset, after_offset + 5);
        assert!(
            range_after.is_some(),
            "Diagnostic after prologue should be kept"
        );
    }

    /// A diagnostic pull must defer to the debounced background worker and
    /// never run the expensive native pass on the request path. Computing
    /// inline holds a tower-lsp concurrency slot for the full multi-second
    /// pass, and editors pull on every keystroke — so a typing burst would
    /// fill every slot and wedge the transport (the regression this guards).
    #[test]
    fn pull_diagnostics_defer_to_worker_and_never_compute_inline() {
        let backend = crate::Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;

        let uri = "file:///defer.php";
        backend.update_ast(uri, "<?php\nclass A { public function f(): void {} }\n");

        backend.trigger_diagnostics_for_pull(uri);

        assert!(
            backend.diag.pending_uris.lock().contains(uri),
            "pull must schedule the file for the background worker"
        );
        assert!(
            !backend.diag.last_full.lock().contains_key(uri),
            "pull must not compute diagnostics inline on the request path"
        );
    }

    /// Files opened before the startup index finished never had the
    /// project tools scheduled, so the catch-up must queue every one of
    /// them for its own run rather than letting the last supersede the
    /// rest.
    #[test]
    fn project_tools_catch_up_queues_every_open_file() {
        let backend = crate::Backend::new_test();
        let uris = ["file:///first.php", "file:///second.php"];
        for uri in uris {
            backend
                .open_files
                .write()
                .insert(uri.to_string(), std::sync::Arc::new("<?php\n".to_string()));
            backend.schedule_external_diagnostics(uri.to_string());
        }
        assert!(
            !backend.phpstan_tool.has_pending(),
            "nothing runs before the index is ready"
        );

        backend.init_complete.store(true, Ordering::Release);
        backend.schedule_external_diagnostics_for_open_files();

        for tool in [
            &backend.phpstan_tool,
            &backend.phpcs_tool,
            &backend.phpmd_tool,
            &backend.mago_lint_tool,
            &backend.mago_analyze_tool,
        ] {
            let mut queued: Vec<String> = std::iter::from_fn(|| tool.take_next()).collect();
            queued.sort();
            assert_eq!(queued, uris);
        }
    }

    /// Regression test: the `analyse` CLI times each Phase 2 collector
    /// individually via the observer, and must see the whole collector
    /// list.  It used to carry its own copy of the list, which omitted
    /// the Laravel checks, so `analyze` reported no `invalid_laravel_*`
    /// errors on a Laravel project while the LSP reported them.
    #[test]
    fn observed_slow_diagnostics_report_every_collector() {
        let backend = Backend::new_test();
        backend
            .resolved_class_cache
            .write()
            .laravel_mut()
            .set_enabled(true);

        let uri = "file:///app/Http/observed.php";
        let php = "<?php\nclass Observed { public function run(): void { config('app.name'); } }\n";
        backend.update_ast(uri, php);

        let mut names: Vec<&'static str> = Vec::new();
        let mut out = Vec::new();
        backend.collect_slow_diagnostics_observed(
            uri,
            php,
            &mut out,
            Some(&mut |name, _elapsed| {
                names.push(name);
                true
            }),
        );

        for expected in [
            "unknown_class",
            "unknown_member",
            "argument_count_mismatch",
            "invalid_class_kind",
            "framework string keys",
            "invalid_laravel_command_parameter",
        ] {
            assert!(
                names.contains(&expected),
                "observer never saw the {expected} collector, only {names:?}"
            );
        }

        // Returning `false` stops the pass — this is how the CLI abandons
        // a file that blows its per-file deadline.
        let mut stopped: Vec<&'static str> = Vec::new();
        let mut out = Vec::new();
        backend.collect_slow_diagnostics_observed(
            uri,
            php,
            &mut out,
            Some(&mut |name, _elapsed| {
                stopped.push(name);
                false
            }),
        );
        assert_eq!(stopped.len(), 1, "observer must be able to stop the pass");
    }

    /// A source run that reproduces the cached diagnostics must not bump
    /// the `resultId` or ask the editor to re-pull.  Every source calls
    /// `assemble_and_push` whenever it finishes and most runs reproduce
    /// the previous result exactly, so bumping unconditionally cost a
    /// workspace-wide re-pull per run (a clean open file burned several
    /// of them during startup alone).
    #[tokio::test]
    async fn assemble_and_push_reports_change_only_on_difference() {
        let backend = Backend::new_test();
        backend.client_caps.write().pull_diagnostics = true;
        let uri = "file:///test.php";

        let diag = |line: u32| Diagnostic {
            range: Range::new(Position::new(line, 0), Position::new(line, 5)),
            severity: Some(DiagnosticSeverity::Error),
            message: "boom".to_string().into(),
            ..Default::default()
        };
        let result_id = || backend.diag.result_ids.lock().get(uri).copied();

        // First assembly: the client has nothing yet, so even an empty
        // set is news.
        assert!(backend.assemble_and_push(uri).await);
        assert_eq!(result_id(), Some(1));

        // Re-running every source over an unchanged file changes
        // nothing, so the client's cached result stays valid.
        assert!(!backend.assemble_and_push(uri).await);
        assert!(!backend.assemble_and_push(uri).await);
        assert_eq!(result_id(), Some(1));

        // A real diagnostic appearing is a change.
        backend
            .diag
            .last_fast
            .lock()
            .insert(uri.to_string(), vec![diag(1)]);
        assert!(backend.assemble_and_push(uri).await);
        assert_eq!(result_id(), Some(2));
        assert!(!backend.assemble_and_push(uri).await);

        // So is a slow source adding to it.
        backend
            .diag
            .last_slow
            .lock()
            .insert(uri.to_string(), vec![diag(7)]);
        assert!(backend.assemble_and_push(uri).await);
        assert_eq!(result_id(), Some(3));
        assert_eq!(
            backend.diag.last_full.lock().get(uri).map(Vec::len),
            Some(2)
        );

        // And so is the file becoming clean again.
        backend.diag.last_fast.lock().remove(uri);
        backend.diag.last_slow.lock().remove(uri);
        assert!(backend.assemble_and_push(uri).await);
        assert_eq!(result_id(), Some(4));
        assert!(!backend.assemble_and_push(uri).await);
        assert_eq!(result_id(), Some(4));
    }

    /// A reopened file must never be assigned a `resultId` the client
    /// could still be holding from before the close. Before the
    /// fix, `result_ids` was a per-file counter that `did_close` reset
    /// to nothing, so a reopened file's ids restarted at 1 and could
    /// climb back through a value the client had cached — a pull with
    /// that stale `previousResultId` would then wrongly answer
    /// `Unchanged` with pre-close diagnostics.
    #[tokio::test]
    async fn reopened_file_never_recycles_a_result_id() {
        let backend = Backend::new_test();
        backend.client_caps.write().pull_diagnostics = true;
        let uri = "file:///reopen.php";
        let result_id = || backend.diag.result_ids.lock().get(uri).copied();

        // The client observes a sequence of ids before closing the file.
        assert!(backend.assemble_and_push(uri).await);
        let seen_before_close = result_id();
        assert!(seen_before_close.is_some());

        backend.diag.last_fast.lock().insert(
            uri.to_string(),
            vec![Diagnostic {
                range: Range::new(Position::new(0, 0), Position::new(0, 1)),
                severity: Some(DiagnosticSeverity::Error),
                message: "boom".to_string().into(),
                ..Default::default()
            }],
        );
        assert!(backend.assemble_and_push(uri).await);
        let last_seen_before_close = result_id();
        assert_ne!(seen_before_close, last_seen_before_close);

        // Close drops the file's cached id and full set entirely.
        backend.clear_diagnostics_for_file(uri).await;
        assert_eq!(result_id(), None);

        // Reopen and recompute enough times that a per-file counter
        // reset to 0 would climb back through every id the client saw
        // before the close.
        backend.diag.last_fast.lock().remove(uri);
        for _ in 0..3 {
            backend.assemble_and_push(uri).await;
            backend.diag.last_fast.lock().insert(
                uri.to_string(),
                vec![Diagnostic {
                    range: Range::new(Position::new(0, 0), Position::new(0, 1)),
                    severity: Some(DiagnosticSeverity::Error),
                    message: "boom again".to_string().into(),
                    ..Default::default()
                }],
            );
            backend.assemble_and_push(uri).await;
            assert_ne!(result_id(), seen_before_close);
            assert_ne!(result_id(), last_seen_before_close);
        }
    }

    /// Pull support is advertised to every client, so a push client may
    /// send `textDocument/diagnostic` too. It must be answered with the
    /// set last published rather than an empty set, and an unchanged set
    /// must keep its `resultId` so a repeat pull answers `Unchanged`.
    #[tokio::test]
    async fn push_client_pull_returns_last_published_set() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        assert!(!backend.caps().pull_diagnostics);
        let uri = "file:///push.php";
        backend.diag.last_fast.lock().insert(
            uri.to_string(),
            vec![Diagnostic {
                range: Range::new(Position::new(0, 0), Position::new(0, 1)),
                severity: Some(DiagnosticSeverity::Error),
                message: "boom".to_string().into(),
                ..Default::default()
            }],
        );

        // Push mode never asks the client to re-pull.
        assert!(!backend.assemble_and_push(uri).await);

        let report = full_report(pull_document(&backend, uri, None).await)
            .expect("first pull must return the full set");
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].message, "boom".to_string().into());

        // Re-publishing the same set leaves the client's result valid.
        backend.assemble_and_push(uri).await;
        assert!(full_report(pull_document(&backend, uri, report.result_id).await).is_none());
    }

    /// The full set a pull answered with, or `None` for `Unchanged`.
    pub(crate) fn full_report(
        report: DocumentDiagnosticReport,
    ) -> Option<FullDocumentDiagnosticReport> {
        match report {
            DocumentDiagnosticReport::RelatedFullDocumentDiagnosticReport(full) => {
                Some(full.full_document_diagnostic_report)
            }
            DocumentDiagnosticReport::RelatedUnchangedDocumentDiagnosticReport(_) => None,
        }
    }

    async fn pull_document(
        backend: &Backend,
        uri: &str,
        previous_result_id: Option<String>,
    ) -> DocumentDiagnosticReport {
        backend
            .document_pull_diagnostic(DocumentDiagnosticParams {
                text_document: TextDocumentIdentifier {
                    uri: uri.parse().unwrap(),
                },
                identifier: None,
                previous_result_id,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap()
    }

    fn edit_open_file(backend: &Backend, uri: &str, text: &str) {
        backend
            .open_files
            .write()
            .insert(uri.to_string(), Arc::new(text.to_string()));
        backend.update_ast(uri, text);
        backend.schedule_diagnostics(uri.to_string());
    }

    /// A pull sent right after an edit must answer with the diagnostics
    /// of the edited text.  Editors pull immediately after `didChange`;
    /// answering from the cache then reported the set from before the
    /// edit as `Unchanged`, and a client that only re-pulls the workspace
    /// on refresh (Neovim) never saw the fresh set.
    #[tokio::test]
    async fn pull_after_edit_answers_with_the_edited_text() {
        let mut backend = Backend::new_test();
        // Parse edits on a background task, as the server does, so the
        // pull lands before the edit's pass is queued.
        backend.state_mut().sync_ast_updates = false;
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///stale_pull.php";
        edit_open_file(&backend, uri, "<?php\n\nclass Foo {\n");
        let broken = full_report(pull_document(&backend, uri, None).await)
            .expect("the first pull must return the full set");
        assert!(
            !broken.items.is_empty(),
            "the unclosed class must report a syntax error"
        );

        backend
            .on_did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    text_document_identifier: TextDocumentIdentifier {
                        uri: uri.parse().unwrap(),
                    },
                    version: 2,
                },
                content_changes: vec![
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        TextDocumentContentChangeWholeDocument {
                            text: "<?php\n\nclass Foo {}\n".to_string(),
                        },
                    ),
                ],
            })
            .await;
        let fixed = full_report(pull_document(&backend, uri, broken.result_id.clone()).await)
            .expect("a pull right after the edit must not answer Unchanged");
        assert!(
            fixed.items.is_empty(),
            "stale diagnostics: {:?}",
            fixed.items
        );
        assert_ne!(fixed.result_id, broken.result_id);

        worker.abort();
    }

    /// How long, on the paused test clock, a pull for `uri` waits for the
    /// pass that `schedule` queues.
    async fn pull_wait(backend: &Backend, uri: &str, schedule: fn(&Backend, String)) -> Duration {
        let start = tokio::time::Instant::now();
        schedule(backend, uri.to_string());
        full_report(pull_document(backend, uri, None).await)
            .expect("the pull must return the full set");
        start.elapsed()
    }

    /// Opening a file is a single event, so its first diagnostics must not
    /// wait out the debounce that coalesces a burst of keystrokes.  An
    /// edit still does.
    #[tokio::test(start_paused = true)]
    async fn opened_file_skips_the_debounce() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();
        let debounce = Duration::from_millis(delivery::DIAGNOSTIC_DEBOUNCE_MS);

        let opened = "file:///opened.php";
        backend
            .open_files
            .write()
            .insert(opened.to_string(), Arc::new("<?php\n".to_string()));
        backend.update_ast(opened, "<?php\n");
        let open_wait = pull_wait(&backend, opened, Backend::schedule_diagnostics_on_open).await;
        assert!(open_wait < debounce, "open waited {open_wait:?}");

        let edited = "file:///edited.php";
        backend
            .open_files
            .write()
            .insert(edited.to_string(), Arc::new("<?php\n".to_string()));
        backend.update_ast(edited, "<?php\n");
        let edit_wait = pull_wait(&backend, edited, Backend::schedule_diagnostics).await;
        assert!(edit_wait >= debounce, "edit waited {edit_wait:?}");

        worker.abort();
    }

    /// A pull that follows an edit releases the one held for the text
    /// before it, so pulls sent on every keystroke while the worker is
    /// still debouncing never pile up in tower-lsp's concurrency slots.
    #[tokio::test]
    async fn pull_after_an_edit_releases_a_held_one() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;

        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///held_pull.php";
        edit_open_file(&backend, uri, "<?php\n");
        let held = spawn_pull(&backend, uri);
        tokio::task::yield_now().await;
        assert!(!held.is_finished(), "a pull must wait for the queued pass");

        edit_open_file(&backend, uri, "<?php\n\n");
        let newer = spawn_pull(&backend, uri);
        held.await.unwrap();
        tokio::task::yield_now().await;
        assert!(!newer.is_finished(), "the newest pull keeps waiting");

        newer.await.unwrap();
        assert!(backend.diag.pull_generations.lock().is_empty());
        worker.abort();
    }

    /// A pull held for a pass must not wait forever once the worker that
    /// owes it has stopped, on shutdown or a panic.
    #[tokio::test]
    async fn stopped_worker_releases_held_pulls() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///orphaned_pull.php";
        edit_open_file(&backend, uri, "<?php\n");
        let held = spawn_pull(&backend, uri);
        tokio::task::yield_now().await;
        assert!(!held.is_finished(), "a pull must wait for the queued pass");

        worker.abort();
        held.await.unwrap();
    }

    /// The worker returns on shutdown and no longer counts as running, so
    /// pulls stop waiting on a queue nothing drains.
    #[tokio::test]
    async fn worker_stops_on_shutdown() {
        let backend = Backend::new_test();
        let worker = backend.spawn_diagnostic_worker();
        assert!(backend.diag.worker_alive.load(Ordering::Acquire));

        backend.shutdown_flag.store(true, Ordering::Release);
        backend.diag.notify.notify_one();
        worker.await.unwrap();
        assert!(!backend.diag.worker_alive.load(Ordering::Acquire));
    }

    /// A pull for a document that is not open queues a pass the worker
    /// skips, and is answered with an empty set once it has.
    #[tokio::test]
    async fn pull_for_an_unopened_document_is_answered_after_the_skipped_pass() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///never_opened.php";
        let report = full_report(pull_document(&backend, uri, None).await)
            .expect("a first pull must return the full set");
        assert!(report.items.is_empty());
        assert!(backend.diag.pending_uris.lock().is_empty());
        assert!(backend.diag.in_flight_uris.lock().is_empty());
        worker.abort();
    }

    /// A pull the client cancels while it is held leaves nothing behind.
    #[tokio::test]
    async fn cancelled_pull_leaves_no_generation_behind() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///cancelled_pull.php";
        edit_open_file(&backend, uri, "<?php\n");
        let held = spawn_pull(&backend, uri);
        tokio::task::yield_now().await;
        assert!(!held.is_finished(), "a pull must wait for the queued pass");

        held.abort();
        assert!(held.await.unwrap_err().is_cancelled());
        assert!(backend.diag.pull_generations.lock().is_empty());
        worker.abort();
    }

    /// A pull for an open file with nothing cached and nothing queued
    /// queues the pass itself and answers with its result, not with an
    /// empty set the client would keep.
    #[tokio::test]
    async fn pull_with_nothing_cached_waits_for_the_pass_it_queues() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///uncached_pull.php";
        let text = "<?php\n\nclass Foo {\n";
        backend
            .open_files
            .write()
            .insert(uri.to_string(), Arc::new(text.to_string()));
        backend.update_ast(uri, text);
        assert!(backend.diag.pending_uris.lock().is_empty());

        let report = full_report(pull_document(&backend, uri, None).await)
            .expect("a first pull must return the full set");
        assert!(
            !report.items.is_empty(),
            "the unclosed class must report a syntax error"
        );
        worker.abort();
    }

    /// A pull that lands while the project is still being indexed waits
    /// for startup and the pass it queues, instead of answering with an
    /// empty set that a client re-pulling only the workspace on refresh
    /// (Neovim) would keep until the first edit.
    #[tokio::test]
    async fn pull_during_startup_waits_for_the_first_pass() {
        let backend = Backend::new_test();
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///startup_pull.php";
        let text = "<?php\n\nclass Foo {\n";
        backend
            .open_files
            .write()
            .insert(uri.to_string(), Arc::new(text.to_string()));
        backend.update_ast(uri, text);
        backend.schedule_diagnostics(uri.to_string());
        assert!(
            backend.diag.pending_uris.lock().is_empty(),
            "nothing is queued before startup completes"
        );

        let held = spawn_pull(&backend, uri);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!held.is_finished(), "a pull must wait for startup");

        backend.init_complete.store(true, Ordering::Release);
        backend.diag.pass_done.notify_waiters();
        let report =
            full_report(held.await.unwrap()).expect("a first pull must return the full set");
        assert!(
            !report.items.is_empty(),
            "the unclosed class must report a syntax error"
        );
        worker.abort();
    }

    /// Two pulls of the same text, as a client sends when it opens a file
    /// and two of its features each ask for its diagnostics.  The first
    /// used to be released by the second and answer at once with an empty
    /// full report, which reads as "this file has no problems".  Both wait
    /// for the pass.
    #[tokio::test]
    async fn second_pull_of_the_same_text_does_not_release_the_first() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        // A worker that never runs: the test delivers the pass itself.
        backend.diag.worker_alive.store(true, Ordering::Release);

        let uri = "file:///two_pulls.php";
        let first = spawn_pull(&backend, uri);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let second = spawn_pull(&backend, uri);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            !first.is_finished(),
            "a pull of the same text must wait for the pass"
        );
        assert!(!second.is_finished(), "the newer pull waits for the pass");

        let found = Diagnostic {
            range: Range::new(Position::new(2, 0), Position::new(2, 1)),
            message: "found by the pass".to_string().into(),
            ..Default::default()
        };
        backend
            .diag
            .last_full
            .lock()
            .insert(uri.to_string(), vec![found]);
        backend.diag.pending_uris.lock().remove(uri);
        backend.diag.pass_done.notify_waiters();

        for held in [first, second] {
            let report = full_report(held.await.unwrap()).expect("a full report");
            assert_eq!(report.items.len(), 1);
        }
    }

    /// A file closed while its pull is held no longer has the text the
    /// pull arrived for, so the next pull of it releases that one.
    #[tokio::test]
    async fn pull_after_a_close_releases_a_held_one() {
        let backend = Backend::new_test();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        // A worker that never runs: the test delivers the pass itself.
        backend.diag.worker_alive.store(true, Ordering::Release);

        let uri = "file:///closed_pull.php";
        backend
            .open_files
            .write()
            .insert(uri.to_string(), Arc::new("<?php\n".to_string()));
        let held = spawn_pull(&backend, uri);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!held.is_finished(), "a pull must wait for the queued pass");

        backend.open_files.write().remove(uri);
        let newer = spawn_pull(&backend, uri);
        held.await.unwrap();
        assert!(!newer.is_finished(), "the newest pull keeps waiting");

        backend.diag.pending_uris.lock().remove(uri);
        backend.diag.pass_done.notify_waiters();
        newer.await.unwrap();
    }

    /// Simulates the worker diagnosing `uri`: in flight, with a set cached.
    fn pass_in_flight(backend: &Backend, uri: &str) {
        backend
            .diag
            .last_full
            .lock()
            .insert(uri.to_string(), Vec::new());
        backend.diag.in_flight_uris.lock().insert(uri.to_string());
    }

    /// In a client that pulls the document again on a refresh, a held pull
    /// answers once the pass has delivered its fast phase, so syntax
    /// errors show without waiting for the slow phase, which reaches the
    /// editor through the refresh after it.
    #[tokio::test]
    async fn fast_phase_releases_a_held_pull() {
        let backend = Backend::new_test();
        *backend.client_name.lock() = "Zed".to_string();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///fast_phase_pull.php";
        pass_in_flight(&backend, uri);
        let held = spawn_pull(&backend, uri);
        tokio::task::yield_now().await;
        assert!(!held.is_finished(), "a pull must wait for the fast phase");

        backend.diag.fast_delivered.lock().insert(uri.to_string());
        backend.diag.pass_done.notify_waiters();
        held.await.unwrap();
        worker.abort();
    }

    /// Clients not known to pull a document again on a refresh (Neovim,
    /// Emacs) would never see the slow phase if the fast phase answered
    /// their pull, so their held pull waits for the slow phase too.
    #[tokio::test]
    async fn unlisted_client_pull_waits_for_the_slow_phase() {
        let backend = Backend::new_test();
        *backend.client_name.lock() = "Neovim".to_string();
        backend.init_complete.store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        let worker = backend.spawn_diagnostic_worker();

        let uri = "file:///neovim_pull.php";
        pass_in_flight(&backend, uri);
        backend.diag.fast_delivered.lock().insert(uri.to_string());
        let held = spawn_pull(&backend, uri);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            !held.is_finished(),
            "an unlisted client's pull must wait for the slow phase"
        );

        backend.diag.in_flight_uris.lock().remove(uri);
        backend.diag.fast_delivered.lock().remove(uri);
        backend.diag.pass_done.notify_waiters();
        held.await.unwrap();
        worker.abort();
    }

    #[test]
    fn only_clients_seen_to_re_pull_get_the_fast_phase_answer() {
        let backend = Backend::new_test();
        for (name, expected) in [
            ("Visual Studio Code", true),
            ("Visual Studio Code - Insiders", true),
            ("Zed", true),
            ("Zed Preview", true),
            ("Neovim", false),
            ("GNU Emacs", false),
            ("Emacs", false),
            ("", false),
        ] {
            *backend.client_name.lock() = name.to_string();
            assert_eq!(backend.fast_phase_answers_pulls(), expected, "{name:?}");
        }
    }

    /// A pull held for startup is released when the server shuts down.
    #[tokio::test]
    async fn shutdown_releases_a_pull_held_for_startup() {
        let backend = Backend::new_test();
        let uri = "file:///shutdown_pull.php";
        let held = spawn_pull(&backend, uri);
        tokio::task::yield_now().await;
        assert!(!held.is_finished(), "a pull must wait for startup");

        backend.shutdown_flag.store(true, Ordering::Release);
        backend.diag.pass_done.notify_waiters();
        held.await.unwrap();
    }

    fn spawn_pull(
        backend: &Backend,
        uri: &'static str,
    ) -> tokio::task::JoinHandle<DocumentDiagnosticReport> {
        let backend = backend.clone_for_blocking();
        tokio::spawn(async move { pull_document(&backend, uri, None).await })
    }

    /// `publish_diagnostics_for_file` must not resurrect a closed file's
    /// caches. Before the fix, both Phase 1 and Phase 2 wrote into
    /// `last_fast`/`last_slow` (and cascaded into `last_full` via
    /// `assemble_and_refresh`) unconditionally, so a close landing
    /// mid-compute left the closed file's caches populated again right
    /// after `clear_diagnostics_for_file` had purged them. A file that
    /// was never in `open_files` exercises the same check.
    #[tokio::test]
    async fn publish_diagnostics_skips_write_when_file_not_open() {
        let backend = Backend::new_test();
        let uri = "file:///not_open.php";
        let content = Arc::new("<?php\nclass Foo {}\n".to_string());

        backend.publish_diagnostics_for_file(uri, &content).await;

        assert!(backend.diag.last_fast.lock().get(uri).is_none());
        assert!(backend.diag.last_slow.lock().get(uri).is_none());
        assert!(backend.diag.last_full.lock().get(uri).is_none());
    }

    /// With `[diagnostics] enabled = false` an open file is shown nothing,
    /// neither what the native passes would find nor what an external tool
    /// already reported, and switching it back on brings both back.
    #[tokio::test]
    async fn switching_diagnostics_off_shows_nothing() {
        let backend = Backend::new_test();
        let uri = "file:///broken.php";
        let content = Arc::new("<?php\n$a = ;\n".to_string());
        backend
            .open_files
            .write()
            .insert(uri.to_string(), Arc::clone(&content));
        backend.update_ast(uri, &content);
        backend.phpstan_tool.last_diags.lock().insert(
            uri.to_string(),
            vec![Diagnostic {
                range: Range::new(Position::new(0, 0), Position::new(0, 1)),
                message: "from phpstan".to_string().into(),
                ..Default::default()
            }],
        );
        let shown = || backend.diag.last_full.lock().get(uri).cloned();

        let set_enabled = |enabled: bool| {
            let mut config = backend.config();
            config.diagnostics.enabled = Some(enabled);
            backend.set_config(config);
        };

        set_enabled(false);
        backend.publish_diagnostics_for_file(uri, &content).await;
        assert_eq!(shown(), Some(Vec::new()));

        set_enabled(true);
        backend.publish_diagnostics_for_file(uri, &content).await;
        let shown = shown().unwrap();
        assert!(
            shown
                .iter()
                .any(|d| d.code == Some(Code::String("syntax_error".to_string())))
        );
        assert!(
            shown
                .iter()
                .any(|d| d.message == "from phpstan".to_string().into())
        );
    }

    /// An open file under a `[diagnostics] exclude` path gets no native
    /// diagnostics, while an external tool's result for it is still shown
    /// and a file beside the excluded directory is diagnosed as usual.
    #[tokio::test]
    async fn an_open_file_under_a_diagnostic_exclude_gets_no_native_diagnostics() {
        let dir = tempfile::tempdir().expect("temp dir");
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        let mut config = backend.config();
        config.diagnostics.exclude = Some(vec!["lib/thirdparty/".to_string()]);
        backend.set_config(config);

        let content = Arc::new("<?php\n$a = ;\n".to_string());
        let excluded = crate::util::path_to_uri(&dir.path().join("lib/thirdparty/a/Broken.php"));
        let own = crate::util::path_to_uri(&dir.path().join("lib/Broken.php"));
        for uri in [&excluded, &own] {
            backend
                .open_files
                .write()
                .insert(uri.clone(), Arc::clone(&content));
            backend.update_ast(uri, &content);
        }
        backend.phpstan_tool.last_diags.lock().insert(
            excluded.clone(),
            vec![Diagnostic {
                range: Range::new(Position::new(0, 0), Position::new(0, 1)),
                message: "from phpstan".to_string().into(),
                ..Default::default()
            }],
        );
        let is_syntax_error =
            |d: &Diagnostic| d.code == Some(Code::String("syntax_error".to_string()));

        backend
            .publish_diagnostics_for_file(&excluded, &content)
            .await;
        let shown = backend.diag.last_full.lock().get(&excluded).cloned();
        let shown = shown.expect("the excluded file's set is delivered");
        assert!(!shown.iter().any(is_syntax_error), "{shown:?}");
        assert!(
            shown
                .iter()
                .any(|d| d.message == "from phpstan".to_string().into())
        );

        backend.publish_diagnostics_for_file(&own, &content).await;
        let shown = backend.diag.last_full.lock().get(&own).cloned();
        assert!(shown.unwrap().iter().any(is_syntax_error));
    }

    /// Claude Code is shown every set published since its agent last acted,
    /// so a PHPStan result from before the agent's edit, which an editor
    /// would show until PHPStan runs again, is left out of what it gets.
    #[tokio::test]
    async fn claude_code_gets_no_external_result_for_an_older_text() {
        let uri = "file:///edited.php";
        let before = Arc::new("<?php\n$a = 1;\n".to_string());
        let after = Arc::new("<?php\n\n$a = 1;\n".to_string());
        let from_phpstan = Diagnostic {
            range: Range::new(Position::new(1, 0), Position::new(1, 1)),
            message: "from phpstan".to_string().into(),
            ..Default::default()
        };
        let shows_phpstan = |backend: &Backend| {
            backend
                .diag
                .last_full
                .lock()
                .get(uri)
                .is_some_and(|set| set.iter().any(|d| d.message == from_phpstan.message))
        };

        for (client, text, expected) in [
            ("Claude Code", &before, true),
            ("Claude Code", &after, false),
            ("Zed", &after, true),
        ] {
            let backend = Backend::new_test();
            *backend.client_name.lock() = client.to_string();
            backend
                .open_files
                .write()
                .insert(uri.to_string(), Arc::clone(text));
            backend.phpstan_tool.store_file_result(
                uri,
                vec![from_phpstan.clone()],
                Some(Arc::clone(&before)),
            );
            backend.assemble_and_push(uri).await;
            assert_eq!(shows_phpstan(&backend), expected, "{client}, {text:?}");
        }
    }

    /// A publish between Claude Code's edit and the slow pass it queued,
    /// such as an external tool finishing, would carry the slow results of
    /// the text before the edit, so it waits for that pass.
    #[tokio::test]
    async fn claude_code_gets_no_slow_results_for_an_older_text() {
        let uri = "file:///edited.php";
        let before = Arc::new("<?php\n$a = 1;\n".to_string());
        let after = Arc::new("<?php\n\n$a = 1;\n".to_string());
        let slow = Diagnostic {
            range: Range::new(Position::new(1, 0), Position::new(1, 1)),
            message: "from the slow pass".to_string().into(),
            ..Default::default()
        };

        for (client, text, expected) in [
            ("Claude Code", &before, true),
            ("Claude Code", &after, false),
            ("Zed", &after, true),
        ] {
            let backend = Backend::new_test();
            *backend.client_name.lock() = client.to_string();
            backend
                .open_files
                .write()
                .insert(uri.to_string(), Arc::clone(text));
            backend
                .diag
                .last_slow
                .lock()
                .insert(uri.to_string(), vec![slow.clone()]);
            backend
                .diag
                .slow_computed_on
                .lock()
                .insert(uri.to_string(), Arc::clone(&before));
            backend.assemble_and_push(uri).await;
            let published = backend
                .diag
                .last_full
                .lock()
                .get(uri)
                .is_some_and(|set| set.iter().any(|d| d.message == slow.message));
            assert_eq!(published, expected, "{client}, {text:?}");
        }
    }
}

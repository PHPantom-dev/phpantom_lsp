//! Undefined variable diagnostics.
//!
//! Walk each function/method/closure body in the file and flag every
//! variable read that has no prior definition (assignment, parameter,
//! foreach binding, catch binding, `global`, `static`, `use()` clause,
//! or `list()`/`[…]` destructuring) in the same scope.
//!
//! Diagnostics use `Severity::Error` because accessing an undefined
//! variable is a runtime notice/warning (and `ErrorException` in strict
//! setups).  This is the single most impactful diagnostic for catching
//! typos in variable names.
//!
//! ## Implementation
//!
//! A variable read is flagged only when no write of the same name exists
//! at a **lower byte offset** in the same frame.  Writes inside any
//! control-flow branch (if/else, switch, try/catch) still count, so the
//! analysis is conservative about branches but strict about source order:
//! it catches the common "used before assigned" typo while avoiding false
//! positives from branch-dependent definitions.  `/** @var Type $var */`
//! annotations are treated as a write at the annotation's position and are
//! scoped to the frame they appear in.  A `for` loop's step clause runs
//! after the body although it sits before it in the source, so a read
//! there also counts the writes in the loop body.
//!
//! ## Suppression / false-positive avoidance
//!
//! The following patterns suppress the diagnostic for a variable:
//!
//! - **Superglobals** (`$_GET`, `$_POST`, `$_SERVER`, etc.) and
//!   `$this` are always considered defined.
//! - **`isset($var)` / `empty($var)`** — the variable is being
//!   guarded, not used.  Reads inside `isset()` and `empty()` are
//!   suppressed.
//! - **What runs once a check found the variable** (`isset($var)`,
//!   `!empty($var)`, `$var ?? false`), and the left of a `??`, as long as
//!   the scope writes the variable somewhere: with no write at all the
//!   check can never pass.
//! - **The same in the body of a Blade or Tempest template**, without the
//!   write: a template's variables come from its caller, so checking for
//!   one is how it says that the caller may leave it out.  The content of
//!   a Tempest component tag is handed the same variables.
//! - **`compact('var')`** — `$var` is referenced by string name.
//!   All variable names mentioned in `compact()` calls are treated
//!   as defined in the scope the call is in.
//! - **`extract($array)`** — any variable could be defined; skip the
//!   scope (function, method, or closure) the call is in.
//! - **`$$dynamic`** — variable variables make static analysis
//!   unsound; skip the scope they are in.
//! - **`@$var`** — the error suppression operator signals intentional
//!   use of a potentially undefined variable.
//! - **`unset($var)`** — the variable is being destroyed, not read.
//!   `unset()` itself should not flag the variable.
//! - **`@var` annotation** — a `/** @var Type $var */` comment on
//!   the preceding line, or a plain `/* @var Type $var */` one, means
//!   the developer asserts the variable exists.
//! - **`$this`** inside a non-static method or closure — always
//!   defined.
//! - **`$this`** inside a static method or top-level code — flagged
//!   separately by other tools; we skip it.

use std::collections::HashSet;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::parser::with_parsed_program;
use crate::scope_collector::{
    AccessKind, ByRefCallKind, ByRefResolver, FrameKind, ScopeBody, ScopeMap,
    collect_function_scope_with_kind_and_resolver, collect_function_scope_with_resolver,
    collect_hook_scope_with_resolver, hook_body_span,
};
use crate::symbol_map::SymbolMap;
use crate::types::{FileContext, ParameterInfo, SharedVec};

use super::helpers::{FileDiagnosticContext, SUPERGLOBALS, make_diagnostic};

/// Emit [`mago_syntax::walker::Walker`] overrides that stop traversal at
/// nested variable scopes (closures, arrow functions, named function
/// declarations) while still walking an anonymous class's constructor
/// arguments, which belong to the enclosing scope.
macro_rules! stop_at_inner_scopes {
    ($ctx:ty) => {
        fn walk_closure(&self, _node: &'ast Closure<'arena>, _context: &mut $ctx) {}
        fn walk_arrow_function(&self, _node: &'ast ArrowFunction<'arena>, _context: &mut $ctx) {}
        stop_at_named_scopes!($ctx);
    };
}

/// Emit [`mago_syntax::walker::Walker`] overrides that stop traversal at
/// named function declarations and anonymous-class bodies, but walk into
/// closures and arrow functions, for collectors whose results the caller
/// assigns to the right frame by offset.
macro_rules! stop_at_named_scopes {
    ($ctx:ty) => {
        fn walk_function(&self, _node: &'ast Function<'arena>, _context: &mut $ctx) {}
        fn walk_anonymous_class(&self, node: &'ast AnonymousClass<'arena>, context: &mut $ctx) {
            if let Some(argument_list) = &node.argument_list {
                self.walk_partial_argument_list(argument_list, context);
            }
        }
    };
}

mod feature_guards;
mod includes;
mod offset_guards;

use feature_guards::collect_frame_features;
pub(crate) use feature_guards::{
    collect_compact_vars, collect_import_offsets, has_get_defined_vars,
};
use includes::{ANY_VARIABLE, IncludeResolver};
use offset_guards::{
    collect_checked_offsets, collect_error_suppressed_offsets, collect_isset_guarded_regions,
    collect_short_circuit_guarded_offsets, collect_var_annotations,
};

/// Diagnostic code used for undefined-variable diagnostics so that
/// code actions can match on it.
pub(crate) const UNKNOWN_VARIABLE_CODE: &str = "unknown_variable";

impl Backend {
    /// Collect undefined-variable diagnostics for a single file.
    ///
    /// Appends diagnostics to `out`.  The caller is responsible for
    /// publishing them via `textDocument/publishDiagnostics`.
    pub fn collect_undefined_variable_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let ctx = FileDiagnosticContext::gather(self, uri);
        self.collect_undefined_variable_diagnostics_with_context(&ctx, uri, content, out);
    }

    /// [`Self::collect_undefined_variable_diagnostics`] over an
    /// already-gathered [`FileDiagnosticContext`].
    pub(crate) fn collect_undefined_variable_diagnostics_with_context(
        &self,
        pass: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        // The file-level context resolves function and class names inside
        // the by-ref resolver.
        let file_ctx = &pass.file;

        with_parsed_program(content, "unknown_variable", |program, content| {
            let mut ctx = DiagnosticCtx {
                backend: self,
                uri,
                content,
                includes: IncludeResolver::new(self, uri),
                namespace: &None,
                var_annotations: None,
                diagnostics: Vec::new(),
            };

            for stmt in program.statements.iter() {
                // A `namespace` block is a top-level statement, and its
                // names resolve through its own imports and namespace.
                let offset = stmt.span().start.offset;
                ctx.namespace = file_ctx.namespace_at(offset);

                // Build a by-ref resolver that uses Backend to look up
                // function and method signatures.  This lets the scope
                // collector mark by-ref arguments as writes for
                // user-defined functions, static methods, and constructors,
                // not just the hardcoded table.
                let site = ByRefSite {
                    file_ctx,
                    at: offset,
                    content,
                    symbol_map: &pass.symbol_map,
                };
                let resolver: ByRefResolver<'_> =
                    &|call_kind: &ByRefCallKind<'_>, enclosing_class_name: Option<&str>| {
                        self.resolve_call_parameters(call_kind, enclosing_class_name, &site)
                    };
                collect_from_statement(stmt, &mut ctx, Some(&resolver));
            }

            out.extend(ctx.diagnostics);
        });
    }

    /// The parameters the callee of a given call declares, or `None` if it
    /// cannot be resolved.
    pub(crate) fn resolve_call_parameters(
        &self,
        call_kind: &ByRefCallKind<'_>,
        enclosing_class_name: Option<&str>,
        site: &ByRefSite<'_>,
    ) -> Option<SharedVec<ParameterInfo>> {
        let file_ctx = site.file_ctx;
        let file_use_map = file_ctx.use_map_at(site.at);
        let file_namespace = file_ctx.namespace_at(site.at);
        let (class_name, method_name) = match call_kind {
            ByRefCallKind::Function(name) => {
                let func_info = self.resolve_function_name(
                    name,
                    file_use_map,
                    &file_ctx.symbol_imports_at(site.at).functions,
                    file_namespace,
                )?;
                return Some(func_info.parameters);
            }
            ByRefCallKind::StaticMethod(class_name, method_name)
            | ByRefCallKind::InstanceMethod(class_name, method_name) => (*class_name, *method_name),
            ByRefCallKind::Constructor(class_name) => (*class_name, "__construct"),
            ByRefCallKind::CallAt(args_start) => {
                // The callee's type comes from the same inference every
                // other consumer of a call site uses.
                let callee = site.symbol_map.call_sites.callee_at(*args_start)?;
                let target = self.resolve_callable_target_at_offset(
                    callee,
                    site.content,
                    *args_start,
                    file_ctx,
                )?;
                return Some(target.parameters);
            }
        };
        let cls = self.resolve_call_class(
            class_name,
            enclosing_class_name,
            file_use_map,
            file_namespace,
        )?;
        let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
            &cls,
            &|name: Fqn<'_>| self.find_or_load_class(&name),
            Some(&self.resolved_class_cache),
        );
        Some(merged.get_method(method_name)?.parameters.clone())
    }

    /// Resolve the class a call names (`Cls::method()`, `new Cls()`,
    /// `(new Cls)->method()`) to its [`ClassInfo`].
    ///
    /// A written name follows PHP's rule (the imports, else the current
    /// namespace, never a global class), and the relative names `self`,
    /// `static` and `parent` resolve against the class enclosing the call.
    fn resolve_call_class(
        &self,
        class_name: &str,
        enclosing_class_name: Option<&str>,
        file_use_map: &std::collections::HashMap<String, String>,
        file_namespace: &Option<String>,
    ) -> Option<std::sync::Arc<crate::types::ClassInfo>> {
        if crate::class_lookup::is_class_keyword(class_name) {
            let enclosing_fqn =
                crate::names::resolve_to_fqn(enclosing_class_name?, file_use_map, file_namespace);
            let enclosing_class = self.find_or_load_class(&enclosing_fqn)?;
            let fqn =
                crate::class_lookup::resolve_class_keyword(class_name, Some(&enclosing_class))?;
            return self.find_or_load_class(&fqn);
        }

        self.find_or_load_class(&crate::names::resolve_to_fqn(
            class_name,
            file_use_map,
            file_namespace,
        ))
    }
}

/// The file a [`ByRefResolver`] looks callees up from.
pub(crate) struct ByRefSite<'a> {
    /// The file's names and classes.
    pub(crate) file_ctx: &'a FileContext,
    /// An offset in the code being collected, which picks the `namespace`
    /// block whose imports resolve a written callee name.
    pub(crate) at: u32,
    /// The text `symbol_map` was built from.
    pub(crate) content: &'a str,
    /// The file's call sites, which a call on an inferred receiver is
    /// resolved through.
    pub(crate) symbol_map: &'a SymbolMap,
}

// ─── Internal context ───────────────────────────────────────────────────────

/// Collects diagnostics while walking the AST.
struct DiagnosticCtx<'a> {
    backend: &'a Backend,
    uri: &'a str,
    content: &'a str,
    includes: IncludeResolver<'a>,
    /// The namespace of the top-level statement being walked, which the
    /// constants in an include path resolve against.
    namespace: &'a Option<String>,
    /// The file's `/** @var Type $var */` annotations, collected on first
    /// use: they come from one scan of the whole file, so every scope
    /// shares them.
    var_annotations: Option<std::rc::Rc<[(String, u32)]>>,
    diagnostics: Vec<Diagnostic>,
}

// ─── AST walking — find all function/method/closure bodies ──────────────────

/// Walk a top-level statement, recursing into namespace blocks,
/// class declarations, and function bodies.
fn collect_from_statement(
    stmt: &Statement<'_>,
    ctx: &mut DiagnosticCtx<'_>,
    resolver: Option<ByRefResolver<'_>>,
) {
    match stmt {
        Statement::Function(func) => {
            if !super::incremental::reports_site(func.name.span.start.offset) {
                return;
            }
            let body_start = func.body.left_brace.start.offset;
            let body_end = func.body.right_brace.end.offset;
            let scope = collect_function_scope_with_resolver(
                &func.parameter_list,
                func.body.statements.as_slice(),
                body_start,
                body_end,
                resolver,
            );
            check_scope(
                &scope,
                ScopeBody::Statements(func.body.statements.as_slice()),
                ctx,
                ScopeTraits {
                    this_is_defined: false,
                    is_template_body: is_template_wrapper(func.name.value),
                },
            );
        }
        Statement::Class(class) => {
            let class_name = crate::atom::bytes_to_str(class.name.value).to_string();
            collect_from_class_members(class.members.as_slice(), ctx, resolver, Some(&class_name));
        }
        Statement::Trait(tr) => {
            let trait_name = crate::atom::bytes_to_str(tr.name.value).to_string();
            collect_from_class_members(tr.members.as_slice(), ctx, resolver, Some(&trait_name));
        }
        Statement::Enum(en) => {
            let enum_name = crate::atom::bytes_to_str(en.name.value).to_string();
            collect_from_class_members(en.members.as_slice(), ctx, resolver, Some(&enum_name));
        }
        Statement::Interface(_) => {
            // Interfaces don't have method bodies.
        }
        Statement::Namespace(ns) => {
            for inner in ns.statements().iter() {
                collect_from_statement(inner, ctx, resolver);
            }
        }
        // Top-level code (outside any function/class).
        _ => {
            // We don't diagnose top-level code because PHP's global
            // scope has too many implicit variable definitions
            // (include/require, extract in bootstrap files, etc.).
        }
    }
}

/// Walk class-like members to find method and property hook bodies.
fn collect_from_class_members(
    members: &[ClassLikeMember<'_>],
    ctx: &mut DiagnosticCtx<'_>,
    resolver: Option<ByRefResolver<'_>>,
    class_name: Option<&str>,
) {
    for member in members.iter() {
        if !super::incremental::reports_site(member.span().start.offset) {
            continue;
        }
        match member {
            ClassLikeMember::Method(method) => {
                // A constructor-promoted property carries its hooks in
                // the parameter list, so they need checking whether or
                // not the constructor itself has a body.
                for param in method.parameter_list.parameters.iter() {
                    if let Some(hooks) = &param.hooks {
                        check_property_hooks(hooks, ctx, resolver, class_name);
                    }
                }

                let MethodBody::Concrete(block) = &method.body else {
                    continue;
                };
                let body_start = block.left_brace.start.offset;
                let body_end = block.right_brace.end.offset;

                let is_static = method
                    .modifiers
                    .iter()
                    .any(|m| matches!(m, Modifier::Static(_)));

                let body = ScopeBody::Statements(block.statements.as_slice());
                let scope = collect_function_scope_with_kind_and_resolver(
                    &method.parameter_list,
                    body,
                    body_start,
                    body_end,
                    FrameKind::Method,
                    resolver,
                    class_name.map(|s| s.to_string()),
                );

                check_scope(
                    &scope,
                    body,
                    ctx,
                    ScopeTraits {
                        this_is_defined: !is_static,
                        is_template_body: is_template_wrapper(method.name.value),
                    },
                );
            }
            ClassLikeMember::Property(Property::Hooked(hooked)) => {
                check_property_hooks(&hooked.hook_list, ctx, resolver, class_name);
            }
            _ => {}
        }
    }
}

/// Check each `get`/`set` body of a hooked property.
///
/// A hook body is a variable scope of its own, with `$this` always
/// defined (a hook is never static) and, for a `set` hook, the assigned
/// value as a parameter.
fn check_property_hooks(
    hooks: &PropertyHookList<'_>,
    ctx: &mut DiagnosticCtx<'_>,
    resolver: Option<ByRefResolver<'_>>,
    class_name: Option<&str>,
) {
    for hook in hooks.hooks.iter() {
        let Some((body_start, body_end, body)) = hook_body_span(hook) else {
            continue;
        };

        let scope = collect_hook_scope_with_resolver(
            hook,
            body,
            body_start,
            body_end,
            resolver,
            class_name.map(|s| s.to_string()),
        );

        check_scope(
            &scope,
            body,
            ctx,
            ScopeTraits {
                this_is_defined: true,
                is_template_body: false,
            },
        );
    }
}

// ─── Scope analysis ─────────────────────────────────────────────────────────

/// What [`check_scope`] needs to know about a scope besides its body.
struct ScopeTraits {
    this_is_defined: bool,
    /// Whether the scope is the function a template's body is lowered
    /// into, rather than PHP the template declares, such as the class of a
    /// single-file component.
    is_template_body: bool,
}

/// Whether `name` is the function template lowering wraps a body in.
fn is_template_wrapper(name: &[u8]) -> bool {
    name == crate::template::WRAPPER_FUNCTION.as_bytes()
}

/// Check a single scope (function/method body) for undefined variable reads.
///
/// For each variable read, we check whether the variable has been
/// written (assigned, declared as a parameter, etc.) at a **lower byte
/// offset** in the same frame.  Writes inside control-flow branches
/// (if/else, switch, try/catch) still count — we are conservative
/// about branches but strict about source order.  This catches the
/// common "used before assigned" typo while still avoiding false
/// positives from branch-dependent definitions.
fn check_scope(
    scope: &ScopeMap,
    body: ScopeBody<'_, '_>,
    ctx: &mut DiagnosticCtx<'_>,
    traits: ScopeTraits,
) {
    if scope.frames.is_empty() {
        return;
    }

    // Variable variables and `extract()` make a frame's variables
    // unknowable, and `compact()` names variables by string.  Each
    // applies to the frame it is written in.
    let features = collect_frame_features(body);

    // Collect variable names annotated with `/** @var Type $var */`
    // inline docblocks, each with the byte offset of its `$` sigil so it
    // can be treated as a scoped, source-ordered write rather than a
    // file-wide "always defined" name.
    let content = ctx.content;
    let var_annotated = std::rc::Rc::clone(
        ctx.var_annotations
            .get_or_insert_with(|| collect_var_annotations(content).into()),
    );

    // Collect byte offsets suppressed by the `@` error control
    // operator (e.g. `@$var`).
    let error_suppressed_offsets = collect_error_suppressed_offsets(body);

    // Collect byte offsets of variables inside `isset()` and `empty()`,
    // plus reads guarded by an `isset()`/`!isset()` earlier in the same
    // short-circuiting `&&`/`||` chain.
    let checked = collect_checked_offsets(body);
    let mut guarded_offsets = checked.guarded;
    guarded_offsets.extend(collect_short_circuit_guarded_offsets(body));

    // Collect the branches an `isset()` or `!empty()` check guards, so a
    // read there is not reported just because the only write to the
    // variable sits later in the source.
    let isset_regions = collect_isset_guarded_regions(body);

    // An include defines whatever the included file's top level does, at
    // the point the include ends.
    let include_writes = ctx.includes.include_writes(body, ctx.namespace);

    // Build a set of "always-defined" names that do not require a
    // prior write: superglobals and optionally $this.
    let mut always_defined: HashSet<&str> = HashSet::new();
    for sg in SUPERGLOBALS {
        always_defined.insert(sg);
    }
    if traits.this_is_defined {
        always_defined.insert("$this");
    }

    // Pre-compute the "own writes" for each frame: writes that are
    // directly inside the frame (not inside a nested sub-frame).
    let frame_own_writes: Vec<Vec<(&str, u32)>> = scope
        .frames
        .iter()
        .map(|frame| {
            let mut writes: Vec<(&str, u32)> = Vec::new();
            // Parameters (offset 0 = always before any read).
            for param in &frame.parameters {
                writes.push((param.as_str(), 0));
            }
            // Writes inside the frame body (excluding nested frames).
            for access in &scope.accesses {
                if !matches!(access.kind, AccessKind::Write | AccessKind::ReadWrite) {
                    continue;
                }
                if access.offset >= frame.start
                    && access.offset <= frame.end
                    && !is_in_nested_frame(access.offset, frame, &scope.frames)
                {
                    writes.push((access.name.as_str(), access.offset));
                }
            }
            // `/** @var Type $var */` annotations act as a write at the
            // annotation's offset, but only within the frame they appear in.
            for (name, offset) in var_annotated.iter() {
                if *offset >= frame.start
                    && *offset <= frame.end
                    && !is_in_nested_frame(*offset, frame, &scope.frames)
                {
                    writes.push((name.as_str(), *offset));
                }
            }
            for (name, offset) in &include_writes {
                if *offset >= frame.start
                    && *offset <= frame.end
                    && !is_in_nested_frame(*offset, frame, &scope.frames)
                {
                    writes.push((name.as_str(), *offset));
                }
            }
            writes
        })
        .collect();

    let template_frames = if traits.is_template_body {
        collect_template_frames(scope, ctx)
    } else {
        Vec::new()
    };

    for (frame_idx, frame) in scope.frames.iter().enumerate() {
        let sees = |offset: u32| sees_frame_offset(frame_idx, offset, &scope.frames);
        let template_scopes = template_scopes(frame_idx, &scope.frames, &template_frames);

        if features.bail_offsets.iter().any(|&offset| sees(offset)) {
            continue;
        }
        let compact_vars: HashSet<&str> = features
            .compact_names
            .iter()
            .filter(|(_, offset)| sees(*offset))
            .map(|(name, _)| name.as_str())
            .collect();

        // Build the list of writes visible to this frame by walking
        // up the parent-frame chain.  This correctly handles
        // arbitrary nesting depths (e.g. arrow fn inside closure
        // inside method, catch block inside closure, etc.).
        //
        // Visibility rules per frame kind:
        // - **Outermost / TopLevel / Function / Method**: own writes only
        // - **ArrowFunction / Catch**: parent's visible writes + own writes
        // - **Closure**: own writes only (captures are already recorded
        //   as Write accesses at body_start by the scope collector)
        let visible_writes = build_visible_writes(frame_idx, &scope.frames, &frame_own_writes);

        // Check reads: for each read, verify that a write of the same
        // name exists at a lower offset (or the name is always-defined).
        let frame_writes = &visible_writes;
        for access in &scope.accesses {
            if access.offset < frame.start || access.offset > frame.end {
                continue;
            }

            // Skip accesses inside nested frames.
            if is_in_nested_frame(access.offset, frame, &scope.frames) {
                continue;
            }

            if !matches!(access.kind, AccessKind::Read) {
                continue;
            }

            // Skip pseudo-variables.
            if access.name == "self" || access.name == "static" || access.name == "parent" {
                continue;
            }

            // Skip $this — even if not "defined", we don't flag it
            // (static methods will have $this reads flagged by other tools).
            if access.name == "$this" {
                continue;
            }

            // Skip if this read is guarded by isset() or empty().
            if guarded_offsets.contains(&access.offset) {
                continue;
            }

            // Skip if this read is under the @ error suppression operator.
            if error_suppressed_offsets.contains(&access.offset) {
                continue;
            }

            // Skip always-defined names.
            if always_defined.contains(access.name.as_str())
                || compact_vars.contains(access.name.as_str())
            {
                continue;
            }

            // Check if any write of this variable exists at a lower
            // offset.  Parameters use offset 0 so they always qualify.
            let defines_read = |name: &str| name == access.name || name == ANY_VARIABLE;
            let has_prior_write = frame_writes
                .iter()
                .any(|(name, off)| defines_read(name) && *off < access.offset);

            if has_prior_write {
                continue;
            }

            // A `for` loop's step clause runs after the loop body, so a
            // read there also sees the body's writes, which sit later in
            // the source.
            if scope.for_steps.iter().any(|step| {
                step.step_holds(access.offset)
                    && frame_writes
                        .iter()
                        .any(|(name, off)| defines_read(name) && step.body_holds(*off))
            }) {
                continue;
            }

            // The variable is only checked for, or an enclosing branch runs
            // once a check found it.  Outside a template, require a write
            // somewhere in the scope: with none at all the check can never
            // pass, and the read is a genuine typo rather than a write this
            // source-ordered pass missed.
            let is_checked = checked.coalesced.contains(&access.offset)
                || isset_regions.iter().any(|region| {
                    access.offset >= region.start
                        && access.offset < region.end
                        && region.names.contains(&access.name)
                        && (sees(region.start)
                            || template_scopes.iter().skip(1).any(|&outer| {
                                sees_frame_offset(outer, region.start, &scope.frames)
                                    && !assigns_in_frame(outer, &access.name, scope)
                            }))
                });
            if is_checked
                && (!template_scopes.is_empty()
                    || frame_writes.iter().any(|(name, _)| *name == access.name))
            {
                continue;
            }

            let var_len = access.name.len();
            let range = match ctx.backend.offset_range_to_lsp_range(
                ctx.uri,
                ctx.content,
                access.offset as usize,
                access.offset as usize + var_len,
            ) {
                Some(r) => r,
                None => continue,
            };

            let message = format!("Undefined variable {}", access.name);

            ctx.diagnostics.push(make_diagnostic(
                range,
                DiagnosticSeverity::Error,
                UNKNOWN_VARIABLE_CODE,
                message,
            ));
        }
    }
}

/// The frames of a template body that are handed the template's variables:
/// the body itself, and the closures the lowering isolates the content of
/// component tags in.  A closure the template wrote gets none of them.
fn collect_template_frames(scope: &ScopeMap, ctx: &DiagnosticCtx<'_>) -> Vec<usize> {
    let mut found: Vec<usize> = (0..scope.frames.len())
        .min_by_key(|&idx| scope.frames[idx].start)
        .into_iter()
        .collect();
    let mut closures = scope
        .frames
        .iter()
        .enumerate()
        .filter(|(_, frame)| frame.kind == FrameKind::Closure)
        .peekable();
    if closures.peek().is_some()
        && let Some(map) = ctx.backend.template_source_map(ctx.uri)
    {
        let lines = crate::text_position::LineIndex::new(ctx.content);
        found.extend(
            closures
                .filter(|(_, frame)| map.is_generated(lines.position(frame.start as usize)))
                .map(|(idx, _)| idx),
        );
    }
    found
}

/// The template frames whose variables reach the frame at `frame_idx`,
/// innermost first.  Empty when it is, or sits in, a scope of its own.
///
/// The first is the one whose variables the frame sees.  The others enclose
/// it: they share the data the template was rendered with, not what they
/// assign themselves.
fn template_scopes(
    frame_idx: usize,
    frames: &[crate::scope_collector::Frame],
    template_frames: &[usize],
) -> Vec<usize> {
    let mut scopes = Vec::new();
    if template_frames.is_empty() {
        return scopes;
    }
    let mut current = Some(frame_idx);
    while let Some(idx) = current {
        if template_frames.contains(&idx) {
            scopes.push(idx);
        } else if !matches!(
            frames[idx].kind,
            FrameKind::ArrowFunction | FrameKind::Catch
        ) {
            break;
        }
        current = find_parent_frame_idx(idx, frames);
    }
    scopes
}

/// Whether the frame at `frame_idx` assigns `name` itself.
fn assigns_in_frame(frame_idx: usize, name: &str, scope: &ScopeMap) -> bool {
    scope.accesses.iter().any(|access| {
        matches!(access.kind, AccessKind::Write | AccessKind::ReadWrite)
            && access.name == name
            && sees_frame_offset(frame_idx, access.offset, &scope.frames)
    })
}

/// Check whether a variable access at `offset` is inside a nested
/// frame (closure, arrow function) relative to the given `frame`.
/// Catch blocks are not treated as nested frames for this purpose
/// because variables defined in catch blocks leak into the enclosing
/// scope.
fn is_in_nested_frame(
    offset: u32,
    frame: &crate::scope_collector::Frame,
    frames: &[crate::scope_collector::Frame],
) -> bool {
    frame
        .nested_frames_at(frames, offset)
        .any(|f| f.kind != FrameKind::Catch)
}

/// Whether something written at `offset` belongs to the variables the
/// frame at `frame_idx` sees: it sits in the frame itself (catch blocks
/// included), or the frame is an arrow function or catch block, which
/// sees its parent's variables, and the parent sees it.
fn sees_frame_offset(
    frame_idx: usize,
    offset: u32,
    frames: &[crate::scope_collector::Frame],
) -> bool {
    let frame = &frames[frame_idx];
    if offset >= frame.start && offset <= frame.end && !is_in_nested_frame(offset, frame, frames) {
        return true;
    }
    matches!(frame.kind, FrameKind::ArrowFunction | FrameKind::Catch)
        && find_parent_frame_idx(frame_idx, frames)
            .is_some_and(|parent| sees_frame_offset(parent, offset, frames))
}

/// Find the index of the parent frame for `frame_idx`.
///
/// The parent is the smallest frame that strictly contains the given
/// frame.  Returns `None` for the outermost frame.
fn find_parent_frame_idx(
    frame_idx: usize,
    frames: &[crate::scope_collector::Frame],
) -> Option<usize> {
    let frame = &frames[frame_idx];
    let mut best: Option<usize> = None;
    for (i, candidate) in frames.iter().enumerate() {
        if i == frame_idx {
            continue;
        }
        // candidate must strictly contain frame
        if candidate.start <= frame.start
            && candidate.end >= frame.end
            && !(candidate.start == frame.start && candidate.end == frame.end)
        {
            match best {
                None => best = Some(i),
                Some(prev) => {
                    let prev_frame = &frames[prev];
                    // Pick the tighter (smaller) enclosing frame.
                    if (candidate.end - candidate.start) < (prev_frame.end - prev_frame.start) {
                        best = Some(i);
                    }
                }
            }
        }
    }
    best
}

/// Build the set of writes visible to the frame at `frame_idx` by
/// walking up the parent chain.
///
/// - **Arrow functions and catch blocks** inherit all writes visible
///   to their parent, plus their own direct writes.
/// - **Closures** see only their own direct writes (captures are
///   already recorded as Write accesses by the scope collector).
/// - **Outermost / function / method** frames see only their own
///   direct writes.
fn build_visible_writes<'a>(
    frame_idx: usize,
    frames: &[crate::scope_collector::Frame],
    frame_own_writes: &[Vec<(&'a str, u32)>],
) -> Vec<(&'a str, u32)> {
    let frame = &frames[frame_idx];
    let own = &frame_own_writes[frame_idx];

    match frame.kind {
        FrameKind::ArrowFunction | FrameKind::Catch => {
            // Inherit parent's visible writes, then add our own.
            let parent_writes = match find_parent_frame_idx(frame_idx, frames) {
                Some(parent_idx) => build_visible_writes(parent_idx, frames, frame_own_writes),
                None => Vec::new(),
            };
            let mut combined = parent_writes;
            combined.extend_from_slice(own);
            combined
        }
        _ => {
            // Closures, outermost, functions, methods: own writes only.
            own.clone()
        }
    }
}

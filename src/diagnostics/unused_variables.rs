//! Unused variable diagnostics.
//!
//! Catch variables are only flagged when the target PHP version is >= 8.0,
//! because prior versions require the variable in `catch` syntax (there is
//! no way to omit it).
//!
//! Flag variables that are assigned (or declared as parameters) but
//! never read in the same scope, and values that are always replaced
//! before anything reads them.  This catches dead code, typos in
//! variable names, and forgotten refactoring leftovers.
//!
//! Severity: `Hint` with `DiagnosticTag::Unnecessary` so editors
//! render unused variables as dimmed/faded text.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use super::helpers::{FileDiagnosticContext, SUPERGLOBALS, make_tagged_diagnostic};

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::diagnostics::undefined_variables::{
    ByRefSite, collect_compact_vars, collect_import_offsets, has_get_defined_vars,
};
use crate::parser::with_parsed_program;
use crate::scope_collector::{
    AccessKind, AccessRole, ByRefCallKind, Frame, FrameKind, ReferenceArgument, ScopeBody,
    ScopeMap, VarAccess, VarFlow, collect_function_flow,
};
use crate::template::source_map::TemplateSourceMap;
use crate::text_position::LineIndex;
use crate::types::PhpVersion;

/// Diagnostic code used for unused-variable diagnostics.
pub(crate) const UNUSED_VARIABLE_CODE: &str = "unused_variable";

impl Backend {
    /// Collect unused-variable diagnostics for a single file.
    pub fn collect_unused_variable_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if self.should_skip_diagnostics(uri) {
            return;
        }

        let php_version = self.php_version();

        let template_map = self.template_source_map(uri);

        with_parsed_program(content, "unused_variable", |program, content| {
            let mut ctx = DiagnosticCtx {
                backend: self,
                uri,
                content,
                generated: template_map.map(|map| (map, LineIndex::new(content))),
                php_version,
                pass: OnceCell::new(),
                diagnostics: Vec::new(),
            };

            let walker = UnusedVariableWalker;
            for stmt in program.statements.iter() {
                mago_syntax::walker::Walker::walk_statement(&walker, stmt, &mut ctx);
            }

            out.extend(ctx.diagnostics);
        });
    }
}

// ─── Internal context ───────────────────────────────────────────────────────

struct DiagnosticCtx<'a> {
    backend: &'a Backend,
    uri: &'a str,
    content: &'a str,
    /// For a template, its source map and a line index over the virtual
    /// PHP, to tell the writes the lowering generated from the author's.
    generated: Option<(Arc<TemplateSourceMap>, LineIndex<'a>)>,
    php_version: PhpVersion,
    /// What callees are looked up from, gathered only when a finding hangs
    /// on whether a call takes its argument by reference.
    pass: OnceCell<FileDiagnosticContext>,
    diagnostics: Vec<Diagnostic>,
}

impl DiagnosticCtx<'_> {
    /// Whether the template lowering, not the author, wrote the code at
    /// `offset`: the `$loop` of a `@foreach`, the `$message` of an
    /// `@error`, the variables a component tag binds.  A template is under
    /// no obligation to read those.
    fn is_generated(&self, offset: u32) -> bool {
        self.generated
            .as_ref()
            .is_some_and(|(map, lines)| map.is_generated(lines.position(offset as usize)))
    }

    /// Dim the variable `name` at `offset`.
    fn report(&mut self, name: &str, offset: u32, message: String) {
        let start = offset as usize;
        if let Some(range) = self.backend.offset_range_to_lsp_range(
            self.uri,
            self.content,
            start,
            start + name.len(),
        ) {
            self.diagnostics.push(make_tagged_diagnostic(
                range,
                DiagnosticSeverity::Hint,
                UNUSED_VARIABLE_CODE,
                message,
                Some(DiagnosticTag::Unnecessary),
            ));
        }
    }
}

// ─── AST walking ────────────────────────────────────────────────────────────

/// Walker that runs unused-variable analysis on every function and method
/// body it encounters. The generated traversal reaches bodies at any depth
/// (top-level, class members, nested functions, anonymous-class methods),
/// so no node kind needs an explicit dispatch arm. Closures and arrow
/// functions are not visited as their own scopes here; their frames are
/// analysed as part of the enclosing function/method scope by the scope
/// collector.
struct UnusedVariableWalker;

impl<'ast, 'arena, 'a> mago_syntax::walker::Walker<'ast, 'arena, DiagnosticCtx<'a>>
    for UnusedVariableWalker
{
    crate::ast_walk::iterative_binary_walk!(DiagnosticCtx<'a>);

    fn walk_in_function(&self, func: &'ast Function<'arena>, ctx: &mut DiagnosticCtx<'a>) {
        check_body(
            &func.parameter_list,
            &func.body,
            FrameKind::Function,
            None,
            ctx,
        );
    }

    fn walk_in_method(&self, method: &'ast Method<'arena>, ctx: &mut DiagnosticCtx<'a>) {
        let MethodBody::Concrete(block) = &method.body else {
            return;
        };
        // Collect promoted parameter names so we can exclude them.
        let promoted_params = collect_promoted_params(&method.parameter_list);
        check_body(
            &method.parameter_list,
            block,
            FrameKind::Method,
            Some(&promoted_params),
            ctx,
        );
    }
}

/// Check the body of one function or method.
fn check_body(
    params: &FunctionLikeParameterList<'_>,
    block: &Block<'_>,
    kind: FrameKind,
    promoted_params: Option<&HashSet<String>>,
    ctx: &mut DiagnosticCtx<'_>,
) {
    let body = ScopeBody::Statements(block.statements.as_slice());
    let compact_vars = collect_compact_vars(body);
    let has_get_defined = has_get_defined_vars(body);
    let imports = collect_import_offsets(body);
    let (scope, flow) = collect_function_flow(params, block, kind, None, None);
    let unread = unread_writes(&scope, &flow, || {
        resolve_reference_arguments(params, block, kind, ctx)
    });
    check_scope(
        &scope,
        ctx,
        promoted_params,
        &compact_vars,
        has_get_defined,
        &imports,
        &unread,
    );
    check_replaced_values(
        &scope,
        &flow,
        ctx,
        promoted_params,
        &compact_vars,
        &imports,
        &unread,
    );
}

/// Collect names of promoted constructor parameters (those with a
/// visibility modifier like `public`, `protected`, `private`).
/// These become class properties and are never "unused".
fn collect_promoted_params(params: &FunctionLikeParameterList<'_>) -> HashSet<String> {
    let mut promoted = HashSet::new();
    for param in params.parameters.iter() {
        if param.is_promoted_property() {
            promoted.insert(bytes_to_str(param.variable.name).to_string());
        }
    }
    promoted
}

// ─── Scope analysis ────────────────────────────────────────────────────────

/// The indices in `scope.accesses` of the writes no path reads the value
/// of.
///
/// A variable that is another name for something else is left out: a write
/// to it can be read under that other name.  `resolve_arguments` finds out
/// which arguments the calls in the body really take by reference.
fn unread_writes(
    scope: &ScopeMap,
    flow: &VarFlow,
    resolve_arguments: impl Fn() -> Vec<ReferenceArgument>,
) -> Vec<usize> {
    let resolved = OnceCell::new();
    let mut unread = flow.dead_writes(&scope.accesses);
    unread.retain(|&index| {
        let write = &scope.accesses[index];
        let Some(owner) = owner_frame(scope, write) else {
            return false;
        };
        let shares_value = scope.is_reference_bound(&write.name, owner)
            || scope.accesses.iter().any(|a| {
                a.name == write.name
                    && match a.role {
                        // `use (&$x)`: the closure reads it when it is called.
                        AccessRole::ClosureUse => a.kind == AccessKind::ReadWrite,
                        // The next call of the function reads it.
                        AccessRole::StaticDeclaration => true,
                        _ => false,
                    }
                    && scope.frame_owns(owner, a.offset)
            });
        // `$stmt->bind_param('s', $name)` reads what `$name` holds when the
        // statement runs, so a callee may see what is written after the call.
        let held_by_callee = |arguments: &[ReferenceArgument]| {
            arguments.iter().any(|argument| {
                argument.name == write.name
                    && scope.frame_owns(owner, argument.offset)
                    && (argument.offset < write.offset
                        || scope
                            .loops
                            .iter()
                            .any(|l| l.start <= write.offset && argument.offset < l.end))
            })
        };
        !shares_value
            && (write.role == AccessRole::CatchBinding
                || !held_by_callee(&flow.reference_arguments)
                || !held_by_callee(resolved.get_or_init(&resolve_arguments)))
    });
    unread
}

/// The variable scope a write belongs to.  A parameter is declared ahead of
/// its scope's body, so it has none.
fn owner_frame<'a>(scope: &'a ScopeMap, write: &VarAccess) -> Option<&'a Frame> {
    if write.role == AccessRole::Parameter {
        return None;
    }
    scope.enclosing_frame_for_range(write.offset, write.offset)
}

/// Every variable the body passes to a parameter that takes it by
/// reference, or to a call that cannot be resolved.
fn resolve_reference_arguments(
    params: &FunctionLikeParameterList<'_>,
    block: &Block<'_>,
    kind: FrameKind,
    ctx: &DiagnosticCtx<'_>,
) -> Vec<ReferenceArgument> {
    let pass = ctx
        .pass
        .get_or_init(|| FileDiagnosticContext::gather(ctx.backend, ctx.uri));
    let at = block.left_brace.start.offset;
    let site = ByRefSite {
        file_ctx: &pass.file,
        at,
        content: ctx.content,
        symbol_map: &pass.symbol_map,
    };
    let resolver = |call_kind: &ByRefCallKind<'_>, enclosing_class_name: Option<&str>| {
        ctx.backend
            .resolve_call_parameters(call_kind, enclosing_class_name, &site)
    };
    let class_name = crate::class_lookup::find_class_at_offset(&pass.file.classes, at)
        .map(|class| class.name.to_string());
    let (_, flow) = collect_function_flow(params, block, kind, Some(&resolver), class_name);
    flow.reference_arguments
}

/// Report the values that are always replaced, or never looked at again,
/// although the variable itself is read elsewhere.
fn check_replaced_values(
    scope: &ScopeMap,
    flow: &VarFlow,
    ctx: &mut DiagnosticCtx<'_>,
    promoted_params: Option<&HashSet<String>>,
    compact_vars: &HashSet<String>,
    import_offsets: &[u32],
    unread: &[usize],
) {
    for &index in unread {
        let write = &scope.accesses[index];
        let name = write.name.as_str();
        if write.role != AccessRole::Expression
            || name == "$this"
            || name.starts_with("$_")
            || SUPERGLOBALS.contains(&name)
            || compact_vars.contains(name)
            || promoted_params.is_some_and(|promoted| promoted.contains(name))
            || ctx.is_generated(write.offset)
        {
            continue;
        }
        let Some(owner) = owner_frame(scope, write) else {
            continue;
        };
        // A variable nothing reads at all is `check_scope`'s to report.
        if !has_reads_in_scope(name, owner, scope)
            || import_offsets
                .iter()
                .any(|&offset| frame_owns_import(offset, owner, &scope.frames))
        {
            continue;
        }
        // `$lock = null;` lets go of what the variable held, which runs its
        // destructor or frees its memory.
        if flow.stores_null(index)
            && (owner.parameters.iter().any(|param| param == name)
                || scope.accesses.iter().any(|a| {
                    a.name == name
                        && a.kind != AccessKind::Read
                        && a.offset < write.offset
                        && scope.frame_owns(owner, a.offset)
                }))
        {
            continue;
        }
        ctx.report(
            name,
            write.offset,
            format!("Value assigned to {name} is never used"),
        );
    }
}

/// Check a single scope for unused variables.
///
/// `promoted_params` is `Some` when checking a method — it lists
/// constructor promoted parameter names that should be skipped.
///
/// `import_offsets` holds the start offset of every `include`/`require` in
/// the body; a frame containing one is left alone entirely (see
/// [`frame_owns_import`]).  `unread` is what [`unread_writes`] found.
fn check_scope(
    scope: &ScopeMap,
    ctx: &mut DiagnosticCtx<'_>,
    promoted_params: Option<&HashSet<String>>,
    compact_vars: &HashSet<String>,
    has_get_defined_vars: bool,
    import_offsets: &[u32],
    unread: &[usize],
) {
    if scope.frames.is_empty() {
        return;
    }

    let always_skip: HashSet<&str> = {
        let mut set: HashSet<&str> = HashSet::new();
        for sg in SUPERGLOBALS {
            set.insert(sg);
        }
        set.insert("$this");
        set
    };

    // Nested frames (closures, arrow functions, catch blocks) have their
    // own scope, so writes inside them must not be counted against this
    // frame.  Closure and arrow function parameters are written at
    // offsets that fall inside the parent frame but before the child's
    // body starts, so the parent must not claim those as its own writes
    // either.
    for frame in scope.frames.iter() {
        // Skip top-level frames — global scope has too many implicit defs.
        if frame.kind == FrameKind::TopLevel {
            continue;
        }

        // `get_defined_vars()` only consumes variables from the enclosing
        // function/method scope. Nested closures, arrow functions, and catch
        // blocks still need their own unused-variable analysis.
        if has_get_defined_vars && matches!(frame.kind, FrameKind::Function | FrameKind::Method) {
            continue;
        }

        // An `include`/`require` runs the target file in this frame's own
        // variable scope, so any local here can be read from a file this
        // analysis never sees.
        if import_offsets
            .iter()
            .any(|&offset| frame_owns_import(offset, frame, &scope.frames))
        {
            continue;
        }

        // For catch frames, we only check the catch variable (which is
        // in frame.parameters).  We don't re-check variables inherited
        // from the parent — those are the parent frame's responsibility.
        // This avoids duplicate diagnostics.
        if frame.kind == FrameKind::Catch {
            // Before PHP 8.0, catch variables are mandatory syntax —
            // there is no way to omit them, so flagging them is noise.
            if ctx.php_version >= PhpVersion::new(8, 0) {
                check_catch_frame(frame, scope, ctx, &always_skip, compact_vars, unread);
            }
            continue;
        }

        // Collect all variables written in this frame (directly, not
        // inside nested frames that create their own scope).
        let mut written_vars: HashMap<&str, u32> = HashMap::new();

        for access in &scope.accesses {
            if !matches!(access.kind, AccessKind::Write | AccessKind::ReadWrite) {
                continue;
            }
            if access.offset < frame.start || access.offset > frame.end {
                continue;
            }
            // Skip writes inside nested frames (closures, arrow fns,
            // catch blocks) — those belong to the child scope.
            if is_in_nested_frame(access.offset, frame, &scope.frames) {
                continue;
            }
            // Skip writes that are catch variable declarations — these
            // are checked separately by check_catch_frame and must not
            // be double-counted as regular writes in the parent scope.
            if is_catch_frame_parameter(access.name.as_str(), access.offset, frame, &scope.frames) {
                continue;
            }
            // Skip writes that are actually parameters of a nested
            // closure or arrow function.  Their parameter declaration
            // offset falls between the parent frame.start and the
            // child frame.start, so is_in_nested_frame doesn't catch them.
            if is_nested_frame_parameter(access.name.as_str(), access.offset, frame, &scope.frames)
            {
                continue;
            }
            if ctx.is_generated(access.offset) {
                continue;
            }
            written_vars
                .entry(access.name.as_str())
                .or_insert(access.offset);
        }

        // Also record this frame's own parameters as written.
        for param in &frame.parameters {
            if !written_vars.contains_key(param.as_str()) {
                let offset = scope
                    .accesses
                    .iter()
                    .find(|a| a.name == param.as_str() && matches!(a.kind, AccessKind::Write))
                    .map(|a| a.offset)
                    .unwrap_or(frame.start);
                written_vars.insert(param.as_str(), offset);
            }
        }

        // For each written variable, check if it has any reads.
        for (&var_name, &write_offset) in &written_vars {
            if always_skip.contains(var_name) {
                continue;
            }

            if var_name == "$_" || var_name.starts_with("$_") {
                continue;
            }

            // Skip variables bound by reference (`global $var`,
            // `use (&$var)`, `$var = &...`).  A write through the binding
            // lands outside this frame, so it is used even if this frame
            // never reads it back.
            if scope
                .reference_bindings
                .iter()
                .any(|b| b.frame_start == frame.start && b.name == var_name)
            {
                continue;
            }

            // Skip variables referenced by compact().
            if compact_vars.contains(var_name) {
                continue;
            }

            // Skip promoted constructor parameters.
            if let Some(promoted) = promoted_params
                && promoted.contains(var_name)
            {
                continue;
            }

            // Check for reads in the frame scope (including nested arrow
            // functions and catch blocks, but NOT nested closures).
            if has_reads_in_scope(var_name, frame, scope) {
                continue;
            }

            let is_parameter = frame.parameters.iter().any(|p| p.as_str() == var_name);

            // Skip parameters entirely for now — flagging unused parameters
            // is unsafe without suppression support because callbacks, interface
            // implementations, and framework conventions often require specific
            // signatures even when not all parameters are used.
            if is_parameter {
                continue;
            }

            ctx.report(
                var_name,
                write_offset,
                format!("Unused variable {}", var_name),
            );
        }
    }
}

/// Check a catch frame for unused catch variables only.
///
/// Catch frames inherit the parent scope, so we only flag variables
/// that are in the catch frame's own `parameters` list (the catch
/// variable itself, e.g. `$e` in `catch (Exception $e)`).  The variable
/// outlives the block, so a read the caught exception reaches afterwards
/// uses it too.
fn check_catch_frame(
    frame: &Frame,
    scope: &ScopeMap,
    ctx: &mut DiagnosticCtx<'_>,
    always_skip: &HashSet<&str>,
    compact_vars: &HashSet<String>,
    unread: &[usize],
) {
    for param in &frame.parameters {
        let var_name = param.as_str();

        if always_skip.contains(var_name) {
            continue;
        }
        if var_name == "$_" || var_name.starts_with("$_") {
            continue;
        }
        // `compact('e')` reads it.
        if compact_vars.contains(var_name) {
            continue;
        }

        // The binding is the closest one before this frame's start: a
        // nested catch may bind the same name.
        let binding = scope
            .accesses
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.role == AccessRole::CatchBinding && a.name == var_name && a.offset <= frame.start
            })
            .max_by_key(|(_, a)| a.offset);
        if let Some((index, access)) = binding
            && unread.binary_search(&index).is_ok()
        {
            ctx.report(
                var_name,
                access.offset,
                format!("Unused variable {}", var_name),
            );
        }
    }
}

/// Check whether the variable `name` has any read accesses within the
/// given frame, including reads inside nested arrow functions and catch
/// blocks (which inherit the parent scope), but excluding reads inside
/// nested closures (which have their own scope).
fn has_reads_in_scope(name: &str, frame: &Frame, scope: &ScopeMap) -> bool {
    scope.accesses.iter().any(|a| {
        a.name == name
            && matches!(a.kind, AccessKind::Read | AccessKind::ReadWrite)
            && a.offset >= frame.start
            && a.offset <= frame.end
            && !is_in_nested_closure(a.offset, frame, &scope.frames)
    })
}

/// Check whether the `include`/`require` at `offset` runs in `frame`'s own
/// variable scope.
///
/// Catch blocks share the enclosing scope, so an import inside one exposes
/// the enclosing frame's locals too; a closure, arrow function, or named
/// function nested in between gets its own scope, which is where the import
/// stops.
fn frame_owns_import(offset: u32, frame: &Frame, frames: &[Frame]) -> bool {
    if offset < frame.start || offset > frame.end {
        return false;
    }
    !frame.nested_frames_at(frames, offset).any(|f| {
        matches!(
            f.kind,
            FrameKind::Closure | FrameKind::ArrowFunction | FrameKind::Function
        )
    })
}

/// Check whether `offset` falls inside a nested closure frame (but not
/// an arrow function or catch frame) within the given parent frame.
fn is_in_nested_closure(offset: u32, parent: &Frame, frames: &[Frame]) -> bool {
    parent
        .nested_frames_at(frames, offset)
        .any(|f| f.kind == FrameKind::Closure)
}

/// Check whether a variable at the given offset is a catch frame's
/// parameter declaration within the given parent frame.
fn is_catch_frame_parameter(name: &str, offset: u32, parent: &Frame, frames: &[Frame]) -> bool {
    frames.iter().any(|f| {
        f.kind == FrameKind::Catch
            && f.start > parent.start
            && f.end < parent.end
            && f.parameters.iter().any(|p| p.as_str() == name)
            && offset < f.start
    })
}

/// Check whether `offset` falls inside any nested frame (closure,
/// arrow function, or catch) within the given parent frame.
fn is_in_nested_frame(offset: u32, parent: &Frame, frames: &[Frame]) -> bool {
    parent.nested_frames_at(frames, offset).next().is_some()
}

/// Check whether a write access at `offset` for variable `name` is
/// actually a parameter declaration of a nested closure or arrow
/// function frame.
///
/// Closure and arrow function parameters are declared at offsets that
/// fall between `parent.start` and `child.start` — the parent frame
/// body contains them, but `is_in_nested_frame` does not catch them
/// because the child frame's body hasn't started yet.  We must not
/// let the parent frame claim these parameter writes as its own.
fn is_nested_frame_parameter(name: &str, offset: u32, parent: &Frame, frames: &[Frame]) -> bool {
    frames.iter().any(|f| {
        // Only consider frames nested within the parent.
        f.start > parent.start
            && f.end < parent.end
            // The parameter declaration is between the parent body start
            // and the child body start (e.g. in the parameter list of a
            // closure or arrow function).
            && offset < f.start
            && offset > parent.start
            // Check that this variable is actually a parameter of this frame.
            && f.parameters.iter().any(|p| p.as_str() == name)
    })
}

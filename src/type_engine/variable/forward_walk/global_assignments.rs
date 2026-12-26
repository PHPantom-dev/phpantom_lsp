//! What a file assigns a global variable, where the global itself is
//! written: its top level, which is global scope, and the functions and
//! methods that import the global with `global $x;`.
//!
//! Feeds [`Backend::load_assigned_global`], which joins the readings
//! of every file the discovery scan found assigning the global.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mago_syntax::walker::Walker;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::resolution::FileLoaders;
use crate::symbol_index::GlobalWriteScope;
use crate::types::ResolvedType;

use super::*;

/// The types a file assigns a global, read just after each assignment.
#[derive(Default)]
pub(crate) struct AssignedTypes {
    /// The assignments of the file's top level.
    pub top_level: Vec<ResolvedType>,
    /// The assignments of the functions and methods that import it.
    pub in_functions: Vec<ResolvedType>,
}

/// The types the files at `paths` assign the global `name` (with its `$`),
/// read just after each assignment of their top level and of each function
/// or method that imports it, or `None` when they hold more than
/// `max_assignments` assignments of it.  The files are read in turn, and
/// the reading stops at the first one whose assignments no longer fit, so
/// no more than that many are walked to.
pub(crate) fn assigned_global_types(
    backend: &Backend,
    paths: &[PathBuf],
    name: &str,
    scope: GlobalWriteScope,
    max_assignments: usize,
) -> Option<AssignedTypes> {
    let mut left = max_assignments;
    let mut types = AssignedTypes::default();
    for path in paths {
        let found = types_assigned_in(backend, path, name, scope, &mut left)?;
        types.top_level.extend(found.top_level);
        types.in_functions.extend(found.in_functions);
    }
    Some(types)
}

/// The types the file at `path` assigns the global `name`, its assignments
/// counted off the `left` that may still be read; `None` when there are
/// more of them than that.
fn types_assigned_in(
    backend: &Backend,
    path: &Path,
    name: &str,
    scope: GlobalWriteScope,
    left: &mut usize,
) -> Option<AssignedTypes> {
    let uri = backend
        .open_file_at_path(path)
        .map_or_else(|| crate::util::path_to_uri(path), |(uri, _)| uri);
    let Some(content) = backend.get_file_content_arc(&uri) else {
        return Some(AssignedTypes::default());
    };
    backend.ensure_parsed(path, &uri);
    // One parse serves the count and the walks.
    let _parse_guard = crate::parser::with_parse_cache_arc(Arc::clone(&content));
    let assignments =
        crate::parser::with_parsed_program(&content, "global_assignments", |program, _| {
            sites_of(program, name, scope).count()
        });
    *left = left.checked_sub(assignments)?;
    Some(walk_to_assignments(backend, &uri, &content, name, scope))
}

/// The types `content`, the text of the file at `uri`, assigns the global
/// `name`, read just after each assignment of its top level and of each
/// function or method that imports it.
fn walk_to_assignments(
    backend: &Backend,
    uri: &str,
    content: &str,
    name: &str,
    scope: GlobalWriteScope,
) -> AssignedTypes {
    let file_ctx = backend.file_context_in(uri, content);
    let loaders = backend.file_loaders(&file_ctx);

    // The scope cache and the chain cache both key on offsets alone, and
    // the offsets below belong to another file.  Neither may answer, nor
    // record, anything while these walks run.
    let _isolated = (
        suspend_diagnostic_scope(),
        crate::type_engine::resolver::with_isolated_chain_cache(),
    );

    crate::parser::with_parsed_program(content, "global_assignments", |program, content| {
        let sites = sites_of(program, name, scope);
        // Each read sits on the assignment's variable, where the walk has
        // run the assignment.
        let mut types = AssignedTypes::default();
        for at in sites.top_level {
            let flow = WalkFlow::default();
            types.top_level.extend(
                resolve_in_top_level(
                    CursorRead::Variable(name),
                    program.statements.iter(),
                    &read_ctx(backend, &loaders, content, at, &flow),
                )
                .unwrap_or_default(),
            );
        }
        for (body, offsets) in sites.bodies {
            for at in offsets {
                let flow = WalkFlow::default();
                types.in_functions.extend(
                    resolve_in_method_body(
                        CursorRead::Variable(name),
                        body.parameters.parameters.iter(),
                        body.block.statements.iter(),
                        body.span_start,
                        body.owner,
                        &read_ctx(backend, &loaders, content, at, &flow),
                    )
                    .unwrap_or_default(),
                );
            }
        }
        types
    })
}

/// The context for a read at `at` of `content`, the file `loaders` were
/// built for.
pub(super) fn read_ctx<'c>(
    backend: &'c Backend,
    loaders: &'c FileLoaders<'_>,
    content: &'c str,
    at: u32,
    flow: &'c WalkFlow,
) -> ForwardWalkCtx<'c> {
    ForwardWalkCtx {
        loaders: loaders.loaders_at(at),
        resolved_class_cache: Some(&backend.resolved_class_cache),
        ..ForwardWalkCtx::new(
            loaders.file_ctx_at(content, at),
            loaders.class_at(at),
            at,
            flow,
        )
    }
}

/// Where a file writes the global [`Finder`] looks for, by the offset of
/// each assignment.
#[derive(Default)]
struct Sites<'a> {
    /// The assignments of its top level.
    top_level: Vec<u32>,
    /// The functions and methods that import it, with their assignments.
    bodies: Vec<(FunctionLikeBody<'a>, Vec<u32>)>,
    /// The function-likes the walk is inside, innermost last.
    frames: Vec<Frame<'a>>,
}

/// A function-like the walk is inside.
struct Frame<'a> {
    /// The body, for a function or method; a closure, arrow function or
    /// property hook cannot import a global and assign it as one.
    body: Option<FunctionLikeBody<'a>>,
    imports: bool,
    assignments: Vec<u32>,
}

/// Where `program` writes the global `name`, its top level included for
/// [`GlobalWriteScope::All`].
fn sites_of<'ast>(program: &'ast Program<'_>, name: &str, scope: GlobalWriteScope) -> Sites<'ast> {
    let mut sites = Sites::default();
    for statement in program.statements.iter() {
        Finder { name, scope }.walk_statement(statement, &mut sites);
    }
    sites
}

impl<'a> Sites<'a> {
    /// How many assignments were found.
    fn count(&self) -> usize {
        self.top_level.len()
            + self
                .bodies
                .iter()
                .map(|(_, offsets)| offsets.len())
                .sum::<usize>()
    }

    fn enter(&mut self, body: Option<FunctionLikeBody<'a>>) {
        self.frames.push(Frame {
            body,
            imports: false,
            assignments: Vec::new(),
        });
    }

    fn leave(&mut self) {
        if let Some(Frame {
            body: Some(body),
            imports: true,
            assignments,
        }) = self.frames.pop()
            && !assignments.is_empty()
        {
            self.bodies.push((body, assignments));
        }
    }
}

/// Finds where a file writes the global `name`.
struct Finder<'n> {
    name: &'n str,
    scope: GlobalWriteScope,
}

impl<'ast, 'arena: 'ast> Walker<'ast, 'arena, Sites<'ast>> for Finder<'_> {
    crate::ast_walk::iterative_binary_walk!(Sites<'ast>);

    fn walk_in_function(&self, function: &'ast Function<'arena>, sites: &mut Sites<'ast>) {
        sites.enter(Some(FunctionLikeBody {
            parameters: &function.parameter_list,
            block: &function.body,
            span_start: function.span().start.offset,
            owner: BodyOwner::function(function),
        }));
    }

    fn walk_out_function(&self, _: &'ast Function<'arena>, sites: &mut Sites<'ast>) {
        sites.leave();
    }

    fn walk_in_method(&self, method: &'ast Method<'arena>, sites: &mut Sites<'ast>) {
        let body = match &method.body {
            MethodBody::Concrete(block) => Some(FunctionLikeBody {
                parameters: &method.parameter_list,
                block,
                span_start: method.span().start.offset,
                owner: BodyOwner::method(method),
            }),
            MethodBody::Abstract(_) => None,
        };
        sites.enter(body);
    }

    fn walk_out_method(&self, _: &'ast Method<'arena>, sites: &mut Sites<'ast>) {
        sites.leave();
    }

    fn walk_in_closure(&self, _: &'ast Closure<'arena>, sites: &mut Sites<'ast>) {
        sites.enter(None);
    }

    fn walk_out_closure(&self, _: &'ast Closure<'arena>, sites: &mut Sites<'ast>) {
        sites.leave();
    }

    fn walk_in_arrow_function(&self, _: &'ast ArrowFunction<'arena>, sites: &mut Sites<'ast>) {
        sites.enter(None);
    }

    fn walk_out_arrow_function(&self, _: &'ast ArrowFunction<'arena>, sites: &mut Sites<'ast>) {
        sites.leave();
    }

    fn walk_in_property_hook(&self, _: &'ast PropertyHook<'arena>, sites: &mut Sites<'ast>) {
        sites.enter(None);
    }

    fn walk_out_property_hook(&self, _: &'ast PropertyHook<'arena>, sites: &mut Sites<'ast>) {
        sites.leave();
    }

    fn walk_in_global(&self, global: &'ast Global<'arena>, sites: &mut Sites<'ast>) {
        let Some(frame) = sites.frames.last_mut() else {
            return;
        };
        frame.imports |= global.variables.iter().any(
            |variable| matches!(variable, Variable::Direct(direct) if bytes_to_str(direct.name) == self.name),
        );
    }

    fn walk_in_assignment(&self, assignment: &'ast Assignment<'arena>, sites: &mut Sites<'ast>) {
        let Expression::Variable(Variable::Direct(direct)) = assignment.lhs else {
            return;
        };
        if bytes_to_str(direct.name) != self.name {
            return;
        }
        let at = direct.span.start.offset;
        match sites.frames.last_mut() {
            Some(frame) => frame.assignments.push(at),
            None if self.scope == GlobalWriteScope::All => sites.top_level.push(at),
            None => {}
        }
    }
}

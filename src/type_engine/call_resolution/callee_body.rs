//! Reading the body a call runs, wherever it is declared, with the shared
//! forward walker.

use mago_span::HasSpan;
use mago_syntax::cst::Program;
use mago_syntax::cst::class_like::member::ClassLikeMember;
use mago_syntax::cst::class_like::method::MethodBody;
use mago_syntax::cst::statement::Statement;

use crate::Backend;
use crate::parser::with_parsed_program;
use crate::type_engine::resolver::{FileCtx, Loaders};
use crate::type_engine::variable::forward_walk::{BodyOwner, FunctionLikeBody};
use crate::type_engine::variable::resolution::VarQuery;

/// Hand `read` the body of the function or method whose name token starts
/// at `name_offset` in `uri`, with a query for `var_name` at its closing
/// brace that resolves names as the declaring file does.
///
/// `T::default()` when there is no such body to read.
pub(super) fn with_callee_body<T: Default>(
    backend: &Backend,
    uri: &str,
    name_offset: u32,
    var_name: &str,
    read: impl FnOnce(&Program<'_>, VarQuery<'_>, FunctionLikeBody<'_>) -> T,
) -> T {
    let Some(content) = backend.get_file_content_arc(uri) else {
        return T::default();
    };
    let file_ctx = backend.file_context_in(uri, &content);
    // A file may declare several `namespace` blocks; the callee's names
    // resolve against the namespace and imports of the one its declaration
    // sits in.
    let namespace = file_ctx.namespace_at(name_offset);
    let use_map = file_ctx.use_map_at(name_offset);
    let class_loader = backend.class_loader_with(&file_ctx.classes, use_map, namespace);
    let resolved_class_loader = backend.resolved_class_loader_with(&file_ctx.classes);
    let function_loader = backend.function_loader_with(
        file_ctx.resolved_names.as_deref(),
        use_map,
        &file_ctx.symbol_imports_at(name_offset).functions,
        namespace,
    );

    // The scope cache and the chain cache both key on offsets alone, and
    // the offsets below belong to another file. Neither may answer, nor
    // record, anything while this walk runs.
    let _isolated = (
        crate::type_engine::variable::forward_walk::suspend_diagnostic_scope(),
        crate::type_engine::resolver::with_isolated_chain_cache(),
    );

    // Every resolution while the walk below reads the body parses the
    // declaring file, so share one parse of it with the rest of the pass.
    let _parse_guard = crate::parser::with_parse_cache_arc(std::sync::Arc::clone(&content));
    with_parsed_program(&content, "callee_body", |program, content| {
        let Some(body) = declared_body(program, name_offset) else {
            return T::default();
        };
        let body_end = body.block.right_brace.start.offset;
        let enclosing_class = file_ctx.classes.iter().find(|c| {
            !c.name.starts_with("__anonymous@")
                && body_end >= c.start_offset
                && body_end <= c.end_offset
        });
        let placeholder;
        let current_class = match enclosing_class {
            Some(cls) => cls.as_ref(),
            None => {
                placeholder = crate::class_lookup::class_context_placeholder(content, body_end);
                &placeholder
            }
        };
        read(
            program,
            VarQuery {
                loaders: Loaders::with_function(Some(&function_loader)),
                ..VarQuery::new(
                    var_name,
                    FileCtx::new(
                        content,
                        &file_ctx.classes,
                        &resolved_class_loader,
                        &class_loader,
                    )
                    .with_imports(Some(use_map))
                    .with_backend(Some(backend)),
                    Some(current_class),
                    body_end,
                )
            },
            body,
        )
    })
}

/// The body of the function or method whose name token starts at
/// `name_offset`.
///
/// `None` for a declaration with no body (abstract, interface) and for an
/// offset that names nothing in this file, which is what a stale index
/// entry looks like.
fn declared_body<'a>(program: &'a Program<'a>, name_offset: u32) -> Option<FunctionLikeBody<'a>> {
    fn in_statements<'a>(
        statements: impl Iterator<Item = &'a Statement<'a>>,
        name_offset: u32,
    ) -> Option<FunctionLikeBody<'a>> {
        for stmt in statements {
            let found = match stmt {
                Statement::Function(func) if func.name.span.start.offset == name_offset => {
                    Some(FunctionLikeBody {
                        parameters: &func.parameter_list,
                        block: &func.body,
                        span_start: func.span().start.offset,
                        owner: BodyOwner::function(func),
                    })
                }
                _ if let Some(body) = crate::parser::class_like_body(stmt) => {
                    in_members(body.members.iter(), name_offset)
                }
                Statement::Namespace(ns) => in_statements(ns.statements().iter(), name_offset),
                Statement::Block(block) => in_statements(block.statements.iter(), name_offset),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn in_members<'a>(
        members: impl Iterator<Item = &'a ClassLikeMember<'a>>,
        name_offset: u32,
    ) -> Option<FunctionLikeBody<'a>> {
        for member in members {
            if let ClassLikeMember::Method(method) = member
                && method.name.span.start.offset == name_offset
                && let MethodBody::Concrete(block) = &method.body
            {
                return Some(FunctionLikeBody {
                    parameters: &method.parameter_list,
                    block,
                    span_start: method.span().start.offset,
                    owner: BodyOwner::method(method),
                });
            }
        }
        None
    }

    in_statements(program.statements.iter(), name_offset)
}

#[cfg(test)]
#[path = "callee_body_tests.rs"]
mod tests;

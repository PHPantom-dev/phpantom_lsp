//! The type of an expression, read where it is written.

use mago_span::HasSpan;
use mago_syntax::cst::{Expression, Variable};

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::parser::with_parsed_program;
use crate::type_engine::variable::iterable_elements::resolve_expression_type;
use crate::type_engine::variable::resolution::{resolve_value_at, resolve_variable_php_type};
use crate::types::ResolvedType;

use super::formatting::shorten_php_type;

impl Backend {
    /// The type of the outermost expression that starts at `offset` in
    /// `content`, spelled as hover spells a variable's type.
    ///
    /// The expression is read in place rather than through a variable
    /// assigned from it, so a `void` call stays `void` and no variable is
    /// added to the scope, but against the scope the walk reached it with,
    /// as an assignment reads its right-hand side.  The `assertType()`
    /// fixture runner reads its assertions through this.
    pub fn expression_type_at(&self, uri: &str, content: &str, offset: u32) -> Option<String> {
        let _scope = self.enter_request_scope_borrowed(uri, content);
        let file_ctx = self.file_context(uri);
        let loaders = self.file_loaders(&file_ctx);
        with_parsed_program(content, "expression_type_at", |program, content| {
            let mut found = None;
            for stmt in program.statements.iter() {
                mago_syntax::walker::Walker::walk_statement(
                    &ExpressionStartWalker { offset },
                    stmt,
                    &mut found,
                );
                if found.is_some() {
                    break;
                }
            }
            let expr = found?;
            let ctx = loaders.var_ctx_at(content, offset);
            let ty = match expr {
                Expression::Variable(Variable::Direct(var)) => {
                    resolve_variable_php_type(ctx.var_query(bytes_to_str(var.name), offset))
                }
                // Code no walk reaches (a constant's initializer, a
                // parameter default) reads each variable at its own
                // position instead.
                expr => {
                    let walked = resolve_value_at(program, ctx.var_query("", offset), expr);
                    if walked.is_empty() {
                        resolve_expression_type(expr, &ctx)
                    } else {
                        Some(ResolvedType::types_joined(&walked))
                    }
                }
            }?;
            Some(shorten_php_type(&ty))
        })
    }
}

/// Finds the first expression the walk enters at `offset`, which is the
/// outermost one starting there.
struct ExpressionStartWalker {
    offset: u32,
}

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Option<&'ast Expression<'arena>>>
    for ExpressionStartWalker
{
    crate::ast_walk::iterative_binary_walk!(Option<&'ast Expression<'arena>>);

    fn walk_in_expression(
        &self,
        node: &'ast Expression<'arena>,
        found: &mut Option<&'ast Expression<'arena>>,
    ) {
        if found.is_none() && node.span().start.offset == self.offset {
            *found = Some(node);
        }
    }
}

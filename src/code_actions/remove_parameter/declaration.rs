//! A function or method declaration, read out of its file.

use mago_span::HasSpan;
use mago_syntax::cst::Program;

use super::rewrite::{Param, body_reads_arguments, body_uses_variable};
use crate::atom::bytes_to_str;
use crate::code_actions::FunctionDocblock;
use crate::code_actions::cursor_context::{FunctionLike, innermost_at};
use crate::code_actions::docblock_edit::DocblockAbove;

/// A function or method declaration, read out of its file.
pub(super) struct Declaration {
    pub(super) name: String,
    pub(super) name_start: usize,
    pub(super) is_method: bool,
    pub(super) params: Vec<Param>,
    /// The bytes between the parameter list's parentheses.
    pub(super) interior: (usize, usize),
    body: Option<(usize, usize)>,
    pub(super) docblock: Option<DocblockAbove>,
}

impl Declaration {
    pub(super) fn of(
        program: &Program<'_>,
        content: &str,
        function: FunctionLike<'_, '_>,
    ) -> Option<Self> {
        let (name, name_span, is_method) = match function {
            FunctionLike::Function(f) => (f.name.value, f.name.span, false),
            FunctionLike::Method(m) => (m.name.value, m.name.span, true),
            _ => return None,
        };
        let list = function.parameter_list();
        let params = list
            .parameters
            .iter()
            .map(|p| {
                let span = p.span();
                // The parameter's own span starts at its `...` ahead of a
                // `&` written before it.
                let start = p.ampersand.map_or(span.start.offset, |amp| {
                    amp.start.offset.min(span.start.offset)
                });
                Param {
                    name: bytes_to_str(p.variable.name)
                        .trim_start_matches('$')
                        .to_string(),
                    span: (start as usize, span.end.offset as usize),
                    variadic: p.is_variadic(),
                    promoted: p.is_promoted_property(),
                }
            })
            .collect();
        Some(Self {
            name: bytes_to_str(name).to_string(),
            name_start: name_span.start.offset as usize,
            is_method,
            params,
            interior: (
                list.left_parenthesis.end.offset as usize,
                list.right_parenthesis.start.offset as usize,
            ),
            body: function.body().map(|block| {
                let span = block.span();
                (span.start.offset as usize, span.end.offset as usize)
            }),
            docblock: FunctionDocblock::of(program, content, function.span()).docblock,
        })
    }

    pub(super) fn is_constructor(&self) -> bool {
        self.is_method && self.name.eq_ignore_ascii_case("__construct")
    }

    /// The text of its body, empty for an abstract method.
    fn body_text<'c>(&self, content: &'c str) -> &'c str {
        self.body.map_or("", |(start, end)| &content[start..end])
    }

    /// Why the parameter at `index` cannot be removed from this
    /// declaration, if it cannot.
    pub(super) fn refusal(&self, content: &str, index: usize) -> Option<String> {
        let name = format!("{}()", self.name);
        let Some(param) = self.params.get(index) else {
            return Some(format!("`{name}` has a declaration without that parameter"));
        };
        let body = self.body_text(content);
        if param.promoted {
            Some(format!("`${}` declares a property", param.name))
        } else if body_uses_variable(body, &param.name) {
            Some(format!("`${}` is still used in `{name}`", param.name))
        } else if body_reads_arguments(body) {
            Some(format!("`{name}` reads its arguments by position"))
        } else {
            None
        }
    }
}

/// The function-like declaration whose name starts at `name_start`.
pub(super) fn declaration_at(content: &str, name_start: usize) -> Option<Declaration> {
    crate::parser::with_parsed_program(content, "remove_parameter", |program, content| {
        innermost_at(program, name_start as u32, |node| {
            let function = FunctionLike::of(node)?;
            Declaration::of(program, content, function).filter(|decl| decl.name_start == name_start)
        })
    })
}

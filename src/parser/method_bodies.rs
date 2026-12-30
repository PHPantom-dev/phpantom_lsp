//! Where in a file `$this` can only be the object a method was called on.

use std::cell::OnceCell;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

/// The bodies of the methods a file's declared classes, traits and enums
/// have, in source order, and the closures written in each.
#[derive(Default)]
pub(super) struct MethodBodies {
    bodies: Vec<MethodBody>,
}

struct MethodBody {
    start: u32,
    end: u32,
    is_static: bool,
    /// The outermost closures, arrow functions and anonymous classes in the
    /// body, in source order, collected on first use.
    nested: OnceCell<Vec<(u32, u32)>>,
}

impl MethodBodies {
    pub(super) fn collect(program: &Program<'_>) -> Self {
        let mut bodies = Vec::new();
        for_each_method_body(program.statements.as_slice(), &mut |body, is_static| {
            bodies.push(MethodBody {
                start: body.left_brace.start.offset,
                end: body.right_brace.end.offset,
                is_static,
                nested: OnceCell::new(),
            });
        });
        Self { bodies }
    }

    /// Whether `offset` is in the body of an instance method and outside
    /// everything written there that can have a `$this` of its own.
    ///
    /// `program` is the one these bodies were collected from.
    pub(super) fn outside_closures(&self, program: &Program<'_>, offset: u32) -> bool {
        let Some(index) = self
            .bodies
            .partition_point(|body| body.start <= offset)
            .checked_sub(1)
        else {
            return false;
        };
        let body = &self.bodies[index];
        if body.is_static || offset > body.end {
            return false;
        }
        let nested = body
            .nested
            .get_or_init(|| nested_scopes(program, body.start));
        let before = nested.partition_point(|&(start, _)| start <= offset);
        before
            .checked_sub(1)
            .is_none_or(|last| offset > nested[last].1)
    }
}

/// The [`MethodBody::nested`] of the method body starting at `start`.
fn nested_scopes(program: &Program<'_>, start: u32) -> Vec<(u32, u32)> {
    struct NestedScopes;
    impl<'ast, 'arena> Walker<'ast, 'arena, Vec<(u32, u32)>> for NestedScopes {
        crate::ast_walk::iterative_binary_walk!(Vec<(u32, u32)>);

        fn walk_expression(
            &self,
            expression: &'ast Expression<'arena>,
            nested: &mut Vec<(u32, u32)>,
        ) {
            if matches!(
                expression,
                Expression::Closure(_)
                    | Expression::ArrowFunction(_)
                    | Expression::AnonymousClass(_)
            ) {
                let span = expression.span();
                nested.push((span.start.offset, span.end.offset));
                return;
            }
            mago_syntax::walker::walk_expression(self, expression, nested);
        }

        // A class or function declared in the body is walked as it would be
        // outside it, so none of what it holds is this method's.
        fn walk_statement(&self, statement: &'ast Statement<'arena>, nested: &mut Vec<(u32, u32)>) {
            if matches!(
                statement,
                Statement::Class(_)
                    | Statement::Trait(_)
                    | Statement::Enum(_)
                    | Statement::Interface(_)
                    | Statement::Function(_)
            ) {
                let span = statement.span();
                nested.push((span.start.offset, span.end.offset));
                return;
            }
            mago_syntax::walker::walk_statement(self, statement, nested);
        }
    }

    let mut nested = Vec::new();
    for_each_method_body(program.statements.as_slice(), &mut |body, _| {
        if body.left_brace.start.offset == start {
            for statement in body.statements.iter() {
                NestedScopes.walk_statement(statement, &mut nested);
            }
        }
    });
    nested.sort_unstable();
    nested
}

/// Visit the body of every method of the classes, traits and enums
/// declared in `statements`, with whether the method is static.
fn for_each_method_body<'ast, 'arena>(
    statements: &'ast [Statement<'arena>],
    visit: &mut impl FnMut(&'ast Block<'arena>, bool),
) {
    for statement in statements {
        let members = match statement {
            Statement::Class(class) => &class.members,
            Statement::Trait(class) => &class.members,
            Statement::Enum(class) => &class.members,
            Statement::Namespace(namespace) => {
                for_each_method_body(namespace.statements().as_slice(), visit);
                continue;
            }
            _ => continue,
        };
        for member in members.iter() {
            if let ClassLikeMember::Method(method) = member
                && let mago_syntax::cst::MethodBody::Concrete(body) = &method.body
            {
                visit(body, method.modifiers.contains_static());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// The offsets just past each `@` marker that are in an instance method
    /// and outside its closures, by the marker's letter.
    fn outside(php: &str) -> String {
        let _guard = crate::parser::with_parse_cache(php);
        php.match_indices('@')
            .filter(|(at, _)| crate::parser::in_method_outside_closures(php, *at as u32))
            .map(|(at, _)| &php[at + 1..at + 2])
            .collect()
    }

    #[test]
    fn only_instance_method_code_outside_closures_counts() {
        let php = r#"<?php
namespace A;
/*@a*/
function f() { /*@b*/ }
class C {
    public $p = [/*@c*/];
    function one() {
        /*@d*/ $x = 1 . 2 . (function () { /*@e*/ fn() => /*@f*/ 1; })() . 3; /*@g*/
        $y = fn() => /*@h*/ 1;
        if ($x) { /*@i*/ new class { function n() { /*@j*/ } }; }
        function g() { /*@k*/ }
        /*@l*/
    }
    static function two() { /*@m*/ }
    function three() { /*@n*/ }
}
trait T { function four() { /*@o*/ } }
/*@p*/
"#;
        assert_eq!(outside(php), "dgilno");
    }

    #[test]
    fn nothing_counts_without_a_parse_cache() {
        let php = "<?php class C { function m() { 1; } }";
        let at = php.find('1').unwrap() as u32;
        assert!(!crate::parser::in_method_outside_closures(php, at));
    }
}

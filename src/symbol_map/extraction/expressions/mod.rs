use mago_span::HasSpan;
use mago_syntax::cst::sequence::TokenSeparatedSequence;

use super::*;

mod anonymous_class;
mod assignment;
mod call_sites;
mod callable_strings;
mod calls;
mod closures;
mod constructs;
mod member_access;
mod string_names;

use anonymous_class::*;
use assignment::*;
use callable_strings::*;
use calls::*;
use closures::*;
use constructs::*;
use member_access::*;
use string_names::*;

use call_sites::emit_call_site;
pub(crate) use call_sites::emit_partial_call_site;
pub(crate) use callable_strings::callable_parameters;
#[cfg(feature = "wordpress")]
pub(crate) use callable_strings::{callable_function_span, callable_parameters_in};
pub(crate) use string_names::merge_string_callable_spans;

// ─── Expression extractor ───────────────────────────────────────────────────

pub(super) fn extract_variable_symbol_spans<'a>(
    var: &'a Variable<'a>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    match var {
        Variable::Direct(dv) => {
            let raw = bytes_to_str(dv.name);
            if raw == "$this" {
                // `$this` is semantically equivalent to `static` for
                // go-to-definition — resolve it to the enclosing class.
                ctx.spans.push(SymbolSpan {
                    start: dv.span.start.offset,
                    end: dv.span.end.offset,
                    kind: SymbolKind::SelfStaticParent(SelfStaticParentKind::This),
                });
            } else {
                let name = crate::atom::atom(raw.strip_prefix('$').unwrap_or(raw));
                ctx.spans.push(SymbolSpan {
                    start: dv.span.start.offset,
                    end: dv.span.end.offset,
                    kind: SymbolKind::Variable { name },
                });
            }
        }
        Variable::Indirect(iv) => extract_indirect_variable(iv.expression, ctx, scope_start),
        Variable::Nested(nv) => extract_variable_symbol_spans(nv.variable, ctx, scope_start),
    }
}

/// Extract what a computed member name reads: `$name` in `$obj->$name()`,
/// or the expression in `$obj->{$name}`.  A name written out reads nothing.
fn extract_dynamic_selector<'a>(
    selector: &'a ClassLikeMemberSelector<'a>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    match selector {
        ClassLikeMemberSelector::Variable(var) => {
            extract_variable_symbol_spans(var, ctx, scope_start)
        }
        ClassLikeMemberSelector::Expression(selector) => {
            extract_from_expression(selector.expression, ctx, scope_start)
        }
        ClassLikeMemberSelector::Identifier(_) | ClassLikeMemberSelector::Missing(_) => {}
    }
}

/// Extract the inside of a `${…}` variable.
///
/// Outside a string this is a variable-variable, whose body is a real
/// expression (`${$name}`, `${'name'}`) and is extracted as one.  Inside a
/// string it is the `"${data}"` / `"${data['code']}"` spelling, where the
/// name is a bare word that PHP reads as the variable `$data`.  Only that
/// spelling leaves a bare `Identifier` behind (everywhere else the parser
/// promotes one to `ConstantAccess`), so extracting it as an expression
/// reported the variable's own name as an unknown class.
fn extract_indirect_variable<'a>(
    expr: &'a Expression<'a>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    // `"${data}"`
    if let Expression::Identifier(ident) = expr {
        emit_interpolated_variable_name(ident, ctx);
        return;
    }

    // `"${data['code']}"` — the offset is a real expression here, unlike
    // the `"$data[code]"` spelling, so it is extracted as usual.
    if let Expression::ArrayAccess(access) = expr
        && let Expression::Identifier(ident) = access.array
    {
        emit_interpolated_variable_name(ident, ctx);
        extract_from_expression(access.index, ctx, scope_start);
        return;
    }

    extract_from_expression(expr, ctx, scope_start);
}

/// Emit the bare name of a `"${data}"` interpolation as a variable
/// reference.  `CompactVariable` is the kind for a variable named without
/// its `$`, so hover, go-to-definition, find-references, and rename all
/// treat the name as the local variable while rewriting only the bare text.
fn emit_interpolated_variable_name<'a>(ident: &'a Identifier<'a>, ctx: &mut ExtractionCtx<'a>) {
    let span = ident.span();
    ctx.spans.push(SymbolSpan {
        start: span.start.offset,
        end: span.end.offset,
        kind: SymbolKind::CompactVariable {
            name: crate::atom::atom(bytes_to_str(ident.value())),
        },
    });
}

pub(super) fn extract_from_expression<'a>(
    expr: &'a Expression<'a>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    // A member chain is a chain, not a tree: each link's receiver is the
    // link before it.  Visiting the outermost link and recursing into its
    // receiver costs a stack frame per link, and a generated fluent chain has
    // no length bound, so peel the links and visit them innermost-out.
    if subject_text::spine_receiver(expr).is_some() {
        // The subject text of each link spells the chain before it:
        // rendering the links one by one, innermost first, would render
        // each from scratch.
        ctx.spine_texts.prime(expr, ctx.content);
        let mut links: Vec<&'a Expression<'a>> = Vec::new();
        let mut receiver = expr;
        let mut heads_calls = true;
        while let Some(object) = subject_text::spine_receiver(receiver) {
            let is_call = matches!(receiver, Expression::Call(_));
            if is_call && heads_calls {
                // A route chain is read whole, from its outermost call.
                record_yii_route_chain(receiver, ctx);
                // And so is a query chain, whose names are read against
                // the tables the whole chain names.
                record_yii_query_chain(receiver, ctx, scope_start);
            }
            heads_calls = !is_call;
            links.push(receiver);
            receiver = object;
        }
        extract_from_expression(receiver, ctx, scope_start);
        for link in links.iter().rev() {
            match link {
                Expression::Call(call) => extract_call_expr_members(call, ctx, scope_start),
                Expression::Access(access) => {
                    extract_property_access_members(access, ctx, scope_start)
                }
                _ => {}
            }
        }
        return;
    }

    match expr {
        // ── Variables: `$name`, `${…}`, `$$name` ──
        Expression::Variable(var) => extract_variable_symbol_spans(var, ctx, scope_start),

        // ── self / static / parent keywords ──
        Expression::Self_(kw) => {
            ctx.spans.push(SymbolSpan {
                start: kw.span.start.offset,
                end: kw.span.end.offset,
                kind: SymbolKind::SelfStaticParent(SelfStaticParentKind::Self_),
            });
        }
        Expression::Static(kw) => {
            ctx.spans.push(SymbolSpan {
                start: kw.span.start.offset,
                end: kw.span.end.offset,
                kind: SymbolKind::SelfStaticParent(SelfStaticParentKind::Static),
            });
        }
        Expression::Parent(kw) => {
            ctx.spans.push(SymbolSpan {
                start: kw.span.start.offset,
                end: kw.span.end.offset,
                kind: SymbolKind::SelfStaticParent(SelfStaticParentKind::Parent),
            });
        }

        // ── Identifiers (standalone class/constant references) ──
        Expression::Identifier(ident) => {
            if is_navigable_type(strip_fqn_prefix(bytes_to_str(ident.value()))) {
                ctx.spans
                    .push(identifier_class_ref(ident, ClassRefContext::Other));
            }
        }

        // ── Instantiation: `new Foo(...)` ──
        Expression::Instantiation(inst) => extract_instantiation_expr(inst, ctx, scope_start),

        // ── Function calls ──
        Expression::Call(call) => extract_call_expr(call, ctx, scope_start),

        // ── Property / constant access ──
        Expression::Access(access) => extract_access_expr(access, ctx, scope_start),

        // ── Assignment ──
        Expression::Assignment(assign) => extract_assignment_expr(assign, ctx, scope_start),

        // ── Binary operations ──
        // Left-associative operators nest on the left (`"a" . "b" . "c"` is
        // `("a" . "b") . "c"`), and generated code can chain thousands of
        // them, so walk the left spine in a loop rather than a frame per
        // operator.  Every operator's LHS starts at the leftmost operand, so
        // they all share one `lhs_spans` mark.
        Expression::Binary(_) => {
            let mut spine: Vec<&'a Binary<'a>> = Vec::new();
            let mut leftmost = expr;
            while let Expression::Binary(bin) = leftmost {
                if ctx.laravel {
                    record_morph_column_comparison(bin, ctx.content, &mut ctx.morph_column_sites);
                }
                spine.push(bin);
                leftmost = bin.lhs;
            }
            let lhs_spans = ctx.spans.len();
            extract_from_expression(leftmost, ctx, scope_start);
            for bin in spine.iter().rev() {
                if bin.operator.is_null_coalesce() {
                    note_isset_operand(bin.lhs, &mut ctx.property_uses);
                    if ctx.yii_params {
                        mark_yii_param_reads_optional(lhs_spans, ctx);
                    }
                }
                // Tag the RHS of `instanceof` with the Instanceof context.
                if bin.operator.is_instanceof()
                    && let Expression::Identifier(ident) = bin.rhs
                {
                    ctx.spans
                        .push(identifier_class_ref(ident, ClassRefContext::Instanceof));
                } else {
                    extract_from_expression(bin.rhs, ctx, scope_start);
                }
            }
        }

        // ── Unary operations ──
        Expression::UnaryPrefix(un) => {
            if un.operator.is_cast() {
                let op_start = un.operator.span().start.offset;
                let raw = bytes_to_str(un.operator.as_bytes());
                if let Some(open) = raw.find('(')
                    && let Some(close) = raw.find(')')
                {
                    let inner = raw[open + 1..close].trim();
                    if !inner.is_empty() {
                        let inner_start_in_raw = raw.find(inner).unwrap_or(open + 1);
                        let type_start = op_start + inner_start_in_raw as u32;
                        let type_end = type_start + inner.len() as u32;
                        ctx.spans.push(SymbolSpan {
                            start: type_start,
                            end: type_end,
                            kind: SymbolKind::CastType,
                        });
                    }
                }
            }
            match un.operator {
                UnaryPrefixOperator::PreIncrement(_) | UnaryPrefixOperator::PreDecrement(_) => {
                    note_write_target(un.operand, PropertyUse::ReadWrite, &mut ctx.property_uses)
                }
                // `&$obj->prop` in any position: the right-hand side of an
                // assignment, an array element, a `foreach` target.
                UnaryPrefixOperator::Reference(_) => {
                    note_write_target(un.operand, PropertyUse::Reference, &mut ctx.property_uses)
                }
                _ => {}
            }
            extract_from_expression(un.operand, ctx, scope_start);
        }
        Expression::UnaryPostfix(un) => {
            // The only postfix operators are `++` and `--`.
            note_write_target(un.operand, PropertyUse::ReadWrite, &mut ctx.property_uses);
            extract_from_expression(un.operand, ctx, scope_start);
        }

        // ── Parenthesized ──
        Expression::Parenthesized(paren) => {
            extract_from_expression(paren.expression, ctx, scope_start);
        }

        // ── Ternary ──
        Expression::Conditional(ternary) => {
            extract_from_expression(ternary.condition, ctx, scope_start);
            if let Some(then_branch) = ternary.then {
                extract_from_expression(then_branch, ctx, scope_start);
            }
            extract_from_expression(ternary.r#else, ctx, scope_start);
        }

        // ── Array ──
        Expression::Array(array) => {
            try_emit_array_callable_span(
                &array.elements,
                ctx.content,
                &mut ctx.spans,
                &mut ctx.string_callables,
            );
            emit_drupal_config_target_entry_spans(&array.elements, ctx);
            emit_drupal_render_element_reads(&array.elements, ctx);
            emit_drupal_render_array_spans(&array.elements, ctx);
            emit_drupal_attached_array_spans(&array.elements, ctx);
            emit_drupal_callback_spans(&array.elements, ctx);
            emit_yii_definition_spans(&array.elements, array.span().start.offset, ctx);
            emit_magento_enabled_modules(&array.elements, ctx);
            extract_from_array_elements(&array.elements, ctx, scope_start);
        }
        Expression::LegacyArray(array) => {
            try_emit_array_callable_span(
                &array.elements,
                ctx.content,
                &mut ctx.spans,
                &mut ctx.string_callables,
            );
            emit_drupal_config_target_entry_spans(&array.elements, ctx);
            emit_drupal_render_element_reads(&array.elements, ctx);
            emit_drupal_render_array_spans(&array.elements, ctx);
            emit_drupal_attached_array_spans(&array.elements, ctx);
            emit_drupal_callback_spans(&array.elements, ctx);
            emit_yii_definition_spans(&array.elements, array.span().start.offset, ctx);
            emit_magento_enabled_modules(&array.elements, ctx);
            extract_from_array_elements(&array.elements, ctx, scope_start);
        }
        Expression::List(list) => {
            extract_from_array_elements(&list.elements, ctx, scope_start);
        }

        // ── Array access ──
        Expression::ArrayAccess(access) => {
            if ctx.yii_params {
                record_yii_param_read(access, ctx);
            }
            extract_from_expression(access.array, ctx, scope_start);
            // An index that is still a bare `Identifier` can only have come
            // from the unquoted offset of a simple interpolation
            // (`"$data[code]"`), where PHP reads the offset as the literal
            // string `'code'`.  Everywhere else the parser promotes a bare
            // identifier to `ConstantAccess` once it sees the following
            // token, so a genuine constant key (`$data[MY_KEY]`) never
            // reaches here as an `Identifier`.  Emitting the offset would
            // report it as an unknown class, one per interpolated key.
            if !matches!(access.index, Expression::Identifier(_)) {
                extract_from_expression(access.index, ctx, scope_start);
            }
        }

        // ── Closures / arrow functions ──
        Expression::Closure(closure) => extract_closure_expr(closure, ctx),
        Expression::ArrowFunction(arrow) => extract_arrow_function_expr(arrow, ctx),

        // ── Match expression ──
        Expression::Match(match_expr) => {
            emit_keyword(&match_expr.r#match, ctx);
            extract_from_expression(match_expr.expression, ctx, scope_start);
            for arm in match_expr.arms.iter() {
                match arm {
                    MatchArm::Expression(arm) => {
                        for cond in arm.conditions.iter() {
                            extract_from_expression(cond, ctx, scope_start);
                        }
                        extract_from_expression(arm.expression, ctx, scope_start);
                    }
                    MatchArm::Default(arm) => {
                        emit_keyword(&arm.default, ctx);
                        extract_from_expression(arm.expression, ctx, scope_start);
                    }
                }
            }
        }

        // ── Throw expression (PHP 8) ──
        Expression::Throw(throw_expr) => {
            emit_keyword(&throw_expr.throw, ctx);
            extract_from_expression(throw_expr.exception, ctx, scope_start);
        }

        // ── Yield ──
        Expression::Yield(yield_expr) => match yield_expr {
            Yield::Value(yv) => {
                emit_keyword(&yv.r#yield, ctx);
                if let Some(value) = yv.value {
                    extract_from_expression(value, ctx, scope_start);
                }
            }
            Yield::Pair(yp) => {
                emit_keyword(&yp.r#yield, ctx);
                extract_from_expression(yp.key, ctx, scope_start);
                extract_from_expression(yp.value, ctx, scope_start);
            }
            Yield::From(yf) => {
                emit_keyword(&yf.r#yield, ctx);
                emit_keyword(&yf.from, ctx);
                extract_from_expression(yf.iterator, ctx, scope_start);
            }
        },

        // ── Clone ──
        Expression::Clone(clone) => {
            emit_keyword(&clone.clone, ctx);
            extract_from_expression(clone.object, ctx, scope_start);
        }

        // ── Anonymous class ──
        // `new class(...) extends Foo implements Bar { ... }`
        Expression::AnonymousClass(anon) => extract_anonymous_class_expr(anon, ctx, scope_start),

        // ── Language constructs ──
        // `isset($a, $b)`, `empty($x)`, `eval(...)`, `print(...)`,
        // `include ...`, `require ...`, `exit(...)`, `die(...)`
        Expression::Construct(construct) => extract_construct_expr(construct, ctx, scope_start),

        // ── Composite strings (interpolation) ──
        // `"Hello {$obj->method()}"`, heredocs, shell-exec backticks.
        Expression::CompositeString(composite) => {
            for part in composite.parts().iter() {
                match part {
                    StringPart::Expression(expr) => {
                        extract_from_expression(expr, ctx, scope_start);
                    }
                    StringPart::BracedExpression(braced) => {
                        extract_from_expression(braced.expression, ctx, scope_start);
                    }
                    StringPart::Literal(_) => {}
                }
            }
        }

        // ── Array append ──
        // `$arr[]` — the array expression is navigable.
        Expression::ArrayAppend(append) => {
            extract_from_expression(append.array, ctx, scope_start);
        }

        // ── Standalone constant access ──
        // `PHP_EOL`, `SORT_ASC`, `PHPStan\PHP_VERSION_ID`, etc.
        // The parser produces `ConstantAccess` for all standalone
        // constant references — including namespaced ones.  These are
        // never class names, so always emit `ConstantReference`.
        Expression::ConstantAccess(ca) => {
            let name = bytes_to_str(ca.name.value());
            let name_clean = crate::atom::atom(strip_fqn_prefix(name));
            ctx.spans.push(SymbolSpan {
                start: ca.name.span().start.offset,
                end: ca.name.span().end.offset,
                kind: SymbolKind::ConstantReference {
                    name: name_clean,
                    is_definition: false,
                },
            });
        }

        // ── Pipe operator (PHP 8.5) ──
        // `$value |> transform(...)`
        Expression::Pipe(pipe) => {
            extract_from_expression(pipe.input, ctx, scope_start);
            extract_from_expression(pipe.callable, ctx, scope_start);
        }

        // ── First-class callable / partial application ──
        // `strlen(...)`, `$obj->method(...)`, `Class::method(...)`
        Expression::PartialApplication(partial) => {
            extract_partial_application_expr(partial, ctx, scope_start)
        }

        // ── A Yii path alias a string starts with: `'@runtime/logs'` ──
        // ── A callable string naming a method: `'Foo::bar'` ──
        Expression::Literal(Literal::String(literal)) => {
            if ctx.yii {
                record_yii_alias(literal, ctx);
            }
            try_emit_string_callable_span(expr, ctx.content, &mut ctx.string_callables);
        }

        // Any expression variant without an explicit arm: descend generically
        // so nested expressions/statements still get extracted.  Non-navigable
        // leaves (literals, etc.) have no such children, so this is a no-op for
        // them.
        _ => descend_unhandled(Node::Expression(expr), ctx, scope_start),
    }
}

/// Collect variable definition sites from a destructuring pattern
/// (`[$a, $b] = ...` or `list($a, $b) = ...`).
pub(super) fn collect_destructuring_var_defs(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    var_defs: &mut Vec<VarDefSite>,
    scope_start: u32,
    kind: VarDefKind,
    effective_from: u32,
) {
    for element in elements.iter() {
        let value_expr = match element {
            ArrayElement::KeyValue(kv) => kv.value,
            ArrayElement::Value(val) => val.value,
            _ => continue,
        };
        match value_expr {
            Expression::Variable(Variable::Direct(dv)) => {
                let name = bare_variable_name(dv.name);
                var_defs.push(VarDefSite {
                    offset: dv.span.start.offset,
                    name,
                    kind: kind.clone(),
                    scope_start,
                    effective_from,
                    nesting_depth: 0,
                    block_end: u32::MAX,
                });
            }
            // Nested destructuring: `[[$a, $b], $c] = ...`
            Expression::Array(arr) => {
                collect_destructuring_var_defs(
                    &arr.elements,
                    var_defs,
                    scope_start,
                    kind.clone(),
                    effective_from,
                );
            }
            Expression::List(list) => {
                collect_destructuring_var_defs(
                    &list.elements,
                    var_defs,
                    scope_start,
                    kind.clone(),
                    effective_from,
                );
            }
            _ => {}
        }
    }
}

// ─── Shared helpers ─────────────────────────────────────────────────────────

/// Walk an argument list and extract symbols from each argument expression.
pub(super) fn extract_from_arguments<'a>(
    args: &TokenSeparatedSequence<'a, Argument<'a>>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    for arg in args.iter() {
        let arg_expr = match arg {
            Argument::Positional(pos) => pos.value,
            Argument::Named(named) => named.value,
        };
        extract_from_expression(arg_expr, ctx, scope_start);
    }
}

/// Walk an argument list and extract symbols from each partial argument expression.
pub(super) fn extract_from_partial_arguments<'a>(
    args: &TokenSeparatedSequence<'a, PartialArgument<'a>>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    for arg in args.iter() {
        let arg_expr = match arg {
            PartialArgument::Positional(pos) => pos.value,
            PartialArgument::Named(named) => named.value,
            _ => continue,
        };
        extract_from_expression(arg_expr, ctx, scope_start);
    }
}

/// Walk array elements and extract symbols from each element expression.
pub(super) fn extract_from_array_elements<'a>(
    elements: &TokenSeparatedSequence<'a, ArrayElement<'a>>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    for element in elements.iter() {
        match element {
            ArrayElement::KeyValue(kv) => {
                extract_from_expression(kv.key, ctx, scope_start);
                extract_from_expression(kv.value, ctx, scope_start);
            }
            ArrayElement::Value(val) => {
                extract_from_expression(val.value, ctx, scope_start);
            }
            ArrayElement::Variadic(variadic) => {
                extract_from_expression(variadic.value, ctx, scope_start);
            }
            _ => {}
        }
    }
}

/// For the class part of `new`, a static call, or a static property or
/// constant access, emit the appropriate span.
///
/// Unlike a standalone identifier, which may be a pseudo-type keyword, a
/// name in class position is always a class reference.
pub(super) fn emit_class_expr_span<'a>(
    expr: &'a Expression<'a>,
    context: ClassRefContext,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    if let Expression::Identifier(ident) = expr {
        ctx.spans.push(identifier_class_ref(ident, context));
    } else {
        extract_from_expression(expr, ctx, scope_start);
    }
}

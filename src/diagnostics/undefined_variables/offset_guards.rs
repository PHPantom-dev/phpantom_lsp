//! Byte-offset guard collection for the undefined-variable diagnostic.
//!
//! These helpers scan a function/method body (or its raw source text)
//! for byte offsets that the diagnostic must treat specially: reads
//! guarded by `isset()`/`empty()`, reads under the `@` error
//! suppression operator, and `/** @var Type $var */` inline docblock
//! annotations, which act as a write at the annotation's offset rather
//! than a guard.
//!
//! The AST-based collectors are [`Walker`] visitors. They walk into
//! closures and arrow functions, whose reads the diagnostic checks along
//! with the enclosing body's, and stop at named function declarations and
//! anonymous-class bodies; an anonymous class still has its constructor
//! arguments walked, since those live in the enclosing scope. What an
//! `isset()` or `@` guards in one scope does not cover the body of a
//! closure written inside it, which runs later with its own variables.

use std::collections::HashSet;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

use crate::atom::bytes_to_str;
use crate::docblock::VarComment;
use crate::scope_collector::ScopeBody;
use crate::type_engine::variable::rhs_resolution::static_condition_truthiness;

// ─── @var annotation collection ─────────────────────────────────────────────

/// The variables the file's `/** @var Type $varName */` docblocks declare,
/// and the plain comments that are one such tag (see [`VarComment`]), each
/// paired with the byte offset of its `$` sigil in the comment.
///
/// The offset lets callers treat the annotation as a write at that
/// position so it (a) only defines the variable within the scope it
/// appears in, and (b) follows the same "prior write in source order"
/// rule as ordinary assignments.
pub(super) fn collect_var_annotations(content: &str) -> Vec<(String, u32)> {
    use crate::parser::CommentKind;
    use crate::type_engine::variable::forward_walk::parse_var_docblock_pairs;
    crate::parser::with_comments(content, |comments| {
        let mut vars = Vec::new();
        for comment in comments {
            if comment.kind == CommentKind::Line {
                continue;
            }
            let Some(text) = content.get(comment.start as usize..comment.end as usize) else {
                continue;
            };
            let declared = match VarComment::read(text) {
                Some(var_comment) => parse_var_docblock_pairs(&var_comment.docblock),
                None if comment.kind == CommentKind::Doc => parse_var_docblock_pairs(text),
                None => continue,
            };
            for (name, _) in declared {
                if let Some(at) = tag_variable_offset(text, &name) {
                    vars.push((name, comment.start + at as u32));
                }
            }
        }
        vars
    })
}

/// Where the tag variable `name` is written in `doc`: its last occurrence
/// as a whole name, since the variable follows the type, which may name
/// parameters of its own (`Closure(int $x): void $x2`).
fn tag_variable_offset(doc: &str, name: &str) -> Option<usize> {
    let bytes = doc.as_bytes();
    let mut end = doc.len();
    while let Some(at) = doc[..end].rfind(name) {
        let after = at + name.len();
        if bytes
            .get(after)
            .is_none_or(|&b| !crate::text_scan::is_ident_byte(b))
        {
            return Some(at);
        }
        end = at;
    }
    None
}

// ─── Error suppression (@) offset collection ────────────────────────────────

/// Collect byte offsets of variable reads that appear under the `@` error
/// suppression operator (e.g. `@$var`, `@foo($var)`).
pub(super) fn collect_error_suppressed_offsets(body: ScopeBody<'_, '_>) -> HashSet<u32> {
    let mut ctx = SuppressedCtx {
        offsets: HashSet::new(),
        error_depth: 0,
        outer_depths: Vec::new(),
    };
    body.walk_with(&SuppressedWalker, &mut ctx);
    ctx.offsets
}

struct SuppressedCtx {
    offsets: HashSet<u32>,
    error_depth: u32,
    /// The enclosing scopes' `error_depth`, while walking a closure or
    /// arrow function: creating one under `@` does not suppress the
    /// errors its body raises when it runs.
    outer_depths: Vec<u32>,
}

impl SuppressedCtx {
    fn enter_scope(&mut self) {
        self.outer_depths
            .push(std::mem::take(&mut self.error_depth));
    }

    fn leave_scope(&mut self) {
        self.error_depth = self.outer_depths.pop().unwrap_or_default();
    }
}

struct SuppressedWalker;

impl<'ast, 'arena> Walker<'ast, 'arena, SuppressedCtx> for SuppressedWalker {
    crate::ast_walk::iterative_binary_walk!(SuppressedCtx);

    fn walk_unary_prefix(&self, node: &'ast UnaryPrefix<'arena>, context: &mut SuppressedCtx) {
        if node.operator.is_error_control() {
            context.error_depth += 1;
            self.walk_expression(node.operand, context);
            context.error_depth -= 1;
        } else {
            self.walk_expression(node.operand, context);
        }
    }

    fn walk_in_direct_variable(
        &self,
        node: &'ast DirectVariable<'arena>,
        context: &mut SuppressedCtx,
    ) {
        if context.error_depth > 0 {
            context.offsets.insert(node.span().start.offset);
        }
    }

    fn walk_in_closure(&self, _node: &'ast Closure<'arena>, context: &mut SuppressedCtx) {
        context.enter_scope();
    }

    fn walk_out_closure(&self, _node: &'ast Closure<'arena>, context: &mut SuppressedCtx) {
        context.leave_scope();
    }

    fn walk_in_arrow_function(
        &self,
        _node: &'ast ArrowFunction<'arena>,
        context: &mut SuppressedCtx,
    ) {
        context.enter_scope();
    }

    fn walk_out_arrow_function(
        &self,
        _node: &'ast ArrowFunction<'arena>,
        context: &mut SuppressedCtx,
    ) {
        context.leave_scope();
    }

    stop_at_named_scopes!(SuppressedCtx);
}

// ─── isset() / empty() guarded offset collection ───────────────────────────

/// Byte offsets of the variable reads that only check for the variable.
#[derive(Default)]
pub(super) struct CheckedOffsets {
    /// Reads inside `isset()` or `empty()`.
    pub guarded: HashSet<u32>,
    /// Reads on the left of a `??`, which answers with its right side for
    /// a variable that does not exist.
    pub coalesced: HashSet<u32>,
}

/// Collect the variable reads that check for the variable instead of
/// using it.
pub(super) fn collect_checked_offsets(body: ScopeBody<'_, '_>) -> CheckedOffsets {
    let mut offsets = CheckedOffsets::default();
    body.walk_with(&CheckWalker, &mut offsets);
    offsets
}

struct CheckWalker;

impl<'ast, 'arena> Walker<'ast, 'arena, CheckedOffsets> for CheckWalker {
    crate::ast_walk::iterative_binary_walk!(CheckedOffsets);

    fn walk_in_isset_construct(
        &self,
        node: &'ast IssetConstruct<'arena>,
        context: &mut CheckedOffsets,
    ) {
        for value in node.values.iter() {
            collect_check_targets(value, &mut context.guarded);
        }
    }

    fn walk_in_empty_construct(
        &self,
        node: &'ast EmptyConstruct<'arena>,
        context: &mut CheckedOffsets,
    ) {
        // `empty()` evaluates a call like any other expression.
        if !matches!(node.value, Expression::Call(_)) {
            collect_check_targets(node.value, &mut context.guarded);
        }
    }

    fn walk_in_binary(&self, node: &'ast Binary<'arena>, context: &mut CheckedOffsets) {
        if matches!(node.operator, BinaryOperator::NullCoalesce(_)) {
            collect_check_targets(node.lhs, &mut context.coalesced);
        }
    }

    stop_at_named_scopes!(CheckedOffsets);
}

/// Collect the offset of the variable a checked expression starts from:
/// the variable itself, or the base of an array access (`$arr['key']`) or
/// property (`$obj->prop`) chain.
///
/// PHP evaluates everything else in the expression normally and warns
/// about an undefined variable there: an array index, a dynamic property
/// name, the object of a method call, and the class of a static property.
/// The exception is a nullsafe call made on the variable itself.
fn collect_check_targets(expr: &Expression<'_>, offsets: &mut HashSet<u32>) {
    match expr {
        Expression::Variable(Variable::Direct(dv)) => {
            offsets.insert(dv.span().start.offset);
        }
        Expression::Parenthesized(inner) => collect_check_targets(inner.expression, offsets),
        Expression::ArrayAccess(aa) => collect_check_targets(aa.array, offsets),
        Expression::Access(Access::Property(pa)) => collect_check_targets(pa.object, offsets),
        Expression::Access(Access::NullSafeProperty(pa)) => {
            collect_check_targets(pa.object, offsets)
        }
        Expression::Call(Call::NullSafeMethod(call)) => {
            if let Expression::Variable(Variable::Direct(dv)) = call.object {
                offsets.insert(dv.span().start.offset);
            }
        }
        _ => {}
    }
}

// ─── Short-circuit `isset()` guard collection ──────────────────────────────

/// Collect byte offsets of variable reads that are guarded by an
/// `isset()`/`!isset()` check (or another [existence
/// check](collect_proven_names)) earlier in the same short-circuiting `&&`
/// or `||` chain, e.g. `isset($x) && $x > 1` or `!isset($x) || $x > 1`.
/// The right-hand side only evaluates once the left-hand side has
/// established that the variable exists, so a read there is not a use
/// of an undefined variable.
///
/// This only covers the operands of the boolean expression itself, not
/// the surrounding `if`/`while` body — a plain `isset($x)` check does
/// not otherwise define `$x` (see `flags_undefined_variable_after_isset_guard`).
pub(super) fn collect_short_circuit_guarded_offsets(body: ScopeBody<'_, '_>) -> HashSet<u32> {
    let mut state = ShortCircuitState::default();
    body.walk_with(&ShortCircuitWalker, &mut state);
    state.offsets
}

struct ShortCircuitWalker;

#[derive(Default)]
struct ShortCircuitState {
    offsets: HashSet<u32>,
    /// The operators further down the left spine of a chain already
    /// handled from its outermost operator, by address.  Each one's
    /// operands are a prefix of that chain's, so handling it again finds
    /// nothing new, and doing so at every operator of a long chain is
    /// quadratic.  (Not by span: finding an operator's span walks down its
    /// left edge, which is quadratic over the chain too.)
    handled: HashSet<usize>,
}

impl<'ast, 'arena> Walker<'ast, 'arena, ShortCircuitState> for ShortCircuitWalker {
    crate::ast_walk::iterative_binary_walk!(ShortCircuitState);

    fn walk_in_binary(&self, node: &'ast Binary<'arena>, context: &mut ShortCircuitState) {
        let is_or = match node.operator {
            BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => false,
            BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => true,
            _ => return,
        };
        if context.handled.remove(&binary_key(node)) {
            return;
        }

        let mut operands = Vec::new();
        collect_chain_operands(node.lhs, is_or, &mut operands);
        collect_chain_operands(node.rhs, is_or, &mut operands);
        if operands.len() < 2 {
            return;
        }
        let mut spine = node.lhs;
        while let Expression::Binary(inner) = spine
            && joins_chain(&inner.operator, is_or)
        {
            context.handled.insert(binary_key(inner));
            spine = inner.lhs;
        }

        // A later operand of `&&` runs only once the earlier ones held,
        // and one of `||` only once they failed.
        let mut guarded: HashSet<String> = HashSet::new();
        for operand in &operands {
            mark_guarded_reads(operand, &guarded, &mut context.offsets);
            collect_proven_names(operand, !is_or, &mut guarded);
        }
    }

    stop_at_named_scopes!(ShortCircuitState);
}

/// The address of an operator node, as [`ShortCircuitState::handled`]
/// keys it.
fn binary_key(node: &Binary<'_>) -> usize {
    std::ptr::from_ref(node).addr()
}

/// Flatten a left-associative chain of the same short-circuiting
/// operator (`&&`/`and` when `is_or` is `false`, `||`/`or` otherwise)
/// into its individual operands, unwrapping parentheses around nested
/// chains of the same operator.
fn collect_chain_operands<'e>(
    expr: &'e Expression<'e>,
    is_or: bool,
    out: &mut Vec<&'e Expression<'e>>,
) {
    // The chain nests on the left and can be thousands of operators long,
    // so walk its left spine in a loop rather than a frame per operator.
    let mut right_operands = Vec::new();
    let mut leftmost = expr;
    while let Expression::Binary(bin) = leftmost
        && joins_chain(&bin.operator, is_or)
    {
        right_operands.push(bin.rhs);
        leftmost = bin.lhs;
    }
    push_chain_operand(leftmost, is_or, out);
    for rhs in right_operands.into_iter().rev() {
        collect_chain_operands(rhs, is_or, out);
    }
}

/// Whether `operator` is `||`/`or` when `is_or`, or `&&`/`and` otherwise.
fn joins_chain(operator: &BinaryOperator<'_>, is_or: bool) -> bool {
    if is_or {
        matches!(operator, BinaryOperator::Or(_) | BinaryOperator::LowOr(_))
    } else {
        matches!(operator, BinaryOperator::And(_) | BinaryOperator::LowAnd(_))
    }
}

/// One operand of a chain that is not itself joined by the chain's operator.
fn push_chain_operand<'e>(
    expr: &'e Expression<'e>,
    is_or: bool,
    out: &mut Vec<&'e Expression<'e>>,
) {
    if let Expression::Parenthesized(inner) = expr {
        let mut inner_operands = Vec::new();
        collect_chain_operands(inner.expression, is_or, &mut inner_operands);
        if inner_operands.len() > 1 {
            out.extend(inner_operands);
            return;
        }
    }
    out.push(expr);
}

// ─── isset()-guarded branch regions ────────────────────────────────────────

/// A source region in which an [existence check](collect_proven_names) has
/// proven a set of variables to exist.
pub(super) struct IssetGuardedRegion {
    /// Byte offset of the start of the guarded region.
    pub start: u32,
    /// Byte offset just past the guarded region.
    pub end: u32,
    /// Variable names (including the `$` sigil) the check proves exist.
    pub names: HashSet<String>,
}

/// Collect the branches that an existence check guards.
///
/// `if (isset($x) && …) { … }` proves `$x` exists for the whole truthy
/// branch, not just for the rest of the condition, and `if (empty($x))`
/// for whatever runs when it is false.  The
/// undefined-variable pass compares reads against writes in source
/// order, so without this it reports a read in the branch whenever the
/// only write to `$x` sits later in the source — which is exactly the
/// shape a loop back-edge produces:
///
/// ```php
/// foreach ($tokens as $token) {
///     if (isset($type) && $type !== T_WHITESPACE) { use($type); }
///     $type = $token;
/// }
/// ```
pub(super) fn collect_isset_guarded_regions(body: ScopeBody<'_, '_>) -> Vec<IssetGuardedRegion> {
    let mut regions = Vec::new();
    body.walk_with(&IssetRegionWalker, &mut regions);
    regions
}

struct IssetRegionWalker;

impl IssetRegionWalker {
    /// Record a region spanning `start..end` for every variable that
    /// `condition` proves to exist when it comes out as `holds`.
    fn record(
        condition: &Expression<'_>,
        holds: bool,
        start: u32,
        end: u32,
        regions: &mut Vec<IssetGuardedRegion>,
    ) {
        let mut names = HashSet::new();
        collect_proven_names(condition, holds, &mut names);
        if !names.is_empty() {
            regions.push(IssetGuardedRegion { start, end, names });
        }
    }
}

impl<'ast, 'arena> Walker<'ast, 'arena, Vec<IssetGuardedRegion>> for IssetRegionWalker {
    crate::ast_walk::iterative_binary_walk!(Vec<IssetGuardedRegion>);

    fn walk_in_if(&self, node: &'ast If<'arena>, context: &mut Vec<IssetGuardedRegion>) {
        // Each condition with the branch it leads to.  Whatever follows
        // that branch (`elseif` conditions, `else`) runs when it failed.
        let branches: Vec<(&Expression<'_>, u32, u32)> = match &node.body {
            IfBody::Statement(body) => {
                let first = body.statement.span();
                std::iter::once((node.condition, first))
                    .chain(
                        body.else_if_clauses
                            .iter()
                            .map(|clause| (clause.condition, clause.statement.span())),
                    )
                    .map(|(condition, span)| (condition, span.start.offset, span.end.offset))
                    .collect()
            }
            IfBody::ColonDelimited(body) => {
                let first_end = body
                    .else_if_clauses
                    .iter()
                    .next()
                    .map(|clause| clause.span())
                    .or_else(|| body.else_clause.as_ref().map(|clause| clause.span()))
                    .map_or_else(|| body.span().end.offset, |next| next.start.offset);
                std::iter::once((node.condition, body.colon.end.offset, first_end))
                    .chain(body.else_if_clauses.iter().map(|clause| {
                        (
                            clause.condition,
                            clause.colon.end.offset,
                            clause.span().end.offset,
                        )
                    }))
                    .collect()
            }
        };
        let end = node.span().end.offset;
        for (condition, branch_start, branch_end) in branches {
            Self::record(condition, true, branch_start, branch_end, context);
            if branch_end < end {
                Self::record(condition, false, branch_end, end, context);
            }
        }
    }

    fn walk_in_while(&self, node: &'ast While<'arena>, context: &mut Vec<IssetGuardedRegion>) {
        let span = node.body.span();
        Self::record(
            node.condition,
            true,
            span.start.offset,
            span.end.offset,
            context,
        );
    }

    fn walk_in_conditional(
        &self,
        node: &'ast Conditional<'arena>,
        context: &mut Vec<IssetGuardedRegion>,
    ) {
        let arms = [(true, node.then), (false, Some(node.r#else))];
        for (holds, arm) in arms {
            if let Some(arm) = arm {
                let span = arm.span();
                Self::record(
                    node.condition,
                    holds,
                    span.start.offset,
                    span.end.offset,
                    context,
                );
            }
        }
    }

    stop_at_named_scopes!(Vec<IssetGuardedRegion>);
}

/// Collect the base names of the variables `condition` proves to exist
/// when it comes out as `holds`: a passed `isset($x)`, a failed
/// `empty($x)`, and a `$x ?? …` that came out the way its fallback cannot
/// (`$x ?? false` passed, `$x ?? true` failed).
///
/// Every operand of an `&&` chain holds when the chain does, and every
/// operand of an `||` chain fails when the chain does.  The other outcome
/// of either proves nothing.
fn collect_proven_names(condition: &Expression<'_>, holds: bool, names: &mut HashSet<String>) {
    let (inner, negated) = crate::parser::unwrap_negation(condition);
    let holds = holds != negated;
    match inner {
        Expression::Binary(chain) if joins_chain(&chain.operator, !holds) => {
            let mut operands = Vec::new();
            collect_chain_operands(inner, !holds, &mut operands);
            for operand in operands {
                collect_proven_names(operand, holds, names);
            }
        }
        Expression::Binary(coalesce)
            if matches!(coalesce.operator, BinaryOperator::NullCoalesce(_))
                && fallback_truthiness(coalesce.rhs) == Some(!holds) =>
        {
            names.extend(base_variable_name(coalesce.lhs));
        }
        Expression::Construct(Construct::Isset(isset)) if holds => {
            names.extend(
                isset
                    .values
                    .iter()
                    .filter_map(|value| base_variable_name(value)),
            );
        }
        Expression::Construct(Construct::Empty(empty)) if !holds => {
            names.extend(base_variable_name(empty.value));
        }
        _ => {}
    }
}

/// The truthiness of a `??` fallback that is a literal.
fn fallback_truthiness(fallback: &Expression<'_>) -> Option<bool> {
    static_condition_truthiness(fallback).or_else(|| {
        crate::parser::array_literal_elements(fallback).map(|elements| !elements.is_empty())
    })
}

/// Resolve the base variable name of an `isset()` guard target, e.g.
/// `$arr` for `$arr['key']` or `$obj` for `$obj->prop`.
fn base_variable_name(expr: &Expression<'_>) -> Option<String> {
    match expr {
        Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name).to_string()),
        Expression::Parenthesized(inner) => base_variable_name(inner.expression),
        Expression::ArrayAccess(aa) => base_variable_name(aa.array),
        Expression::Access(Access::Property(pa)) => base_variable_name(pa.object),
        Expression::Access(Access::NullSafeProperty(pa)) => base_variable_name(pa.object),
        Expression::Access(Access::StaticProperty(spa)) => base_variable_name(spa.class),
        _ => None,
    }
}

/// Mark the byte offsets of every read of a variable named in `names`
/// found anywhere within `expr`, which includes the arrow functions in it
/// and what its closures capture: both take the variable's value when they
/// are created.
fn mark_guarded_reads(expr: &Expression<'_>, names: &HashSet<String>, offsets: &mut HashSet<u32>) {
    if names.is_empty() {
        return;
    }
    let walker = VarNameOffsetWalker;
    let mut ctx = VarNameOffsetCtx {
        names,
        offsets: HashSet::new(),
    };
    walker.walk_expression(expr, &mut ctx);
    offsets.extend(ctx.offsets);
}

struct VarNameOffsetCtx<'n> {
    names: &'n HashSet<String>,
    offsets: HashSet<u32>,
}

struct VarNameOffsetWalker;

impl<'ast, 'arena, 'n> Walker<'ast, 'arena, VarNameOffsetCtx<'n>> for VarNameOffsetWalker {
    crate::ast_walk::iterative_binary_walk!(VarNameOffsetCtx<'n>);

    fn walk_in_direct_variable(
        &self,
        node: &'ast DirectVariable<'arena>,
        context: &mut VarNameOffsetCtx<'n>,
    ) {
        if context.names.contains(bytes_to_str(node.name)) {
            context.offsets.insert(node.span().start.offset);
        }
    }

    fn walk_closure(&self, node: &'ast Closure<'arena>, context: &mut VarNameOffsetCtx<'n>) {
        if let Some(use_clause) = &node.use_clause {
            self.walk_closure_use_clause(use_clause, context);
        }
    }

    stop_at_named_scopes!(VarNameOffsetCtx<'n>);
}

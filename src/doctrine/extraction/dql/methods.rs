//! Which query builders a function body keeps to itself, and what each
//! method declares on the builders it returns or is passed.

use crate::doctrine::sites::{DqlProvider, DqlSlot};
use crate::symbol_map::VarDefKind;
use crate::symbol_map::extraction::prelude::*;

use super::{Builder, DqlPending, DqlTable, Origin, is_this, undeclared_uses};

/// A method's body, what its parameters are named (`None` for one that is
/// variadic or promoted) and whether each is typed a query builder, and
/// whether its return type is one.
#[derive(Debug)]
pub(super) struct MethodNote<'a> {
    pub(super) scope_start: u32,
    pub(super) name_offset: u32,
    pub(super) parameters: Vec<Option<(&'a str, bool)>>,
    pub(super) returns_builder: bool,
}

/// Whether every declaration the DQL of `table` can see is read, and if so
/// the calls of other methods whose bodies hold some of them.  A function
/// body that returns a builder is not closed: its caller may go on to
/// declare anything on it.
pub(super) fn is_closed(
    table: DqlTable,
    pending: &DqlPending,
    ctx: &ExtractionCtx<'_>,
) -> Option<Vec<DqlProvider>> {
    if pending.opaque.contains(&table) {
        return None;
    }
    let DqlTable::Scope(scope_start) = table else {
        return Some(Vec::new());
    };
    let mut providers: Vec<DqlProvider> = Vec::new();
    let mut checked: Vec<&str> = Vec::new();
    let mut any = false;
    for (_, builder) in pending.builders.iter().filter(|(t, _)| *t == table) {
        any = true;
        match builder {
            Builder::Created => {}
            Builder::Method(call) => providers.push(DqlProvider {
                call: *call,
                slot: DqlSlot::Returned,
            }),
            Builder::Variable(name) => {
                if checked.contains(&name.as_str()) {
                    continue;
                }
                checked.push(name);
                if !keeps_builder(
                    name,
                    scope_start,
                    pending,
                    ctx,
                    Keep::Report,
                    &mut providers,
                ) {
                    return None;
                }
            }
            Builder::Elsewhere => return None,
        }
    }
    if !any || returns_builder(scope_start, pending) {
        return None;
    }
    providers.sort_by_key(|p| p.call);
    providers.dedup();
    Some(providers)
}

/// What a variable that holds a query builder is checked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Keep {
    /// The function body's own queries: the builder may come from another
    /// method, or be passed to one, whose body is read in turn.
    Report,
    /// What a method returns: a builder it creates or gets from another
    /// method, which it may return.
    Returned,
    /// What a method is passed: a parameter, only ever used to call its
    /// methods, to pass on to other methods, or to return.
    Parameter,
}

/// Whether the variable `name` of the function body starting at
/// `scope_start` only ever holds a builder of the kind `keep` allows, and
/// is only ever used to call its methods: passed to anything else, the
/// builder may have variables declared on it out of sight.  The calls of
/// other methods the builder comes from or is passed to are added to
/// `providers`.
pub(super) fn keeps_builder(
    name: &str,
    scope_start: u32,
    pending: &DqlPending,
    ctx: &ExtractionCtx<'_>,
    keep: Keep,
    providers: &mut Vec<DqlProvider>,
) -> bool {
    let bare = name.strip_prefix('$').unwrap_or(name);
    let defs = ctx
        .var_defs
        .iter()
        .filter(|def| def.scope_start == scope_start && def.name == bare);
    let mut assigned = false;
    let mut def_offsets: Vec<u32> = Vec::new();
    for def in defs {
        def_offsets.push(def.offset);
        match def.kind {
            VarDefKind::Assignment => {
                let origin = pending
                    .created
                    .iter()
                    .find(|(o, _)| *o == def.offset)
                    .map(|&(_, origin)| origin);
                match origin {
                    Some(Origin::Same) => {}
                    // A parameter assigned a builder of its own no longer
                    // holds the one it was passed.
                    Some(Origin::New) if keep != Keep::Parameter => assigned = true,
                    Some(Origin::Method(call)) if keep != Keep::Parameter => {
                        assigned = true;
                        providers.push(DqlProvider {
                            call,
                            slot: DqlSlot::Returned,
                        });
                    }
                    _ => return false,
                }
            }
            VarDefKind::Parameter if keep == Keep::Parameter => assigned = true,
            VarDefKind::DocblockVar | VarDefKind::DocblockParam | VarDefKind::Unset => {}
            _ => return false,
        }
    }
    if !assigned {
        return false;
    }
    let Some((start, end)) = scope_range(scope_start, ctx) else {
        return false;
    };
    let returned: Vec<u32> = match keep {
        Keep::Returned | Keep::Parameter => returned_values(scope_start, pending)
            .filter_map(|value| match value {
                Some(Expression::Variable(Variable::Direct(variable))) => {
                    Some(variable.span.start.offset)
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    for span in &ctx.spans {
        let SymbolKind::Variable { name } = &span.kind else {
            continue;
        };
        if span.start < start
            || span.end > end
            || name.as_str() != bare
            || pending.receivers.contains(&span.start)
            || def_offsets.contains(&span.start)
            || returned.contains(&span.start)
        {
            continue;
        }
        match pending.passes.iter().find(|pass| pass.at == span.start) {
            Some(pass) => providers.push(DqlProvider {
                call: pass.call,
                slot: DqlSlot::Parameter(pass.index),
            }),
            None => return false,
        }
    }
    true
}

/// The source range of the function body starting at `scope_start`.
fn scope_range(scope_start: u32, ctx: &ExtractionCtx<'_>) -> Option<(u32, u32)> {
    match scope_start {
        0 => Some((0, ctx.content.len() as u32)),
        start => ctx.scopes.iter().find(|(s, _)| *s == start).copied(),
    }
}

/// The values the function body starting at `scope_start` returns, `None`
/// for a `return;`.
fn returned_values<'p, 'a>(
    scope_start: u32,
    pending: &'p DqlPending<'a>,
) -> impl Iterator<Item = Option<&'a Expression<'a>>> + 'p {
    pending
        .bodies
        .iter()
        .filter(move |(start, _)| *start == scope_start)
        .flat_map(|&(_, statements)| {
            let mut values = Vec::new();
            collect_returns(statements, &mut values);
            values
        })
}

/// Collect the values `statements` return, leaving out the functions they
/// declare.
fn collect_returns<'a>(statements: &'a [Statement<'a>], out: &mut Vec<Option<&'a Expression<'a>>>) {
    for statement in statements {
        match statement {
            Statement::Return(ret) => out.push(ret.value),
            Statement::Block(block) => collect_returns(block.statements.as_slice(), out),
            Statement::If(if_stmt) => {
                collect_returns(if_stmt.body.statements(), out);
                for (_, statements) in if_stmt.body.else_if_clauses() {
                    collect_returns(statements, out);
                }
                if let Some(statements) = if_stmt.body.else_statements() {
                    collect_returns(statements, out);
                }
            }
            Statement::While(while_stmt) => collect_returns(while_stmt.body.statements(), out),
            Statement::Foreach(foreach) => collect_returns(foreach.body.statements(), out),
            Statement::For(for_stmt) => collect_returns(for_stmt.body.statements(), out),
            Statement::DoWhile(do_while) => {
                collect_returns(std::slice::from_ref(do_while.statement), out);
            }
            Statement::Switch(switch) => {
                for case in switch.body.cases().iter() {
                    collect_returns(case.statements(), out);
                }
            }
            Statement::Try(try_stmt) => {
                collect_returns(try_stmt.block.statements.as_slice(), out);
                for catch in try_stmt.catch_clauses.iter() {
                    collect_returns(catch.block.statements.as_slice(), out);
                }
                if let Some(finally) = &try_stmt.finally_clause {
                    collect_returns(finally.block.statements.as_slice(), out);
                }
            }
            _ => {}
        }
    }
}

/// The builder `expr` is when it is one: the chain of builder calls it is
/// starts with a `createQueryBuilder()` call, a variable, or the call of
/// another method.
fn returned_builder(mut expr: &Expression<'_>) -> Option<Builder> {
    loop {
        expr = match expr {
            Expression::Parenthesized(inner) => inner.expression,
            Expression::Call(Call::Method(call)) => {
                let ClassLikeMemberSelector::Identifier(ident) = &call.method else {
                    return None;
                };
                let name = crate::atom::bytes_to_str(ident.value);
                if name.eq_ignore_ascii_case("createQueryBuilder") {
                    return Some(Builder::Created);
                }
                if crate::doctrine::query::is_replayed(name) {
                    call.object
                } else if is_this(call.object)
                    || !matches!(
                        call.object,
                        Expression::Call(_)
                            | Expression::Parenthesized(_)
                            | Expression::Variable(Variable::Direct(_))
                    )
                {
                    return Some(Builder::Method(ident.span.start.offset));
                } else {
                    return None;
                }
            }
            Expression::Call(Call::StaticMethod(call)) => {
                let ClassLikeMemberSelector::Identifier(ident) = &call.method else {
                    return None;
                };
                return Some(Builder::Method(ident.span.start.offset));
            }
            Expression::Variable(Variable::Direct(variable)) if !is_this(expr) => {
                return Some(Builder::Variable(
                    crate::atom::bytes_to_str(variable.name).to_string(),
                ));
            }
            _ => return None,
        };
    }
}

/// Whether the function body starting at `scope_start` returns one of the
/// query builders its DQL is given to.
pub(super) fn returns_builder(scope_start: u32, pending: &DqlPending) -> bool {
    let table = DqlTable::Scope(scope_start);
    returned_values(scope_start, pending).any(|value| {
        match value.and_then(|value| returned_builder(value)) {
            Some(Builder::Variable(name)) => pending
                .builders
                .iter()
                .any(|(t, builder)| *t == table && *builder == Builder::Variable(name.clone())),
            Some(_) => true,
            None => false,
        }
    })
}

/// Record the variables each method declares on a query builder it
/// creates or gets from another method and returns, or is passed and only
/// calls the methods of or passes on, for the callers that build a query on
/// the builder.  The calls of the other methods are recorded with them, for
/// the diagnostic pass to follow.  A method that may declare a variable its
/// text does not spell declares nothing known.
pub(super) fn summarize_methods(pending: &DqlPending, ctx: &mut ExtractionCtx<'_>) {
    let mut summaries: Vec<crate::doctrine::sites::DqlBuilderMethod> = Vec::new();
    for method in &pending.methods {
        let table = DqlTable::Scope(method.scope_start);
        if pending.opaque.contains(&table) {
            continue;
        }
        let mut aliases: Vec<crate::atom::Atom> = Vec::new();
        for decl in pending.decls.iter().filter(|d| d.table == table) {
            let alias = crate::atom::atom(&decl.alias);
            if !aliases.contains(&alias) {
                aliases.push(alias);
            }
        }
        // Only a method that is typed to hand a builder on, or that gives
        // one DQL, is worth reading: plenty of methods return another
        // method's result or pass their parameters on.
        let gives_dql = pending.builders.iter().any(|(t, _)| *t == table);
        let mut slots: Vec<(DqlSlot, Vec<DqlProvider>)> = Vec::new();
        let mut providers = Vec::new();
        if (gives_dql || method.returns_builder)
            && returns_own_builder(method.scope_start, pending, ctx, &mut providers)
        {
            slots.push((DqlSlot::Returned, providers));
        }
        for (index, parameter) in method.parameters.iter().enumerate() {
            let Some((name, typed)) = *parameter else {
                continue;
            };
            let mut providers = Vec::new();
            if handles_builder(name, method.scope_start, pending, typed)
                && keeps_builder(
                    name,
                    method.scope_start,
                    pending,
                    ctx,
                    Keep::Parameter,
                    &mut providers,
                )
            {
                slots.push((DqlSlot::Parameter(index as u32), providers));
            }
        }
        let mut undeclared: Option<Vec<crate::atom::Atom>> = None;
        for (slot, mut providers) in slots {
            providers.sort_by_key(|p| p.call);
            providers.dedup();
            let uses = if only_slot_builders(method, slot, table, pending) {
                undeclared
                    .get_or_insert_with(|| {
                        let (sites, flags) = undeclared_uses(table, pending);
                        let mut uses: Vec<crate::atom::Atom> = Vec::new();
                        for (site, bad) in sites.iter().zip(flags) {
                            let alias = crate::atom::atom(&site.alias);
                            if bad && !uses.contains(&alias) {
                                uses.push(alias);
                            }
                        }
                        uses
                    })
                    .clone()
                    .into_boxed_slice()
            } else {
                Box::default()
            };
            summaries.push(crate::doctrine::sites::DqlBuilderMethod {
                name_offset: method.name_offset,
                slot,
                aliases: aliases.clone().into_boxed_slice(),
                uses,
                requires: providers.into_boxed_slice(),
            });
        }
    }
    ctx.doctrine_state.builder_methods = summaries;
}

/// Whether every builder the DQL of the method's body `table` is given to
/// is the one in `slot`, so the variables that DQL uses are used on it: for
/// the builder it returns, one it creates, gets from another method, or
/// returns from a variable; for a parameter, that parameter.
fn only_slot_builders(
    method: &MethodNote,
    slot: DqlSlot,
    table: DqlTable,
    pending: &DqlPending,
) -> bool {
    let returned: Vec<String> = match slot {
        DqlSlot::Returned => returned_values(method.scope_start, pending)
            .filter_map(
                |value| match value.and_then(|value| returned_builder(value)) {
                    Some(Builder::Variable(name)) => Some(name),
                    _ => None,
                },
            )
            .collect(),
        DqlSlot::Parameter(_) => Vec::new(),
    };
    let parameter = match slot {
        DqlSlot::Parameter(index) => match method.parameters.get(index as usize) {
            Some(Some((name, _))) => Some(*name),
            _ => return false,
        },
        DqlSlot::Returned => None,
    };
    pending
        .builders
        .iter()
        .filter(|(t, _)| *t == table)
        .all(|(_, builder)| match (builder, parameter) {
            (Builder::Variable(name), Some(parameter)) => name == parameter,
            (_, Some(_)) => false,
            (Builder::Created | Builder::Method(_), None) => true,
            (Builder::Variable(name), None) => returned.contains(name),
            (Builder::Elsewhere, None) => false,
        })
}

/// Whether the variable `name` of the function body starting at
/// `scope_start` is given DQL, or is `typed` a query builder and passed to
/// another method, which makes it worth following through the body as a
/// builder.
fn handles_builder(name: &str, scope_start: u32, pending: &DqlPending, typed: bool) -> bool {
    let table = DqlTable::Scope(scope_start);
    pending
        .builders
        .iter()
        .any(|(t, b)| *t == table && matches!(b, Builder::Variable(v) if v == name))
        || (typed
            && pending
                .passes
                .iter()
                .any(|pass| pass.scope == scope_start && pass.name == name))
}

/// Whether every value the function body starting at `scope_start` returns
/// is `null` or a builder the body creates or gets from another method and
/// keeps to itself, and one is a builder.  The calls of the other methods
/// are added to `providers`.
fn returns_own_builder(
    scope_start: u32,
    pending: &DqlPending,
    ctx: &ExtractionCtx<'_>,
    providers: &mut Vec<DqlProvider>,
) -> bool {
    let mut any = false;
    for value in returned_values(scope_start, pending) {
        let Some(value) = value else {
            continue;
        };
        if matches!(value, Expression::Literal(literal::Literal::Null(_))) {
            continue;
        }
        let kept = match returned_builder(value) {
            Some(Builder::Created) => true,
            Some(Builder::Method(call)) => {
                providers.push(DqlProvider {
                    call,
                    slot: DqlSlot::Returned,
                });
                true
            }
            Some(Builder::Variable(name)) if handles_builder(&name, scope_start, pending, true) => {
                keeps_builder(&name, scope_start, pending, ctx, Keep::Returned, providers)
            }
            _ => false,
        };
        if !kept {
            return false;
        }
        any = true;
    }
    any
}

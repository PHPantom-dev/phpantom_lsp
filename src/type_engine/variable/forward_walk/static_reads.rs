//! Whether the code that runs after a call can still read a static
//! property.
//!
//! Finding out which static properties a call writes can take a walk of
//! most of the project
//! ([`static_writes`](crate::type_engine::call_resolution::static_writes)).
//! What a scope says about a property only matters to code that names it,
//! and much of the code that narrows one never names it again:
//! `if (isset(self::$cache[$key])) { return self::$cache[$key]; }` is
//! followed by the work the cache saves and a write of the result.  So the
//! source is asked first, and only a property it may still read has the
//! call followed.
//!
//! The answer errs towards a read.

use std::rc::Rc;

use mago_span::{HasSpan, Span};
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

use super::{ForwardWalkCtx, ScopeState};
use crate::php_type::PhpType;

type ByteRange = (u32, u32);

fn range(span: Span) -> ByteRange {
    (span.start.offset, span.end.offset)
}

fn holds((start, end): ByteRange, offset: u32) -> bool {
    start <= offset && offset < end
}

/// What the order code runs in depends on, in the body of one function or
/// method.
#[derive(Default)]
pub(crate) struct BodyOrder {
    body: ByteRange,
    /// Every statement but a bare block, outer ones before the ones in them.
    statements: Vec<ByteRange>,
    returns: Vec<ByteRange>,
    loops: Vec<ByteRange>,
    tries: Vec<ByteRange>,
    /// Closures and arrow functions, which may run anywhere.
    closures: Vec<ByteRange>,
    /// Where the static property of each `self::$a[…] = …` is named, and
    /// how many offsets deep the write goes.  It reads nothing at that
    /// depth or below.
    element_writes: Vec<(u32, usize)>,
    /// The static properties changed in place by a statement that does
    /// nothing else (`self::$depth++;`, `unset(self::$seen[$key]);`).
    updates: Vec<Update>,
    /// It jumps, runs code from elsewhere in its own scope, or names a
    /// static property only at runtime.
    opaque: bool,
}

/// See [`BodyOrder::updates`].
struct Update {
    /// Where the property is named.
    named: u32,
    statement: ByteRange,
    kind: UpdateKind,
}

#[derive(Clone, Copy, PartialEq)]
enum UpdateKind {
    /// `++` or `--` of the property itself.
    Step,
    /// `unset()` of an element of it.
    Unset,
}

/// What is asked about: a path into a static property.
struct Path<'p> {
    /// The property, without the `$`.
    name: &'p str,
    /// How many offsets into the property the path starts with.
    offsets: usize,
    /// The update what the scope says about the path has no bearing on.
    ignores: Option<UpdateKind>,
    /// The position the walk answers for.  The type of a property at an
    /// update is asked for there, and only there.
    cursor: u32,
}

impl BodyOrder {
    /// Whether code that runs once the call spanning `call` has may read
    /// `path`.
    fn may_read_after(&self, content: &str, call: ByteRange, path: &Path<'_>) -> bool {
        if self.opaque {
            return true;
        }
        // A closure runs after it is written, so what runs after a call in
        // one runs after that too, or is in a closure itself.
        let from = self
            .closures
            .iter()
            .filter(|&&closure| holds(closure, call.0))
            .map(|&(start, _)| start)
            .fold(call.0, u32::min);
        let innermost = |ranges: &[ByteRange]| {
            ranges
                .iter()
                .copied()
                .filter(|&range| holds(range, from))
                .min_by_key(|(start, end)| end - start)
        };
        let looped = self
            .loops
            .iter()
            .filter(|&&range| holds(range, from))
            .map(|&(start, _)| start)
            .min();
        let returned = innermost(&self.returns).filter(|_| innermost(&self.tries).is_none());
        let after = if let Some(returned) = returned {
            returned
        } else {
            // What the statement evaluated before the call counts too: the
            // target of an assignment is written after its value is known.
            let Some((statement, _)) = innermost(&self.statements) else {
                return true;
            };
            (looped.unwrap_or(statement).min(statement), self.body.1)
        };
        // The receiver and the arguments are evaluated before the call.
        let once = looped.is_none() || returned.is_some();
        let before_call = |at| once && holds(call, at);
        static_property_mentions(content, self.body, path.name).any(|at| {
            let in_closure = self.closures.iter().any(|&closure| holds(closure, at));
            let runs_after = in_closure || (holds(after, at) && !before_call(at));
            runs_after && !self.overwrites(at, path) && !self.only_updates(at, path)
        })
    }

    /// Whether the property is named at `at` to be given another value for
    /// `path`.
    fn overwrites(&self, at: u32, path: &Path<'_>) -> bool {
        self.element_writes
            .iter()
            .any(|&(named, offsets)| named == at && offsets <= path.offsets)
    }

    /// Whether the property is named at `at` only for an update that comes
    /// out the same whatever the scope says about `path`.
    fn only_updates(&self, at: u32, path: &Path<'_>) -> bool {
        self.updates.iter().any(|update| {
            let (start, end) = update.statement;
            update.named == at
                && path.ignores == Some(update.kind)
                && !(start..=end).contains(&path.cursor)
        })
    }
}

/// Where `content` writes `::$name` within `body`, by the offset of the `$`.
///
/// The text is searched rather than the tree, which leaves out code that
/// does not parse yet: `self::$box->` while a member is being completed.
fn static_property_mentions<'c>(
    content: &'c str,
    (start, end): ByteRange,
    name: &'c str,
) -> impl Iterator<Item = u32> + 'c {
    let bytes = content.as_bytes();
    let body = bytes
        .get(start as usize..(end as usize).min(bytes.len()))
        .unwrap_or_default();
    memchr::memchr_iter(b'$', body)
        .filter(move |&at| {
            let rest = &body[at + 1..];
            rest.starts_with(name.as_bytes())
                && !rest
                    .get(name.len())
                    .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80)
        })
        .filter(move |&at| {
            let before = body[..at].trim_ascii_end();
            if before.ends_with(b"::") {
                return true;
            }
            // A comment may stand between the two.
            let line = memchr::memrchr(b'\n', before).map_or(0, |newline| newline + 1);
            before.ends_with(b"*/")
                || body[before.len()..at].contains(&b'\n')
                    && (before[line..].contains(&b'#')
                        || memchr::memmem::find(&before[line..], b"//").is_some())
        })
        .map(move |at| start + at as u32)
}

/// How many offsets the scope key of a static property path goes into the
/// property before anything else: 2 for `self::$a[$i][$j]->b`.
fn offsets_of_key(key: &str, name: &str) -> usize {
    let Some(path) = key
        .split_once("::$")
        .and_then(|(_, rest)| rest.strip_prefix(name))
    else {
        return 0;
    };
    let (mut offsets, mut open) = (0, 0usize);
    let mut quote = None;
    for byte in path.bytes() {
        match (quote, byte) {
            (Some(q), _) => {
                if byte == q {
                    quote = None;
                }
            }
            (None, b'\'' | b'"') if open > 0 => quote = Some(byte),
            (None, b'[') => {
                offsets += usize::from(open == 0);
                open += 1;
            }
            (None, b']') => open = open.saturating_sub(1),
            (None, _) if open == 0 => break,
            _ => {}
        }
    }
    offsets
}

/// Whether code that runs after `call` may read the scope key `key`, a path
/// through the static property `name`.
pub(super) fn may_be_read_after(
    key: &str,
    name: &str,
    call: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    // A name bound to it by reference reads it without naming it.
    if name.is_empty() || scope.ref_links.is_some() {
        return true;
    }
    let call = range(call.span());
    let known = ctx
        .flow
        .body_orders
        .borrow()
        .iter()
        .find(|order| holds(order.body, call.0))
        .cloned();
    let order = known.or_else(|| {
        let order = Rc::new(order_of_body_at(ctx.file.content, call.0)?);
        ctx.flow.body_orders.borrow_mut().push(Rc::clone(&order));
        Some(order)
    });
    let Some(order) = order else {
        return true;
    };
    let offsets = offsets_of_key(key, name);
    let is_all = |test: fn(&PhpType) -> bool| {
        let types = scope.get(key);
        !types.is_empty() && types.iter().all(|t| test(&t.type_string))
    };
    // An integer stays one when it is counted up or down, and an array
    // when it loses an element.
    let ignores = if offsets > 0 {
        None
    } else if is_all(PhpType::is_int_subtype) {
        Some(UpdateKind::Step)
    } else if is_all(PhpType::is_array_like) {
        Some(UpdateKind::Unset)
    } else {
        None
    };
    let path = Path {
        name,
        offsets,
        ignores,
        cursor: ctx.cursor_offset,
    };
    order.may_read_after(ctx.file.content, call, &path)
}

/// The innermost function or method body holding `offset`; `None` for code
/// outside one.
fn order_of_body_at(content: &str, offset: u32) -> Option<BodyOrder> {
    crate::parser::with_parsed_program(content, "static_reads", |program, _| {
        let mut finder = Finder {
            offset,
            open: Vec::new(),
            found: None,
        };
        for statement in program.statements.iter() {
            if holds(range(statement.span()), offset) {
                OrderWalker.walk_statement(statement, &mut finder);
            }
        }
        finder.found
    })
}

struct Finder {
    offset: u32,
    /// The bodies the walk is inside of, innermost last.
    open: Vec<BodyOrder>,
    /// The first body closed, which is the innermost one.
    found: Option<BodyOrder>,
}

impl Finder {
    fn note(&mut self, add: impl FnOnce(&mut BodyOrder)) {
        if let Some(order) = self.open.last_mut() {
            add(order);
        }
    }
}

/// Where `target` names the static property it is an element of, and how
/// many offsets deep the element is: 0 for the property itself.
fn static_property_target(mut target: &Expression<'_>) -> Option<(u32, usize)> {
    let mut offsets = 0;
    loop {
        target = match target {
            Expression::ArrayAccess(access) => access.array,
            Expression::ArrayAppend(append) => append.array,
            Expression::Access(Access::StaticProperty(access)) => {
                return Some((access.property.span().start.offset, offsets));
            }
            _ => return None,
        };
        offsets += 1;
    }
}

struct OrderWalker;

impl OrderWalker {
    /// Read `block` when it holds the offset looked for.  Any other body is
    /// passed over: it has a scope of its own.
    fn walk_body<'ast, 'arena>(&self, block: &'ast Block<'arena>, out: &mut Finder) {
        let body = range(block.span());
        if !holds(body, out.offset) {
            return;
        }
        out.open.push(BodyOrder {
            body,
            ..BodyOrder::default()
        });
        self.walk_block(block, out);
        let closed = out.open.pop();
        if out.found.is_none() {
            out.found = closed;
        }
    }
}

impl<'ast, 'arena> Walker<'ast, 'arena, Finder> for OrderWalker {
    crate::ast_walk::iterative_binary_walk!(Finder);

    fn walk_method(&self, method: &'ast Method<'arena>, out: &mut Finder) {
        if let MethodBody::Concrete(block) = &method.body {
            self.walk_body(block, out);
        }
    }
    fn walk_function(&self, function: &'ast Function<'arena>, out: &mut Finder) {
        self.walk_body(&function.body, out);
    }
    fn walk_in_statement(&self, statement: &'ast Statement<'arena>, out: &mut Finder) {
        if !matches!(statement, Statement::Block(_)) {
            out.note(|order| order.statements.push(range(statement.span())));
        }
    }
    fn walk_in_return(&self, r#return: &'ast Return<'arena>, out: &mut Finder) {
        out.note(|order| order.returns.push(range(r#return.span())));
    }
    fn walk_in_try(&self, r#try: &'ast Try<'arena>, out: &mut Finder) {
        out.note(|order| order.tries.push(range(r#try.span())));
    }
    fn walk_in_while(&self, r#while: &'ast While<'arena>, out: &mut Finder) {
        out.note(|order| order.loops.push(range(r#while.span())));
    }
    fn walk_in_do_while(&self, do_while: &'ast DoWhile<'arena>, out: &mut Finder) {
        out.note(|order| order.loops.push(range(do_while.span())));
    }
    fn walk_in_for(&self, r#for: &'ast For<'arena>, out: &mut Finder) {
        out.note(|order| order.loops.push(range(r#for.span())));
    }
    fn walk_in_foreach(&self, foreach: &'ast Foreach<'arena>, out: &mut Finder) {
        out.note(|order| order.loops.push(range(foreach.span())));
    }
    fn walk_in_closure(&self, closure: &'ast Closure<'arena>, out: &mut Finder) {
        out.note(|order| order.closures.push(range(closure.span())));
    }
    fn walk_in_arrow_function(&self, arrow: &'ast ArrowFunction<'arena>, out: &mut Finder) {
        out.note(|order| order.closures.push(range(arrow.span())));
    }
    fn walk_in_assignment(&self, assignment: &'ast Assignment<'arena>, out: &mut Finder) {
        if !matches!(assignment.operator, AssignmentOperator::Assign(_)) {
            return;
        }
        if let Some((named, offsets)) = static_property_target(assignment.lhs)
            && offsets > 0
        {
            out.note(|order| order.element_writes.push((named, offsets)));
        }
    }
    fn walk_in_statement_expression(
        &self,
        statement: &'ast ExpressionStatement<'arena>,
        out: &mut Finder,
    ) {
        let stepped = match statement.expression {
            Expression::UnaryPostfix(unary) => unary.operand,
            Expression::UnaryPrefix(unary) if unary.operator.is_increment_or_decrement() => {
                unary.operand
            }
            _ => return,
        };
        if let Some((named, 0)) = static_property_target(stepped) {
            out.note(|order| {
                order.updates.push(Update {
                    named,
                    statement: range(statement.span()),
                    kind: UpdateKind::Step,
                });
            });
        }
    }
    fn walk_in_unset(&self, unset: &'ast Unset<'arena>, out: &mut Finder) {
        for value in unset.values.iter() {
            if let Some((named, offsets)) = static_property_target(value)
                && offsets > 0
            {
                out.note(|order| {
                    order.element_writes.push((named, offsets));
                    order.updates.push(Update {
                        named,
                        statement: range(unset.span()),
                        kind: UpdateKind::Unset,
                    });
                });
            }
        }
    }
    fn walk_in_static_property_access(
        &self,
        access: &'ast StaticPropertyAccess<'arena>,
        out: &mut Finder,
    ) {
        if !matches!(access.property, Variable::Direct(_)) {
            out.note(|order| order.opaque = true);
        }
    }
    fn walk_in_goto(&self, _: &'ast Goto<'arena>, out: &mut Finder) {
        out.note(|order| order.opaque = true);
    }
    fn walk_in_construct(&self, construct: &'ast Construct<'arena>, out: &mut Finder) {
        if matches!(
            construct,
            Construct::Eval(_)
                | Construct::Include(_)
                | Construct::IncludeOnce(_)
                | Construct::Require(_)
                | Construct::RequireOnce(_)
        ) {
            out.note(|order| order.opaque = true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `self::$p`, held as `key`, may be read after the `call()` in
    /// a method with the body `body`, by a walk that answers for `cursor`.
    fn read_at(body: &str, key: &str, ignores: Option<UpdateKind>, cursor: u32) -> bool {
        let php = format!(
            "<?php\nclass A {{\n    function before() {{ self::$p; }}\n    function m() {{ {body} }}\n    function after() {{ self::$p; }}\n}}\n"
        );
        let start = php.find("call(").expect("a call") as u32;
        let end = start + php[start as usize..].find(')').expect("its end") as u32 + 1;
        let order = order_of_body_at(&php, start).expect("a body");
        let path = Path {
            name: "p",
            offsets: offsets_of_key(key, "p"),
            ignores,
            cursor,
        };
        order.may_read_after(&php, (start, end), &path)
    }

    fn read(body: &str) -> bool {
        read_at(body, "self::$p", None, u32::MAX)
    }

    #[test]
    fn code_that_runs_after_the_call_reads() {
        for body in [
            "call(); echo self::$p;",
            "call(); echo static :: $p;",
            "call(); echo self::/* the */$p;",
            "call(); echo self:: // the\n $p;",
            "call(); echo \"{$this::$p}\";",
            "call(); self::$p->",
            "self::$p ?? call();",
            "self::$p .= call();",
            "while ($a) { echo self::$p; call(); }",
            "while ($a) { foreach ($b as $c) { call(); } echo self::$p; }",
            "do { self::$p ? 1 : 2; } while (call());",
            "while ($a) { call(self::$p); }",
            "try { return call(); } finally { echo self::$p; }",
            "try { return call(); } catch (E) { echo self::$p; }",
            "if ($a) { call(); } echo self::$p;",
            "$f = fn() => self::$p; call(); $f();",
            "$f = function () { return self::$p; }; return call() . $f();",
            "$f = function () { return call(); }; $f(); echo self::$p;",
            "a: echo self::$p; call(); goto a;",
            "call(); include 'a.php';",
            "call(); echo self::$$n;",
        ] {
            assert!(read(body), "{body}");
        }
    }

    #[test]
    fn code_that_cannot_run_after_the_call_does_not_read() {
        for body in [
            "echo self::$p; call();",
            "echo self::$p; call(); echo $p, self::$pp;",
            "if (self::$p) { return call(); } echo self::$p;",
            "while ($a) { if (self::$p) { return call(); } }",
            "return call(self::$p);",
            "call(self::$p);",
            "echo self::$p; return array_map(fn($a) => call(), $b);",
            "echo self::$p; $f = function () { return call(); }; $f();",
        ] {
            assert!(!read(body), "{body}");
        }
    }

    #[test]
    fn writing_an_element_reads_only_what_it_is_an_element_of() {
        let element = |body| read_at(body, "self::$p[$k]", None, u32::MAX);
        assert!(!element("$a = call(); return self::$p[$k] = $a;"));
        assert!(!element("self::$p[$k] = call();"));
        assert!(!element("call(); unset(self::$p[$k]);"));
        assert!(element("call(); self::$p[$k][] = 1;"));
        assert!(element("call(); self::$p[$k] ??= 1;"));
        assert!(element("call(); self::$p[self::$p[$k]] = 1;"));
        assert!(element("call(); self::$p[$k] = 1; echo self::$p[$k];"));
        assert!(read("call(); self::$p[$k] = 1;"));
    }

    /// The value left by an update nobody uses is not read, except by who
    /// asks for the type of the property right there.
    #[test]
    fn an_update_reads_only_for_a_walk_to_it() {
        let step = "self::$p++; try { call(); } finally { self::$p--; }";
        let unset = "call(); unset(self::$p[$k]);";
        for (body, kind, other) in [
            (step, UpdateKind::Step, UpdateKind::Unset),
            (unset, UpdateKind::Unset, UpdateKind::Step),
        ] {
            let at = |ignores, cursor| read_at(body, "self::$p", ignores, cursor);
            assert!(!at(Some(kind), u32::MAX), "{body}");
            assert!(at(Some(other), u32::MAX), "{body}");
            assert!(at(None, u32::MAX), "{body}");
            let prefix =
                "<?php\nclass A {\n    function before() { self::$p; }\n    function m() { ";
            let update = prefix.len() + body.rfind("self::$p").expect("an update");
            assert!(at(Some(kind), update as u32 + 7), "{body}");
        }
        assert!(read_at(
            "call(); $a = self::$p++;",
            "self::$p",
            Some(UpdateKind::Step),
            u32::MAX
        ));
    }

    #[test]
    fn offsets_are_counted_up_to_the_first_other_access() {
        for (key, offsets) in [
            ("self::$p", 0),
            ("self::$p->a[0]", 0),
            ("A::$p[$a[0]][$this->b()]", 2),
            ("self::$p[\"a]\"]->b[0]", 1),
        ] {
            assert_eq!(offsets_of_key(key, "p"), offsets, "{key}");
        }
    }
}

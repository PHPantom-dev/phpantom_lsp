use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::sequence::TokenSeparatedSequence;

use super::*;
use crate::type_engine::subject_expr::{BracketSegment, SubjectExpr, anonymous_class_text};

// ─── Expression to subject text ─────────────────────────────────────────────

/// Convert an AST expression to the subject text string that
/// `resolve_target_classes` expects.
///
/// This is a thin renderer over [`expr_to_subject_expr`]: the AST is first
/// lowered into a structured [`SubjectExpr`], which is then serialised by
/// [`SubjectExpr::to_subject_text`].  Keeping a single serialiser (the one on
/// `SubjectExpr`) prevents this AST path and the string-parse path
/// (`SubjectExpr::parse`) from drifting apart.  Expressions with no subject
/// representation (dynamic member names on nested chains, unsupported forms)
/// lower to `None` and render as the empty string.
pub(crate) fn expr_to_subject_text(expr: &Expression<'_>) -> String {
    expr_to_subject_expr(expr)
        .map(|se| se.to_subject_text())
        .unwrap_or_default()
}

/// The [`SubjectText`] of a member access whose subject is `expr`.
pub(super) fn subject_text_of(expr: &Expression<'_>, content: &str) -> SubjectText {
    let span = expr.span();
    SubjectText::new(
        expr_to_subject_text(expr),
        span.start.offset,
        span.end.offset,
        content,
    )
}

/// The receiver texts of the method chains extracted so far.
///
/// Each link of a chain has the chain written up to that link as its
/// subject, so rendering every link on its own costs the square of the
/// chain's length, in time and, once the texts are stored, in memory too.
/// Generated code (database dumps written as one `insert()` chain with a
/// `values([...])` link per row) runs to thousands of links.  Instead the
/// chain is rendered once, from its outermost link, and each link's
/// subject is a prefix of that one text.
#[derive(Default)]
pub(crate) struct SpineTexts {
    spines: Vec<RenderedSpine>,
    /// What each rendered expression spells, keyed by its span.  Every
    /// link of a chain starts where its base does, so the end offset is
    /// what tells them apart.
    links: std::collections::HashMap<(u32, u32), SpineLinkText>,
    /// Where each member link seen so far starts, keyed by the address of
    /// its node.  A link starts where its chain's base does, and mago
    /// finds that by recursing once per link below it, which overflows the
    /// stack on a generated fluent chain and costs the square of its length
    /// when asked of every link.
    starts: std::collections::HashMap<usize, u32>,
}

struct RenderedSpine {
    text: String,
    /// The text, once a span needed it shared.  Most chains are written
    /// the way they render, so their spans slice the source instead.
    shared: Option<Arc<Box<str>>>,
    /// Where the text was copied into the file's call-site arena, once a
    /// call site needed it.
    call_text_start: Option<u32>,
}

#[derive(Clone, Copy)]
struct SpineLinkText {
    /// The spine whose text this expression's is a prefix of, or `None`
    /// when the expression has no representation.
    spine: Option<u32>,
    /// The length of the prefix of the spine's text this expression spells.
    len: u32,
    /// Whether that prefix is exactly the source text of the expression.
    raw: bool,
}

/// What the call expression of an instance method call is, for
/// [`CallSites`](crate::symbol_map::CallSites).
pub(super) enum CallText {
    Owned(String),
    /// The first `len` bytes of the text at `start` in the call-site arena.
    Arena {
        start: u32,
        len: u32,
    },
}

impl SpineTexts {
    /// Render the chain `expr` heads, unless it was rendered as part of a
    /// longer one already.  Expressions that are not a property or method
    /// link have nothing to share and are left alone.
    pub(super) fn prime(&mut self, expr: &Expression<'_>, content: &str) {
        // A link straight on its base has no link before it to share with.
        if !spine_receiver(expr).is_some_and(|receiver| spine_receiver(receiver).is_some()) {
            return;
        }
        let start = self.start_of(expr);
        if self.links.contains_key(&(start, end_of(expr))) {
            return;
        }
        let spine = self.spines.len() as u32;
        let links = &mut self.links;
        let text = render_spine(expr, start, content, |key, rendered| {
            let (len, raw) = rendered.unwrap_or_default();
            let spine = rendered.map(|_| spine);
            links.insert(key, SpineLinkText { spine, len, raw });
        });
        if let Some(text) = text {
            self.spines.push(RenderedSpine {
                text,
                shared: None,
                call_text_start: None,
            });
        }
    }

    fn link(&mut self, expr: &Expression<'_>, content: &str) -> Option<SpineLinkText> {
        self.prime(expr, content);
        let key = self.span_key(expr);
        self.links.get(&key).copied()
    }

    fn text(&self, link: SpineLinkText) -> &str {
        link.spine.map_or("", |spine| {
            &self.spines[spine as usize].text[..link.len as usize]
        })
    }

    /// The [`SubjectText`] of a member access whose subject is `expr`.
    pub(crate) fn subject_text_of(&mut self, expr: &Expression<'_>, content: &str) -> SubjectText {
        let Some(link) = self.link(expr, content) else {
            return subject_text_of(expr, content);
        };
        match link.spine {
            Some(_) if link.raw => {
                let (start, end) = self.span_key(expr);
                SubjectText::Range { start, end }
            }
            Some(spine) => {
                let spine = &mut self.spines[spine as usize];
                let text = spine
                    .shared
                    .get_or_insert_with(|| Arc::new(spine.text.as_str().into()));
                SubjectText::prefix(Arc::clone(text), link.len)
            }
            None => SubjectText::owned(String::new()),
        }
    }

    /// The call expression of `object->member(…)`, a call ending at
    /// `call_end`.  When the call is a link of a rendered chain, it points
    /// into the copy of the chain's text in `call_sites`, so that the links
    /// of a chain do not each copy everything before them there.
    pub(super) fn method_call_text(
        &mut self,
        object: &Expression<'_>,
        call_end: u32,
        member: &str,
        content: &str,
        call_sites: &mut CallSites,
    ) -> CallText {
        let Some(object_link) = self.link(object, content) else {
            return CallText::Owned(format!("{}->{}", expr_to_subject_text(object), member));
        };
        let start = self.start_of(object);
        let call_link = self.links.get(&(start, call_end)).copied();
        match (object_link.spine, call_link.and_then(|link| link.spine)) {
            (Some(spine), Some(call_spine)) if spine == call_spine => {
                let spine = &mut self.spines[spine as usize];
                let start = *spine
                    .call_text_start
                    .get_or_insert_with(|| call_sites.push_text(&spine.text));
                CallText::Arena {
                    start,
                    len: object_link.len + 2 + member.len() as u32,
                }
            }
            _ => CallText::Owned(format!("{}->{}", self.text(object_link), member)),
        }
    }

    /// Where `expr` starts in the source.  For a member link this is where
    /// its chain's base starts, found by one loop down the chain the first
    /// time any link of it is asked about.
    pub(super) fn start_of(&mut self, expr: &Expression<'_>) -> u32 {
        if spine_receiver(expr).is_none() {
            return expr.span().start.offset;
        }
        if let Some(&start) = self.starts.get(&node_key(expr)) {
            return start;
        }
        let mut unknown = Vec::new();
        let mut current = expr;
        let start = loop {
            let Some(receiver) = spine_receiver(current) else {
                break current.span().start.offset;
            };
            if let Some(&start) = self.starts.get(&node_key(current)) {
                break start;
            }
            unknown.push(node_key(current));
            current = receiver;
        };
        self.starts
            .extend(unknown.into_iter().map(|key| (key, start)));
        start
    }

    fn span_key(&mut self, expr: &Expression<'_>) -> (u32, u32) {
        (self.start_of(expr), end_of(expr))
    }
}

fn node_key(expr: &Expression<'_>) -> usize {
    std::ptr::from_ref(expr).addr()
}

/// Where `expr` ends in the source.  A member link ends with its own last
/// token, so this does not recurse down the chain the way `span()` does.
pub(super) fn end_of(expr: &Expression<'_>) -> u32 {
    match expr {
        Expression::Call(Call::Method(mc)) => mc.argument_list.right_parenthesis.end.offset,
        Expression::Call(Call::NullSafeMethod(mc)) => mc.argument_list.right_parenthesis.end.offset,
        Expression::Access(Access::Property(pa)) => pa.property.span().end.offset,
        Expression::Access(Access::NullSafeProperty(pa)) => pa.property.span().end.offset,
        _ => expr.span().end.offset,
    }
}

/// The receiver of a property or method link, or `None` when `expr` is
/// not one.
pub(super) fn spine_receiver<'a>(expr: &'a Expression<'a>) -> Option<&'a Expression<'a>> {
    match expr {
        Expression::Access(Access::Property(pa)) => Some(pa.object),
        Expression::Access(Access::NullSafeProperty(pa)) => Some(pa.object),
        Expression::Call(Call::Method(mc)) => Some(mc.object),
        Expression::Call(Call::NullSafeMethod(mc)) => Some(mc.object),
        _ => None,
    }
}

/// Render the receiver spine `expr` heads in one pass, calling `mark` for
/// the base and for each link after it with its span and, when it has a
/// representation, the length of the text up to it and whether that text
/// is the expression's source verbatim.
///
/// Returns the text of the longest prefix of the spine that has a
/// representation, which renders each link the way [`expr_to_subject_text`]
/// does.  Once a link has none, no link after it has one either.
fn render_spine(
    expr: &Expression<'_>,
    start: u32,
    content: &str,
    mut mark: impl FnMut((u32, u32), Option<(u32, bool)>),
) -> Option<String> {
    let mut links: Vec<(SpineLink<'_>, u32)> = Vec::new();
    let mut current = expr;
    loop {
        let end = end_of(current);
        match current {
            Expression::Access(Access::Property(pa)) => {
                links.push((SpineLink::Property(&pa.property), end));
                current = pa.object;
            }
            Expression::Access(Access::NullSafeProperty(pa)) => {
                links.push((SpineLink::Property(&pa.property), end));
                current = pa.object;
            }
            Expression::Call(Call::Method(mc)) => {
                links.push((
                    SpineLink::Method(&mc.method, &mc.argument_list.arguments),
                    end,
                ));
                current = mc.object;
            }
            Expression::Call(Call::NullSafeMethod(mc)) => {
                links.push((
                    SpineLink::Method(&mc.method, &mc.argument_list.arguments),
                    end,
                ));
                current = mc.object;
            }
            _ => break,
        }
    }

    let mut end = end_of(current);
    let mut rendered = lower_spine_base(current).map(|base| {
        let text = base.to_subject_text();
        let raw = content.get(start as usize..end as usize) == Some(text.as_str());
        (text, raw)
    });
    mark(
        (start, end),
        rendered
            .as_ref()
            .map(|(text, raw)| (text.len() as u32, *raw)),
    );
    let mut complete = rendered.is_some();
    for (link, link_end) in links.iter().rev() {
        if let Some((text, raw)) = rendered.as_mut().filter(|_| complete) {
            let before = text.len();
            // What `SubjectExpr::to_subject_text` writes for a
            // `PropertyChain`, and for a `CallExpr` calling a `MethodCall`.
            match link {
                SpineLink::Property(property) => match selector_member_name(property) {
                    Some(name) => {
                        text.push_str("->");
                        text.push_str(&name);
                    }
                    None => complete = false,
                },
                SpineLink::Method(method, args) => {
                    text.push_str("->");
                    match selector_member_name(method) {
                        Some(name) => {
                            text.push_str(&name);
                            text.push('(');
                            text.push_str(&format_all_call_args(args));
                            text.push(')');
                        }
                        None => text.push_str("?()"),
                    }
                }
            }
            if complete {
                *raw =
                    *raw && content.get(end as usize..*link_end as usize) == Some(&text[before..]);
            }
        }
        end = *link_end;
        mark(
            (start, end),
            rendered
                .as_ref()
                .filter(|_| complete)
                .map(|(text, raw)| (text.len() as u32, *raw)),
        );
    }
    debug_assert!(
        !complete
            || rendered.as_ref().map(|(text, _)| text.as_str())
                == Some(expr_to_subject_text(expr).as_str())
    );
    rendered.map(|(text, _)| text)
}

/// Render the callee of a function-call expression (`callee(…)`) as the
/// call expression [`CallSite::call_expression`] stores.
///
/// That format reads `base->name` and `Class::name` as method calls, but a
/// function call's callee is a *value* being invoked: `($this->onClose)()`
/// calls the closure the property holds, not a method named `onClose`.  A
/// callee that reads a member therefore keeps its parentheses, which is how
/// the callable resolver tells an invoked value apart from a method name.
/// So does a freshly built instance: `(new Action())()` invokes the object,
/// where its lowered text alone (`Action`) would read as a function name.
///
/// A callable string keeps its quotes, and a first-class callable invoked
/// on the spot (`(fill(...))($out)`) is a call of what it wraps.
pub(super) fn invoked_callee_text(callee: &Expression<'_>) -> String {
    if is_closure_literal(callee) {
        return String::new();
    }
    match crate::parser::unwrap_parens(callee) {
        Expression::Literal(Literal::String(literal)) => {
            return bytes_to_str(literal.raw).to_string();
        }
        Expression::PartialApplication(pa) if pa.is_first_class_callable() => {
            return match pa {
                PartialApplication::Function(fpa) => invoked_callee_text(fpa.function),
                _ => wrapped_callee(pa)
                    .map(|callee| callee.to_subject_text())
                    .unwrap_or_default(),
            };
        }
        _ => {}
    }
    if matches!(
        crate::parser::unwrap_parens(callee),
        Expression::Instantiation(_)
    ) {
        return expr_to_subject_expr(callee)
            .map(|value| format!("({})", value.to_subject_text()))
            .unwrap_or_default();
    }
    match expr_to_subject_expr(callee) {
        Some(value @ (SubjectExpr::PropertyChain { .. } | SubjectExpr::StaticAccess { .. })) => {
            format!("({})", value.to_subject_text())
        }
        Some(other) => other.to_subject_text(),
        None => String::new(),
    }
}

/// Whether `expr` is a closure or arrow-function literal, possibly in
/// parentheses.  Invoking one immediately yields what its body returns,
/// not a `Closure`, so a call on it has no name-based subject.
pub(super) fn is_closure_literal(expr: &Expression<'_>) -> bool {
    matches!(
        crate::parser::unwrap_parens(expr),
        Expression::Closure(_) | Expression::ArrowFunction(_)
    )
}

/// One link of a receiver spine: `->property` or `->method(args)`.
enum SpineLink<'a> {
    Property(&'a ClassLikeMemberSelector<'a>),
    Method(
        &'a ClassLikeMemberSelector<'a>,
        &'a TokenSeparatedSequence<'a, Argument<'a>>,
    ),
}

/// Lower an AST expression into a structured [`SubjectExpr`].
///
/// Returns `None` when the expression has no subject-text representation
/// (e.g. it is a form the type engine cannot resolve).  Call arguments are
/// serialised eagerly via [`format_all_call_args`] and stored as the raw
/// `args_text` of the resulting [`SubjectExpr::CallExpr`].
///
/// A receiver spine (`$base->a()->b->c()`) is a chain, not a tree: every
/// link's child is the link before it.  Lowering it from the outermost link
/// inward would cost a stack frame per link, and generated fluent code runs
/// long enough to exhaust any stack, so the spine is peeled into a `Vec`
/// and rebuilt outward from its base instead.
///
/// Note on null-safe access: `SubjectExpr` does not distinguish `?->` from
/// `->` (`SubjectExpr::parse` strips the `?` and the resolver normalises the
/// two), so null-safe property and method access lower to the same
/// `PropertyChain` / `MethodCall` shapes as their plain counterparts.
pub(super) fn expr_to_subject_expr<'a>(expr: &'a Expression<'a>) -> Option<SubjectExpr> {
    let mut links: Vec<SpineLink<'a>> = Vec::new();
    let mut current = expr;
    loop {
        match current {
            Expression::Access(Access::Property(pa)) => {
                links.push(SpineLink::Property(&pa.property));
                current = pa.object;
            }
            Expression::Access(Access::NullSafeProperty(pa)) => {
                links.push(SpineLink::Property(&pa.property));
                current = pa.object;
            }
            Expression::Call(Call::Method(mc)) => {
                links.push(SpineLink::Method(&mc.method, &mc.argument_list.arguments));
                current = mc.object;
            }
            Expression::Call(Call::NullSafeMethod(mc)) => {
                links.push(SpineLink::Method(&mc.method, &mc.argument_list.arguments));
                current = mc.object;
            }
            _ => break,
        }
    }

    let mut lowered = lower_spine_base(current)?;
    for link in links.iter().rev() {
        lowered = match link {
            SpineLink::Property(property) => lower_property(lowered, property)?,
            SpineLink::Method(method, args) => lower_method_call(lowered, method, args),
        };
    }
    Some(lowered)
}

/// Lower the base of a receiver spine: everything except the property and
/// method links [`expr_to_subject_expr`] peels off itself.
fn lower_spine_base<'a>(expr: &'a Expression<'a>) -> Option<SubjectExpr> {
    match expr {
        Expression::Variable(Variable::Direct(dv)) => {
            Some(SubjectExpr::Variable(bytes_to_str(dv.name).to_string()))
        }
        Expression::Self_(_) => Some(SubjectExpr::SelfKw),
        Expression::Static(_) => Some(SubjectExpr::StaticKw),
        Expression::Parent(_) => Some(SubjectExpr::Parent),
        Expression::Identifier(ident) => Some(SubjectExpr::ClassName(
            bytes_to_str(ident.value()).to_string(),
        )),

        Expression::Access(Access::StaticProperty(spa)) => {
            let class = expr_to_subject_expr(spa.class)?;
            if let Variable::Direct(dv) = &spa.property {
                Some(SubjectExpr::StaticAccess {
                    class: class.to_subject_text(),
                    member: bytes_to_str(dv.name).to_string(),
                })
            } else {
                Some(class)
            }
        }
        Expression::Access(Access::ClassConstant(cca)) => {
            let class = expr_to_subject_expr(cca.class)?;
            match &cca.constant {
                ClassLikeConstantSelector::Identifier(ident) => Some(SubjectExpr::StaticAccess {
                    class: class.to_subject_text(),
                    member: bytes_to_str(ident.value).to_string(),
                }),
                _ => Some(class),
            }
        }

        Expression::Call(Call::StaticMethod(sc)) => {
            let class = expr_to_subject_expr(sc.class)?;
            let (method, args_text) = match selector_member_name(&sc.method) {
                Some(name) => (name, format_all_call_args(&sc.argument_list.arguments)),
                None => ("?".to_string(), String::new()),
            };
            Some(SubjectExpr::CallExpr {
                callee: std::rc::Rc::new(SubjectExpr::StaticMethodCall {
                    class: class.to_subject_text(),
                    method,
                }),
                args_text,
            })
        }
        Expression::Call(Call::Function(fc)) => {
            // Invoking a partial application on the spot is the call it
            // wraps: `$r->find(...)($id)` is `$r->find($id)`, and
            // `$r->find(?, 1)($id)` is `$r->find($id, 1)`.
            if let Expression::PartialApplication(pa) = crate::parser::unwrap_parens(fc.function) {
                let args_text = if pa.is_first_class_callable() {
                    format_all_call_args(&fc.argument_list.arguments)
                } else {
                    let bound = crate::call_args::bind_partial_arguments(
                        pa.get_argument_list(),
                        &fc.argument_list,
                    );
                    format_all_call_args(&TokenSeparatedSequence {
                        nodes: &bound,
                        tokens: &[],
                    })
                };
                return lower_invoked_callable(pa, args_text);
            }
            let args_text = format_all_call_args(&fc.argument_list.arguments);
            // A closure literal is kept as written, so invoking it reads
            // the signature and body it was written with.
            if is_closure_literal(fc.function) {
                return Some(SubjectExpr::CallExpr {
                    callee: std::rc::Rc::new(SubjectExpr::Closure(format_arg_expr(
                        crate::parser::unwrap_parens(fc.function),
                    ))),
                    args_text,
                });
            }
            if let Expression::Literal(Literal::String(name)) =
                crate::parser::unwrap_parens(fc.function)
            {
                return Some(SubjectExpr::CallExpr {
                    callee: std::rc::Rc::new(SubjectExpr::parse_string_callee(bytes_to_str(
                        name.raw,
                    ))?),
                    args_text,
                });
            }
            let mut callee = expr_to_subject_expr(fc.function)?;
            // `(new Action())($x)` invokes the object, where a call whose
            // callee is the bare `new` is the constructor call.
            if matches!(callee, SubjectExpr::NewExpr { .. }) {
                callee = SubjectExpr::CallExpr {
                    callee: std::rc::Rc::new(callee),
                    args_text: String::new(),
                };
            }
            // `SubjectExpr::to_subject_text` wraps callees that are not
            // callable-by-name (property chains, array access, nested calls)
            // in parentheses, so `($this->formatter)()` round-trips through
            // `SubjectExpr::parse` as an invoke rather than a method call.
            Some(SubjectExpr::CallExpr {
                callee: std::rc::Rc::new(callee),
                args_text,
            })
        }

        // A bare name read as a value is a global constant.  `true`,
        // `false` and `null` are literals some parsers read as one.
        Expression::ConstantAccess(access) => {
            let name = bytes_to_str(access.name.value());
            (!["true", "false", "null"]
                .iter()
                .any(|literal| crate::util::strip_fqn_prefix(name).eq_ignore_ascii_case(literal)))
            .then(|| SubjectExpr::ClassName(name.to_string()))
        }

        // `new Foo(...)` as a subject keeps the `new`: without it,
        // `(new Foo)->bar` would read as a member of the constant `Foo`, and
        // `(new $class)->bar` as one of whatever the variable itself holds.
        // It keeps the constructor arguments too, which bind the class's
        // templates.
        Expression::Instantiation(inst) => {
            let class = crate::parser::unwrap_parens(inst.class);
            if matches!(
                class,
                Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_)
            ) {
                return expr_to_subject_expr(class);
            }
            let built = SubjectExpr::NewExpr {
                class_name: built_class_text(class)?,
            };
            let args_text = constructor_args_text(inst);
            Some(if args_text.is_empty() {
                built
            } else {
                SubjectExpr::CallExpr {
                    callee: std::rc::Rc::new(built),
                    args_text,
                }
            })
        }

        Expression::Parenthesized(paren) => expr_to_subject_expr(paren.expression),

        // A closure literal used as a subject (`(fn() => …)->call($o)`) is
        // a `Closure` instance.
        Expression::Closure(_) | Expression::ArrowFunction(_) => {
            Some(SubjectExpr::ClassName("\\Closure".to_string()))
        }

        // An assignment used as a value (`($x = $map[$key])->m()`,
        // `($c ??= $map[$key])->m()`) evaluates to whatever its target
        // holds once it has run, so it lowers to the target.  That is the
        // same subject the equivalent two-statement form produces, which
        // is what keeps the two spellings resolving alike.  A target with
        // no subject representation (list destructuring, a dynamic
        // property) falls back to the assigned value.
        Expression::Assignment(assign) => match expr_to_subject_expr(assign.lhs) {
            Some(se) if !se.to_subject_text().is_empty() => Some(se),
            _ => expr_to_subject_expr(assign.rhs),
        },

        // `clone $expr` preserves the type of the operand.
        Expression::Clone(clone) => expr_to_subject_expr(clone.object),

        // Array literals: `[Foo::class, 'bar']` → `[Foo::class, 'bar']`.
        // Elements are formatted the way call arguments are, so literals
        // survive (an array callable names its method by one), and an
        // element that cannot be represented is elided as `...` so that
        // callers (especially conditional return-type resolution) can see
        // that an argument was provided and is not null.
        Expression::Array(Array { elements, .. })
        | Expression::LegacyArray(LegacyArray { elements, .. }) => {
            let parts = elements
                .iter()
                .map(|element| match element {
                    ArrayElement::KeyValue(kv) => {
                        let val = format_arg_expr(kv.value);
                        let key = format_arg_expr(kv.key);
                        if val == "..." || key == "..." {
                            val
                        } else {
                            format!("{} => {}", key, val)
                        }
                    }
                    ArrayElement::Value(v) => format_arg_expr(v.value),
                    ArrayElement::Variadic(v) => {
                        let val = format_arg_expr(v.value);
                        if val == "..." {
                            val
                        } else {
                            format!("...{}", val)
                        }
                    }
                    ArrayElement::Missing(_) => "...".to_string(),
                })
                .collect();
            Some(SubjectExpr::InlineArray {
                elements: parts,
                index_segments: Vec::new(),
            })
        }

        // `@$x` and `&$x` are the operand, and `$n++` is what it held.
        Expression::UnaryPrefix(UnaryPrefix {
            operator: UnaryPrefixOperator::ErrorControl(_) | UnaryPrefixOperator::Reference(_),
            operand,
        })
        | Expression::UnaryPostfix(UnaryPostfix { operand, .. }) => expr_to_subject_expr(operand),

        // Any other operator makes a value of its own, or hands on that of
        // an operand (`??`, a ternary, a `match`).  Like the object of an
        // anonymous class, it is typed from the text a call argument
        // carries it as.
        Expression::Binary(_)
        | Expression::UnaryPrefix(_)
        | Expression::Conditional(_)
        | Expression::Match(_)
        | Expression::AnonymousClass(_) => {
            let text = format_arg_expr(expr);
            (text != ELIDED).then_some(SubjectExpr::Operator(text))
        }

        Expression::ArrayAccess(access) => {
            let base = expr_to_subject_expr(access.array)?;
            if base.to_subject_text().is_empty() {
                return None;
            }
            // Preserve string keys for array-shape resolution, integer
            // indices for positional narrowing, and an index computed from
            // a variable so `$types[$i]` and `$types[$count - 2]` are each
            // one subject a guard can narrow; collapse everything else to
            // generic element access (`[]`), matching the convention used
            // by `extract_arrow_subject`.
            let segment = match access.index {
                Expression::Literal(Literal::String(s)) => {
                    // `s.raw` includes surrounding quotes (e.g. `'key'`).
                    let raw_str = bytes_to_str(s.raw);
                    let inner = crate::text_scan::unquote_php_string(raw_str).unwrap_or(raw_str);
                    BracketSegment::StringKey(inner.to_string())
                }
                Expression::Literal(Literal::Integer(i)) => {
                    let n = i
                        .value
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| bytes_to_str(i.raw).to_string());
                    BracketSegment::IntKey(n)
                }
                other => crate::type_engine::type_ops::condition_facts::array_index_key(other)
                    .filter(|index| index.contains('$'))
                    .map_or(BracketSegment::ElementAccess, BracketSegment::ComputedIndex),
            };
            Some(SubjectExpr::ArrayAccess {
                base: std::rc::Rc::new(base),
                segments: vec![segment],
            })
        }

        _ => None,
    }
}

/// The call a partial application `pa` makes when it is invoked, given the
/// arguments the wrapped call receives as `args_text`.
fn lower_invoked_callable(pa: &PartialApplication<'_>, args_text: String) -> Option<SubjectExpr> {
    Some(SubjectExpr::CallExpr {
        callee: std::rc::Rc::new(wrapped_callee(pa)?),
        args_text,
    })
}

/// The function or method a partial application `pa` wraps, as the callee
/// of a call.
fn wrapped_callee(pa: &PartialApplication<'_>) -> Option<SubjectExpr> {
    Some(match pa {
        PartialApplication::Function(fpa) => expr_to_subject_expr(fpa.function)?,
        PartialApplication::Method(mpa) => SubjectExpr::MethodCall {
            base: std::rc::Rc::new(expr_to_subject_expr(mpa.object)?),
            method: selector_member_name(&mpa.method)?,
        },
        PartialApplication::StaticMethod(spa) => SubjectExpr::StaticMethodCall {
            class: expr_to_subject_expr(spa.class)?.to_subject_text(),
            method: selector_member_name(&spa.method)?,
        },
    })
}

/// The member name a selector is lowered to: the identifier it spells,
/// the name a braced string literal spells (`$obj->{'name'}`), or the
/// `$variable` a dynamic name reads (`$obj->$name`, `$obj->{$name}`),
/// which the resolver expands to the literals the variable holds.  Any
/// other expression has no representation.
fn selector_member_name(selector: &ClassLikeMemberSelector<'_>) -> Option<String> {
    let variable = match selector {
        ClassLikeMemberSelector::Identifier(ident) => {
            return Some(bytes_to_str(ident.value).to_string());
        }
        ClassLikeMemberSelector::Variable(variable) => variable,
        ClassLikeMemberSelector::Expression(braced) => {
            match crate::parser::unwrap_parens(braced.expression) {
                Expression::Variable(variable) => variable,
                // Only a name that reads back as one: the subject text
                // has no quoting to keep `->` or `(` inside a name.
                Expression::Literal(Literal::String(literal)) => {
                    return literal
                        .value
                        .filter(|value| {
                            !value.is_empty()
                                && value
                                    .iter()
                                    .all(|&b| b == b'_' || b.is_ascii_alphanumeric())
                        })
                        .map(|value| bytes_to_str(value).to_string());
                }
                _ => return None,
            }
        }
        ClassLikeMemberSelector::Missing(_) => return None,
    };
    match variable {
        Variable::Direct(dv) => Some(bytes_to_str(dv.name).to_string()),
        _ => None,
    }
}

/// Add a property access (`base->property` or `base?->property`) to an
/// already-lowered base.  A property name with no representation has no
/// subject either: the value is whichever property the name picks, not
/// the base object.
fn lower_property(
    base: SubjectExpr,
    property: &ClassLikeMemberSelector<'_>,
) -> Option<SubjectExpr> {
    Some(SubjectExpr::PropertyChain {
        base: std::rc::Rc::new(base),
        property: selector_member_name(property)?,
    })
}

/// Add an instance method call (`base->method(args)` or the null-safe form)
/// to an already-lowered base.  A method name with no representation
/// lowers to a `?` method with no arguments, since the type engine cannot
/// resolve it either way.
fn lower_method_call(
    base: SubjectExpr,
    method: &ClassLikeMemberSelector<'_>,
    args: &TokenSeparatedSequence<'_, Argument<'_>>,
) -> SubjectExpr {
    let (method, args_text) = match selector_member_name(method) {
        Some(name) => (name, format_all_call_args(args)),
        None => ("?".to_string(), String::new()),
    };
    SubjectExpr::CallExpr {
        callee: std::rc::Rc::new(SubjectExpr::MethodCall {
            base: std::rc::Rc::new(base),
            method,
        }),
        args_text,
    }
}

/// Format all arguments of a call expression as a comma-separated string.
///
/// Each argument is serialized to a text representation that preserves
/// enough information for downstream consumers:
/// - Conditional return-type resolution needs the first argument value
///   (`Foo::class`, string literals, `null`, etc.)
/// - Template parameter inference needs closure/arrow-function signatures
///   (parameter types and return type) and constructor calls (`new Foo()`)
///
/// When an argument cannot be represented, it is emitted as `...`, wherever
/// it sits: the call did pass it, so its parameter must not read as left out
/// and take its default.
pub(super) fn format_all_call_args(args: &TokenSeparatedSequence<'_, Argument<'_>>) -> String {
    let mut parts = Vec::new();
    for arg in args.iter() {
        let text = match arg {
            Argument::Positional(pos) if pos.ellipsis.is_some() => {
                match format_arg_expr(pos.value).as_str() {
                    // An array of unknown contents, which the placeholder
                    // for a single argument would not say.
                    "..." => "...[...]".to_string(),
                    array => format!("...{array}"),
                }
            }
            Argument::Positional(pos) => format_arg_expr(pos.value),
            Argument::Named(named) => format!(
                "{}: {}",
                bytes_to_str(named.name.value),
                format_arg_expr(named.value)
            ),
        };
        parts.push(text);
    }
    parts.join(", ")
}

/// Longest closure body kept verbatim in an argument's subject text.
///
/// A callback binds a `callable(): T` template through its body, so the
/// body has to survive into the text.  Real callbacks are short (`fn ($p) => $p->slug`); this
/// bound keeps a pathological one from bloating the symbol map, at the
/// cost of losing the binding for that call.
const MAX_INLINE_CLOSURE_BODY: usize = 160;

/// Longest operator expression kept verbatim in an argument's subject text.
/// Past it only what the operator alone says of the result is kept.
const MAX_OPERATOR_TEXT: usize = 160;

/// Longest `match` kept in a subject text once its conditions are left out.
/// A lookup table of hundreds of arms past it has no text.
const MAX_MATCH_TEXT: usize = 2048;

/// The placeholder for an expression with no text.
const ELIDED: &str = "...";

/// [`ELIDED`] for the operand an expression starts with.
const ELIDED_LEADING: &str = "(...)";

/// The text of an expression known to be a string and nothing more: a
/// concatenation with a placeholder, which types as `string`.
const ELIDED_STRING: &str = "'' . ...";

/// Format a single argument expression to text.
///
/// For closures and arrow functions the parameter list and return type
/// annotation are always preserved, since template inference reads them,
/// and so is a short body: a callback really returns what its body
/// produces narrowed by what it declares, so the body is what binds the
/// callback's return template even under an annotation.
pub(super) fn format_arg_expr(expr: &Expression<'_>) -> String {
    match expr {
        // Foo::class. Any other class constant (`Foo::BAR`) is rendered by
        // the general formatter below, so a conditional return keyed on its
        // value can read it.
        Expression::Access(Access::ClassConstant(cca)) if crate::parser::is_class_fetch(cca) => {
            format!("{}::class", expr_to_subject_text(cca.class))
        }
        // String literals: 'web', "guard"
        Expression::Literal(Literal::String(lit_str)) => bytes_to_str(lit_str.raw).to_string(),
        // Integer literals: 0, 42
        Expression::Literal(Literal::Integer(lit_int)) => bytes_to_str(lit_int.raw).to_string(),
        // Float literals: 3.14
        Expression::Literal(Literal::Float(lit_float)) => bytes_to_str(lit_float.raw).to_string(),
        // null
        Expression::Literal(Literal::Null(_)) => "null".to_string(),
        // true
        Expression::Literal(Literal::True(_)) => "true".to_string(),
        // false
        Expression::Literal(Literal::False(_)) => "false".to_string(),
        // $variable
        Expression::Variable(Variable::Direct(dv)) => bytes_to_str(dv.name).to_string(),
        // new ClassName(…)
        Expression::Instantiation(inst) => format_instantiation(inst, &constructor_args_text(inst)),
        // Arrow function: fn(Type $a, Type $b): ReturnType => …
        // Serialize the signature so template inference can extract
        // parameter types and the return type annotation.
        Expression::ArrowFunction(arrow) => {
            let params = format_callable_params(&arrow.parameter_list);
            let body = inline_closure_body(arrow.expression);
            match &arrow.return_type_hint {
                Some(rth) => format!(
                    "fn({}): {} => {}",
                    params,
                    crate::parser::extract_hint_type(&rth.hint),
                    body
                ),
                None => format!("fn({}) => {}", params, body),
            }
        }
        // Closure: function(Type $a, Type $b): ReturnType { … }
        Expression::Closure(closure) => {
            let params = format_callable_params(&closure.parameter_list);
            let ret = closure
                .return_type_hint
                .as_ref()
                .map(|rth| format!(": {}", crate::parser::extract_hint_type(&rth.hint)))
                .unwrap_or_default();
            match first_return_expr(closure.body.statements.as_slice()) {
                Some(value) => format!(
                    "function({}){} {{ return {}; }}",
                    params,
                    ret,
                    inline_closure_body(value)
                ),
                None => format!("function({}){} {{ ... }}", params, ret),
            }
        }
        // Parentheses around a whole argument say nothing.
        Expression::Parenthesized(paren) => format_arg_expr(paren.expression),
        Expression::Binary(binary) if binary.operator.is_null_coalesce() => format_coalesce(binary),
        Expression::Binary(binary) => format_binary(binary),
        Expression::Conditional(conditional) => format_conditional(conditional),
        Expression::Match(r#match) => format_match(r#match),
        Expression::AnonymousClass(anon) => anonymous_class_text(anon.left_brace.start.offset),
        Expression::Construct(Construct::Isset(isset)) => {
            let values: Vec<String> = isset.values.iter().map(|v| format_operand(v)).collect();
            format!("isset({})", values.join(", "))
        }
        Expression::Construct(Construct::Empty(empty)) => {
            format!("empty({})", format_operand(empty.value))
        }
        Expression::UnaryPrefix(unary) => format_unary_prefix(unary),
        // `$n++` is what `$n` held before the step.
        Expression::UnaryPostfix(unary) => format_arg_expr(unary.operand),
        Expression::CompositeString(string) => format_composite_string(string),
        // Any other expression — delegate to the general subject text
        // formatter.  Falls back to `...` when it can't be represented.
        _ => {
            let text = expr_to_subject_text(expr);
            if text.is_empty() {
                "...".to_string()
            } else {
                text
            }
        }
    }
}

/// Format one operand of an operator, keeping the parentheses that group it.
fn format_operand(expr: &Expression<'_>) -> String {
    let text = match expr {
        Expression::Parenthesized(paren) => match format_arg_expr(paren.expression) {
            inner if inner == ELIDED => inner,
            inner => format!("({inner})"),
        },
        _ => format_arg_expr(expr),
    };
    // A call of one unknown argument would make the whole expression end
    // the way a first-class callable does.
    if text.ends_with("(...)") {
        ELIDED.to_string()
    } else {
        text
    }
}

/// Format the operand an expression starts with.  A bare placeholder there
/// would make the whole expression read as an unpacked argument.
fn format_leading_operand(expr: &Expression<'_>) -> String {
    match format_operand(expr) {
        text if text == ELIDED => ELIDED_LEADING.to_string(),
        text => text,
    }
}

/// Format an operand a `??`, a ternary or a `match` may hand on.
fn format_branch(expr: &Expression<'_>) -> String {
    match expr {
        // Neither produces a value, which leaves the other operand's.
        Expression::Throw(throw) => format!("throw {}", format_operand(throw.exception)),
        Expression::Construct(Construct::Exit(_) | Construct::Die(_)) => "exit".to_string(),
        // The colon of a return type is not the ternary's.
        Expression::Closure(_) | Expression::ArrowFunction(_) => {
            format!("({})", format_operand(expr))
        }
        _ => format_operand(expr),
    }
}

/// Format a ternary with every operand it has.
fn format_conditional(conditional: &Conditional<'_>) -> String {
    let mut condition = format_leading_operand(conditional.condition);
    let otherwise = format_branch(conditional.r#else);
    let Some(then) = conditional.then else {
        return format!("{condition} ?: {otherwise}");
    };
    // The condition only narrows the branches.
    if condition.len() > MAX_OPERATOR_TEXT {
        condition = ELIDED_LEADING.to_string();
    }
    format!("{condition} ? {} : {otherwise}", format_branch(then))
}

/// Format a `match` with every arm it has.
fn format_match(r#match: &Match<'_>) -> String {
    let values: Vec<String> = r#match
        .arms
        .iter()
        .map(|arm| format_branch(arm.expression()))
        .collect();

    // The subject and the conditions only narrow the arms.
    let mut head = format_arg_expr(r#match.expression);
    let mut conditions = Vec::with_capacity(values.len());
    let mut conditions_len = head.len();
    for arm in r#match.arms.iter() {
        if conditions_len > MAX_OPERATOR_TEXT {
            break;
        }
        let condition = match arm {
            MatchArm::Expression(arm) => arm
                .conditions
                .iter()
                .map(|condition| format_operand(condition))
                .collect::<Vec<_>>()
                .join(", "),
            MatchArm::Default(_) => "default".to_string(),
        };
        conditions_len += condition.len();
        conditions.push(condition);
    }

    let arms: Vec<String> = if conditions_len > MAX_OPERATOR_TEXT {
        head = ELIDED.to_string();
        let mut seen = std::collections::HashSet::new();
        values
            .iter()
            .filter(|value| seen.insert(value.as_str()))
            .map(|value| format!("default => {value}"))
            .collect()
    } else {
        conditions
            .iter()
            .zip(&values)
            .map(|(condition, value)| format!("{condition} => {value}"))
            .collect()
    };
    let text = format!("match ({head}) {{ {} }}", arms.join(", "));
    if text.len() > MAX_MATCH_TEXT {
        return ELIDED.to_string();
    }
    text
}

/// Format a `??` chain with every operand it has.
fn format_coalesce(binary: &Binary<'_>) -> String {
    let mut text = format_leading_operand(binary.lhs);
    let mut rest = binary.rhs;
    while let Expression::Binary(inner) = rest
        && inner.operator.is_null_coalesce()
    {
        text.push_str(" ?? ");
        text.push_str(&format_operand(inner.lhs));
        rest = inner.rhs;
    }
    text.push_str(" ?? ");
    text.push_str(&format_branch(rest));
    text
}

/// Format a binary operator expression as it is written.
///
/// The left operands of a chain are walked in a loop, since generated code
/// concatenates long enough to exhaust the stack.
fn format_binary(binary: &Binary<'_>) -> String {
    let mut links = vec![(&binary.operator, binary.rhs)];
    let mut first = binary.lhs;
    while let Expression::Binary(inner) = first
        && !inner.operator.is_null_coalesce()
    {
        links.push((&inner.operator, inner.rhs));
        first = inner.lhs;
    }

    let mut text = format_leading_operand(first);
    let mut elided = text == ELIDED_LEADING;
    for (operator, rhs) in links.into_iter().rev() {
        if text.len() > MAX_OPERATOR_TEXT {
            break;
        }
        let rhs = format_operand(rhs);
        elided |= rhs == ELIDED;
        text.push(' ');
        text.push_str(bytes_to_str(operator.as_bytes()));
        text.push(' ');
        text.push_str(&rhs);
    }

    let operator = &binary.operator;
    if text.len() > MAX_OPERATOR_TEXT {
        return if operator.is_concatenation() {
            ELIDED_STRING.to_string()
        } else {
            ELIDED.to_string()
        };
    }
    // What arithmetic gives depends on its operands, where the other
    // operators name their own result.
    let reads_operands = operator.is_arithmetic() || operator.is_bitwise();
    if reads_operands && elided {
        return ELIDED.to_string();
    }
    text
}

/// Format a cast, a `!`, a `~` or a sign as it is written.
fn format_unary_prefix(unary: &UnaryPrefix<'_>) -> String {
    use UnaryPrefixOperator as Op;

    let operator = bytes_to_str(unary.operator.as_bytes());
    let operand = match &unary.operator {
        // `@` leaves the value alone.
        Op::ErrorControl(_) => return format_arg_expr(unary.operand),
        Op::Reference(_)
        | Op::PreIncrement(_)
        | Op::PreDecrement(_)
        | Op::UnsetCast(..)
        | Op::VoidCast(..) => return ELIDED.to_string(),
        // `**` binds tighter than the operator in front of it, which the
        // text of a cast would not say.
        _ if matches!(unary.operand, Expression::Binary(_)) => {
            match format_arg_expr(unary.operand) {
                text if text == ELIDED => text,
                text => format!("({text})"),
            }
        }
        _ => format_operand(unary.operand),
    };
    let is_string_cast = matches!(unary.operator, Op::StringCast(..) | Op::BinaryCast(..));
    if operand.len() > MAX_OPERATOR_TEXT || operand == ELIDED {
        return match &unary.operator {
            Op::Not(_) => "!...".to_string(),
            _ if is_string_cast => ELIDED_STRING.to_string(),
            _ => ELIDED.to_string(),
        };
    }
    // `- -$n` must not become the decrement `--$n`.
    let separator = if unary.operator.is_cast() || operand.starts_with(operator) {
        " "
    } else {
        ""
    };
    format!("{operator}{separator}{operand}")
}

/// Format an interpolated string as the concatenation it stands for:
/// `"a-$b"` is `"a-" . $b`.
fn format_composite_string(string: &CompositeString<'_>) -> String {
    let parts = match string {
        // `shell_exec()` may answer `null` or `false`.
        CompositeString::ShellExecute(_) => return ELIDED.to_string(),
        // A heredoc's text would need its quotes escaped.
        CompositeString::Document(_) => return ELIDED_STRING.to_string(),
        CompositeString::Interpolated(interpolated) => &interpolated.parts,
    };
    let mut text = String::new();
    for part in parts.iter() {
        let part = match part {
            StringPart::Literal(literal) => format!("\"{}\"", bytes_to_str(literal.raw)),
            StringPart::Expression(expr) => format_operand(expr),
            StringPart::BracedExpression(braced) => format_operand(braced.expression),
        };
        if text.is_empty() && !part.starts_with('"') {
            text.push_str("''");
        }
        if !text.is_empty() {
            text.push_str(" . ");
        }
        text.push_str(&part);
        if text.len() > MAX_OPERATOR_TEXT {
            return ELIDED_STRING.to_string();
        }
    }
    text
}

/// The arguments `new Foo(…)` passes, formatted as a call's are.
fn constructor_args_text(inst: &Instantiation<'_>) -> String {
    inst.argument_list
        .as_ref()
        .map(|list| format_all_call_args(&list.arguments))
        .unwrap_or_default()
}

/// The class operand of a `new`, as [`SubjectExpr::NewExpr`] spells it: a
/// name or variable as written, and any other expression in parentheses,
/// since its value names the class (`new ($job->class())`).
fn built_class_text(class: &Expression<'_>) -> Option<String> {
    match crate::parser::unwrap_parens(class) {
        Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name).to_string()),
        Expression::Identifier(ident) => Some(bytes_to_str(ident.value()).to_string()),
        class => {
            let text = expr_to_subject_text(class);
            match class {
                _ if text.is_empty() => None,
                Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_) => Some(text),
                _ => Some(format!("({text})")),
            }
        }
    }
}

/// `new Foo(args_text)` as an argument, or the `...` placeholder when the
/// class has no representation.
fn format_instantiation(inst: &Instantiation<'_>, args_text: &str) -> String {
    match built_class_text(inst.class) {
        Some(class_text) => format!("new {class_text}({args_text})"),
        None => "...".to_string(),
    }
}

/// Render a closure body, keeping it only while it stays short.  A longer
/// one falls back to the `...` placeholder, except that an object it builds
/// still names its class without the constructor arguments.
fn inline_closure_body(body: &Expression<'_>) -> String {
    let text = format_arg_expr(body);
    if text.len() <= MAX_INLINE_CLOSURE_BODY {
        return text;
    }
    if let Expression::Instantiation(inst) = crate::parser::unwrap_parens(body) {
        let text = format_instantiation(inst, "");
        if text.len() <= MAX_INLINE_CLOSURE_BODY {
            return text;
        }
    }
    "...".to_string()
}

/// The value of a closure body's first top-level `return`.
///
/// Returns inside nested blocks are skipped: the point is to recover the
/// single-expression bodies callbacks are usually written as, not to
/// reconstruct control flow.
fn first_return_expr<'a>(statements: &'a [Statement<'a>]) -> Option<&'a Expression<'a>> {
    statements.iter().find_map(|stmt| match stmt {
        Statement::Return(ret) => ret.value,
        _ => None,
    })
}

/// Format a callable's parameter list as a comma-separated string of
/// `Type $name` pairs, preserving type annotations for template inference.
pub(super) fn format_callable_params(params: &FunctionLikeParameterList<'_>) -> String {
    let mut parts = Vec::new();
    for param in params.parameters.iter() {
        let name = bytes_to_str(param.variable.name).to_string();
        let type_text = param
            .hint
            .as_ref()
            .map(|h| crate::parser::extract_hint_type(h).to_string());
        match type_text {
            Some(t) => parts.push(format!("{} {}", t, name)),
            None => parts.push(name),
        }
    }
    parts.join(", ")
}

/// Check whether `expr` is an `assert(… instanceof …)` call.
///
/// Returns `true` for patterns like:
/// - `assert($var instanceof Foo)`
/// - `assert($var instanceof Foo || $var instanceof Bar)`
///
/// This is intentionally loose — it does not check which variable is
/// being narrowed.  The diagnostic cache uses the result only to know
/// that *some* assert-instanceof boundary exists at this offset, which
/// is enough to split cache entries before vs after the assert.
pub(super) fn is_assert_instanceof(expr: &Expression<'_>) -> bool {
    let expr = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    if let Expression::Call(Call::Function(func_call)) = expr {
        let func_name = match func_call.function {
            Expression::Identifier(ident) => bytes_to_str(ident.value()),
            _ => return false,
        };
        let func_name = func_name.strip_prefix('\\').unwrap_or(func_name);
        if !func_name.eq_ignore_ascii_case("assert") {
            return false;
        }
        if let Some(first_arg) = func_call.argument_list.arguments.iter().next() {
            let arg_expr = match first_arg {
                Argument::Positional(pos) => pos.value,
                Argument::Named(named) => named.value,
            };
            return arg_contains_instanceof(arg_expr);
        }
    }
    false
}
/// Recursively check whether an expression contains an `instanceof` operator.
pub(super) fn arg_contains_instanceof(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Parenthesized(inner) => arg_contains_instanceof(inner.expression),
        Expression::UnaryPrefix(prefix) => arg_contains_instanceof(prefix.operand),
        Expression::Binary(bin) => {
            if bin.operator.is_instanceof() {
                return true;
            }
            arg_contains_instanceof(bin.lhs) || arg_contains_instanceof(bin.rhs)
        }
        _ => false,
    }
}

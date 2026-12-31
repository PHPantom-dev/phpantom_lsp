//! Structured subject expression parsing.
//!
//! This module defines [`SubjectExpr`], a typed enum that represents the
//! structured form of a completion subject string.  It replaces ad-hoc
//! string-shape dispatch (checking `starts_with('$')`, `contains("->")`,
//! `ends_with(')')`, etc.) with exhaustive `match` in the resolver.
//!
//! The parser ([`SubjectExpr::parse`]) accepts the raw subject strings
//! produced by the symbol map or by
//! [`subject_extraction`](super::subject_extraction) and returns the
//! corresponding variant, which the resolver or
//! [`subject_resolution`](super::subject_resolution) then types.

use std::rc::Rc;

use crate::text_scan::{
    ScanStep, find_matching_backward, find_matching_forward, scan_top_level_backward,
    split_top_level_commas, trim_php_trivia,
};
use crate::type_engine::scope_paths::collect_paths;

// ─── Structured Subject Expression ──────────────────────────────────────────

/// Structured representation of a completion subject expression.
///
/// Replaces the string-shape dispatch (checking `starts_with('$')`,
/// `contains("->")`, `ends_with(')')`, etc.) with a typed enum so that
/// `resolve_target_classes` and `resolve_call_return_types_expr_with_hint`
/// can use exhaustive `match` instead of fragile if-else chains.
///
/// Constructed via [`SubjectExpr::parse`] from the raw subject string
/// that the symbol map or text scanner produces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubjectExpr {
    /// `$this` keyword.
    This,
    /// `self` keyword (may appear before `::` or as a subject).
    SelfKw,
    /// `static` keyword.
    StaticKw,
    /// `parent` keyword.
    Parent,
    /// A bare `$variable` (no chain, no brackets).
    Variable(String),
    /// A property chain: `base->property` or `base?->property`.
    ///
    /// The `base` is itself a `SubjectExpr` (e.g. `$this`, `$var`,
    /// or another `PropertyChain`), and `property` is the trailing
    /// identifier after the last `->`.
    PropertyChain {
        /// The expression to the left of the last `->`.
        base: Rc<SubjectExpr>,
        /// The property name to the right of the last `->`.
        property: String,
    },
    /// A method/function call expression: `base(args)`.
    ///
    /// `callee` is the structured expression for the call target
    /// (which may be an instance method chain, a static method, or a
    /// bare function name) and `args_text` is the raw text between
    /// the parentheses (preserved for conditional return type
    /// resolution and template substitution).
    CallExpr {
        /// The structured callee expression (e.g. `MethodCall`,
        /// `StaticMethodCall`, `FunctionCall`, or a nested `CallExpr`).
        callee: Rc<SubjectExpr>,
        /// Raw text of the arguments between `(` and `)`.
        args_text: String,
    },
    /// Instance method call target: `base->method`.
    ///
    /// This variant represents the *callee* of a call expression
    /// (i.e. what appears to the left of `(…)`), not the full call.
    /// The full call is wrapped in [`CallExpr`](SubjectExpr::CallExpr).
    MethodCall {
        /// The expression to the left of `->`.
        base: Rc<SubjectExpr>,
        /// The method name to the right of `->`.
        method: String,
    },
    /// Static method call target: `ClassName::method`.
    ///
    /// Like `MethodCall`, this is the callee portion; the full call
    /// with arguments is wrapped in `CallExpr`.
    StaticMethodCall {
        /// The class name (or keyword) to the left of `::`.
        class: String,
        /// The method name to the right of `::`.
        method: String,
    },
    /// Static member access (enum case or constant): `ClassName::MEMBER`.
    ///
    /// Used when the RHS of `::` is a non-call identifier (e.g.
    /// `Status::Active`, `MyClass::SOME_CONST`).
    StaticAccess {
        /// The class name to the left of `::`.
        class: String,
        /// The member name to the right of `::`.
        member: String,
    },
    /// Constructor call target: `new ClassName`.
    ///
    /// The wrapping `CallExpr` (if any) carries the constructor
    /// arguments.
    NewExpr {
        /// The class name being instantiated, or what holds it at runtime:
        /// a variable (`$class`), or any other expression in parentheses
        /// (`($job->class())`).  See [`names_class_at_runtime`].
        class_name: String,
    },
    /// A bare name used as a subject: a class before `::`, and a global
    /// constant before `->`, which PHP reads no class name in front of.
    ClassName(String),
    /// A bare function name used as a call target.
    FunctionCall(String),
    /// A closure or arrow-function literal used as a call target, written
    /// the way call arguments carry one (`fn(int $x): User => new User()`).
    Closure(String),
    /// The value of an operator, a cast or a `match` (`($net * 2)->sign()`),
    /// or the object of an anonymous class (see [`anonymous_class_text`]),
    /// holding the expression without the parentheses it is written in.
    Operator(String),
    /// Array index access: `base['key']` or `base[]`.
    ArrayAccess {
        /// The base expression being indexed.
        base: Rc<SubjectExpr>,
        /// The bracket segments in left-to-right order.
        segments: Vec<BracketSegment>,
    },
    /// The entity a Doctrine Query Language variable joined through an
    /// association stands for, `base.association`: the target of the
    /// association of the entity `base` stands for.  DQL's own path
    /// notation, which no PHP expression is written in, so the symbol map
    /// can name a joined variable's entity by a subject text.
    DqlAssociation {
        /// What the variable the path starts from stands for.
        base: Rc<SubjectExpr>,
        /// The association's field.
        association: String,
    },
    /// The entity the Doctrine Query Language variable `alias` of the query
    /// builder `base` stands for, `alias@base`: the variable a builder
    /// declared before it got to the code that uses it, which the builder's
    /// type carries.  No PHP expression is written this way either.
    DqlBuilderAlias {
        /// The query builder.
        base: Rc<SubjectExpr>,
        /// The variable.
        alias: String,
    },
    /// Inline array literal with index access: `[expr1, expr2][0]`.
    InlineArray {
        /// The raw element expressions inside the `[…]` literal.
        elements: Vec<String>,
        /// The bracket segments after the literal.
        index_segments: Vec<BracketSegment>,
    },
}

/// A single bracket segment in an array access chain.
///
/// Used by [`SubjectExpr::ArrayAccess`] and [`SubjectExpr::InlineArray`]
/// to represent each `[…]` dereference in a chain like `$var['a'][0][]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BracketSegment {
    /// A string-key access, e.g. `['items']`.
    StringKey(String),
    /// An integer-literal index access, e.g. `[0]` or `[2]`. Carries the
    /// decimal string form so it can address positional shape entries
    /// (`array{Foo, Bar}`) as well as explicit numeric keys.
    IntKey(String),
    /// An index computed from at least one variable, e.g. `[$i]` or
    /// `[$count - 2]`.
    ///
    /// Carries the index in its spaceless written form.  Which entry it
    /// addresses is unknown, so it yields the same element type
    /// [`ElementAccess`](BracketSegment::ElementAccess) does; the text is
    /// kept because two reads written the same way are the same subject,
    /// which is what lets a guard on `$types[$i]` narrow a later read of
    /// it.
    ComputedIndex(String),
    /// An otherwise non-literal index access, e.g. `[strlen($s)]` or `[]`.
    ElementAccess,
}

/// Classify the text inside a `[…]` bracket into a [`BracketSegment`].
///
/// Quoted strings become [`BracketSegment::StringKey`]; bare integer
/// literals become [`BracketSegment::IntKey`]; an arithmetic offset built
/// from variables becomes [`BracketSegment::ComputedIndex`]; everything
/// else (empty `[]`, a call, a nested literal key) becomes
/// [`BracketSegment::ElementAccess`].
fn classify_bracket_inner(inner: &str) -> BracketSegment {
    if let Some(key) = crate::text_scan::unquote_php_string(inner) {
        BracketSegment::StringKey(key.to_string())
    } else if !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_digit()) {
        BracketSegment::IntKey(inner.to_string())
    } else if let Some(text) = computed_index_text(inner) {
        BracketSegment::ComputedIndex(text)
    } else {
        BracketSegment::ElementAccess
    }
}

/// The spaceless form of an index that reads a variable (`$i`,
/// `$count - 2`), or `None` when the text is anything else.
///
/// Written text reaches this from the source (`$a[$count - 2]`) and from a
/// stored subject that was already normalised, so the spaces come out and
/// both spellings land on the key the AST side builds. The accepted
/// alphabet is deliberately narrow: an index that calls, concatenates, or
/// reads a nested literal key is left as a plain element access rather
/// than risk two different reads normalising to one string.
fn computed_index_text(inner: &str) -> Option<String> {
    if !inner.contains('$') {
        return None;
    }
    if !inner.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'_' | b'$' | b'+' | b'-' | b'*' | b'/' | b'%' | b'(' | b')'
            )
            || b.is_ascii_whitespace()
            || b >= 0x80
    }) {
        return None;
    }
    let text: String = inner.chars().filter(|c| !c.is_whitespace()).collect();
    (!text.is_empty()).then_some(text)
}

impl SubjectExpr {
    /// Parse a raw subject string into a structured `SubjectExpr`.
    ///
    /// This is the bridge between the text-based world (symbol map
    /// `subject_text`, text scanner output) and the structured enum.
    /// The parser handles the same patterns that `resolve_target_classes`
    /// and `resolve_call_return_types_expr_with_hint` previously checked
    /// with `starts_with`, `contains`, `rfind`, etc.
    pub fn parse(subject: &str) -> Self {
        parse_chain(ChainStep::Subject(subject))
    }

    /// Return the raw text representation of this expression.
    ///
    /// This is used as a bridge while callers are migrated: they can
    /// parse a string into `SubjectExpr`, match on it, and still pass
    /// the original text to functions that haven't been converted yet.
    ///
    /// A method or property chain nests one variant per link, so this walks
    /// an explicit work stack rather than recursing: recursion would spend a
    /// stack frame per link (and re-format the whole prefix at every one),
    /// and a generated fluent chain has no length bound.
    pub fn to_subject_text(&self) -> String {
        /// A pending piece of output.  The stack is popped LIFO, so each
        /// node pushes its parts in reverse of the order they are written.
        enum Step<'a> {
            Node(&'a SubjectExpr),
            Text(&'a str),
            Brackets(&'a [BracketSegment]),
        }

        let mut out = String::new();
        let mut stack = vec![Step::Node(self)];
        while let Some(step) = stack.pop() {
            let node = match step {
                Step::Text(text) => {
                    out.push_str(text);
                    continue;
                }
                Step::Brackets(segments) => {
                    for segment in segments {
                        match segment {
                            BracketSegment::StringKey(key) => {
                                out.push('[');
                                out.push('\'');
                                out.push_str(key);
                                out.push('\'');
                                out.push(']');
                            }
                            BracketSegment::IntKey(n) => {
                                out.push('[');
                                out.push_str(n);
                                out.push(']');
                            }
                            BracketSegment::ComputedIndex(index) => {
                                out.push('[');
                                out.push_str(index);
                                out.push(']');
                            }
                            BracketSegment::ElementAccess => out.push_str("[]"),
                        }
                    }
                    continue;
                }
                Step::Node(node) => node,
            };
            match node {
                SubjectExpr::This => out.push_str("$this"),
                SubjectExpr::SelfKw => out.push_str("self"),
                SubjectExpr::StaticKw => out.push_str("static"),
                SubjectExpr::Parent => out.push_str("parent"),
                SubjectExpr::Variable(v) => out.push_str(v),
                SubjectExpr::PropertyChain { base, property } => {
                    stack.push(Step::Text(property));
                    stack.push(Step::Text("->"));
                    stack.push(Step::Node(base));
                }
                SubjectExpr::CallExpr { callee, args_text } => {
                    // Wrap the callee in parentheses when it is an
                    // expression form that is not naturally callable by
                    // name.  Without this, `PropertyChain { $this, "prop" }`
                    // serialises as `$this->prop(args)` (a method call)
                    // instead of the correct `($this->prop)(args)` (invoke
                    // property as callable via __invoke).
                    let needs_parens = matches!(
                        callee.as_ref(),
                        SubjectExpr::PropertyChain { .. }
                            | SubjectExpr::StaticAccess { .. }
                            | SubjectExpr::This
                            | SubjectExpr::SelfKw
                            | SubjectExpr::StaticKw
                            | SubjectExpr::Parent
                            | SubjectExpr::ArrayAccess { .. }
                            | SubjectExpr::InlineArray { .. }
                            | SubjectExpr::CallExpr { .. }
                            | SubjectExpr::Closure(_)
                    );
                    // A constructor's arguments go inside the parentheses
                    // a bare `new` is written with: `(new Foo(args))`.
                    let new_class = match callee.as_ref() {
                        SubjectExpr::NewExpr { class_name } => Some(class_name),
                        _ => None,
                    };
                    if new_class.is_some() {
                        stack.push(Step::Text(")"));
                    }
                    stack.push(Step::Text(")"));
                    stack.push(Step::Text(args_text));
                    stack.push(Step::Text("("));
                    if let Some(class_name) = new_class {
                        stack.push(Step::Text(class_name));
                        out.push_str("(new ");
                        continue;
                    }
                    if needs_parens {
                        // The opening paren precedes the callee, so it is
                        // written now rather than queued.
                        out.push('(');
                        stack.push(Step::Text(")"));
                    }
                    stack.push(Step::Node(callee));
                }
                SubjectExpr::MethodCall { base, method } => {
                    stack.push(Step::Text(method));
                    stack.push(Step::Text("->"));
                    stack.push(Step::Node(base));
                }
                SubjectExpr::DqlAssociation { base, association } => {
                    stack.push(Step::Text(association));
                    stack.push(Step::Text("."));
                    stack.push(Step::Node(base));
                }
                SubjectExpr::DqlBuilderAlias { base, alias } => {
                    out.push_str(alias);
                    out.push('@');
                    stack.push(Step::Node(base));
                }
                SubjectExpr::StaticMethodCall { class, method } => {
                    out.push_str(class);
                    out.push_str("::");
                    out.push_str(method);
                }
                SubjectExpr::StaticAccess { class, member } => {
                    out.push_str(class);
                    out.push_str("::");
                    out.push_str(member);
                }
                // Parenthesised, so a member access on the instance does not
                // read as `new ($class->member)`.
                SubjectExpr::NewExpr { class_name } => {
                    out.push_str("(new ");
                    out.push_str(class_name);
                    out.push(')');
                }
                SubjectExpr::ClassName(name) => out.push_str(name),
                SubjectExpr::FunctionCall(name) => out.push_str(name),
                SubjectExpr::Closure(text) => out.push_str(text),
                SubjectExpr::Operator(text) => {
                    out.push('(');
                    out.push_str(text);
                    out.push(')');
                }
                SubjectExpr::ArrayAccess { base, segments } => {
                    stack.push(Step::Brackets(segments));
                    stack.push(Step::Node(base));
                }
                SubjectExpr::InlineArray {
                    elements,
                    index_segments,
                } => {
                    out.push('[');
                    out.push_str(&elements.join(", "));
                    out.push(']');
                    stack.push(Step::Brackets(index_segments));
                }
            }
        }
        out
    }

    /// The class a `new Foo` names, with or without constructor arguments,
    /// or `None` when this is anything else.  `new $class` names the
    /// variable.
    pub(crate) fn built_class(&self) -> Option<&str> {
        let built = match self {
            SubjectExpr::CallExpr { callee, .. } => callee.as_ref(),
            other => other,
        };
        match built {
            SubjectExpr::NewExpr { class_name } => Some(class_name),
            _ => None,
        }
    }

    /// The link below this one when the expression is rendered as a
    /// forward-walker scope key, or `None` when this node is the base of
    /// the key.
    ///
    /// Property and array-access links are always descended.  So is an
    /// *argument-less* method call: the AST side keys `$h->get()->name()`
    /// under its own written form, so everything below it has to render
    /// in the same format or the two never meet.  A call that carries
    /// arguments stops the walk, because its key spells the arguments in
    /// a canonical form that only the AST side can produce.
    pub fn scope_key_base(&self) -> Option<&SubjectExpr> {
        match self {
            SubjectExpr::PropertyChain { base, .. } | SubjectExpr::ArrayAccess { base, .. } => {
                Some(base.as_ref())
            }
            SubjectExpr::CallExpr { callee, args_text } if args_text.trim().is_empty() => {
                match callee.as_ref() {
                    SubjectExpr::MethodCall { base, .. } => Some(base.as_ref()),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether this is a static property (`Foo::$prop`) rather than a class
    /// constant or an enum case, which the same variant holds.
    pub fn is_static_property(&self) -> bool {
        matches!(self, SubjectExpr::StaticAccess { member, .. } if member.starts_with('$'))
    }

    /// Whether this is an array literal itself (`[$object, 'method']`)
    /// rather than an element read off one.
    pub(crate) fn is_array_literal(&self) -> bool {
        matches!(self, SubjectExpr::InlineArray { index_segments, .. } if index_segments.is_empty())
    }

    /// Whether the base of a scope key path is a variable, `$this`, one of
    /// the class keywords, a static property, or a global constant — the
    /// roots the forward walker tracks.
    ///
    /// Walks the same links [`Self::scope_key_base`] does, so a receiver
    /// reached through calls and element accesses (`$e->getExpr()`,
    /// `$rows[0]->getExpr()`) counts as rooted just like a direct one.
    pub fn scope_key_roots_in_variable(&self) -> bool {
        let mut node = self;
        loop {
            if matches!(
                node,
                SubjectExpr::This
                    | SubjectExpr::SelfKw
                    | SubjectExpr::StaticKw
                    | SubjectExpr::Parent
                    | SubjectExpr::Variable(_)
                    | SubjectExpr::ClassName(_)
            ) || node.is_static_property()
            {
                return true;
            }
            match node.scope_key_base() {
                Some(base) => node = base,
                None => return false,
            }
        }
    }

    /// Returns `true` if this expression is one of the "current class"
    /// keywords (`$this`, `self`, `static`).
    pub fn is_self_like(&self) -> bool {
        matches!(
            self,
            SubjectExpr::This | SubjectExpr::SelfKw | SubjectExpr::StaticKw
        )
    }

    /// Collects the variables this expression reads, and the paths its
    /// arguments read: `$stmt` as a receiver (`$stmt->foo()`), and `$stmt`,
    /// `$this`, or `$this->stmt` as a call argument
    /// (`$this->parse($this->stmt)`).  They are appended to `out` spelled
    /// as the forward walker keys them, possibly with duplicates.
    ///
    /// What they hold comes from assignments and checks visible at the
    /// cursor, so the same expression text can resolve to different types
    /// at different call sites.  Any cache keyed by the subject text alone
    /// must therefore mix in a discriminator built from their resolved
    /// types.  A receiver that is `$this`, `self`, `static`, or `parent` is
    /// class-relative, so it is not collected.
    ///
    /// A property whose value picks what the expression reaches, as the
    /// class before `::` (`self::$cls::make()`) or as the closure being
    /// called (`(self::$make)()`), is written and narrowed like a variable,
    /// so its path is collected too.
    ///
    /// Walks the spine iteratively: a chain nests one variant per link, and
    /// there is no bound on how long a generated chain gets.
    pub fn collect_scope_paths(&self, out: &mut Vec<String>) {
        // Argument texts are set aside on the way down the spine and drained
        // innermost-first afterwards, so `out` keeps the base-first order a
        // recursive walk produces.
        let mut pending_args: Vec<&str> = Vec::new();
        let mut node = self;
        loop {
            node = match node {
                SubjectExpr::Variable(name) => {
                    out.push(name.clone());
                    break;
                }
                SubjectExpr::NewExpr { class_name } if class_name.starts_with('$') => {
                    out.push(class_name.clone());
                    break;
                }
                SubjectExpr::NewExpr { class_name } if class_name.starts_with('(') => {
                    collect_paths(&class_name[1..class_name.len() - 1], out);
                    break;
                }
                // A member named by a variable (`$obj->$name`) reads that
                // variable as well, and is set aside with the arguments.
                SubjectExpr::PropertyChain {
                    base,
                    property: member,
                }
                | SubjectExpr::MethodCall {
                    base,
                    method: member,
                } => {
                    pending_args.push(member);
                    base
                }
                SubjectExpr::ArrayAccess { base, .. }
                | SubjectExpr::DqlAssociation { base, .. }
                | SubjectExpr::DqlBuilderAlias { base, .. } => base,
                SubjectExpr::CallExpr { callee, args_text } => {
                    pending_args.push(args_text);
                    if matches!(callee.as_ref(), SubjectExpr::PropertyChain { .. })
                        || callee.is_static_property()
                    {
                        collect_paths(&callee.to_subject_text(), out);
                    }
                    callee
                }
                SubjectExpr::StaticMethodCall { class, .. }
                | SubjectExpr::StaticAccess { class, .. } => {
                    collect_paths(class, out);
                    break;
                }
                SubjectExpr::InlineArray { elements, .. } => {
                    for elem in elements {
                        collect_paths(elem, out);
                    }
                    break;
                }
                SubjectExpr::Closure(text) | SubjectExpr::Operator(text) => {
                    collect_paths(text, out);
                    break;
                }
                SubjectExpr::This
                | SubjectExpr::SelfKw
                | SubjectExpr::StaticKw
                | SubjectExpr::Parent
                | SubjectExpr::NewExpr { .. }
                | SubjectExpr::ClassName(_)
                | SubjectExpr::FunctionCall(_) => break,
            };
        }
        for args_text in pending_args.into_iter().rev() {
            collect_paths(args_text, out);
        }
    }

    /// Parse the callee portion of a call expression (everything before
    /// the opening `(`).
    ///
    /// This distinguishes instance method calls (`base->method`), static
    /// method calls (`Class::method`), constructor calls (`new Class`),
    /// and bare function names.
    pub fn parse_callee(call_body: &str) -> SubjectExpr {
        parse_chain(ChainStep::Callee(call_body))
    }

    /// Parse the string literal `literal` as the callee it names when it is
    /// called.  `'make'()` calls the function, and `'Foo::make'()` is
    /// `['Foo', 'make']()`: unlike a written `Foo::make()`, neither may name
    /// an instance method.
    pub(crate) fn parse_string_callee(literal: &str) -> Option<SubjectExpr> {
        let callee =
            crate::type_engine::variable::array_func_rules::named_callable_callee(literal)?;
        Some(match callee.trim_start_matches('\\').split_once("::") {
            Some((class, method)) => SubjectExpr::InlineArray {
                elements: vec![format!("'{class}'"), format!("'{method}'")],
                index_segments: Vec::new(),
            },
            None => SubjectExpr::FunctionCall(callee),
        })
    }
}

/// A chain nests one `Rc` per link, so the derived drop glue recurses
/// through the spine — and a generated fluent chain has no length bound, so
/// that recursion can exhaust the stack while merely *freeing* an
/// expression.  Dismantle the spine iteratively instead.
impl Drop for SubjectExpr {
    fn drop(&mut self) {
        let mut pending: Vec<SubjectExpr> = Vec::new();
        detach_child(self, &mut pending);
        while let Some(mut node) = pending.pop() {
            detach_child(&mut node, &mut pending);
            // `node` is freed at the end of this iteration.  Its own child
            // is a leaf by now, so its drop cannot recurse back into the
            // spine.
        }
    }
}

/// Move `node`'s child (if it has one) into `pending`, leaving a leaf in its
/// place so that dropping `node` cannot recurse.  A child another
/// expression shares stays put: dropping `node` only releases its share.
fn detach_child(node: &mut SubjectExpr, pending: &mut Vec<SubjectExpr>) {
    let child = match node {
        SubjectExpr::PropertyChain { base, .. }
        | SubjectExpr::MethodCall { base, .. }
        | SubjectExpr::ArrayAccess { base, .. }
        | SubjectExpr::DqlAssociation { base, .. }
        | SubjectExpr::DqlBuilderAlias { base, .. } => base,
        SubjectExpr::CallExpr { callee, .. } => callee,
        SubjectExpr::This
        | SubjectExpr::SelfKw
        | SubjectExpr::StaticKw
        | SubjectExpr::Parent
        | SubjectExpr::Variable(_)
        | SubjectExpr::StaticMethodCall { .. }
        | SubjectExpr::StaticAccess { .. }
        | SubjectExpr::NewExpr { .. }
        | SubjectExpr::ClassName(_)
        | SubjectExpr::FunctionCall(_)
        | SubjectExpr::Closure(_)
        | SubjectExpr::Operator(_)
        | SubjectExpr::InlineArray { .. } => return,
    };
    if let Some(child) = Rc::get_mut(child) {
        pending.push(std::mem::replace(child, SubjectExpr::This));
    }
}

// ─── SubjectExpr parsing helpers ────────────────────────────────────────────

/// Split a DQL association path, `base.association`, at its last `.`: the
/// association is a name, and the base ends the way a subject does.  A PHP
/// subject has no `.` outside a string or a number, neither of which can
/// end it in front of a name.
///
/// Only the trailing name is scanned, so a subject that is not a DQL path
/// costs the length of its last name rather than of the whole text.
fn split_dql_association(subject: &str) -> Option<(&str, &str)> {
    let bytes = subject.as_bytes();
    let name_start = bytes.len() - bytes.iter().rev().take_while(|&&b| is_name_byte(b)).count();
    let dot = name_start.checked_sub(1)?;
    if bytes[dot] != b'.' || !bytes.get(name_start).is_some_and(|&b| starts_name_byte(b)) {
        return None;
    }
    let (base, association) = (&subject[..dot], &subject[name_start..]);
    base.ends_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | ')' | ']'))
        .then_some((base, association))
}

/// Split a query builder's DQL variable, `alias@base`, into the variable
/// and the builder.
fn split_dql_builder_alias(subject: &str) -> Option<(&str, &str)> {
    let bytes = subject.as_bytes();
    let at = bytes.iter().take_while(|&&b| is_name_byte(b)).count();
    if bytes.get(at) != Some(&b'@') || !bytes.first().is_some_and(|&b| starts_name_byte(b)) {
        return None;
    }
    let (alias, base) = (&subject[..at], &subject[at + 1..]);
    (!base.is_empty()).then_some((alias, base))
}

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn starts_name_byte(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

/// What is left to parse of a chain: a whole subject, or the callee of a
/// call (everything before its opening `(`).
#[derive(Clone, Copy)]
enum ChainStep<'a> {
    Subject(&'a str),
    Callee(&'a str),
    Done,
}

/// One link peeled off the outside of a chain, waiting for the expression
/// inside it to be built.
enum ChainLink<'a> {
    Call(&'a str),
    Method(&'a str),
    Property(&'a str),
    Index(Vec<BracketSegment>),
    DqlAssociation(&'a str),
    DqlBuilderAlias(&'a str),
}

impl ChainLink<'_> {
    fn wrap(self, inner: Rc<SubjectExpr>) -> SubjectExpr {
        match self {
            ChainLink::Call(args_text) => SubjectExpr::CallExpr {
                callee: inner,
                args_text: args_text.to_string(),
            },
            ChainLink::Method(method) => SubjectExpr::MethodCall {
                base: inner,
                method: method.to_string(),
            },
            ChainLink::Property(property) => SubjectExpr::PropertyChain {
                base: inner,
                property: property.to_string(),
            },
            ChainLink::Index(segments) => SubjectExpr::ArrayAccess {
                base: inner,
                segments,
            },
            ChainLink::DqlAssociation(association) => SubjectExpr::DqlAssociation {
                base: inner,
                association: association.to_string(),
            },
            ChainLink::DqlBuilderAlias(alias) => SubjectExpr::DqlBuilderAlias {
                base: inner,
                alias: alias.to_string(),
            },
        }
    }
}

/// Parse a subject or callee text into a [`SubjectExpr`].
///
/// A chain nests one variant per link, and a generated fluent chain has no
/// length bound, so this peels links off the outside in a loop and builds
/// the expression innermost first rather than recursing per link.  Each
/// step looks only at the link it peels (scanning back from the end of the
/// text, or forward over its first group), so a chain parses in time
/// linear in its length.
fn parse_chain(start: ChainStep<'_>) -> SubjectExpr {
    let mut links = Vec::new();
    let mut leaf = None;
    let mut step = start;
    loop {
        step = match step {
            ChainStep::Subject(subject) => subject_step(subject, &mut links, &mut leaf),
            ChainStep::Callee(call_body) => callee_step(call_body, &mut links, &mut leaf),
            ChainStep::Done => break,
        };
    }
    let leaf = leaf.unwrap_or_else(|| SubjectExpr::ClassName(String::new()));
    links
        .into_iter()
        .rev()
        .fold(leaf, |inner, link| link.wrap(Rc::new(inner)))
}

/// Parse `subject` the way [`SubjectExpr::parse`] does, sharing the parts it
/// has parsed before.
///
/// Peeling a link off a subject leaves another subject inside it (the
/// receiver of a call, the object of a property), and what is left parses
/// exactly as that text would on its own.  So every such text is first
/// offered to `known`, whose answer is taken as its whole parse, and each
/// one that had to be parsed is handed to `found` along with its parse,
/// innermost first, `subject` itself last.  A fluent chain whose prefixes
/// are all known then parses in the length of its last link.
pub(crate) fn parse_shared<'a>(
    subject: &'a str,
    known: &mut dyn FnMut(&'a str) -> Option<Rc<SubjectExpr>>,
    found: &mut dyn FnMut(&'a str, &Rc<SubjectExpr>),
) -> Rc<SubjectExpr> {
    let mut links = Vec::new();
    let mut leaf = None;
    let mut inner = None;
    // Each subject text met on the way in, with the number of links peeled
    // off before it.
    let mut subjects: Vec<(usize, &'a str)> = Vec::new();
    let mut step = ChainStep::Subject(subject);
    loop {
        step = match step {
            ChainStep::Subject(text) => {
                if let Some(parsed) = known(text) {
                    inner = Some(parsed);
                    break;
                }
                subjects.push((links.len(), text));
                subject_step(text, &mut links, &mut leaf)
            }
            ChainStep::Callee(call_body) => callee_step(call_body, &mut links, &mut leaf),
            ChainStep::Done => break,
        };
    }
    let mut node = inner
        .unwrap_or_else(|| Rc::new(leaf.unwrap_or_else(|| SubjectExpr::ClassName(String::new()))));
    let mut report = |peeled: usize, node: &Rc<SubjectExpr>| {
        while let Some(&(at, text)) = subjects.last()
            && at == peeled
        {
            subjects.pop();
            found(text, node);
        }
    };
    report(links.len(), &node);
    while let Some(link) = links.pop() {
        node = Rc::new(link.wrap(node));
        report(links.len(), &node);
    }
    node
}

/// Peel the outermost link off a subject: push the link and return what is
/// inside it, or store the leaf the subject ends in.
fn subject_step<'a>(
    subject: &'a str,
    links: &mut Vec<ChainLink<'a>>,
    leaf: &mut Option<SubjectExpr>,
) -> ChainStep<'a> {
    let subject = subject.trim();
    if let Some(step) = subject_head_step(subject, links, leaf) {
        return step;
    }

    // ── Call expression with array access: `$c->items()[]` ──────
    // When the subject ends in bracket segments right after a call,
    // parse as `ArrayAccess` with a `CallExpr` base.  This handles
    // patterns like `$c->items()[0]->`, `Collection::all()[0]->`, and
    // `getItems()[0]->`.  The part before the brackets must itself parse
    // as a call, or as an operator in parentheses (`($a + $b)[0]`).
    if subject.ends_with(']')
        && let Some((call_part, segments)) = split_call_array_access(subject)
    {
        let mark = links.len();
        links.push(ChainLink::Index(segments));
        match subject_head_step(call_part, links, leaf) {
            Some(step @ ChainStep::Callee(_)) => return step,
            Some(step) if matches!(leaf, Some(SubjectExpr::Operator(_))) => return step,
            _ => {
                links.truncate(mark);
                *leaf = None;
            }
        }
    }

    // ── Property chain whose last link is a plain name ─────────
    // The static-access and bracket-access branches below need a `::`
    // after the last arrow or a trailing `]`, so when neither is there
    // the property split is taken straight away; their own checks scan
    // the whole subject, which would cost a pass per link.
    if !subject.ends_with(')')
        && !subject.ends_with(']')
        && let Some((base, prop)) = split_last_arrow_raw(subject)
        && !prop.contains("::")
    {
        links.push(ChainLink::Property(prop));
        return ChainStep::Subject(base);
    }

    // ── `$var::member` — class-string variable static access ────
    // When a variable is followed by `::`, it holds a class-string
    // (e.g. `$cls = Pen::class; $cls::make()`).  Parse as
    // `StaticMethodCall` so that callable resolution can route
    // through `resolve_target_classes` with `DoubleColon` access.
    if subject.starts_with('$')
        && subject.contains("::")
        && !subject.ends_with(')')
        && let Some((var_part, member)) = subject.split_once("::")
        && !member.contains("->")
    {
        *leaf = Some(SubjectExpr::StaticMethodCall {
            class: var_part.to_string(),
            method: member.to_string(),
        });
        return ChainStep::Done;
    }

    // ── Enum case / static access: `ClassName::Member` ─────────
    // The last `::` splits it, since what is before it may hold others
    // (`self::$cls::LIMIT`, `(new Box(Foo::class))::LIMIT`).
    // Only match when there is no `->` after `::` (that would be a
    // chain like `ClassName::make()->prop`), and no bracket access
    // after it either: `self::$map['k']` is an element *of* the
    // static property, so it belongs to the array-access branch
    // below, which parses `self::$map` as its base.  Keeping it here
    // would look for a static member literally named `$map['k']`,
    // find nothing, and answer with the class itself.
    if !subject.starts_with('$')
        && subject.contains("::")
        && !subject.ends_with(')')
        && !subject.ends_with(']')
        && let Some((class_part, member)) = subject.rsplit_once("::")
        && !member.contains("->")
    {
        *leaf = Some(SubjectExpr::StaticAccess {
            class: class_part.to_string(),
            member: member.to_string(),
        });
        return ChainStep::Done;
    }

    // ── Variable/property with bracket access: `$var['key']`,
    //    `$this->cache[]`, `$obj->items['k']` ───────────────────
    // Must be checked before the property chain so that
    // `$this->cache[]` is parsed as `ArrayAccess { PropertyChain
    // { This, "cache" }, [ElementAccess] }` instead of
    // `PropertyChain { This, "cache[]" }`.
    if subject.contains('[')
        && subject.ends_with(']')
        && let Some(result) = parse_variable_array_access(subject)
    {
        *leaf = Some(result);
        return ChainStep::Done;
    }

    // ── Property chain (split at last depth-0 arrow) ───────────
    if let Some((base, prop)) = split_last_arrow_raw(subject) {
        links.push(ChainLink::Property(prop));
        return ChainStep::Subject(base);
    }

    // ── Bare variable: `$var` ──────────────────────────────────
    *leaf = Some(if subject.starts_with('$') {
        SubjectExpr::Variable(subject.to_string())
    } else {
        // ── Bare class name ────────────────────────────────────
        SubjectExpr::ClassName(subject.to_string())
    });
    ChainStep::Done
}

/// The subject forms recognised before any member access: keywords, DQL
/// paths, `new`, inline array literals, and calls.  `None` when the subject
/// is none of them.
fn subject_head_step<'a>(
    subject: &'a str,
    links: &mut Vec<ChainLink<'a>>,
    leaf: &mut Option<SubjectExpr>,
) -> Option<ChainStep<'a>> {
    let done = |leaf: &mut Option<SubjectExpr>, expr| {
        *leaf = Some(expr);
        Some(ChainStep::Done)
    };
    if subject.is_empty() {
        return done(leaf, SubjectExpr::ClassName(String::new()));
    }

    // ── Keywords ────────────────────────────────────────────────
    match subject {
        "$this" => return done(leaf, SubjectExpr::This),
        "self" => return done(leaf, SubjectExpr::SelfKw),
        "static" => return done(leaf, SubjectExpr::StaticKw),
        "parent" => return done(leaf, SubjectExpr::Parent),
        _ => {}
    }

    // ── A DQL association path: `base.association` ─────────────
    if let Some((base, association)) = split_dql_association(subject) {
        links.push(ChainLink::DqlAssociation(association));
        return Some(ChainStep::Subject(base));
    }

    // ── A query builder's DQL variable: `alias@base` ───────────
    if let Some((alias, base)) = split_dql_builder_alias(subject) {
        links.push(ChainLink::DqlBuilderAlias(alias));
        return Some(ChainStep::Subject(base));
    }

    // ── `new ClassName(…)` or `(new ClassName(…))` ──────────────
    if let Some(class_name) = parse_new_expression_class(subject) {
        return done(leaf, SubjectExpr::NewExpr { class_name });
    }

    // ── `($a * $b)`, `((object) $row)`: an operator's value ─────
    if let Some(operation) = parenthesized_operator(subject) {
        return done(leaf, SubjectExpr::Operator(operation.to_string()));
    }

    // ── `(new ClassName(args))`: the call inside the parentheses ─
    if subject.starts_with("(new ")
        && find_matching_forward(subject, 0, b'(', b')') == Some(subject.len() - 1)
    {
        return Some(ChainStep::Subject(&subject[1..subject.len() - 1]));
    }

    // ── Inline array literal with index: `[expr][0]` ───────────
    if subject.starts_with('[')
        && subject.contains("][")
        && let Some(result) = parse_inline_array(subject)
    {
        return done(leaf, result);
    }

    // ── Call expression: ends with `)` ──────────────────────────
    // Must be checked before property chains so that
    // `$this->getFactory()` is parsed as a call, not a property.
    if subject.ends_with(')')
        && let Some((call_body, args_text)) = split_call_subject_raw(subject)
    {
        links.push(ChainLink::Call(args_text));
        return Some(ChainStep::Callee(call_body));
    }

    None
}

/// Parse one step of the callee portion of a call expression (everything
/// before the opening `(`).
///
/// This distinguishes instance method calls (`base->method`), static
/// method calls (`Class::method`), constructor calls (`new Class`),
/// and bare function names.
fn callee_step<'a>(
    call_body: &'a str,
    links: &mut Vec<ChainLink<'a>>,
    leaf: &mut Option<SubjectExpr>,
) -> ChainStep<'a> {
    let call_body = call_body.trim();

    // ── First-class callable invocation: `Foo::method(...)()` ───
    // When a first-class callable like `method(...)` is immediately
    // invoked, the return type equals the original method's return
    // type.  Strip the trailing `(...)` so the callee resolves as a
    // normal method/function call.
    let call_body = call_body.strip_suffix("(...)").unwrap_or(call_body);

    // ── Parenthesized expression: `($this->prop)`, `($var)` ─────
    // Strip balanced outer parens so the inner expression is parsed
    // normally.  This handles `($this->formatter)()` etc.
    // Only strip when the opening `(` at position 0 matches the
    // closing `)` at the end (i.e. the entire string is one
    // parenthesized group, not something like `(foo)(bar)`).
    if call_body.starts_with('(')
        && find_matching_forward(call_body, 0, b'(', b')') == Some(call_body.len() - 1)
    {
        let inner = &call_body[1..call_body.len() - 1];
        if crate::completion::source::helpers::closure_literal_parts(inner).is_some() {
            *leaf = Some(SubjectExpr::Closure(inner.trim().to_string()));
            return ChainStep::Done;
        }
        // The value being invoked is the object a `new` built, not the
        // `new` itself, whose call is the constructor's.
        if let Some(class_name) = parse_new_expression_class(inner) {
            *leaf = Some(SubjectExpr::CallExpr {
                callee: Rc::new(SubjectExpr::NewExpr { class_name }),
                args_text: String::new(),
            });
            return ChainStep::Done;
        }
        if let Some(callable) = parse_callable_literal(inner) {
            *leaf = Some(callable);
            return ChainStep::Done;
        }
        if let Some(operation) = parenthesized_operator(call_body) {
            *leaf = Some(SubjectExpr::Operator(operation.to_string()));
            return ChainStep::Done;
        }
        return ChainStep::Subject(inner);
    }

    // ── Array or string callable: `[$object, 'method']`, `'strlen'`
    if let Some(callable) = parse_callable_literal(call_body) {
        *leaf = Some(callable);
        return ChainStep::Done;
    }

    // ── Instance method: `base->method` ─────────────────────────
    // The last `->` at depth 0 (outside parens).  A `new` with a chain
    // after its constructor (`new Decimal($x)->toFixed(2)`) is a method
    // call too, not a bare `new` expression.  A `::` after the arrow makes
    // it a static call on what the chain holds (`$this->cls::make`).
    if let Some((base, method)) = split_last_arrow_raw(call_body)
        && (method.starts_with('{') || !method.contains("::"))
    {
        links.push(ChainLink::Method(method));
        return ChainStep::Subject(base);
    }

    *leaf = Some(callee_leaf(call_body));
    ChainStep::Done
}

/// A callee with no member access left in it.
fn callee_leaf(call_body: &str) -> SubjectExpr {
    // ── `new ClassName` ─────────────────────────────────────────
    // An arrow only inside the constructor arguments still keeps this
    // from being read as a `new`.
    if let Some(end) = call_body
        .strip_prefix("new ")
        .and_then(parenthesized_class_end)
    {
        return SubjectExpr::NewExpr {
            class_name: call_body["new ".len()..][..end].to_string(),
        };
    }
    if call_body.starts_with("new ")
        && !call_body.contains("->")
        && let Some(class_name) = call_body
            .strip_prefix("new ")
            .map(str::trim)
            .filter(|s| !s.trim_start_matches('\\').is_empty())
    {
        // Strip trailing parens content if any (e.g. from `(new Foo(…))`)
        let clean = class_name
            .find(|c: char| c == '(' || c.is_whitespace())
            .map_or(class_name, |pos| &class_name[..pos]);
        return SubjectExpr::NewExpr {
            class_name: clean.to_string(),
        };
    }

    // ── Static method: `Class::method` ──────────────────────────
    if let Some(pos) = call_body.rfind("::") {
        let class_part = &call_body[..pos];
        let method_name = &call_body[pos + 2..];
        return SubjectExpr::StaticMethodCall {
            class: class_part.to_string(),
            method: method_name.to_string(),
        };
    }

    // ── Bare variable: `$fn` ────────────────────────────────────
    if call_body.starts_with('$') {
        return SubjectExpr::Variable(call_body.to_string());
    }

    // ── Bare function name ──────────────────────────────────────
    SubjectExpr::FunctionCall(call_body.to_string())
}

/// Split a subject at the **last** `->` or `?->` at depth 0.
///
/// Returns `(base, property)` or `None` if no arrow is found.
/// Arrows inside brackets or quotes are ignored.
///
/// Scans from the end, so the cost is the length of the last link rather
/// than of the whole subject: parsing a chain splits it once per link, and
/// a scan from the front would make that quadratic in the chain's length.
pub(crate) fn split_last_arrow_raw(subject: &str) -> Option<(&str, &str)> {
    let bytes = subject.as_bytes();
    let arrow_end = scan_top_level_backward(bytes, |bytes, i| {
        if bytes[i] == b'>' && i > 0 && bytes[i - 1] == b'-' {
            ScanStep::Stop
        } else {
            ScanStep::Skip(1)
        }
    })?;
    let arrow_start = if arrow_end > 1 && bytes[arrow_end - 2] == b'?' {
        arrow_end - 2
    } else {
        arrow_end - 1
    };
    let prop_start = arrow_end + 1;
    if prop_start >= subject.len() {
        return None;
    }
    let base = &subject[..arrow_start];
    let prop = &subject[prop_start..];
    if base.is_empty() || prop.is_empty() {
        return None;
    }
    Some((base, prop))
}

/// Split a call expression at the matching `(` for the trailing `)`.
///
/// Returns `(call_body, args_text)` where `call_body` is the expression
/// before `(` and `args_text` is the trimmed content between `(` and `)`.
pub(crate) fn split_call_subject_raw(subject: &str) -> Option<(&str, &str)> {
    let inner = subject.strip_suffix(')')?;
    let open = find_matching_backward(subject, inner.len(), b'(', b')')?;
    let call_body = &inner[..open];
    let args_text = inner[open + 1..].trim();
    if call_body.is_empty() {
        return None;
    }
    Some((call_body, args_text))
}

/// The text that stands for the anonymous class whose body opens at `offset`
/// in the file: PHP that parses as one, naming in a comment the
/// [`ClassInfo`](crate::types::ClassInfo) the parser made of the real one.
pub(crate) fn anonymous_class_text(offset: u32) -> String {
    format!(
        "{ANONYMOUS_CLASS_OPEN}{}{offset}{ANONYMOUS_CLASS_CLOSE}",
        crate::types::ANONYMOUS_CLASS_PREFIX
    )
}

/// The name of the class `text` stands for, when it is one
/// [`anonymous_class_text`] wrote.
pub(crate) fn anonymous_class_name(text: &str) -> Option<&str> {
    text.strip_prefix(ANONYMOUS_CLASS_OPEN)?
        .strip_suffix(ANONYMOUS_CLASS_CLOSE)
        .filter(|name| {
            name.strip_prefix(crate::types::ANONYMOUS_CLASS_PREFIX)
                .is_some_and(|offset| offset.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// `text` as it is shown to a user, without the names
/// [`anonymous_class_text`] put in it.
pub(crate) fn spell_anonymous_classes(text: &str) -> std::borrow::Cow<'_, str> {
    let mut spelled = std::borrow::Cow::Borrowed(text);
    while let Some(open) = spelled.find(ANONYMOUS_CLASS_OPEN)
        && let Some(len) = spelled[open..].find(ANONYMOUS_CLASS_CLOSE)
    {
        let close = open + len + ANONYMOUS_CLASS_CLOSE.len();
        spelled
            .to_mut()
            .replace_range(open..close, "new class { … }");
    }
    spelled
}

const ANONYMOUS_CLASS_OPEN: &str = "new class {/*";
const ANONYMOUS_CLASS_CLOSE: &str = "*/}";

/// The operator or cast expression that `text` is, when one pair of
/// parentheses wraps all of it.
fn parenthesized_operator(text: &str) -> Option<&str> {
    if !text.starts_with('(') || find_matching_forward(text, 0, b'(', b')') != Some(text.len() - 1)
    {
        return None;
    }
    let inner = text[1..text.len() - 1].trim();
    crate::type_engine::call_resolution::is_operator_text(inner).then_some(inner)
}

/// Whether the class a [`SubjectExpr::NewExpr`] names is only known from a
/// value: `new $class` or `new ($job->class())`.
pub(crate) fn names_class_at_runtime(class_name: &str) -> bool {
    class_name.starts_with(['$', '('])
}

/// The end of the parenthesised class expression `rest`, the text after
/// `new `, starts with: `($job->class())` in `($job->class())($id)`.
fn parenthesized_class_end(rest: &str) -> Option<usize> {
    rest.starts_with('(')
        .then(|| find_matching_forward(rest, 0, b'(', b')'))
        .flatten()
        .map(|close| close + 1)
}

/// Parse a `new ClassName` or `(new ClassName(…))` expression and extract
/// the class name.
pub(crate) fn parse_new_expression_class(s: &str) -> Option<String> {
    // Strip outer parentheses, when the opening one is closed by the last
    // character: `(new R())->all()` starts and ends with one, but it is a
    // call on the parenthesised `new`, not the `new` itself.
    let inner =
        if s.starts_with('(') && find_matching_forward(s, 0, b'(', b')') == Some(s.len() - 1) {
            &s[1..s.len() - 1]
        } else {
            s
        };
    let rest = inner.trim().strip_prefix("new ")?;
    let rest = rest.trim_start();
    let parenthesized = parenthesized_class_end(rest);
    let end = parenthesized.unwrap_or_else(|| {
        rest.find(|c: char| c == '(' || c.is_whitespace())
            .unwrap_or(rest.len())
    });

    // If there is a `->` chain after the constructor call (e.g.
    // `new Decimal($x)->toFixed(2)`), bail out so that the call
    // expression / property chain parsers handle the full expression.
    // Also bail out when the constructor has non-empty arguments so
    // that the `CallExpr` parser preserves them for template inference
    // (e.g. `new C("foo")` should become `CallExpr { callee: NewExpr, args_text }`).
    if let Some(paren_start) = rest[end..].find('(') {
        let after_class = &rest[end + paren_start..];
        if let Some(close) = find_matching_forward(after_class, 0, b'(', b')') {
            let remainder = after_class[close + 1..].trim_start();
            if remainder.starts_with("->") {
                return None;
            }
            // Non-empty constructor args: bail out so CallExpr
            // parser wraps NewExpr and preserves the arguments.
            let args_inner = &after_class[1..close];
            if !args_inner.trim().is_empty() {
                return None;
            }
        }
    } else {
        // No opening paren found — check for `->` after the class name.
        let after_name = rest[end..].trim_start();
        if after_name.starts_with("->") {
            return None;
        }
    }

    // A leading `\` stays: it marks an explicit global reference, which
    // resolving the bare name inside a namespace would lose.
    let class_name = &rest[..end];
    if parenthesized.is_some() {
        return Some(class_name.to_string());
    }
    // `new $class` names its class through a variable, and `new class`
    // (unprefixed) opens an anonymous class.
    let is_variable = class_name.starts_with('$');
    let bare = class_name
        .strip_prefix('\\')
        .or_else(|| class_name.strip_prefix('$'))
        .unwrap_or(class_name);
    if bare.is_empty()
        || (!is_variable && bare == "class")
        || !bare
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '\\')
    {
        return None;
    }
    Some(class_name.to_string())
}

/// Parse a variable with bracket access like `$var['key'][0]`.
fn parse_variable_array_access(subject: &str) -> Option<SubjectExpr> {
    let first_bracket = subject.find('[')?;
    let base_var = &subject[..first_bracket];
    if base_var.len() < 2 {
        return None;
    }

    let mut segments = Vec::new();
    let mut rest = &subject[first_bracket..];

    while rest.starts_with('[') {
        let close = find_matching_forward(rest, 0, b'[', b']')?;
        let inner = rest[1..close].trim();

        segments.push(classify_bracket_inner(inner));

        rest = &rest[close + 1..];
    }

    if segments.is_empty() {
        return None;
    }

    let mut result = SubjectExpr::ArrayAccess {
        base: Rc::new(SubjectExpr::parse(base_var)),
        segments,
    };

    // Handle interleaved property-arrow and bracket access patterns.
    // After consuming the first set of bracket segments, there may be
    // a continuation like `->activities[]` (or `?->prop['key']`).
    // Build up the result by alternating PropertyChain and ArrayAccess
    // nodes until the remaining text is consumed.
    while !rest.is_empty() {
        let arrow_len = if rest.starts_with("?->") {
            3
        } else if rest.starts_with("->") {
            2
        } else {
            // Unexpected continuation — bail out with what we have.
            break;
        };

        let after_arrow = &rest[arrow_len..];
        if after_arrow.is_empty() {
            break;
        }

        // Find where the property name ends (at the next `[` or end).
        let prop_end = after_arrow.find('[').unwrap_or(after_arrow.len());
        let prop_name = &after_arrow[..prop_end];
        if prop_name.is_empty() {
            break;
        }

        // PropertyChain doesn't distinguish `->` from `?->` — the operator
        // is already encoded in `to_subject_text` via the base's text, and
        // the resolver handles both equally.
        result = SubjectExpr::PropertyChain {
            base: Rc::new(result),
            property: prop_name.to_string(),
        };

        rest = &after_arrow[prop_end..];

        // If the property is followed by bracket segments, consume them.
        if rest.starts_with('[') {
            let mut new_segments = Vec::new();
            while rest.starts_with('[') {
                let Some(close) = find_matching_forward(rest, 0, b'[', b']') else {
                    break;
                };
                let inner = rest[1..close].trim();
                new_segments.push(classify_bracket_inner(inner));
                rest = &rest[close + 1..];
            }
            if !new_segments.is_empty() {
                result = SubjectExpr::ArrayAccess {
                    base: Rc::new(result),
                    segments: new_segments,
                };
            }
        }
    }

    Some(result)
}

/// Split a call expression followed by bracket access (`$c->items()[]`,
/// `Collection::all()[0]`, `getItems()['k']`) into the call and its bracket
/// segments in left-to-right order.
///
/// The segments are peeled off the end, so only the trailing brackets are
/// scanned.  `None` when the subject does not end in bracket segments that
/// directly follow a `)`.
fn split_call_array_access(subject: &str) -> Option<(&str, Vec<BracketSegment>)> {
    let mut segments = Vec::new();
    let mut call_part = subject;
    while call_part.ends_with(']') {
        let open = find_matching_backward(call_part, call_part.len() - 1, b'[', b']')?;
        segments.push(classify_bracket_inner(
            call_part[open + 1..call_part.len() - 1].trim(),
        ));
        call_part = &call_part[..open];
    }
    if segments.is_empty() || !call_part.ends_with(')') {
        return None;
    }
    segments.reverse();
    Some((call_part, segments))
}

/// Parse a callee that is one array or string literal and nothing else.
fn parse_callable_literal(text: &str) -> Option<SubjectExpr> {
    let text = text.trim();
    match text.as_bytes().first()? {
        b'[' => parse_array_literal(text),
        b'\'' | b'"' => SubjectExpr::parse_string_callee(text),
        _ => None,
    }
}

/// Parse a text that is one array literal and nothing else: `[expr1, expr2]`.
fn parse_array_literal(text: &str) -> Option<SubjectExpr> {
    if find_matching_forward(text, 0, b'[', b']')? != text.len() - 1 {
        return None;
    }
    Some(SubjectExpr::InlineArray {
        elements: inline_array_elements(&text[1..text.len() - 1]),
        index_segments: Vec::new(),
    })
}

/// The element texts between the brackets of an array literal.
fn inline_array_elements(inner: &str) -> Vec<String> {
    split_top_level_commas(inner)
        .into_iter()
        .map(trim_php_trivia)
        // A comment after a trailing comma leaves an empty final element.
        .filter(|element| !element.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parse an inline array literal with index access: `[expr1, expr2][0]`.
///
/// `None` when anything follows the index: `[$a][0]->name()` is a call on
/// the entry, not the entry.
fn parse_inline_array(subject: &str) -> Option<SubjectExpr> {
    let split_pos = find_matching_forward(subject, 0, b'[', b']')?;
    if !subject[split_pos + 1..].starts_with('[') {
        return None;
    }
    let elements = inline_array_elements(&subject[1..split_pos]);

    // Parse the bracket segments after the literal.
    let index_part = &subject[split_pos + 1..];
    let mut index_segments = Vec::new();
    let mut rest = index_part;
    while rest.starts_with('[') {
        let close = find_matching_forward(rest, 0, b'[', b']')?;
        let idx_inner = rest[1..close].trim();
        index_segments.push(classify_bracket_inner(idx_inner));
        rest = &rest[close + 1..];
    }
    if !rest.is_empty() {
        return None;
    }

    Some(SubjectExpr::InlineArray {
        elements,
        index_segments,
    })
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
#[path = "subject_expr_tests.rs"]
mod tests;

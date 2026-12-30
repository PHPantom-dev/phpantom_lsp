//! Which static properties a call writes.
//!
//! A static property is no object's state, so nothing at a call site says
//! that `Box::reset()` assigns `Store::$value`: only the bodies the call
//! runs do.  They are read here, following the calls each one makes to the
//! method it inherits or gets from a trait, to another class by name and
//! to a function, so the walker can forget what it knew about exactly the
//! properties written.
//!
//! The bodies are read when a call is made while such a property is
//! narrowed and may still be read (`forward_walk::static_reads`), which is
//! rare, instead of a list of calls being kept for every method in the
//! project.  Most say what they need to as written; only one that calls a
//! method on an object other than `$this` is walked with the forward
//! walker, for the class of that object.  In code that hands many objects
//! around, most of the project is reached from any one call, so what is
//! read stays in the [`StaticWriteStore`] for every other file.
//!
//! [`StaticWriteStore`]: super::static_write_store::StaticWriteStore
//!
//! The bodies of an installed package are walked only for a property whose
//! class they could name: one of the package's own, or of a package it
//! depends on.  Following every object a framework hands around reaches
//! most of it from any one call.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

use crate::Backend;
use crate::atom::{Atom, AtomMap, atom, atom_bytes, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::scope_collector::ScopeBody;
use crate::type_engine::BoundedInference::ObjectCalls;
use crate::type_engine::type_ops::condition_facts::key_reads_variable;
use crate::types::{
    ANONYMOUS_CLASS_PREFIX, ClassInfo, ClassLikeKind, FileContext, FunctionInfo, MethodInfo,
    Visibility,
};

// ─── What one body says ─────────────────────────────────────────────────────

/// The class a static access or a call in a body names.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ClassRef {
    SelfClass,
    /// `static`, or the object `$this` is.
    Static,
    Parent,
    /// A class written by name, as an FQN.
    Named(Atom),
    /// One only known at runtime (`$class::$value = …`).
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
enum BodyCall {
    Method {
        class: ClassRef,
        name: Atom,
    },
    /// A function as written, and where, for the importing file to resolve.
    Function {
        name: Atom,
        offset: u32,
    },
}

/// The static properties one body writes itself, and the calls it makes
/// that may write more.
///
/// What a closure or arrow function in it does counts: the body usually
/// defines one to run it (`array_map`, a callback).  Nested classes and
/// named functions do not run when the body does.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BodyStatics {
    /// The class and the name, without the `$`, of each property written.
    /// `None` is a name only known at runtime (`static::$$name = …`).
    writes: Vec<(ClassRef, Option<Atom>)>,
    calls: Vec<BodyCall>,
    /// Whether it calls a method on an object other than `$this`, whose
    /// class only a walk of the body knows.
    pub(crate) calls_objects: bool,
    /// What it does to the properties of `$this`, `None` when it may do
    /// anything to them.
    this: Option<ThisBody>,
    /// Whether it hands `$this` to code that may run later, or keep it: a
    /// closure using it, a callable to one of its methods, `$this` passed
    /// along or stored.
    hands_out_this: bool,
}

/// How a body may change one property of `$this`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PropertyWrite {
    /// Assigned, unset, incremented, written into, or handed to a call
    /// that may take it by reference.
    pub(crate) assigned: bool,
    /// Appended to with `.=`, which leaves a string.
    pub(crate) appended: bool,
    /// Read, so the object it holds may have been changed through it.
    pub(crate) reached: bool,
    /// Written by the body itself, rather than only handed to a call that
    /// may take it by reference.
    written: bool,
}

impl PropertyWrite {
    const ASSIGNED: Self = Self {
        assigned: true,
        appended: false,
        reached: false,
        written: true,
    };
    const APPENDED: Self = Self {
        assigned: false,
        appended: true,
        reached: false,
        written: true,
    };
    const REACHED: Self = Self {
        assigned: false,
        appended: false,
        reached: true,
        written: false,
    };
    /// Handed to a call the scan does not follow, which may take it by
    /// reference.
    const PASSED: Self = Self {
        assigned: true,
        appended: false,
        reached: false,
        written: false,
    };

    fn join(self, other: Self) -> Self {
        Self {
            assigned: self.assigned || other.assigned,
            appended: self.appended || other.appended,
            reached: self.reached || other.reached,
            written: self.written || other.written,
        }
    }
}

/// A write to a property of an object that a property of `$this` holds
/// (`$this->ctx->leaf->n = 1`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct ThroughWrite {
    /// The path written, from `$this` on (`ctx->leaf->n`).
    path: Atom,
    /// Whether what is written is somewhere beneath `path` rather than
    /// `path` itself, because an index or a computed name on the way there
    /// means nothing outside the body (`$this->items[$i]->n`).
    beneath: bool,
}

impl ThroughWrite {
    /// The write to `target`, `None` when it is not one through a property
    /// of `$this`.
    fn of(target: &Expression<'_>) -> Option<Self> {
        // Outermost first.
        let mut names: Vec<&str> = Vec::new();
        let mut beneath = false;
        let mut target = target;
        loop {
            let (object, selector) = match target {
                Expression::Variable(_) if is_this(target) => break,
                Expression::Parenthesized(inner) => {
                    target = inner.expression;
                    continue;
                }
                Expression::ArrayAccess(ArrayAccess { array, .. })
                | Expression::ArrayAppend(ArrayAppend { array, .. }) => {
                    // An index at the end writes an entry of the property.
                    beneath |= !names.is_empty();
                    names.clear();
                    target = array;
                    continue;
                }
                Expression::Access(Access::Property(pa)) => (pa.object, &pa.property),
                Expression::Access(Access::NullSafeProperty(pa)) => (pa.object, &pa.property),
                _ => return None,
            };
            match selector {
                ClassLikeMemberSelector::Identifier(ident) => {
                    names.push(bytes_to_str(ident.value));
                }
                _ => {
                    beneath = true;
                    names.clear();
                }
            }
            target = object;
        }
        names.reverse();
        (!names.is_empty()).then(|| Self {
            path: atom(&names.join("->")),
            beneath,
        })
    }

    /// Whether what the scope holds for `key`, a path from the property
    /// `prop` of `receiver`, may be stale after the write.
    fn changes(&self, receiver: &str, prop: &str, key: &str) -> bool {
        // What a method of the held object returns may read any of it.
        let through_prop = self
            .path
            .strip_prefix(prop)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("->"));
        if through_prop && key.contains('(') {
            return true;
        }
        let written = format!("{receiver}->{}", self.path);
        if key == written {
            return !self.beneath;
        }
        key_reads_variable(key, &written)
    }
}

/// Add the writes in `more` that `writes` does not have yet.
fn add_through_writes(writes: &mut Vec<ThroughWrite>, more: &[ThroughWrite]) {
    for write in more {
        if !writes.contains(write) {
            writes.push(*write);
        }
    }
}

/// The properties of `$this` that a call may change.
#[derive(Debug, Default)]
pub(crate) struct WrittenProperties {
    /// Each property the call may change, and how.  One listed with no
    /// change is one the call leaves alone.
    props: Vec<(Atom, PropertyWrite)>,
    /// Whether a property not listed may have been assigned.
    unlisted: bool,
    /// What code outside the class can do to the properties only the
    /// class's own code writes, when that has not been worked out: it takes
    /// reading every method of the class, which only a scope holding one of
    /// those properties needs.  Until then they read as assigned.
    pending: Option<Pending>,
    /// Whether a body the call runs writes a property of `$this` itself,
    /// rather than only reading one or handing it to code that may.
    bodies_write: bool,
    /// What those bodies write in the objects the properties hold.
    through: Vec<ThroughWrite>,
}

/// See [`WrittenProperties::pending`].
#[derive(Debug, PartialEq)]
struct Pending {
    /// The object's class.
    class: Atom,
    /// The private properties, and the protected ones of a final class
    /// that it declares itself.
    props: Vec<Atom>,
    /// Whether an override may run, which can call any method of the class
    /// rather than only what it handed out.
    overridable: bool,
}

impl WrittenProperties {
    /// How the call may change the property `prop`.
    pub(crate) fn get(&self, prop: &str) -> PropertyWrite {
        let listed = match self.props.iter().find(|(p, _)| p.as_str() == prop) {
            Some((_, write)) => *write,
            None if self.unlisted => PropertyWrite::ASSIGNED,
            None => PropertyWrite::default(),
        };
        match &self.pending {
            Some(pending) if pending.props.iter().any(|p| p.as_str() == prop) => {
                listed.join(PropertyWrite::ASSIGNED)
            }
            _ => listed,
        }
    }

    /// Whether the call may change some property other than `prop`.
    pub(crate) fn changes_other_than(&self, prop: &str) -> bool {
        self.unlisted
            || self.pending.is_some()
            || self
                .props
                .iter()
                .any(|(p, w)| p.as_str() != prop && *w != PropertyWrite::default())
    }

    /// Whether a body the call runs writes a property of `$this` itself.
    pub(crate) fn bodies_write(&self) -> bool {
        self.bodies_write
    }

    /// Whether a body the call runs writes what `key`, a path from the
    /// property `prop` of `receiver`, reads in an object held there.
    pub(crate) fn writes_through(&self, receiver: &str, prop: &str, key: &str) -> bool {
        self.through.iter().any(|w| w.changes(receiver, prop, key))
    }

    /// Only what the bodies write in the objects the properties hold,
    /// `None` when they write nothing there.
    pub(crate) fn only_through(&self) -> Option<Self> {
        (!self.through.is_empty()).then(|| Self {
            through: self.through.clone(),
            ..Self::default()
        })
    }

    /// Whether a property not listed may have been assigned.
    pub(crate) fn unlisted(&self) -> bool {
        self.unlisted
    }

    /// The listed properties the call may change.
    pub(crate) fn changed(&self) -> impl Iterator<Item = &str> {
        let pending = self.pending.iter().flat_map(|p| p.props.iter());
        self.props
            .iter()
            .filter(|(_, w)| *w != PropertyWrite::default())
            .map(|(p, _)| p)
            .chain(pending)
            .map(|p| p.as_str())
    }

    /// What either of two calls may change.
    pub(crate) fn join(&self, other: &Self) -> Self {
        let mut props: Vec<(Atom, PropertyWrite)> = Vec::new();
        let names = self
            .props
            .iter()
            .chain(other.props.iter())
            .map(|(p, _)| *p)
            .chain(self.pending.iter().flat_map(|p| p.props.iter().copied()))
            .chain(other.pending.iter().flat_map(|p| p.props.iter().copied()));
        for prop in names {
            if !props.iter().any(|(p, _)| *p == prop) {
                props.push((prop, self.get(&prop).join(other.get(&prop))));
            }
        }
        let mut through = self.through.clone();
        add_through_writes(&mut through, &other.through);
        // Pending properties read as assigned in the join: settling two
        // classes' at once is not worth it.
        Self {
            props,
            unlisted: self.unlisted || other.unlisted,
            pending: None,
            bodies_write: self.bodies_write || other.bodies_write,
            through,
        }
    }
}

/// `writes` with what code outside the class can do to the properties only
/// the class's own code writes worked out, when `narrowed` names one of
/// them.  `None` when the class hands `$this` out, so that such code may
/// write any of them, or a method cannot be read.
pub(crate) fn settle_this_writes<'a>(
    backend: &Backend,
    writes: ThisWrites,
    mut narrowed: impl Iterator<Item = &'a str>,
) -> Option<ThisWrites> {
    let Some(pending) = &writes.pending else {
        return Some(writes);
    };
    if !narrowed.any(|prop| pending.props.iter().any(|p| p.as_str() == prop)) {
        return Some(writes);
    }
    let _memo = with_static_write_memo(crate::type_engine::MemoScope::Shared);
    let class = backend.find_or_load_receiver_class(&Fqn::new(&pending.class))?;
    if class_hands_out_this(backend, &class)? {
        return None;
    }
    let exposed = if pending.overridable {
        exposed_private_writes(backend, &class)?
    } else {
        Rc::from([])
    };
    let mut props = writes.props.clone();
    for &name in &pending.props {
        let write = exposed
            .iter()
            .find(|(p, _)| *p == name)
            .map_or_else(PropertyWrite::default, |(_, w)| *w);
        add_property_write(&mut props, name, write);
    }
    Some(Rc::new(WrittenProperties {
        props,
        unlisted: writes.unlisted,
        pending: None,
        bodies_write: writes.bodies_write,
        through: writes.through.clone(),
    }))
}

/// The properties of `$this` that a call may change.
pub(crate) type ThisWrites = Rc<WrittenProperties>;

/// Add `write` of `prop` to `writes`.
fn add_property_write(writes: &mut Vec<(Atom, PropertyWrite)>, prop: Atom, write: PropertyWrite) {
    match writes.iter_mut().find(|(p, _)| *p == prop) {
        Some((_, existing)) => *existing = existing.join(write),
        None => writes.push((prop, write)),
    }
}

/// What a body does to `$this`, when nothing in it lets `$this` reach code
/// it does not show.
#[derive(Clone, Debug, Default, PartialEq)]
struct ThisBody {
    writes: Vec<(Atom, PropertyWrite)>,
    through: Vec<ThroughWrite>,
    /// The methods it calls that may run on `$this`: through `$this->`, and
    /// through a class name, `self::`, `static::` or `parent::`.
    calls: Vec<(ClassRef, Atom)>,
    /// Whether it runs code outside the class: a function, a method of
    /// another object, a constructor.  Code that holds the object may
    /// write what is visible to it.
    outside: bool,
}

/// What [`Collector`] gathers about `$this` while it reads a body.
#[derive(Default)]
struct ThisScan {
    body: ThisBody,
    /// Something in the body may hand `$this` or one of its properties to
    /// code the scan cannot see.
    escapes: bool,
    /// How often `$this` is written, and how often in a place that does
    /// not let it escape (`$this->prop`, `$this->method()`, `return
    /// $this`).
    seen: u32,
    contained: u32,
    /// How often it is cloned, which copies it without handing it out.
    cloned: u32,
    /// How many closures bound to `$this` the walk is inside.
    closures: u32,
    /// Something in the body hands `$this` to code that may run later: a
    /// closure using it, a callable to one of its methods.
    hands_out: bool,
}

impl BodyStatics {
    /// Read `body`, with `resolve_class` giving the FQN of the class name
    /// written at an offset.
    pub(crate) fn of(
        body: ScopeBody<'_, '_>,
        resolve_class: &dyn Fn(&str, u32) -> String,
    ) -> BodyStatics {
        let mut collector = Collector {
            found: BodyStatics::default(),
            resolve_class,
            this: ThisScan::default(),
        };
        body.walk_with(&BodyWalker, &mut collector);
        let this = collector.this;
        collector.found.hands_out_this = this.hands_out || this.seen > this.contained + this.cloned;
        collector.found.this = (!this.escapes && this.seen <= this.contained).then_some(this.body);
        collector.found
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.writes.is_empty() && self.calls.is_empty() && !self.calls_objects
    }
}

struct Collector<'r> {
    found: BodyStatics,
    resolve_class: &'r dyn Fn(&str, u32) -> String,
    this: ThisScan,
}

/// What writing to an expression reaches.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    /// A local variable, or an element of one.
    Local,
    /// A static property, or an element of one.
    Static,
    /// The property of `$this` with this name.
    Property(Atom),
    /// An element of that property.
    Element(Atom),
    /// The property of an object held in that property.
    Through(Atom),
    /// Anything else.
    Other,
}

impl Target {
    fn of(expr: &Expression<'_>) -> Target {
        match expr {
            Expression::Parenthesized(inner) => Target::of(inner.expression),
            Expression::Variable(Variable::Direct(dv)) if dv.name != b"$this" => Target::Local,
            Expression::ArrayAccess(access) => Target::of(access.array).element(),
            Expression::ArrayAppend(append) => Target::of(append.array).element(),
            Expression::Access(Access::Property(pa)) => Target::property(pa.object, &pa.property),
            Expression::Access(Access::NullSafeProperty(pa)) => {
                Target::property(pa.object, &pa.property)
            }
            Expression::Access(Access::StaticProperty(sp))
                if matches!(sp.property, Variable::Direct(_)) =>
            {
                Target::Static
            }
            _ => Target::Other,
        }
    }

    fn element(self) -> Target {
        match self {
            Target::Property(prop) => Target::Element(prop),
            other => other,
        }
    }

    fn property(object: &Expression<'_>, selector: &ClassLikeMemberSelector<'_>) -> Target {
        if is_this(crate::parser::unwrap_parens(object)) {
            return match selector {
                ClassLikeMemberSelector::Identifier(ident) => {
                    Target::Property(atom_bytes(ident.value))
                }
                _ => Target::Other,
            };
        }
        match Target::of(object) {
            Target::Property(prop) | Target::Element(prop) | Target::Through(prop) => {
                Target::Through(prop)
            }
            _ => Target::Other,
        }
    }
}

/// Builtins that change nothing they are handed.
const PURE_BUILTINS: &[&str] = &[
    "abs",
    "array_key_exists",
    "array_keys",
    "array_merge",
    "array_values",
    "count",
    "get_class",
    "implode",
    "in_array",
    "intdiv",
    "is_array",
    "is_bool",
    "is_int",
    "is_null",
    "is_numeric",
    "is_object",
    "is_string",
    "max",
    "min",
    "sizeof",
    "sprintf",
    "str_contains",
    "str_ends_with",
    "str_starts_with",
    "strlen",
    "strtolower",
    "strtoupper",
    "substr",
    "trim",
];

impl Collector<'_> {
    fn this_write(&mut self, prop: Atom, write: PropertyWrite) {
        add_property_write(&mut self.this.body.writes, prop, write);
    }

    /// Record what writing `target` does to `$this`: `.=` when `appends`.
    fn write_this(&mut self, target: &Expression<'_>, appends: bool) {
        match crate::parser::unwrap_parens(target) {
            Expression::Array(array) => return self.write_this_elements(array.elements.iter()),
            Expression::List(list) => return self.write_this_elements(list.elements.iter()),
            _ => {}
        }
        match Target::of(target) {
            Target::Local | Target::Static => {}
            Target::Property(prop) if appends => self.this_write(prop, PropertyWrite::APPENDED),
            Target::Property(prop) | Target::Element(prop) => {
                self.this_write(prop, PropertyWrite::ASSIGNED)
            }
            Target::Through(prop) => {
                self.this_write(prop, PropertyWrite::REACHED);
                if let Some(write) = ThroughWrite::of(target) {
                    add_through_writes(&mut self.this.body.through, &[write]);
                }
            }
            Target::Other => self.this.escapes = true,
        }
    }

    fn write_this_elements<'e, 'a: 'e>(
        &mut self,
        elements: impl Iterator<Item = &'e ArrayElement<'a>>,
    ) {
        for element in elements {
            match element {
                ArrayElement::KeyValue(kv) => self.write_this(kv.value, false),
                ArrayElement::Value(v) => self.write_this(v.value, false),
                ArrayElement::Missing(_) => {}
                _ => self.this.escapes = true,
            }
        }
    }

    /// A call whose callee the scan does not follow may take a property it
    /// is handed by reference.
    fn pass_this_properties(&mut self, args: &ArgumentList<'_>) {
        for arg in args.arguments.iter() {
            if let Target::Property(prop) | Target::Element(prop) = Target::of(arg.value()) {
                self.this_write(prop, PropertyWrite::PASSED);
            }
        }
    }

    /// `$this->prop`, read or written: what the property holds may be
    /// changed through it.
    fn this_property_read(
        &mut self,
        object: &Expression<'_>,
        selector: &ClassLikeMemberSelector<'_>,
    ) {
        if is_this(object)
            && let ClassLikeMemberSelector::Identifier(ident) = selector
        {
            self.this.contained += 1;
            self.this_write(atom_bytes(ident.value), PropertyWrite::REACHED);
        }
    }

    /// A call to a method that may run on `$this`.
    fn this_call(&mut self, class: ClassRef, method: &ClassLikeMemberSelector<'_>) {
        match (class, method) {
            (ClassRef::Unknown, _) => self.this.escapes = true,
            (_, ClassLikeMemberSelector::Identifier(ident)) => {
                let call = (class, atom_bytes(ident.value));
                if !self.this.body.calls.contains(&call) {
                    self.this.body.calls.push(call);
                }
            }
            _ => self.this.escapes = true,
        }
    }
}

impl Collector<'_> {
    fn class_ref(&self, class: &Expression<'_>) -> ClassRef {
        match class {
            Expression::Parenthesized(inner) => self.class_ref(inner.expression),
            Expression::Self_(_) => ClassRef::SelfClass,
            Expression::Static(_) => ClassRef::Static,
            Expression::Parent(_) => ClassRef::Parent,
            Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => ClassRef::Static,
            Expression::Identifier(ident) => ClassRef::Named(atom(&(self.resolve_class)(
                bytes_to_str(ident.value()),
                ident.span().start.offset,
            ))),
            _ => ClassRef::Unknown,
        }
    }

    /// Record the static property `target` writes, when it is one or is
    /// read through one (`self::$items[] = …`, `self::$inst->x = …`).
    fn write(&mut self, mut target: &Expression<'_>) {
        loop {
            match target {
                Expression::Parenthesized(inner) => target = inner.expression,
                Expression::ArrayAccess(access) => target = access.array,
                Expression::ArrayAppend(append) => target = append.array,
                Expression::Access(Access::Property(pa)) => target = pa.object,
                Expression::Access(Access::NullSafeProperty(pa)) => target = pa.object,
                Expression::Access(Access::StaticProperty(sp)) => {
                    let name = match &sp.property {
                        Variable::Direct(dv) => {
                            let name = bytes_to_str(dv.name);
                            Some(atom(name.strip_prefix('$').unwrap_or(name)))
                        }
                        _ => None,
                    };
                    let write = (self.class_ref(sp.class), name);
                    if !self.found.writes.contains(&write) {
                        self.found.writes.push(write);
                    }
                    return;
                }
                // `[self::$a, self::$b] = …` writes each element.
                Expression::Array(array) => {
                    return self.write_elements(array.elements.iter());
                }
                Expression::List(list) => return self.write_elements(list.elements.iter()),
                _ => return,
            }
        }
    }

    fn write_elements<'e, 'a: 'e>(&mut self, elements: impl Iterator<Item = &'e ArrayElement<'a>>) {
        for element in elements {
            match element {
                ArrayElement::KeyValue(kv) => self.write(kv.value),
                ArrayElement::Value(v) => self.write(v.value),
                _ => {}
            }
        }
    }

    fn method_call(&mut self, class: &Expression<'_>, method: &ClassLikeMemberSelector<'_>) {
        if let ClassLikeMemberSelector::Identifier(ident) = method {
            self.call_on(class, atom_bytes(ident.value));
        }
    }

    fn call_on(&mut self, class: &Expression<'_>, name: Atom) {
        let class = self.class_ref(class);
        if class != ClassRef::Unknown {
            self.push_call(BodyCall::Method { class, name });
        }
    }

    fn push_call(&mut self, call: BodyCall) {
        if !self.found.calls.contains(&call) {
            self.found.calls.push(call);
        }
    }
}

struct BodyWalker;

impl<'ast, 'arena, 'r> Walker<'ast, 'arena, Collector<'r>> for BodyWalker {
    crate::ast_walk::iterative_binary_walk!(Collector<'r>);

    fn walk_in_function_call(&self, call: &'ast FunctionCall<'arena>, out: &mut Collector<'r>) {
        if let Expression::Identifier(ident) = call.function {
            out.push_call(BodyCall::Function {
                name: atom_bytes(ident.value()),
                offset: ident.span().start.offset,
            });
            out.this.body.outside = true;
            let name = bytes_to_str(ident.value());
            let name = name.rsplit('\\').next().unwrap_or(name);
            if !PURE_BUILTINS.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                out.pass_this_properties(&call.argument_list);
            }
        } else {
            // A closure or a callable held in a variable may be bound to
            // `$this`.
            out.this.escapes = true;
        }
    }
    fn walk_in_method_call(&self, call: &'ast MethodCall<'arena>, out: &mut Collector<'r>) {
        if is_this(call.object) {
            out.method_call(call.object, &call.method);
            out.this.contained += 1;
            out.this_call(ClassRef::Static, &call.method);
        } else {
            out.found.calls_objects = true;
            out.this.body.outside = true;
            out.pass_this_properties(&call.argument_list);
        }
    }
    fn walk_in_null_safe_method_call(
        &self,
        call: &'ast NullSafeMethodCall<'arena>,
        out: &mut Collector<'r>,
    ) {
        if is_this(call.object) {
            out.method_call(call.object, &call.method);
            out.this.contained += 1;
            out.this_call(ClassRef::Static, &call.method);
        } else {
            out.found.calls_objects = true;
            out.this.body.outside = true;
            out.pass_this_properties(&call.argument_list);
        }
    }
    fn walk_in_static_method_call(
        &self,
        call: &'ast StaticMethodCall<'arena>,
        out: &mut Collector<'r>,
    ) {
        out.method_call(call.class, &call.method);
        // `Parent::reset()` runs on `$this` as `parent::reset()` does, and
        // a static method has no `$this` to change; which of the two a
        // name is, is for whoever follows the call to find out.
        let class = out.class_ref(call.class);
        if is_this(call.class) {
            out.this.contained += 1;
        }
        out.this_call(class, &call.method);
        out.pass_this_properties(&call.argument_list);
    }
    fn walk_in_instantiation(&self, new: &'ast Instantiation<'arena>, out: &mut Collector<'r>) {
        out.call_on(new.class, atom("__construct"));
        out.this.body.outside = true;
        if let Some(args) = new.argument_list.as_ref() {
            out.pass_this_properties(args);
        }
    }
    fn walk_in_assignment(&self, assignment: &'ast Assignment<'arena>, out: &mut Collector<'r>) {
        out.write(assignment.lhs);
        if matches!(
            assignment.rhs,
            Expression::UnaryPrefix(UnaryPrefix {
                operator: UnaryPrefixOperator::Reference(_),
                ..
            })
        ) {
            out.this.escapes = true;
        }
        out.write_this(
            assignment.lhs,
            matches!(assignment.operator, AssignmentOperator::Concat(_)),
        );
    }
    fn walk_in_unary_prefix(&self, unary: &'ast UnaryPrefix<'arena>, out: &mut Collector<'r>) {
        if unary.operator.is_increment_or_decrement() {
            out.write(unary.operand);
            out.write_this(unary.operand, false);
        } else if matches!(unary.operator, UnaryPrefixOperator::Reference(_)) {
            // A reference to a property writes it through whatever holds
            // the reference.
            match Target::of(unary.operand) {
                Target::Property(prop) | Target::Element(prop) => {
                    out.this_write(prop, PropertyWrite::ASSIGNED);
                }
                Target::Local | Target::Static | Target::Through(_) => {}
                Target::Other => out.this.escapes = true,
            }
        }
    }
    fn walk_in_unary_postfix(&self, unary: &'ast UnaryPostfix<'arena>, out: &mut Collector<'r>) {
        out.write(unary.operand);
        out.write_this(unary.operand, false);
    }
    fn walk_in_unset(&self, unset: &'ast Unset<'arena>, out: &mut Collector<'r>) {
        for value in unset.values.iter() {
            out.write(value);
            out.write_this(value, false);
        }
    }
    fn walk_in_foreach(&self, foreach: &'ast Foreach<'arena>, out: &mut Collector<'r>) {
        let targets: &[&Expression<'_>] = match &foreach.target {
            ForeachTarget::Value(target) => &[target.value],
            ForeachTarget::KeyValue(target) => &[target.key, target.value],
        };
        if !targets.iter().all(|target| is_local_target(target)) {
            out.this.escapes = true;
        }
    }
    fn walk_in_direct_variable(
        &self,
        variable: &'ast DirectVariable<'arena>,
        out: &mut Collector<'r>,
    ) {
        if variable.name == b"$this" {
            out.this.seen += 1;
            out.this.hands_out |= out.this.closures > 0;
        }
    }
    fn walk_in_property_access(
        &self,
        access: &'ast PropertyAccess<'arena>,
        out: &mut Collector<'r>,
    ) {
        out.this_property_read(access.object, &access.property);
    }
    fn walk_in_null_safe_property_access(
        &self,
        access: &'ast NullSafePropertyAccess<'arena>,
        out: &mut Collector<'r>,
    ) {
        out.this_property_read(access.object, &access.property);
    }
    fn walk_in_return(&self, r#return: &'ast Return<'arena>, out: &mut Collector<'r>) {
        // A fluent setter hands back the object it was called on.
        if r#return.value.is_some_and(is_this) {
            out.this.contained += 1;
        }
    }
    fn walk_in_closure(&self, closure: &'ast Closure<'arena>, out: &mut Collector<'r>) {
        // Bound to `$this`, and may run anywhere.
        if closure.r#static.is_none() {
            out.this.escapes = true;
            out.this.closures += 1;
        }
    }
    fn walk_out_closure(&self, closure: &'ast Closure<'arena>, out: &mut Collector<'r>) {
        if closure.r#static.is_none() {
            out.this.closures -= 1;
        }
    }
    fn walk_in_arrow_function(&self, arrow: &'ast ArrowFunction<'arena>, out: &mut Collector<'r>) {
        if arrow.r#static.is_none() {
            out.this.escapes = true;
            out.this.closures += 1;
        }
    }
    fn walk_out_arrow_function(&self, arrow: &'ast ArrowFunction<'arena>, out: &mut Collector<'r>) {
        if arrow.r#static.is_none() {
            out.this.closures -= 1;
        }
    }
    fn walk_in_partial_application(
        &self,
        application: &'ast PartialApplication<'arena>,
        out: &mut Collector<'r>,
    ) {
        out.this.escapes = true;
        // `$this->reset(...)`, `self::reset(...)`: a callable that runs on
        // `$this`.
        let on_this = match application {
            PartialApplication::Method(m) => is_this(m.object),
            PartialApplication::StaticMethod(m) => matches!(
                m.class,
                Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_)
            ),
            _ => false,
        };
        out.this.hands_out |= on_this;
    }
    fn walk_in_clone(&self, clone: &'ast Clone<'arena>, out: &mut Collector<'r>) {
        if is_this(clone.object) {
            out.this.cloned += 1;
        }
    }
    fn walk_in_construct(&self, construct: &'ast Construct<'arena>, out: &mut Collector<'r>) {
        if matches!(
            construct,
            Construct::Eval(_)
                | Construct::Include(_)
                | Construct::IncludeOnce(_)
                | Construct::Require(_)
                | Construct::RequireOnce(_)
        ) {
            out.this.escapes = true;
        }
    }
    fn walk_in_shell_execute_string(
        &self,
        _: &'ast ShellExecuteString<'arena>,
        out: &mut Collector<'r>,
    ) {
        out.this.escapes = true;
    }
    fn walk_in_indirect_variable(
        &self,
        _: &'ast IndirectVariable<'arena>,
        out: &mut Collector<'r>,
    ) {
        out.this.escapes = true;
    }
    fn walk_in_nested_variable(&self, _: &'ast NestedVariable<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    fn walk_in_global(&self, _: &'ast Global<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    fn walk_in_static(&self, _: &'ast Static<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    // A declaration nested in the body does not run when the body does,
    // but what it does is not read either.
    fn walk_anonymous_class(&self, _: &'ast AnonymousClass<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    fn walk_function(&self, _: &'ast Function<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    fn walk_class(&self, _: &'ast Class<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    fn walk_interface(&self, _: &'ast Interface<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    fn walk_trait(&self, _: &'ast Trait<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
    fn walk_enum(&self, _: &'ast Enum<'arena>, out: &mut Collector<'r>) {
        out.this.escapes = true;
    }
}

/// A target that writes only local variables: one, an element of one, or a
/// destructuring of those.
fn is_local_target(target: &Expression<'_>) -> bool {
    let elements_local = |element: &ArrayElement<'_>| match element {
        ArrayElement::KeyValue(kv) => is_local_target(kv.value),
        ArrayElement::Value(v) => is_local_target(v.value),
        ArrayElement::Missing(_) => true,
        _ => false,
    };
    match crate::parser::unwrap_parens(target) {
        Expression::Array(array) => array.elements.iter().all(elements_local),
        Expression::List(list) => list.elements.iter().all(elements_local),
        Expression::UnaryPrefix(UnaryPrefix {
            operator: UnaryPrefixOperator::Reference(_),
            operand,
        }) => is_local_target(operand),
        target => Target::of(target) == Target::Local,
    }
}

pub(crate) fn is_this(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this")
}

/// Every body a file declares, keyed by the offset of the name of the
/// function or method.
type FileBodies = HashMap<u32, BodyStatics>;

/// The bodies read so far, and how to resolve a class name in them.
struct FileCollector<'r> {
    bodies: FileBodies,
    resolve_class: &'r dyn Fn(&str, u32) -> String,
}

impl FileCollector<'_> {
    fn add(&mut self, name_offset: u32, block: &Block<'_>) {
        let body = ScopeBody::Statements(block.statements.as_slice());
        self.bodies
            .insert(name_offset, BodyStatics::of(body, self.resolve_class));
    }
}

struct FileWalker;

impl<'ast, 'arena, 'r> Walker<'ast, 'arena, FileCollector<'r>> for FileWalker {
    crate::ast_walk::iterative_binary_walk!(FileCollector<'r>);

    fn walk_in_method(&self, method: &'ast Method<'arena>, out: &mut FileCollector<'r>) {
        if let MethodBody::Concrete(block) = &method.body {
            out.add(method.name.span.start.offset, block);
        }
    }
    fn walk_in_function(&self, function: &'ast Function<'arena>, out: &mut FileCollector<'r>) {
        out.add(function.name.span.start.offset, &function.body);
    }
}

// ─── The call graph ─────────────────────────────────────────────────────────

/// A static property a call writes: the class it is written through, when
/// that is known, and its name, when that is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct WrittenStatic {
    class: Option<Atom>,
    name: Option<Atom>,
}

impl WrittenStatic {
    /// Whether this writes the property `name`, read through `class`.
    ///
    /// `A::$value` and `B::$value` are one property when both classes get
    /// it from the same declaration.  A class that cannot be found may
    /// share it.
    pub(crate) fn writes(
        &self,
        class: &str,
        name: &str,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> bool {
        if self.name.is_some_and(|written| written != *name) {
            return false;
        }
        let Some(written_class) = self.class else {
            return true;
        };
        if written_class.eq_ignore_ascii_case(class) {
            return true;
        }
        let Some(read) = declaring_class(class, name, class_loader) else {
            return true;
        };
        match declaring_class(&written_class, name, class_loader) {
            Some(written) => written == read,
            // With a computed name, a class without this property writes
            // another one.
            None => self.name.is_some(),
        }
    }
}

/// The FQN of the class or trait that declares the static property `name`
/// that `class` has.
fn declaring_class(class: &str, name: &str, loader: &ResolvedClassLoader<'_>) -> Option<Atom> {
    fn own(
        class: &ClassInfo,
        name: &str,
        loader: &ResolvedClassLoader<'_>,
        visited: &mut HashSet<Atom>,
    ) -> Option<Atom> {
        if !visited.insert(class.fqn()) {
            return None;
        }
        if class
            .properties
            .iter()
            .any(|p| p.is_static && p.name.as_str() == name)
        {
            return Some(class.fqn());
        }
        class
            .used_traits
            .iter()
            .find_map(|t| own(&*loader(Fqn::new(t))?, name, loader, visited))
    }
    let mut visited = HashSet::new();
    let mut current = loader(Fqn::new(class))?;
    loop {
        if let Some(found) = own(&current, name, loader, &mut visited) {
            return Some(found);
        }
        let parent = current.parent_class?;
        if visited.contains(&parent) {
            return None;
        }
        current = loader(Fqn::new(&parent))?;
    }
}

/// A function or method whose body a call runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum StaticCallee {
    Method {
        /// What `static` and `$this` are in the body.
        static_class: Atom,
        /// The class the method is looked up on.
        class: Atom,
        name: Atom,
    },
    /// A function by its FQN.
    Function(Atom),
}

impl StaticCallee {
    /// The method `name` called on an instance of `class`.
    pub(crate) fn method_on(class: Atom, name: &str) -> StaticCallee {
        StaticCallee::Method {
            static_class: class,
            class,
            name: atom(name),
        }
    }
}

/// The classes the keywords in a body name.
#[derive(Clone, Copy)]
pub(crate) struct BodyClasses {
    pub(crate) self_class: Option<Atom>,
    pub(crate) static_class: Option<Atom>,
    pub(crate) parent: Option<Atom>,
}

impl BodyClasses {
    fn resolve(&self, class: ClassRef) -> Option<Atom> {
        match class {
            ClassRef::SelfClass => self.self_class,
            ClassRef::Static => self.static_class,
            ClassRef::Parent => self.parent,
            ClassRef::Named(name) => Some(name),
            ClassRef::Unknown => None,
        }
    }
}

/// What a body writes and the bodies it runs, its names resolved.
#[derive(Default)]
pub(crate) struct ResolvedStatics {
    writes: Vec<WrittenStatic>,
    callees: Vec<StaticCallee>,
}

impl BodyStatics {
    /// Resolve the classes of a body that `classes` describes, with
    /// `function` giving the FQN of the function named at an offset.
    pub(crate) fn resolve(
        &self,
        classes: BodyClasses,
        function: impl Fn(&str, u32) -> Option<Atom>,
    ) -> ResolvedStatics {
        ResolvedStatics {
            writes: self
                .writes
                .iter()
                .map(|&(class, name)| WrittenStatic {
                    class: classes.resolve(class),
                    name,
                })
                .collect(),
            callees: self
                .calls
                .iter()
                .filter_map(|call| match *call {
                    BodyCall::Method { class, name } => {
                        let target = classes.resolve(class)?;
                        // `self::` and `parent::` pass on what `static` is.
                        let static_class = match class {
                            ClassRef::Named(_) => target,
                            _ => classes.static_class?,
                        };
                        Some(StaticCallee::Method {
                            static_class,
                            class: target,
                            name,
                        })
                    }
                    BodyCall::Function { name, offset } => {
                        function(&name, offset).map(StaticCallee::Function)
                    }
                })
                .collect(),
        }
    }

    /// What the body does to `$this`, with the methods it may run on it
    /// resolved; `None` when it may do anything, or names a class that
    /// cannot be resolved.
    fn resolve_this(&self, classes: BodyClasses) -> Option<ResolvedThis> {
        let this = self.this.as_ref()?;
        let callees = this
            .calls
            .iter()
            .map(|&(class, name)| {
                let target = classes.resolve(class)?;
                // A call through a name or a keyword passes on what
                // `static` is.
                let static_class = classes.static_class.unwrap_or(target);
                let dispatch = match class {
                    ClassRef::Static => Dispatch::Dynamic,
                    ClassRef::SelfClass | ClassRef::Parent => Dispatch::Exact,
                    ClassRef::Named(_) | ClassRef::Unknown => Dispatch::Named,
                };
                let callee = StaticCallee::Method {
                    static_class,
                    class: target,
                    name,
                };
                Some((callee, dispatch))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(ResolvedThis {
            writes: this.writes.clone(),
            through: this.through.clone(),
            callees,
            outside: this.outside,
        })
    }
}

/// How a call picks the method it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Dispatch {
    /// `$this->m()`, `static::m()`: the object's class picks, and a
    /// subclass may override it.
    Dynamic,
    /// `self::m()`, `parent::m()`: exactly the method named.
    Exact,
    /// `Foo::m()`: exactly the method named, which runs on `$this` when
    /// `Foo` is the object's class or one of its ancestors.
    Named,
}

/// [`ThisBody`] with its classes resolved.
pub(super) struct ResolvedThis {
    writes: Vec<(Atom, PropertyWrite)>,
    through: Vec<ThroughWrite>,
    callees: Vec<(StaticCallee, Dispatch)>,
    outside: bool,
}

// ─── Request-scoped memo ────────────────────────────────────────────────────

/// What has been read so far, for the request's other calls to reuse.
#[derive(Default)]
pub(crate) struct StaticWriteMemo {
    /// Everything a callee writes, through the calls it makes included,
    /// with and without the ones on objects.
    totals: HashMap<(StaticCallee, FollowObjects), Rc<[WrittenStatic]>>,
    /// What each callee does to `$this`, through the methods it calls on it.
    this_totals: HashMap<(StaticCallee, Dispatch), Option<ThisWrites>>,
    /// The private properties of a class that code outside the class can
    /// have written, by calling its methods.
    exposed: HashMap<Atom, Option<PrivateWrites>>,
    /// Whether a method of a class hands `$this` out.
    hands_out: HashMap<Atom, Option<bool>>,
    /// The packages whose code can reach a package, by its name.
    packages: HashMap<Atom, Rc<HashSet<Atom>>>,
    /// Whose code each file asked about is, by URI: telling compares its
    /// path with where every installed package lies.
    origins: AtomMap<CodeOrigin>,
}

/// The body of a callee, its names resolved.
pub(super) struct ReadBody {
    statics: ResolvedStatics,
    /// Where the body is declared, when it calls methods on objects other
    /// than `$this`.
    objects_at: Option<DeclarationSite>,
    origin: CodeOrigin,
    this: Option<ResolvedThis>,
    hands_out_this: bool,
}

/// Whose code a file is.
#[derive(Clone, Copy, PartialEq)]
enum CodeOrigin {
    Project,
    /// An installed package's, by name when it is known.
    Package(Option<Atom>),
}

impl CodeOrigin {
    fn of(backend: &Backend, uri: &str) -> Self {
        let key = atom(uri);
        if let Some(known) = memo(|m| m.origins.get(&key).copied()).flatten() {
            return known;
        }
        let origin = Self::look_up(backend, uri);
        memo(|m| m.origins.insert(key, origin));
        origin
    }

    fn look_up(backend: &Backend, uri: &str) -> Self {
        let in_package =
            backend.is_installed_package_uri(uri, &backend.workspace.vendor_uri_prefixes.lock());
        if in_package {
            CodeOrigin::Package(backend.installed_package_name(uri))
        } else {
            CodeOrigin::Project
        }
    }
}

/// The file a function or method is declared in, and where its name is.
pub(super) type DeclarationSite = (Atom, u32);

thread_local! {
    static STATIC_WRITE_MEMO: RefCell<Option<StaticWriteMemo>> = const { RefCell::new(None) };
}

/// The guard [`with_static_write_memo`] hands back.
pub(crate) type StaticWriteMemoGuard = crate::type_engine::MemoGuard<StaticWriteMemo>;

pub(super) fn with_static_write_memo(scope: crate::type_engine::MemoScope) -> StaticWriteMemoGuard {
    crate::type_engine::activate_memo(&STATIC_WRITE_MEMO, scope)
}

/// Read the memo.  It must not be borrowed while a body is read, which
/// loads classes and may come back here.
fn memo<T>(read: impl FnOnce(&mut StaticWriteMemo) -> T) -> Option<T> {
    STATIC_WRITE_MEMO.with(|cell| cell.borrow_mut().as_mut().map(read))
}

/// Whether the calls a body makes on objects other than `$this` are
/// followed, which takes a walk of every body reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum FollowObjects {
    No,
    /// In the project's own bodies.
    InProject,
    /// In the bodies that can reach the classes of this installed package
    /// too, or in those of every package when its name is not known.
    Reaching(Option<Atom>),
}

/// Add to `out` every static property `body` writes, itself or through the
/// calls it makes.
pub(crate) fn add_static_writes(
    backend: Option<&Backend>,
    body: ResolvedStatics,
    objects: FollowObjects,
    out: &mut Vec<WrittenStatic>,
) {
    out.extend(body.writes);
    add_callee_static_writes(backend, &body.callees, objects, out);
}

/// Add to `out` every static property the `callees` write.
pub(crate) fn add_callee_static_writes(
    backend: Option<&Backend>,
    callees: &[StaticCallee],
    objects: FollowObjects,
    out: &mut Vec<WrittenStatic>,
) {
    let Some(backend) = backend else {
        return;
    };
    if callees.is_empty() {
        return;
    }
    // Outside a request, what one callee reads still serves the others.
    let _memo = with_static_write_memo(crate::type_engine::MemoScope::Shared);
    for callee in callees {
        out.extend_from_slice(&total(backend, *callee, objects));
    }
}

/// The properties of `$this` that calling `root` on it may change, through
/// the methods it calls on `$this` too, with `dispatch` saying how the call
/// picks the method.  `None` when it may change any of them: a body lets
/// `$this` reach code it does not show (hands it to a call, binds a closure
/// to it, writes a property by a computed name), or one of the methods
/// cannot be read (abstract, magic, built in, declared impure, or taking a
/// parameter by reference).
///
/// A method a subclass may override can be replaced by one that writes any
/// property the subclass sees, and calls any method of the class.  Code
/// outside the class the bodies run (a function, another object's method)
/// may hold the object, and write what is visible to it.
pub(crate) fn this_writes(
    backend: &Backend,
    root: StaticCallee,
    dispatch: Dispatch,
) -> Option<ThisWrites> {
    let _memo = with_static_write_memo(crate::type_engine::MemoScope::Shared);
    if let Some(Some(total)) = memo(|memo| memo.this_totals.get(&(root, dispatch)).cloned()) {
        return total;
    }
    let total = read_this_writes(backend, root, dispatch).map(Rc::new);
    memo(|memo| memo.this_totals.insert((root, dispatch), total.clone()));
    total
}

/// What a class's methods can do to the properties it declares private.
type PrivateWrites = Rc<[(Atom, PropertyWrite)]>;

/// What the bodies reached from some roots do to `$this`.
#[derive(Default)]
struct ThisReach {
    writes: Vec<(Atom, PropertyWrite)>,
    through: Vec<ThroughWrite>,
    /// A method reached may be overridden.
    overridable: bool,
    /// Code outside the class is run.
    outside: bool,
}

/// Follow `roots` through the methods they call on `$this`, an object of
/// the class `object`.  `None` when a body or a method cannot be read.
fn reach_this(
    backend: &Backend,
    object: &ClassInfo,
    roots: Vec<(StaticCallee, Dispatch)>,
) -> Option<ThisReach> {
    let loader = |n: Fqn<'_>| backend.find_or_load_receiver_class(&n);
    let mut reach = ThisReach::default();
    let mut visited: HashSet<StaticCallee> = roots.iter().map(|(c, _)| *c).collect();
    let mut pending = roots;
    while let Some((callee, dispatch)) = pending.pop() {
        let StaticCallee::Method { class, name, .. } = callee else {
            return None;
        };
        if dispatch == Dispatch::Named && !is_ancestor_or_self(&class, object, &loader) {
            // Another class's static method: code outside this one.
            reach.outside = true;
            continue;
        }
        let method = declared_method(loader(Fqn::new(&class))?, &name, &loader)?.method;
        if dispatch == Dispatch::Dynamic
            && !is_final_class(object)
            && !method.is_final
            && method.visibility != Visibility::Private
        {
            reach.overridable = true;
        }
        if method.is_pure {
            continue;
        }
        if method.is_impure
            || method.self_out().is_some()
            || method.parameters.iter().any(|p| p.is_reference)
        {
            return None;
        }
        let body = body(backend, callee)?;
        let this = body.this.as_ref()?;
        for &(prop, write) in &this.writes {
            add_property_write(&mut reach.writes, prop, write);
        }
        add_through_writes(&mut reach.through, &this.through);
        reach.outside |= this.outside;
        pending.extend(
            this.callees
                .iter()
                .copied()
                .filter(|(c, _)| visited.insert(*c)),
        );
    }
    Some(reach)
}

fn read_this_writes(
    backend: &Backend,
    root: StaticCallee,
    dispatch: Dispatch,
) -> Option<WrittenProperties> {
    let loader = |n: Fqn<'_>| backend.find_or_load_receiver_class(&n);
    let StaticCallee::Method { static_class, .. } = root else {
        return None;
    };
    let object = loader(Fqn::new(&static_class))?;
    let reach = reach_this(backend, &object, vec![(root, dispatch)])?;
    let bodies_write = reach.writes.iter().any(|(_, w)| w.written);
    let mut written = WrittenProperties {
        props: reach.writes,
        unlisted: false,
        pending: None,
        bodies_write,
        through: reach.through,
    };
    if reach.overridable || reach.outside {
        // What code outside the class can do to the object: write the
        // properties it sees, and run what the class handed it.  An
        // override can also call any method of the class.  What that
        // does to the properties only the class's own code writes is
        // [`settle_this_writes`]' business.
        written.unlisted = true;
        let mut pending = Vec::new();
        for (name, visibility, own) in class_properties(&object, &loader) {
            let write = match visibility {
                Visibility::Public => PropertyWrite::ASSIGNED,
                // Only the code of a subclass, or of an ancestor declaring
                // it too, can write a protected property.
                Visibility::Protected if reach.overridable || !own || !is_final_class(&object) => {
                    PropertyWrite::ASSIGNED
                }
                Visibility::Private if !own => PropertyWrite::ASSIGNED,
                Visibility::Protected | Visibility::Private => {
                    pending.push(name);
                    PropertyWrite::default()
                }
            };
            add_property_write(&mut written.props, name, write);
        }
        if !pending.is_empty() {
            written.pending = Some(Pending {
                class: object.fqn(),
                props: pending,
                overridable: reach.overridable,
            });
        }
    }
    let changes = written.unlisted
        || written
            .props
            .iter()
            .any(|(_, w)| *w != PropertyWrite::default());
    // A write the object intercepts runs code the bodies do not show: a
    // magic method, or a property's `set` hook.
    if changes
        && (declared_method(Arc::clone(&object), "__set", &loader).is_some()
            || declared_method(Arc::clone(&object), "__unset", &loader).is_some())
    {
        return None;
    }
    let hooked = written.props.iter().any(|(prop, write)| {
        (write.assigned || write.appended)
            && property_has_hooks(&object, prop, &loader, &mut HashSet::new())
    });
    if hooked {
        return None;
    }
    Some(written)
}

/// The private properties of `class` that its methods other code can call
/// write, through the methods they call on `$this`.  `None` when a method
/// of the class lets `$this` reach code it does not show (a closure it
/// hands out may write anything), or a method cannot be read.
fn exposed_private_writes(backend: &Backend, class: &Arc<ClassInfo>) -> Option<PrivateWrites> {
    let fqn = class.fqn();
    if let Some(Some(found)) = memo(|memo| memo.exposed.get(&fqn).cloned()) {
        return found;
    }
    let found = read_exposed_private_writes(backend, class).map(Rc::from);
    memo(|memo| memo.exposed.insert(fqn, found.clone()));
    found
}

fn read_exposed_private_writes(
    backend: &Backend,
    class: &Arc<ClassInfo>,
) -> Option<Vec<(Atom, PropertyWrite)>> {
    let loader = |n: Fqn<'_>| backend.find_or_load_receiver_class(&n);
    let mut methods: Vec<Arc<MethodInfo>> = Vec::new();
    own_and_trait_methods(class, &loader, &mut HashSet::new(), &mut methods);
    let roots = methods
        .iter()
        .filter(|m| {
            !m.is_abstract
                && !m.is_virtual
                && m.visibility != Visibility::Private
                && !m.name.eq_ignore_ascii_case("__construct")
        })
        .map(|m| {
            (
                StaticCallee::method_on(class.fqn(), &m.name),
                Dispatch::Exact,
            )
        })
        .collect();
    Some(reach_this(backend, class, roots)?.writes)
}

/// Whether a method of `class` hands `$this` to code that may run later
/// (see [`BodyStatics::hands_out_this`]), which may then write any of its
/// properties.  `None` when a body cannot be read.
fn class_hands_out_this(backend: &Backend, class: &Arc<ClassInfo>) -> Option<bool> {
    let fqn = class.fqn();
    if let Some(Some(found)) = memo(|memo| memo.hands_out.get(&fqn).copied()) {
        return found;
    }
    let loader = |n: Fqn<'_>| backend.find_or_load_receiver_class(&n);
    let mut methods: Vec<Arc<MethodInfo>> = Vec::new();
    own_and_trait_methods(class, &loader, &mut HashSet::new(), &mut methods);
    let found = methods
        .iter()
        .filter(|m| !m.is_abstract && !m.is_virtual && !m.is_pure && m.name_offset != 0)
        .map(|m| {
            body(backend, StaticCallee::method_on(fqn, &m.name)).map(|body| body.hands_out_this)
        })
        .try_fold(false, |any, one| Some(any || one?));
    memo(|memo| memo.hands_out.insert(fqn, found));
    found
}

/// The methods `class` declares, and the ones the traits it uses do.
fn own_and_trait_methods(
    class: &ClassInfo,
    loader: &ResolvedClassLoader<'_>,
    visited: &mut HashSet<Atom>,
    out: &mut Vec<Arc<MethodInfo>>,
) {
    if !visited.insert(class.fqn()) {
        return;
    }
    out.extend(class.methods.iter().cloned());
    for name in &class.used_traits {
        if let Some(t) = loader(Fqn::new(name)) {
            own_and_trait_methods(&t, loader, visited, out);
        }
    }
}

/// Every property `class` has, with its visibility and whether the class
/// or a trait it uses declares it (rather than only an ancestor).
fn class_properties(
    class: &ClassInfo,
    loader: &ResolvedClassLoader<'_>,
) -> Vec<(Atom, Visibility, bool)> {
    fn collect(
        class: &ClassInfo,
        own: bool,
        loader: &ResolvedClassLoader<'_>,
        visited: &mut HashSet<Atom>,
        out: &mut Vec<(Atom, Visibility, bool)>,
    ) {
        if !visited.insert(class.fqn()) {
            return;
        }
        for p in class.properties.iter().filter(|p| !p.is_static) {
            match out.iter_mut().find(|(name, _, _)| *name == p.name) {
                // An ancestor declaring the property too can write it.
                Some(found) => found.2 &= own,
                None => out.push((p.name, p.visibility, own)),
            }
        }
        for name in &class.used_traits {
            if let Some(t) = loader(Fqn::new(name)) {
                collect(&t, own, loader, visited, out);
            }
        }
        if let Some(parent) = class.parent_class.and_then(|p| loader(Fqn::new(&p))) {
            collect(&parent, false, loader, visited, out);
        }
    }
    let mut out = Vec::new();
    collect(class, true, loader, &mut HashSet::new(), &mut out);
    out
}

/// Whether no class can extend `class`.
fn is_final_class(class: &ClassInfo) -> bool {
    class.is_final
        || class.kind == ClassLikeKind::Enum
        || class.name.starts_with(ANONYMOUS_CLASS_PREFIX)
}

/// Whether `class` is `object`'s class, one of its ancestors, or a trait
/// one of them uses.
fn is_ancestor_or_self(class: &str, object: &ClassInfo, loader: &ResolvedClassLoader<'_>) -> bool {
    let mut visited = HashSet::new();
    let mut pending: Vec<Atom> = vec![object.fqn()];
    while let Some(current) = pending.pop() {
        if current.eq_ignore_ascii_case(class) {
            return true;
        }
        if !visited.insert(current) {
            continue;
        }
        if let Some(info) = loader(Fqn::new(&current)) {
            pending.extend(info.parent_class);
            pending.extend(info.used_traits.iter().copied());
        }
    }
    false
}

/// Whether the property `name` that `class` has, from its own declaration,
/// a trait's, or an ancestor's, has hooks.
fn property_has_hooks(
    class: &ClassInfo,
    name: &str,
    loader: &ResolvedClassLoader<'_>,
    visited: &mut HashSet<Atom>,
) -> bool {
    if !visited.insert(class.fqn()) {
        return false;
    }
    if let Some(property) = class.properties.iter().find(|p| p.name.as_str() == name) {
        return property.has_hooks;
    }
    class
        .used_traits
        .iter()
        .chain(class.parent_class.iter())
        .filter_map(|n| loader(Fqn::new(n)))
        .any(|c| property_has_hooks(&c, name, loader, visited))
}

/// The calls on objects to follow for a write to the static property `name`
/// read through `class`.
///
/// A package's bodies cannot name a class of the project, so they are
/// followed only for a property a package declares, and then only in the
/// packages that depend on that one.  Nothing is followed for
/// a private property of a class that uses no trait when no body of that
/// class, the only ones that can write it, does.
pub(crate) fn objects_to_follow(backend: &Backend, class: &str, name: &str) -> FollowObjects {
    let loader = |n: Fqn<'_>| backend.find_or_load_receiver_class(&n);
    let Some(declaring) =
        declaring_class(class, name, &loader).and_then(|declaring| loader(Fqn::new(&declaring)))
    else {
        return FollowObjects::InProject;
    };
    let Some(uri) = declaration_uri(backend, &declaring.fqn()) else {
        return FollowObjects::InProject;
    };
    let follow = match CodeOrigin::of(backend, &uri) {
        CodeOrigin::Project => FollowObjects::InProject,
        CodeOrigin::Package(name) => FollowObjects::Reaching(name),
    };
    let confined = declaring.kind != ClassLikeKind::Trait
        && declaring.used_traits.is_empty()
        && declaring
            .properties
            .iter()
            .any(|p| p.name.as_str() == name && p.visibility == Visibility::Private);
    if !confined {
        return follow;
    }
    let Some(file) = file(backend, uri) else {
        return follow;
    };
    let written = file.1.values().any(|body| {
        body.writes
            .iter()
            .any(|(_, written)| written.is_none_or(|written| written == *name))
    });
    if written { follow } else { FollowObjects::No }
}

/// Everything `root` writes: what its body does, and every body reachable
/// from it, each read once.
fn total(backend: &Backend, root: StaticCallee, objects: FollowObjects) -> Rc<[WrittenStatic]> {
    if let Some(Some(total)) = memo(|memo| memo.totals.get(&(root, objects)).cloned()) {
        return total;
    }
    let mut writes: HashSet<WrittenStatic> = HashSet::new();
    let mut visited = HashSet::from([root]);
    let mut pending = vec![root];
    // The bodies whose calls on objects no file has asked for yet.
    let mut unwalked: Vec<DeclarationSite> = Vec::new();
    let store = &backend.static_writes;
    let packages = match objects {
        FollowObjects::Reaching(Some(package)) => Some(packages_reaching(backend, package)),
        _ => None,
    };
    loop {
        let Some(callee) = pending.pop() else {
            let Some(site) = store.next_to_walk(&mut unwalked) else {
                break;
            };
            let callees = object_callees(backend, site);
            pending.extend(callees.iter().copied().filter(|&c| visited.insert(c)));
            continue;
        };
        if let Some(Some(total)) = memo(|memo| memo.totals.get(&(callee, objects)).cloned()) {
            writes.extend(total.iter().copied());
            continue;
        }
        let Some(body) = body(backend, callee) else {
            continue;
        };
        writes.extend(body.statics.writes.iter().copied());
        let mut follow = |callees: &[StaticCallee]| {
            pending.extend(callees.iter().copied().filter(|&c| visited.insert(c)));
        };
        follow(&body.statics.callees);
        let followed = match (objects, body.origin) {
            (FollowObjects::No, _) => false,
            (_, CodeOrigin::Project) => true,
            (FollowObjects::InProject, CodeOrigin::Package(_)) => false,
            (FollowObjects::Reaching(_), CodeOrigin::Package(name)) => packages
                .as_ref()
                .zip(name)
                .is_none_or(|(packages, name)| packages.contains(&name)),
        };
        if followed && let Some(site) = body.objects_at {
            // Walking a body may infer the return type of one that makes
            // such a call too.  None is followed there, stored or not, or
            // the answer would depend on which file asked first.
            if crate::type_engine::inference_depth(ObjectCalls) > 0 {
                crate::type_engine::note_inference_cut();
            } else if let Some(callees) = store.object_calls.get(&site) {
                follow(&callees);
            } else {
                unwalked.push(site);
            }
        }
    }
    let total: Rc<[WrittenStatic]> = writes.into_iter().collect();
    memo(|memo| memo.totals.insert((root, objects), Rc::clone(&total)));
    total
}

/// [`Backend::packages_reaching`], read once per request.
fn packages_reaching(backend: &Backend, package: Atom) -> Rc<HashSet<Atom>> {
    if let Some(Some(packages)) = memo(|memo| memo.packages.get(&package).cloned()) {
        return packages;
    }
    let packages = Rc::new(backend.packages_reaching(package));
    memo(|memo| memo.packages.insert(package, Rc::clone(&packages)));
    packages
}

/// The methods the body declared at `site` calls on objects other than
/// `$this`.
///
/// The answer serves every other file, so it must not depend on what is
/// being inferred where it is asked for: the body is walked afresh.
fn object_callees(backend: &Backend, site: DeclarationSite) -> Arc<[StaticCallee]> {
    let store = &backend.static_writes;
    let _walking = store.note_walking(site);
    store.get_or_compute(&store.object_calls, site, || {
        let (uri, name_offset) = site;
        crate::type_engine::body_reads::record(&uri, name_offset);
        super::target_cache::infer_afresh(ObjectCalls, || {
            super::callee_body::with_callee_body(
                backend,
                &uri,
                name_offset,
                "",
                crate::type_engine::variable::resolution::object_callees_in_body,
            )
        })
        .into()
    })
}

fn body(backend: &Backend, callee: StaticCallee) -> Option<Arc<ReadBody>> {
    let store = &backend.static_writes;
    store.get_or_compute(&store.bodies, callee, || {
        read_body(backend, callee).map(Arc::new)
    })
}

/// `None` for a callee without a body to read: abstract, virtual, built
/// in, or not found.  One declared `@pure` promises to write nothing.
fn read_body(backend: &Backend, callee: StaticCallee) -> Option<ReadBody> {
    let (uri, name_offset, classes) = match callee {
        StaticCallee::Method {
            static_class,
            class,
            name,
        } => {
            let loader = |n: Fqn<'_>| backend.find_or_load_receiver_class(&n);
            let DeclaredMethod {
                method,
                owner,
                host,
            } = declared_method(loader(Fqn::new(&class))?, &name, &loader)?;
            if method.is_pure || method.name_offset == 0 {
                return None;
            }
            if crate::stubs::is_builtin_class(backend, &owner.fqn()) {
                return None;
            }
            let uri = declaration_uri(backend, &owner.fqn())?;
            let classes = BodyClasses {
                self_class: Some(host.fqn()),
                static_class: Some(static_class),
                parent: host.parent_class,
            };
            (uri, method.name_offset, classes)
        }
        StaticCallee::Function(fqn) => {
            let functions = backend.symbols.global_functions.read();
            let (uri, info) = functions.get(fqn.as_str())?;
            if info.is_pure
                || info.name_offset == 0
                || uri.starts_with(crate::stubs::STUB_FUNCTION_URI_PREFIX)
            {
                return None;
            }
            let classes = BodyClasses {
                self_class: None,
                static_class: None,
                parent: None,
            };
            (uri.clone(), info.name_offset, classes)
        }
    };
    crate::type_engine::body_reads::record(&uri, name_offset);
    let site = (atom(&uri), name_offset);
    let origin = CodeOrigin::of(backend, &uri);
    let file = file(backend, uri)?;
    let (file_ctx, bodies) = &*file;
    let function_loader = backend.function_loader_with(
        file_ctx.resolved_names.as_deref(),
        file_ctx.use_map_at(name_offset),
        &file_ctx.symbol_imports_at(name_offset).functions,
        file_ctx.namespace_at(name_offset),
    );
    let body = bodies.get(&name_offset)?;
    Some(ReadBody {
        statics: body.resolve(classes, |name, offset| {
            function_loader(name, offset).map(|info| function_fqn(&info))
        }),
        objects_at: body.calls_objects.then_some(site),
        origin,
        this: body.resolve_this(classes),
        hands_out_this: body.hands_out_this,
    })
}

/// The file whose code declares the class `fqn`, which may be an anonymous
/// one.  Not a stub path's file: the bodies there are empty.
fn declaration_uri(backend: &Backend, fqn: &str) -> Option<String> {
    match crate::resolution::anonymous_class_uri(fqn) {
        Some(uri) => Some(uri.to_string()),
        None => backend.symbols.fqn_uri_index.read().get(fqn).cloned(),
    }
}

/// The bodies of a file, all collected from one parse, and the context
/// their names resolve in.
pub(super) type ReadFile = (FileContext, FileBodies);

/// The bodies `uri` declares.
fn file(backend: &Backend, uri: String) -> Option<Arc<ReadFile>> {
    backend.static_writes.file(atom(&uri), || {
        let content = backend.get_file_content_arc(&uri)?;
        let file_ctx = backend.file_context_in(&uri, &content);
        let resolve_class = |name: &str, offset: u32| file_ctx.resolve_name_at(name, offset);
        let bodies = crate::parser::with_parsed_program(&content, "static_writes", |program, _| {
            let mut collector = FileCollector {
                bodies: FileBodies::default(),
                resolve_class: &resolve_class,
            };
            for statement in program.statements.iter() {
                FileWalker.walk_statement(statement, &mut collector);
            }
            collector.bodies
        });
        Some(Arc::new((file_ctx, bodies)))
    })
}

pub(crate) fn function_fqn(info: &FunctionInfo) -> Atom {
    match info.namespace.as_deref() {
        Some(ns) if !ns.is_empty() => atom(&format!("{ns}\\{}", info.name)),
        _ => info.name,
    }
}

/// A method with a body, as a class has it.
struct DeclaredMethod {
    method: Arc<MethodInfo>,
    /// The class or trait whose source declares it.
    owner: Arc<ClassInfo>,
    /// What `self` is in it: the class declaring it, or the one using the
    /// trait that does.
    host: Arc<ClassInfo>,
}

/// The method `name` runs on `class`: its own, a trait's, or the nearest
/// ancestor's.  A name a `use` block gives a trait's method
/// (`reset as protected clear`) finds that method.
fn declared_method(
    class: Arc<ClassInfo>,
    name: &str,
    loader: &ResolvedClassLoader<'_>,
) -> Option<DeclaredMethod> {
    let mut visited = HashSet::new();
    let mut host = class;
    while visited.insert(host.fqn()) {
        let found = own_or_trait_method(&host, name, loader, &mut HashSet::new());
        if let Some((method, owner)) = found {
            return Some(DeclaredMethod {
                method,
                owner,
                host,
            });
        }
        let parent = host.parent_class?;
        host = loader(Fqn::new(&parent))?;
    }
    None
}

fn own_or_trait_method(
    class: &Arc<ClassInfo>,
    name: &str,
    loader: &ResolvedClassLoader<'_>,
    visited: &mut HashSet<(Atom, Atom)>,
) -> Option<(Arc<MethodInfo>, Arc<ClassInfo>)> {
    if !visited.insert((class.fqn(), atom(name))) {
        return None;
    }
    let own = class
        .methods
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(name) && !m.is_abstract && !m.is_virtual);
    if let Some(method) = own {
        return Some((Arc::clone(method), Arc::clone(class)));
    }
    let alias = class
        .trait_aliases
        .iter()
        .find(|a| a.alias.is_some_and(|n| n.eq_ignore_ascii_case(name)));
    let method_name = alias.map_or(name, |a| a.method_name.as_str());
    // `A::run insteadof B` takes the method from `A`.
    let provider = alias.and_then(|a| a.trait_name).or_else(|| {
        class
            .trait_precedences
            .iter()
            .find(|p| p.method_name.eq_ignore_ascii_case(method_name))
            .map(|p| p.trait_name)
    });
    match provider {
        Some(provider) => {
            own_or_trait_method(&loader(Fqn::new(&provider))?, method_name, loader, visited)
        }
        None => class
            .used_traits
            .iter()
            .find_map(|t| own_or_trait_method(&loader(Fqn::new(t))?, method_name, loader, visited)),
    }
}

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
//! narrowed, which is rare, instead of a list of calls being kept for every
//! method in the project.  Most say what they need to as written; only one
//! that calls a method on an object other than `$this` is walked with the
//! forward walker, for the class of that object.
//!
//! The bodies of installed packages are not walked.  Following every object
//! a framework hands around reaches most of it from any one call, and what
//! it reaches cannot name the project's classes.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

use crate::Backend;
use crate::atom::{Atom, atom, atom_bytes, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::scope_collector::ScopeBody;
use crate::types::{ClassInfo, ClassLikeKind, FileContext, FunctionInfo, MethodInfo, Visibility};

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
        };
        body.walk_with(&BodyWalker, &mut collector);
        collector.found
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.writes.is_empty() && self.calls.is_empty() && !self.calls_objects
    }
}

struct Collector<'r> {
    found: BodyStatics,
    resolve_class: &'r dyn Fn(&str, u32) -> String,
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
        }
    }
    fn walk_in_method_call(&self, call: &'ast MethodCall<'arena>, out: &mut Collector<'r>) {
        if is_this(call.object) {
            out.method_call(call.object, &call.method);
        } else {
            out.found.calls_objects = true;
        }
    }
    fn walk_in_null_safe_method_call(
        &self,
        call: &'ast NullSafeMethodCall<'arena>,
        out: &mut Collector<'r>,
    ) {
        if is_this(call.object) {
            out.method_call(call.object, &call.method);
        } else {
            out.found.calls_objects = true;
        }
    }
    fn walk_in_static_method_call(
        &self,
        call: &'ast StaticMethodCall<'arena>,
        out: &mut Collector<'r>,
    ) {
        out.method_call(call.class, &call.method);
    }
    fn walk_in_instantiation(&self, new: &'ast Instantiation<'arena>, out: &mut Collector<'r>) {
        out.call_on(new.class, atom("__construct"));
    }
    fn walk_in_assignment(&self, assignment: &'ast Assignment<'arena>, out: &mut Collector<'r>) {
        out.write(assignment.lhs);
    }
    fn walk_in_unary_prefix(&self, unary: &'ast UnaryPrefix<'arena>, out: &mut Collector<'r>) {
        if unary.operator.is_increment_or_decrement() {
            out.write(unary.operand);
        }
    }
    fn walk_in_unary_postfix(&self, unary: &'ast UnaryPostfix<'arena>, out: &mut Collector<'r>) {
        out.write(unary.operand);
    }
    fn walk_in_unset(&self, unset: &'ast Unset<'arena>, out: &mut Collector<'r>) {
        for value in unset.values.iter() {
            out.write(value);
        }
    }
    fn walk_anonymous_class(&self, _: &'ast AnonymousClass<'arena>, _: &mut Collector<'r>) {}
    fn walk_function(&self, _: &'ast Function<'arena>, _: &mut Collector<'r>) {}
    fn walk_class(&self, _: &'ast Class<'arena>, _: &mut Collector<'r>) {}
    fn walk_interface(&self, _: &'ast Interface<'arena>, _: &mut Collector<'r>) {}
    fn walk_trait(&self, _: &'ast Trait<'arena>, _: &mut Collector<'r>) {}
    fn walk_enum(&self, _: &'ast Enum<'arena>, _: &mut Collector<'r>) {}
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
}

// ─── Request-scoped memo ────────────────────────────────────────────────────

/// What has been read so far, for the request's other calls to reuse.
#[derive(Default)]
pub(crate) struct StaticWriteMemo {
    files: HashMap<String, Option<Rc<(FileContext, FileBodies)>>>,
    bodies: HashMap<StaticCallee, Option<Rc<ReadBody>>>,
}

/// The body of a callee, its names resolved.
struct ReadBody {
    statics: ResolvedStatics,
    /// Where the body is declared, when it calls methods on objects other
    /// than `$this` and is the project's own.
    objects_at: Option<DeclarationSite>,
}

/// The file a function or method is declared in, and where its name is.
type DeclarationSite = (Atom, u32);

/// Everything a callee writes, through the calls it makes included, by the
/// calls on objects followed from it.
type TotalMemo = crate::type_engine::BoundedMemo<(StaticCallee, u8), Rc<[WrittenStatic]>>;

/// The methods each body calls on objects other than `$this`.
type ObjectCallMemo = crate::type_engine::BoundedMemo<DeclarationSite, Rc<[StaticCallee]>>;

thread_local! {
    static STATIC_WRITE_MEMO: RefCell<Option<StaticWriteMemo>> = const { RefCell::new(None) };
    static TOTAL_MEMO: RefCell<Option<TotalMemo>> = const { RefCell::new(None) };
    static OBJECT_CALL_MEMO: RefCell<Option<ObjectCallMemo>> = const { RefCell::new(None) };

    /// The callees being followed, and the bodies being walked.  Walking
    /// one may read another body for its return type, and that walk may
    /// meet a call to follow.
    static TOTALS_VISITED: RefCell<HashSet<StaticCallee>> = RefCell::new(HashSet::new());
    static OBJECT_CALLS_VISITED: RefCell<HashSet<DeclarationSite>> = RefCell::new(HashSet::new());
}

/// How many times in a row a call on an object other than `$this` leads to
/// the next body read, counted from a body the call site runs itself:
/// `$box->reset()` is followed into the `$this->store->clear()` it makes,
/// and that into what it calls on its own class, by name or as a function.
///
/// Each body followed this way has to be walked.  In code that hands many
/// objects around, going on from there reaches most of the project from
/// any one call, so following one more doubles what it costs.
pub(crate) const OBJECT_HOPS: u8 = 1;

/// How many followings, and walks of a body for its calls, may nest.
///
/// The call graph itself is followed in a loop and costs no depth.  They
/// nest only where walking a body reads another one to type an expression.
const MAX_STATIC_WRITE_DEPTH: u8 = 2;

/// The guard [`with_static_write_memo`] hands back.
pub(crate) type StaticWriteMemoGuard = (
    crate::type_engine::MemoGuard<StaticWriteMemo>,
    crate::type_engine::MemoGuard<TotalMemo>,
    crate::type_engine::MemoGuard<ObjectCallMemo>,
);

pub(super) fn with_static_write_memo(scope: crate::type_engine::MemoScope) -> StaticWriteMemoGuard {
    (
        crate::type_engine::activate_memo(&STATIC_WRITE_MEMO, scope),
        crate::type_engine::activate_memo(&TOTAL_MEMO, scope),
        crate::type_engine::activate_memo(&OBJECT_CALL_MEMO, scope),
    )
}

/// Read the memo.  It must not be borrowed while a body is read, which
/// loads classes and may come back here.
fn memo<T>(read: impl FnOnce(&mut StaticWriteMemo) -> T) -> Option<T> {
    STATIC_WRITE_MEMO.with(|cell| cell.borrow_mut().as_mut().map(read))
}

/// Add to `out` every static property `body` writes, itself or through the
/// calls it makes, following calls on objects as many times in a row as
/// `hops` says (see [`OBJECT_HOPS`]).
pub(crate) fn add_static_writes(
    backend: Option<&Backend>,
    body: ResolvedStatics,
    hops: u8,
    out: &mut Vec<WrittenStatic>,
) {
    out.extend(body.writes);
    add_callee_static_writes(backend, &body.callees, hops, out);
}

/// Add to `out` every static property the `callees` write, with `hops` as
/// for [`add_static_writes`].
pub(crate) fn add_callee_static_writes(
    backend: Option<&Backend>,
    callees: &[StaticCallee],
    hops: u8,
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
        out.extend_from_slice(&total(backend, *callee, hops));
    }
}

/// Whether a body other than the one around `offset`, in the class
/// `current` being walked, may write the static property `name` read
/// through `class`.
///
/// Only a private property of a class that uses no trait says: every body
/// that can write it is in that class.  When the one being walked is the
/// only one, as it is for a value a method keeps for its next call, only
/// running that very method again could write it.
pub(crate) fn written_elsewhere(
    backend: &Backend,
    class: &str,
    name: &str,
    current: Atom,
    offset: u32,
) -> bool {
    let loader = |n: Fqn<'_>| backend.find_or_load_class(&n);
    let Some(declaring) =
        declaring_class(class, name, &loader).and_then(|declaring| loader(Fqn::new(&declaring)))
    else {
        return true;
    };
    let confined = declaring.kind != ClassLikeKind::Trait
        && declaring.used_traits.is_empty()
        && declaring
            .properties
            .iter()
            .any(|p| p.name.as_str() == name && p.visibility == Visibility::Private);
    if !confined {
        return true;
    }
    let uri = backend
        .symbols
        .fqn_uri_index
        .read()
        .get(&declaring.fqn())
        .cloned();
    let _memo = with_static_write_memo(crate::type_engine::MemoScope::Shared);
    let Some(file) = uri.and_then(|uri| file(backend, uri)) else {
        return true;
    };
    let bodies = &file.1;
    let here = (declaring.fqn() == current)
        .then(|| bodies.keys().copied().filter(|&at| at <= offset).max())
        .flatten();
    bodies.iter().any(|(&at, body)| {
        Some(at) != here
            && body
                .writes
                .iter()
                .any(|(_, written)| written.is_none_or(|written| written == *name))
    })
}

/// Everything `root` writes: what its body does, and every body reachable
/// from it in `hops` calls on objects, each read once.
fn total(backend: &Backend, root: StaticCallee, hops: u8) -> Rc<[WrittenStatic]> {
    crate::type_engine::memoized_bounded_inference(
        &TOTAL_MEMO,
        &TOTALS_VISITED,
        crate::type_engine::BoundedInference::StaticWrites,
        MAX_STATIC_WRITE_DEPTH,
        (root, hops),
        root,
        || {
            let mut writes: HashSet<WrittenStatic> = HashSet::new();
            let mut visited = HashSet::from([root]);
            // First in, first out, so a callee is first met with the most
            // hops left that it is ever met with.
            let mut pending = VecDeque::from([(root, hops)]);
            while let Some((callee, hops)) = pending.pop_front() {
                if let Some(total) =
                    crate::type_engine::memoized_answer(&TOTAL_MEMO, &(callee, hops))
                {
                    writes.extend(total.iter().copied());
                    continue;
                }
                let Some(body) = body(backend, callee) else {
                    continue;
                };
                writes.extend(body.statics.writes.iter().copied());
                // Ahead of the calls on objects of every body at this hop.
                for callee in body.statics.callees.iter().copied() {
                    if visited.insert(callee) {
                        pending.push_front((callee, hops));
                    }
                }
                if hops > 0
                    && let Some(site) = body.objects_at
                {
                    for callee in object_callees(backend, site).iter().copied() {
                        if visited.insert(callee) {
                            pending.push_back((callee, hops - 1));
                        }
                    }
                }
            }
            writes.into_iter().collect()
        },
    )
}

/// The methods the body declared at `site` calls on objects other than
/// `$this`.
fn object_callees(backend: &Backend, site: DeclarationSite) -> Rc<[StaticCallee]> {
    crate::type_engine::memoized_bounded_inference(
        &OBJECT_CALL_MEMO,
        &OBJECT_CALLS_VISITED,
        crate::type_engine::BoundedInference::ObjectCalls,
        MAX_STATIC_WRITE_DEPTH,
        site,
        site,
        || {
            let (uri, name_offset) = site;
            super::callee_body::with_callee_body(
                backend,
                &uri,
                name_offset,
                "",
                crate::type_engine::variable::resolution::object_callees_in_body,
            )
            .into()
        },
    )
}

fn body(backend: &Backend, callee: StaticCallee) -> Option<Rc<ReadBody>> {
    if let Some(Some(body)) = memo(|memo| memo.bodies.get(&callee).cloned()) {
        return body;
    }
    let body = read_body(backend, callee).map(Rc::new);
    memo(|memo| memo.bodies.insert(callee, body.clone()));
    body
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
            let loader = |n: Fqn<'_>| backend.find_or_load_class(&n);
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
            let uri = backend
                .symbols
                .fqn_uri_index
                .read()
                .get(&owner.fqn())
                .cloned()?;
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
    let in_package =
        backend.is_installed_package_uri(&uri, &backend.workspace.vendor_uri_prefixes.lock());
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
        objects_at: (body.calls_objects && !in_package).then_some(site),
    })
}

/// The bodies `uri` declares, all collected from one parse.
fn file(backend: &Backend, uri: String) -> Option<Rc<(FileContext, FileBodies)>> {
    if let Some(Some(file)) = memo(|memo| memo.files.get(&uri).cloned()) {
        return file;
    }
    let file = backend.get_file_content_arc(&uri).map(|content| {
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
        Rc::new((file_ctx, bodies))
    });
    memo(|memo| memo.files.insert(uri, file.clone()));
    file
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

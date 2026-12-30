//! The classes a class's own methods assign to one of its properties, for
//! a property whose declaration names no class (`object`, `mixed`,
//! `object|bool`, or no type at all) or whose type is itself only read off
//! the assignments the parser can type.
//!
//! Each `$this->prop = …` in a method of the class is read just before the
//! assignment runs, by walking the method to it, so the value is typed the
//! way the method sees it there: narrowed by the checks around it, and
//! resolved through calls and the rest of the shared pipeline.
//!
//! The class a property is asked of and every property that question leads
//! to are worked out together (see [`Solver`]): a value read from another
//! such property takes what has been found for that one so far, and the
//! methods are walked again when more turns up.  So a method is walked a
//! few times however many properties it assigns, and properties assigned
//! from each other cost no more than independent ones.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use mago_syntax::walker::Walker;

use crate::Backend;
use crate::atom::{Atom, atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::PhpType;
use crate::type_engine::BoundedInference::PropertyAssignments;
use crate::type_engine::call_resolution::{infer_afresh_over, isolated_body_memos};
use crate::types::{ClassInfo, Visibility};

use super::*;

/// The classes each property a method assigns is assigned there.
type MethodValues = Rc<[(Atom, Vec<ResolvedType>)]>;

/// What has been worked out, for the length of a request or a file's
/// diagnostic pass.
#[derive(Default)]
pub(crate) struct AssignedMemo {
    /// By class FQN and property.
    properties: HashMap<(Atom, Atom), Vec<ResolvedType>>,
    /// By class FQN and where the method starts.
    methods: HashMap<(Atom, u32), MethodValues>,
}

thread_local! {
    static ASSIGNED_MEMO: RefCell<Option<AssignedMemo>> = const { RefCell::new(None) };

    /// The question being answered on this thread, if any.
    static SOLVER: RefCell<Option<Solver>> = const { RefCell::new(None) };

    /// Numbers the states a solver goes through; see [`Solver::state`].
    static STATES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };

    /// How many method bodies this thread has walked for what they assign.
    #[cfg(test)]
    static TEST_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many classes away from the one asked about the properties of other
/// classes are still read.
///
/// Within one class every property a value leads to is read.  Following
/// them from class to class would reach most of a project from any one
/// property.
const MAX_CLASS_DISTANCE: u8 = 2;

/// The guard [`with_property_assignment_memo`] hands back.
pub(crate) type PropertyAssignmentMemoGuard = crate::type_engine::MemoGuard<AssignedMemo>;

/// Activate [`ASSIGNED_MEMO`] for the current thread.
pub(crate) fn with_property_assignment_memo(
    scope: crate::type_engine::MemoScope,
) -> PropertyAssignmentMemoGuard {
    crate::type_engine::activate_memo(&ASSIGNED_MEMO, scope)
}

/// Set the property assignments being read aside, for an inference that
/// starts afresh.
pub(crate) fn set_property_assignments_aside() -> crate::type_engine::SetAside<Option<Solver>> {
    crate::type_engine::SetAside::new(&SOLVER)
}

/// What identifies the state of the property assignments being read on this
/// thread, or `None` when none are.  A walk made while they are read sees
/// only what was found so far, so memos keyed on the inference context fold
/// this in.
pub(crate) fn property_assignments_in_progress() -> Option<u64> {
    SOLVER.with(|solver| solver.borrow().as_ref().map(|solver| solver.state))
}

/// Whether a property declared as `declared` (`None` for no type) can hold
/// an object without naming its class, so that what it is assigned says
/// more than the declaration does.
pub(crate) fn declares_no_class(declared: Option<&PhpType>) -> bool {
    let Some(declared) = declared else {
        return true;
    };
    declared
        .union_members()
        .into_iter()
        .any(|member| member.is_mixed() || member.is_object())
}

/// The classes the methods of `owner` and its ancestors assign to its
/// property `prop_name`, when `declared`, the type a read of it has by its
/// declaration, can hold an object but names no class (see
/// [`declares_no_class`]); nothing otherwise.
pub(crate) fn assigned_classes_of_vague_property(
    backend: Option<&Backend>,
    owner: &ClassInfo,
    prop_name: &str,
    declared: Option<&PhpType>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<ResolvedType> {
    match backend {
        Some(backend) if declares_no_class(declared) => {
            assigned_property_classes(backend, owner, prop_name, class_loader)
        }
        _ => Vec::new(),
    }
}

/// `read`, the type a read of `owner`'s property `prop_name` has going by
/// the class alone, joined by the classes the methods of `owner` and its
/// ancestors assign to it when that type is only what the parser could read
/// off the assignments (see [`crate::types::PropertyInfo::type_is_inferred`]).
///
/// A class `read` already names keeps the spelling it has there.
pub(crate) fn join_assigned_to_inferred(
    read: PhpType,
    backend: Option<&Backend>,
    owner: &ClassInfo,
    prop_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    let Some(backend) = backend else {
        return read;
    };
    // One that names no class is joined by the readers of vague properties.
    if declares_no_class(Some(&read))
        || !crate::inheritance::property_type_is_inferred(owner, prop_name, class_loader)
    {
        return read;
    }
    let mut assigned = assigned_property_classes(backend, owner, prop_name, class_loader);
    if assigned.is_empty() {
        return read;
    }
    let named: Vec<Atom> = read
        .extract_class_names()
        .iter()
        .filter_map(|name| class_loader(Fqn::new(name.trim_start_matches('\\'))))
        .map(|class| class.fqn())
        .collect();
    // A template of the class reads as its bound inside the class; `read`
    // has what this instance binds it to.
    let templates: Vec<String> = owner.template_params.iter().map(Atom::to_string).collect();
    assigned.retain(|rt| {
        rt.class_info
            .as_ref()
            .is_some_and(|class| !named.contains(&class.fqn()))
            && !rt.type_string.references_any_template_param(&templates)
    });
    if assigned.is_empty() {
        return read;
    }
    PhpType::union(vec![read, ResolvedType::types_joined(&assigned)])
}

/// The classes the methods of `owner` and of its ancestors assign to its
/// property `prop_name`, each read where it is assigned.
///
/// Only an ordinary property is read: one that is declared, holds no
/// hooks, and is not reached through `__set`.  A private property is only
/// written by the class that declares it.
pub(super) fn assigned_property_classes(
    backend: &Backend,
    owner: &ClassInfo,
    prop_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<ResolvedType> {
    let mut chain: Vec<Arc<ClassInfo>> = Vec::new();
    let mut seen: HashSet<Atom> = HashSet::new();
    let mut next = class_loader(Fqn::new(&owner.fqn()));
    let mut declared = false;
    while let Some(class) = next {
        if !seen.insert(atom(&class.fqn())) {
            break;
        }
        next = class
            .parent_class
            .as_ref()
            .and_then(|parent| class_loader(Fqn::new(parent)));
        let own = class.properties.iter().find(|p| p.name == prop_name);
        if let Some(prop) = own {
            if prop.has_hooks || prop.is_static || prop.is_virtual {
                return Vec::new();
            }
            if prop.visibility == Visibility::Private {
                // The subclasses below it write a property of their own.
                chain.clear();
                chain.push(Arc::clone(&class));
                push_traits(&class, class_loader, &mut seen, &mut chain);
                declared = true;
                break;
            }
            declared = true;
        }
        chain.push(Arc::clone(&class));
        push_traits(&class, class_loader, &mut seen, &mut chain);
    }
    // A trait's property is declared on the class that uses it.
    declared = declared
        || chain.iter().any(|class| {
            class.kind == crate::types::ClassLikeKind::Trait
                && class
                    .properties
                    .iter()
                    .any(|p| p.name == prop_name && !p.has_hooks && !p.is_static && !p.is_virtual)
        });
    if !declared
        || crate::virtual_members::property_write_is_magic(
            owner,
            prop_name,
            class_loader,
            Some(&backend.resolved_class_cache),
        )
    {
        return Vec::new();
    }

    let mut classes: Vec<ResolvedType> = Vec::new();
    for class in &chain {
        for rt in assigned_in_class(backend, class, prop_name) {
            ResolvedType::push_unique(&mut classes, rt);
        }
    }
    classes
}

/// Add the traits `class` uses, and the traits they use, to `chain`.
fn push_traits(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    seen: &mut HashSet<Atom>,
    chain: &mut Vec<Arc<ClassInfo>>,
) {
    for name in &class.used_traits {
        if let Some(used) = class_loader(Fqn::new(name))
            && seen.insert(atom(&used.fqn()))
        {
            chain.push(Arc::clone(&used));
            push_traits(&used, class_loader, seen, chain);
        }
    }
}

/// The classes the methods `class` itself declares assign to `$this->prop_name`.
///
/// Asked while a [`Solver`] is at work, this is what it found so far.
fn assigned_in_class(
    backend: &Backend,
    class: &Arc<ClassInfo>,
    prop_name: &str,
) -> Vec<ResolvedType> {
    let prop = atom(prop_name);
    let known = ASSIGNED_MEMO.with(|memo| {
        memo.borrow()
            .as_ref()?
            .properties
            .get(&(atom(&class.fqn()), prop))
            .cloned()
    });
    if let Some(known) = known {
        return known;
    }
    if let Some(so_far) = Solver::with(|solver| solver.read(class, prop)) {
        return so_far;
    }
    infer_afresh_over(PropertyAssignments, || solve(backend, class, prop))
}

/// Works out what a property is assigned together with every property that
/// question leads to.
///
/// The methods that assign a property asked for are walked once each.  A
/// walk that reads another property asks for it and goes on with the
/// classes found for it so far, so walks never nest.  If a property gained
/// a class after it was read, the methods are walked again, until none
/// does.
pub(crate) struct Solver {
    /// The classes with a property asked for; the first is the one the
    /// question is about.
    classes: Vec<ClassReading>,
    index: HashMap<Atom, usize>,
    /// The class whose method is being walked.
    walking: usize,
    /// Whether a property that was already read gained a class.
    gained: bool,
    /// Whether a property was left unread for being too many classes away.
    cut: bool,
    /// Whether what a property is assigned changed after a walk read it,
    /// a new class or not.
    changed: bool,
    /// Changes whenever what a walk can see may have, and is unique to this
    /// solver.
    state: u64,
}

/// What a [`Solver`] knows about one class.
struct ClassReading {
    class: Arc<ClassInfo>,
    /// How many classes away it is from the one the question is about.
    distance: u8,
    properties: HashMap<Atom, PropertyReading>,
    /// What each method walked so far assigns, by where it starts.
    methods: HashMap<u32, MethodValues>,
    /// The methods that need no walk until something is gained.
    walked: HashSet<u32>,
    /// Whether a method that assigns a property asked for may still have
    /// to be walked.
    pending: bool,
}

#[derive(Default)]
struct PropertyReading {
    asked: bool,
    /// Whether a walk already went by `classes`.
    read: bool,
    classes: Vec<ResolvedType>,
    /// Every class named by what `classes` has ever held.  Walking again
    /// only for a new one ends even where a value wraps the one before
    /// (`$this->box = new Box($this->box)`).
    names: HashSet<String>,
}

impl Solver {
    fn new(class: &Arc<ClassInfo>, prop: Atom) -> Self {
        let mut solver = Self {
            classes: Vec::new(),
            index: HashMap::new(),
            walking: 0,
            gained: false,
            cut: false,
            changed: false,
            state: next_state(),
        };
        let class = solver.add(class, 0);
        solver.ask(class, prop);
        solver
    }

    /// Run `f` on the solver at work on this thread, if there is one.
    fn with<T>(f: impl FnOnce(&mut Self) -> T) -> Option<T> {
        SOLVER.with(|solver| solver.borrow_mut().as_mut().map(f))
    }

    fn add(&mut self, class: &Arc<ClassInfo>, distance: u8) -> usize {
        self.classes.push(ClassReading {
            class: Arc::clone(class),
            distance,
            properties: HashMap::new(),
            methods: HashMap::new(),
            walked: HashSet::new(),
            pending: false,
        });
        self.index
            .insert(atom(&class.fqn()), self.classes.len() - 1);
        self.classes.len() - 1
    }

    fn ask(&mut self, class: usize, prop: Atom) -> &mut PropertyReading {
        let class = &mut self.classes[class];
        let reading = class.properties.entry(prop).or_default();
        if !reading.asked {
            reading.asked = true;
            class.pending = true;
        }
        reading
    }

    /// What `prop` of `class` was found assigned so far, for the walk being
    /// made.
    fn read(&mut self, class: &Arc<ClassInfo>, prop: Atom) -> Vec<ResolvedType> {
        let index = self.index.get(&atom(&class.fqn())).copied();
        let distance = match index {
            Some(index) if index == self.walking => self.classes[index].distance,
            _ => self.classes[self.walking].distance + 1,
        };
        let index = match index {
            Some(index) => {
                let known = &mut self.classes[index].distance;
                if distance < *known {
                    *known = distance;
                    // What was too far from it may be near enough now.
                    self.gained |= self.cut;
                }
                index
            }
            None if distance > MAX_CLASS_DISTANCE => {
                self.cut = true;
                return Vec::new();
            }
            None => self.add(class, distance),
        };
        let reading = self.ask(index, prop);
        reading.read = true;
        reading.classes.clone()
    }

    /// The class to walk methods of next, nearest first.
    fn next_class(&self) -> Option<usize> {
        (0..self.classes.len())
            .filter(|&index| self.classes[index].pending)
            .min_by_key(|&index| self.classes[index].distance)
    }

    /// Whether the methods have to be walked again, having noted that none
    /// was.
    fn starts_over(&mut self) -> bool {
        if !std::mem::take(&mut self.gained) {
            return false;
        }
        self.cut = false;
        self.changed = false;
        self.state = next_state();
        for class in &mut self.classes {
            class.walked.clear();
            class.pending = true;
        }
        true
    }

    /// Note what the method starting at `start` of `class` assigns.
    /// `methods` are the starts of the class's methods in source order.
    fn found(&mut self, class: usize, start: u32, values: MethodValues, methods: &[u32]) {
        let class = &mut self.classes[class];
        class.walked.insert(start);
        let before = class.methods.insert(start, Rc::clone(&values));
        let props = values.iter().chain(before.iter().flat_map(|b| b.iter()));
        for prop in props.map(|(prop, _)| *prop).collect::<HashSet<_>>() {
            let mut classes = Vec::new();
            for values in methods.iter().filter_map(|m| class.methods.get(m)) {
                for (_, types) in values.iter().filter(|(p, _)| *p == prop) {
                    for rt in types {
                        ResolvedType::push_unique(&mut classes, rt.clone());
                    }
                }
            }
            let reading = class.properties.entry(prop).or_default();
            for rt in &classes {
                let named = rt.class_info.iter().map(|class| class.fqn().to_string());
                for name in named.chain(rt.type_string.extract_class_names()) {
                    self.gained |= reading.names.insert(name) && reading.read;
                }
            }
            self.changed |= reading.read && !same_types(&reading.classes, &classes);
            reading.classes = classes;
        }
    }

    /// Keep what holds for whoever asks next, and answer the question.
    ///
    /// That is everything when no property was too far away to read, and
    /// otherwise what was found for the class the question is about: asked
    /// about another of its properties, a solver would read as far.
    fn finish(mut self, prop: Atom) -> Vec<ResolvedType> {
        let answer = self.classes[0]
            .properties
            .get(&prop)
            .map(|reading| reading.classes.clone())
            .unwrap_or_default();
        let settled = if self.cut { 1 } else { self.classes.len() };
        ASSIGNED_MEMO.with(|memo| {
            let mut memo = memo.borrow_mut();
            let Some(memo) = memo.as_mut() else { return };
            for reading in self.classes.drain(..settled) {
                let fqn = atom(&reading.class.fqn());
                for (prop, found) in reading.properties {
                    if found.asked {
                        memo.properties.insert((fqn, prop), found.classes);
                    }
                }
                for (start, values) in reading.methods {
                    memo.methods.insert((fqn, start), values);
                }
            }
        });
        answer
    }
}

fn next_state() -> u64 {
    STATES.with(|states| {
        states.set(states.get().wrapping_add(1));
        states.get()
    })
}

/// The text a class is declared in, parsed for as long as a solver is at
/// work.
struct Source {
    uri: String,
    content: Arc<String>,
    _parsed: crate::parser::ParseCacheGuard<'static>,
}

/// What `prop` of `class` is assigned, worked out by a [`Solver`].
fn solve(backend: &Backend, class: &Arc<ClassInfo>, prop: Atom) -> Vec<ResolvedType> {
    let own_text = crate::parser::own_file_address();
    SOLVER.set(Some(Solver::new(class, prop)));
    // Before the memos below, which hold what was found in these texts by
    // their address.
    let mut sources: HashMap<usize, Option<Source>> = HashMap::new();
    let mut memos = Some(isolated_body_memos());
    loop {
        let Some(Some((index, class))) = Solver::with(|solver| {
            let index = solver.next_class()?;
            Some((index, Arc::clone(&solver.classes[index].class)))
        }) else {
            if Solver::with(Solver::starts_over) != Some(true) {
                break;
            }
            // They hold answers read off the properties as they were.
            drop(memos.take());
            memos = Some(isolated_body_memos());
            continue;
        };
        let source = sources
            .entry(index)
            .or_insert_with(|| source_of(backend, &class));
        if let Some(source) = source {
            walk_methods(backend, index, &class, source);
        }
        Solver::with(|solver| solver.classes[index].pending = false);
    }
    // Every property the last walks read held what it was found to hold in
    // the end, so they saw what a walk made from here on sees. The methods
    // that assign a property are often the longest there are, and the pass
    // walks those of its own file again for their diagnostics. Only that
    // file's text is sure to outlive the memos the loops go into.
    let reusable = match (
        own_text,
        Solver::with(|solver| solver.cut || solver.changed),
    ) {
        (Some(text), Some(false)) => settled_loops_of(
            text,
            crate::type_engine::call_resolution::body_inference_context(),
        ),
        _ => Vec::new(),
    };
    drop(memos);
    offer_settled_loops(reusable);
    SOLVER
        .take()
        .map(|solver| solver.finish(prop))
        .unwrap_or_default()
}

fn source_of(backend: &Backend, class: &ClassInfo) -> Option<Source> {
    let uri = backend
        .symbols
        .fqn_uri_index
        .read()
        .get(&class.fqn())
        .cloned()?;
    let content = backend.get_file_content_arc(&uri)?;
    Some(Source {
        _parsed: crate::parser::with_parse_cache_arc(Arc::clone(&content)),
        uri,
        content,
    })
}

/// Whether the text `body` of a class has an assignment to
/// `$this->prop_name`.
fn assigns(body: &str, prop_name: &str) -> bool {
    let target = format!("$this->{prop_name}");
    body.match_indices(&target).any(|(at, _)| {
        body[at + target.len()..]
            .trim_start()
            .strip_prefix('=')
            .is_some_and(|rest| !rest.starts_with(['=', '>']))
    })
}

/// Walk the methods of the solver's class `index` that assign a property
/// asked for, those the walks themselves ask for included.
fn walk_methods(backend: &Backend, index: usize, class: &ClassInfo, source: &Source) {
    let Source { uri, content, .. } = source;
    // Most classes never assign the property: tell from the text before
    // parsing anything.
    let Some(body) = content.get(class.start_offset as usize..class.end_offset as usize) else {
        return;
    };
    let assigned = Solver::with(|solver| {
        let properties = &solver.classes[index].properties;
        properties
            .iter()
            .any(|(prop, reading)| reading.asked && assigns(body, prop))
    });
    if assigned != Some(true) {
        return;
    }

    let fqn = atom(&class.fqn());
    let file_ctx = backend.file_context_in(uri, content);
    let loaders = backend.file_loaders(&file_ctx);
    // The scope cache keys on offsets alone, and the offsets below may
    // belong to another file.
    let _isolated = suspend_diagnostic_scope();

    crate::parser::with_parsed_program(content, "property_assignments", |program, content| {
        let mut sites = Sites {
            range: (class.start_offset, class.end_offset),
            method: None,
            found: Vec::new(),
        };
        for statement in program.statements.iter() {
            Finder.walk_statement(statement, &mut sites);
        }
        let starts: Vec<u32> = sites
            .found
            .iter()
            .map(|(method, _)| method.span().start.offset)
            .collect();

        let mut settled = false;
        while !settled {
            settled = true;
            for ((method, values), &start) in sites.found.iter().zip(&starts) {
                let (asked, tells) = Solver::with(|solver| {
                    let class = &solver.classes[index];
                    if class.walked.contains(&start) {
                        return (false, false);
                    }
                    let mut asked = values.iter().filter(|(prop, _)| {
                        class.properties.get(prop).is_some_and(|prop| prop.asked)
                    });
                    match asked.next() {
                        None => (false, false),
                        Some(first) => (
                            true,
                            std::iter::once(first)
                                .chain(asked)
                                .any(|(_, value)| !is_never_object(value)),
                        ),
                    }
                })
                .unwrap_or_default();
                if !asked {
                    continue;
                }
                crate::type_engine::body_reads::record(uri, method.name.span.start.offset);
                if !tells {
                    continue;
                }
                let known = ASSIGNED_MEMO
                    .with(|memo| memo.borrow().as_ref()?.methods.get(&(fqn, start)).cloned());
                let found = known.unwrap_or_else(|| {
                    Solver::with(|solver| solver.walking = index);
                    values_assigned_in(backend, &loaders, content, method, values)
                });
                Solver::with(|solver| solver.found(index, start, found, &starts));
                settled = false;
            }
        }
    });
}

/// Walk `method` for the classes of `values`, what it assigns to each
/// property.
fn values_assigned_in(
    backend: &Backend,
    loaders: &crate::resolution::FileLoaders<'_>,
    content: &str,
    method: &Method<'_>,
    values: &[(Atom, &Expression<'_>)],
) -> MethodValues {
    let MethodBody::Concrete(block) = &method.body else {
        return Rc::default();
    };
    let flow = WalkFlow {
        assigned_values: Some(AssignedValues::of(values.iter().map(|(_, value)| *value))),
        ..WalkFlow::default()
    };
    #[cfg(test)]
    TEST_WALKS.with(|walks| walks.set(walks.get() + 1));
    // Keyed on offsets alone, like the scope cache.
    let _isolated = crate::type_engine::resolver::with_isolated_chain_cache();
    let start = method.span().start.offset;
    walk_whole_body(
        FunctionLikeBody {
            parameters: &method.parameter_list,
            block,
            span_start: start,
            owner: BodyOwner::method(method),
        },
        &super::global_assignments::read_ctx(backend, loaders, content, start, &flow),
    );
    let mut assigned: Vec<(Atom, Vec<ResolvedType>)> = Vec::new();
    for (prop, value) in values {
        let types = flow
            .assigned_values
            .iter()
            .flat_map(|seen| seen.take(value));
        for rt in types.filter(|rt| rt.class_info.is_some()) {
            let at = assigned
                .iter()
                .position(|(p, _)| p == prop)
                .unwrap_or_else(|| {
                    assigned.push((*prop, Vec::new()));
                    assigned.len() - 1
                });
            ResolvedType::push_unique(&mut assigned[at].1, rt);
        }
    }
    assigned.into()
}

/// Whether `value` is one PHP never makes an object, whatever its operands
/// hold.
///
/// An arithmetic operator is not enough to tell: `GMP` and `BcMath\Number`
/// overload them.
fn is_never_object(value: &Expression<'_>) -> bool {
    let mut value = value;
    loop {
        match value {
            Expression::Parenthesized(inner) => value = inner.expression,
            Expression::Assignment(assignment) if assignment.operator.is_assign() => {
                value = assignment.rhs;
            }
            Expression::Literal(_)
            | Expression::CompositeString(_)
            | Expression::MagicConstant(_)
            | Expression::Array(_)
            | Expression::LegacyArray(_)
            | Expression::Construct(Construct::Isset(_) | Construct::Empty(_)) => return true,
            Expression::UnaryPrefix(prefix) => match prefix.operator {
                UnaryPrefixOperator::Not(_)
                | UnaryPrefixOperator::ArrayCast(..)
                | UnaryPrefixOperator::BoolCast(..)
                | UnaryPrefixOperator::BooleanCast(..)
                | UnaryPrefixOperator::DoubleCast(..)
                | UnaryPrefixOperator::RealCast(..)
                | UnaryPrefixOperator::FloatCast(..)
                | UnaryPrefixOperator::IntCast(..)
                | UnaryPrefixOperator::IntegerCast(..)
                | UnaryPrefixOperator::StringCast(..)
                | UnaryPrefixOperator::BinaryCast(..) => return true,
                UnaryPrefixOperator::Plus(_)
                | UnaryPrefixOperator::Negation(_)
                | UnaryPrefixOperator::ErrorControl(_) => value = prefix.operand,
                _ => return false,
            },
            Expression::Binary(binary) => {
                let operator = &binary.operator;
                if operator.is_concatenation()
                    || operator.is_comparison()
                    || operator.is_logical()
                    || operator.is_instanceof()
                {
                    return true;
                }
                if !is_never_object(binary.rhs) {
                    return false;
                }
                value = binary.lhs;
            }
            Expression::Conditional(conditional) => {
                if !is_never_object(conditional.r#else) {
                    return false;
                }
                value = conditional.then.unwrap_or(conditional.condition);
            }
            _ => return false,
        }
    }
}

/// Where the methods of one class assign its properties.
struct Sites<'a> {
    /// The span of the class's body.
    range: (u32, u32),
    /// The method being walked, when it belongs to the class.
    method: Option<&'a Method<'a>>,
    /// Each method that assigns a property, with the properties and the
    /// values it assigns them.
    found: Vec<(&'a Method<'a>, Vec<(Atom, &'a Expression<'a>)>)>,
}

/// Finds the `$this->prop = …` assignments of a class's methods.  A
/// closure, arrow function, nested function or anonymous class is left
/// out: what `$this` is there is not up to the class.
struct Finder;

impl<'ast, 'arena: 'ast> Walker<'ast, 'arena, Sites<'ast>> for Finder {
    crate::ast_walk::iterative_binary_walk!(Sites<'ast>);

    fn walk_in_method(&self, method: &'ast Method<'arena>, sites: &mut Sites<'ast>) {
        let start = method.span().start.offset;
        if sites.method.is_none() && start >= sites.range.0 && start < sites.range.1 {
            sites.method = Some(method);
        }
    }

    fn walk_out_method(&self, method: &'ast Method<'arena>, sites: &mut Sites<'ast>) {
        if sites
            .method
            .is_some_and(|current| std::ptr::eq(current, method))
        {
            sites.method = None;
        }
    }

    fn walk_function(&self, _: &'ast Function<'arena>, _: &mut Sites<'ast>) {}

    fn walk_closure(&self, _: &'ast Closure<'arena>, _: &mut Sites<'ast>) {}

    fn walk_arrow_function(&self, _: &'ast ArrowFunction<'arena>, _: &mut Sites<'ast>) {}

    fn walk_anonymous_class(&self, _: &'ast AnonymousClass<'arena>, _: &mut Sites<'ast>) {}

    fn walk_in_assignment(&self, assignment: &'ast Assignment<'arena>, sites: &mut Sites<'ast>) {
        let Some(method) = sites.method else {
            return;
        };
        if !matches!(assignment.operator, AssignmentOperator::Assign(_)) {
            return;
        }
        let Expression::Access(Access::Property(access)) = assignment.lhs else {
            return;
        };
        let Expression::Variable(Variable::Direct(object)) = access.object else {
            return;
        };
        if object.name != b"$this" {
            return;
        }
        let ClassLikeMemberSelector::Identifier(name) = &access.property else {
            return;
        };
        let assigned = (atom(bytes_to_str(name.value)), assignment.rhs);
        match sites.found.last_mut() {
            Some((current, values)) if std::ptr::eq(*current, method) => {
                values.push(assigned);
            }
            _ => sites.found.push((method, vec![assigned])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URI: &str = "file:///Table.php";

    /// How many times the diagnostics of `php` walk a method for what it
    /// assigns.
    fn walks(php: &str) -> usize {
        let backend = Backend::new_test();
        backend
            .open_files
            .write()
            .insert(URI.to_string(), Arc::new(php.to_string()));
        backend.update_ast(URI, php);
        let before = TEST_WALKS.with(std::cell::Cell::get);
        backend.collect_slow_diagnostics(URI, php, &mut Vec::new());
        TEST_WALKS.with(std::cell::Cell::get) - before
    }

    /// A class of `count` untyped properties, each computed from the next
    /// in a method that assigns them all.
    fn computed_from_each_other(count: usize) -> String {
        let declared: String = (0..count).map(|i| format!("public $p{i}; ")).collect();
        let assigned: String = (0..count)
            .map(|i| {
                let next = (i + 1) % count;
                format!("if ($row['k{i}']) {{ $this->p{i} = $this->p{next} + $row['w{i}']; }}\n")
            })
            .collect();
        format!(
            "<?php\nclass Table {{\n{declared}\npublic function fill(array $rows): void {{\n\
             foreach ($rows as $row) {{\n{assigned}}}\n}}\n}}\n"
        )
    }

    #[test]
    fn properties_computed_from_each_other_share_one_walk() {
        assert_eq!(walks(&computed_from_each_other(3)), 1);
        assert_eq!(walks(&computed_from_each_other(30)), 1);
    }

    #[test]
    fn a_method_that_only_assigns_scalars_is_not_walked() {
        let php = r#"<?php
class Table {
    public $width;
    public function reset(string $unit): void {
        $this->width = 0;
        $this->width = 'auto' . $unit;
        $this->width = $unit === 'px' ? [1, 2] : -1.5;
    }
    public function width() { return $this->width->value; }
}
"#;
        assert_eq!(walks(php), 0);
    }

    /// Each reading of `$box` wraps the one before, so its type never
    /// stops changing.
    #[test]
    fn a_value_wrapping_its_own_property_settles() {
        let php = r#"<?php
/** @template T */
class Box {
    /** @param T $value */
    public function __construct(public $value) {}
}
/**
 * @template T
 * @param T $value
 * @return Box<T>
 */
function boxed($value) { return new Box($value); }
class Table {
    public $box;
    public function wrap(): void { $this->box = boxed($this->box); }
    public function open() { return $this->box->value; }
}
"#;
        let walks = walks(php);
        assert!((1..=3).contains(&walks), "walked {walks} times");
    }
}

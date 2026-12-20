//! The classes a class's own methods assign to one of its properties, for
//! a property whose declaration names no class (`object`, `mixed`,
//! `object|bool`, or no type at all).
//!
//! Each `$this->prop = …` in a method of the class is read just before the
//! assignment runs, by walking the method to it, so the value is typed the
//! way the method sees it there: narrowed by the checks around it, and
//! resolved through calls and the rest of the shared pipeline.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

use mago_syntax::walker::Walker;

use crate::Backend;
use crate::atom::{Atom, atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::PhpType;
use crate::types::{ClassInfo, Visibility};

use super::*;

type AssignedKey = (Atom, Atom);
type AssignedMemo = crate::type_engine::BoundedMemo<AssignedKey, Vec<ResolvedType>>;

thread_local! {
    /// The `(class FQN, property)` pairs whose assignments are being read
    /// on this thread.  An assignment whose value reads the same property
    /// back (`$this->node = $this->node->next`) sees no assignments of it.
    static ASSIGNED_VISITED: RefCell<HashSet<AssignedKey>> = RefCell::new(HashSet::new());

    /// What each `(class FQN, property)` was found assigned, for the
    /// length of a request or a file's diagnostic pass.
    static ASSIGNED_MEMO: RefCell<Option<AssignedMemo>> = const { RefCell::new(None) };
}

/// How deep a property's assignments are read while reading another's.
///
/// Every level walks the methods that assign the property, and a value
/// that reads another property with no class of its own starts the next
/// level.  The re-entry guard stops a cycle; this bounds an acyclic chain.
const MAX_PROPERTY_ASSIGNMENT_DEPTH: u8 = 3;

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
pub(crate) fn set_property_assignments_aside() -> crate::type_engine::SetAside<HashSet<AssignedKey>>
{
    crate::type_engine::SetAside::new(&ASSIGNED_VISITED)
}

/// A hash of the property assignments being read on this thread, or
/// `None` when none is.  A walk made while one is read can see less than
/// one made outside it, so memos keyed on the inference context fold this
/// in.
pub(crate) fn property_assignments_in_progress() -> Option<u64> {
    use std::hash::{Hash, Hasher};
    ASSIGNED_VISITED.with(|set| {
        let set = set.borrow();
        if set.is_empty() {
            return None;
        }
        Some(set.iter().fold(0u64, |sum, key| {
            let mut member = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut member);
            sum.wrapping_add(member.finish())
        }))
    })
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

/// The classes the methods of `owner` and of its ancestors assign to its
/// property `prop_name`, each read where it is assigned.
///
/// Only an ordinary property is read: one that is declared, holds no
/// hooks, and is not reached through `__set`.  A private property is only
/// written by the class that declares it.
fn assigned_property_classes(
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
fn assigned_in_class(backend: &Backend, class: &ClassInfo, prop_name: &str) -> Vec<ResolvedType> {
    let key = (atom(&class.fqn()), atom(prop_name));
    crate::type_engine::memoized_bounded_inference(
        &ASSIGNED_MEMO,
        &ASSIGNED_VISITED,
        crate::type_engine::BoundedInference::PropertyAssignments,
        MAX_PROPERTY_ASSIGNMENT_DEPTH,
        key,
        key,
        || read_assignments(backend, class, prop_name),
    )
}

fn read_assignments(backend: &Backend, class: &ClassInfo, prop_name: &str) -> Vec<ResolvedType> {
    let Some(uri) = backend
        .symbols
        .fqn_uri_index
        .read()
        .get(&class.fqn())
        .cloned()
    else {
        return Vec::new();
    };
    let Some(content) = backend.get_file_content_arc(&uri) else {
        return Vec::new();
    };
    // Most classes never assign the property: tell from the text before
    // parsing anything.
    let Some(body) = content.get(class.start_offset as usize..class.end_offset as usize) else {
        return Vec::new();
    };
    let target = format!("$this->{prop_name}");
    if !body.match_indices(&target).any(|(at, _)| {
        body[at + target.len()..]
            .trim_start()
            .strip_prefix('=')
            .is_some_and(|rest| !rest.starts_with(['=', '>']))
    }) {
        return Vec::new();
    }

    let _parse_guard = crate::parser::with_parse_cache_arc(Arc::clone(&content));
    let file_ctx = backend.file_context_in(&uri, &content);
    let loaders = backend.file_loaders(&file_ctx);
    // The scope cache and the chain cache both key on offsets alone, and
    // the offsets below may belong to another file.
    let _isolated = (
        suspend_diagnostic_scope(),
        crate::type_engine::resolver::with_isolated_chain_cache(),
    );

    crate::parser::with_parsed_program(&content, "property_assignments", |program, content| {
        let mut sites = Sites {
            range: (class.start_offset, class.end_offset),
            method: None,
            found: Vec::new(),
        };
        let finder = Finder { prop_name };
        for statement in program.statements.iter() {
            finder.walk_statement(statement, &mut sites);
        }

        let mut classes: Vec<ResolvedType> = Vec::new();
        for (method, values) in sites.found {
            let MethodBody::Concrete(block) = &method.body else {
                continue;
            };
            crate::type_engine::body_reads::record(&uri, method.name.span.start.offset);
            for value in values {
                let at = value.span().start.offset;
                let flow = WalkFlow::default();
                let ctx =
                    super::global_assignments::read_ctx(backend, &loaders, content, at, &flow);
                let types = resolve_in_method_body(
                    CursorRead::Value(value),
                    method.parameter_list.parameters.iter(),
                    block.statements.iter(),
                    method.span().start.offset,
                    BodyOwner::method(method),
                    &ctx,
                )
                .unwrap_or_default();
                for rt in types {
                    if rt.class_info.is_some() {
                        ResolvedType::push_unique(&mut classes, rt);
                    }
                }
            }
        }
        classes
    })
}

/// Where the methods of one class assign the property [`Finder`] looks
/// for.
struct Sites<'a> {
    /// The span of the class's body.
    range: (u32, u32),
    /// The method being walked, when it belongs to the class.
    method: Option<&'a Method<'a>>,
    /// Each method that assigns the property, with the assigned values.
    found: Vec<(&'a Method<'a>, Vec<&'a Expression<'a>>)>,
}

/// Finds the `$this->prop = …` assignments of a class's methods.  A
/// closure, arrow function, nested function or anonymous class is left
/// out: what `$this` is there is not up to the class.
struct Finder<'n> {
    prop_name: &'n str,
}

impl<'ast, 'arena: 'ast> Walker<'ast, 'arena, Sites<'ast>> for Finder<'_> {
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
        if bytes_to_str(name.value) != self.prop_name {
            return;
        }
        match sites.found.last_mut() {
            Some((current, values)) if std::ptr::eq(*current, method) => {
                values.push(assignment.rhs);
            }
            _ => sites.found.push((method, vec![assignment.rhs])),
        }
    }
}

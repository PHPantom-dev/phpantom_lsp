//! A controller method named after @ in a route action. Indexing and
//! completion read the same registrations, including incomplete method names.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::call_args::argument_at;
use crate::laravel::virtual_members::route_groups::*;
use crate::laravel::virtual_members::router_bindings::{CallbackRun, RouterBindings, RouterRoot};
use crate::names::OwnedResolvedNames;
use crate::parser::{resolved_string_literal, walk_nodes_with};
use crate::symbol_map::StringKeyDependency;

#[derive(Clone, Default, PartialEq)]
struct Group {
    namespace: Option<NamespaceValue>,
    dependency: Option<StringKeyDependency>,
}

#[derive(Default)]
struct Scope<'a> {
    routers: RouterBindings<'a>,
    group: Group,
}

impl<'a> Scope<'a> {
    fn receiver<'n>(
        &self,
        root: &'n Expression<'n>,
        names: Option<&'n OwnedResolvedNames>,
    ) -> Option<Receiver> {
        let resolve = |class: &'n Identifier<'n>| match names {
            Some(names) => names.get(class.span().start.offset),
            None => Some(bytes_to_str(class.value())),
        };
        Some(Receiver {
            dependency: match self.routers.root(root, &resolve)? {
                RouterRoot::Facade(name) => {
                    StringKeyDependency::root_facade(strip_fqn_prefix(name))
                }
                RouterRoot::Bound | RouterRoot::Container => None,
            },
        })
    }

    fn closure(&self, expr: &'a Expression<'a>, callback: Option<Callback>) -> Option<Self> {
        let run = match callback {
            Some(Callback::Group(_)) => CallbackRun::Group,
            Some(_) => CallbackRun::Immediate,
            None => CallbackRun::Deferred,
        };
        let mut child = Scope {
            routers: self.routers.callback(expr, run)?,
            group: self.group.clone(),
        };
        if let Some(Callback::Group(group)) = callback {
            child.group = group;
        } else if run == CallbackRun::Deferred && child.group.namespace.is_some() {
            // A deferred callback can run after its declaring group has closed.
            child.group.namespace = Some(NamespaceValue::Unknowable);
        }
        Some(child)
    }
}

struct Receiver {
    dependency: Option<StringKeyDependency>,
}

struct Action<'a> {
    controller: String,
    method: &'a str,
    start: u32,
    end: u32,
    dependency: Option<StringKeyDependency>,
}

fn string_action<'a>(
    expr: &'a Expression<'a>,
    content: &str,
    group: &Group,
    receiver: Receiver,
) -> Option<Action<'a>> {
    let expr = crate::parser::unwrap_parens(expr);
    let expr = match expr {
        Expression::Array(_) | Expression::LegacyArray(_) => {
            let RouteOption::Value(value) = route_option(expr, content, "uses", None) else {
                return None;
            };
            value
        }
        other => other,
    };
    let (value, start, end) = resolved_string_literal(crate::parser::unwrap_parens(expr), content)?;
    let (class, method) = value.split_once('@')?;
    // An included file can acquire a namespace at its load site. A short
    // class name without a local prefix would guess a global controller.
    if matches!(group.namespace, None | Some(NamespaceValue::Absent)) && !class.contains('\\') {
        return None;
    }
    let controller = prefix_class(class, group.namespace.as_ref())?;
    let delimiter = content.get(start..end)?.find('@')?;
    Some(Action {
        controller,
        method,
        start: (start + delimiter + 1) as u32,
        end: end as u32,
        dependency: receiver.dependency.or(group.dependency),
    })
}

struct Macro<'a> {
    body: &'a Expression<'a>,
    declaration: Option<StringKeyDependency>,
    invocation: Option<Group>,
}

/// Group attributes are evaluated outside the callback. Record the scope
/// by the callback's own offset, including each member of a callback array.
enum Callback {
    Group(Group),
    Immediate,
    Macro,
}

#[derive(Default)]
struct Registrations<'a> {
    callbacks: HashMap<u32, Callback>,
    declarations: HashSet<u32>,
    macros: HashMap<&'a str, Macro<'a>>,
    invoked: Vec<&'a str>,
}

impl<'a> Registrations<'a> {
    fn registration(
        &mut self,
        call: &'a Call<'a>,
        scope: &Scope<'a>,
        content: &str,
        names: Option<&OwnedResolvedNames>,
    ) -> Option<Action<'a>> {
        let (method, args, object, class) = match call {
            Call::Method(mc) => (&mc.method, &mc.argument_list, Some(mc.object), None),
            Call::StaticMethod(sc) => (&sc.method, &sc.argument_list, None, Some(sc.class)),
            Call::Function(f) => {
                if let Some(callee) = crate::parser::invoked_closure_literal(f.function) {
                    self.callbacks
                        .insert(callee.span().start.offset, Callback::Immediate);
                }
                return None;
            }
            _ => return None,
        };
        let ClassLikeMemberSelector::Identifier(ident) = method else {
            return None;
        };
        let name = ident.value;
        let group = name.eq_ignore_ascii_case(b"group");
        let register_macro = name.eq_ignore_ascii_case(b"macro");
        if !group && !register_macro && !is_registration_verb(name) && self.macros.is_empty() {
            return None;
        }
        let (root, registrar) = class
            .map(|c| (c, false))
            .or_else(|| object.and_then(router_receiver))?;
        let receiver = scope.receiver(root, names)?;
        let dependency = receiver.dependency.or(scope.group.dependency);
        if group {
            let body = group_callback(args, registrar)?;
            let own = match object {
                Some(o) if registrar => chain_namespace_prefix(o, content),
                _ => namespace_option_from_args(args, content),
            };
            let namespace = merge_namespace(scope.group.namespace.as_ref(), own);
            for_each_route_body(body, |expr| {
                if matches!(expr, Expression::Closure(_) | Expression::ArrowFunction(_)) {
                    self.callbacks.insert(
                        expr.span().start.offset,
                        Callback::Group(Group {
                            namespace: Some(namespace.clone()),
                            dependency,
                        }),
                    );
                }
            });
        } else if register_macro {
            let (key, body) = router_macro(args, content)?;
            let offset = body.span().start.offset;
            self.callbacks.insert(offset, Callback::Macro);
            // A new declaration replaces the previous body. Revisiting
            // the same declaration during propagation must keep its callers.
            if self.declarations.insert(offset) {
                self.macros.insert(
                    key,
                    Macro {
                        body,
                        declaration: dependency,
                        invocation: None,
                    },
                );
            }
        } else if is_registration_verb_for_receiver(name, registrar) {
            let index = action_argument_index(&name.to_ascii_lowercase())?;
            return string_action(
                argument_at(args, index, b"action")?,
                content,
                &scope.group,
                receiver,
            );
        } else if let Some(m) = self.macros.get_mut(bytes_to_str(name)) {
            let mut group = scope.group.clone();
            group.dependency = dependency;
            if let Some(old) = &m.invocation {
                if old.namespace != group.namespace {
                    group.namespace = Some(NamespaceValue::Unknowable);
                }
                group.dependency = group.dependency.or(old.dependency);
            }
            if m.invocation.as_ref() != Some(&group) {
                self.invoked.push(bytes_to_str(name));
                m.invocation = Some(group);
            }
        }
        None
    }

    fn walk(
        &mut self,
        root: Node<'a, 'a>,
        scope: Scope<'a>,
        content: &str,
        names: Option<&OwnedResolvedNames>,
        visit: &mut impl FnMut(Action<'a>),
    ) {
        // The parser hands each child its parent's depth. Discard finished
        // siblings so finding a binding costs only the active scope.
        let mut scopes = vec![scope];
        walk_nodes_with(root, 0usize, |node, depth| {
            scopes.truncate(depth + 1);
            let scope = scopes.last()?;
            match node {
                Node::Function(_) | Node::Method(_) | Node::PropertyHook(_) => {
                    scopes.push(Scope::default());
                    return Some(depth + 1);
                }
                Node::Expression(
                    expr @ (Expression::Closure(_) | Expression::ArrowFunction(_)),
                ) => {
                    let start = expr.span().start.offset;
                    let callback = self.callbacks.remove(&start);
                    if matches!(callback, Some(Callback::Macro)) {
                        return None;
                    }
                    scopes.push(scope.closure(expr, callback)?);
                    return Some(depth + 1);
                }
                Node::Assignment(assign) => scope.routers.assign(assign),
                Node::ForeachTarget(target) => scope.routers.foreach_target(target),
                Node::Call(call) => {
                    if let Some(action) = self.registration(call, scope, content, names) {
                        visit(action);
                    }
                }
                _ => {}
            }
            Some(depth)
        });
    }
}

fn visit_actions<'a>(
    program: &'a Program<'a>,
    content: &str,
    names: Option<&OwnedResolvedNames>,
    route_file: bool,
    mut visit: impl FnMut(Action<'a>),
) {
    let mut file = Scope::default();
    if route_file {
        file.routers = RouterBindings::route_file();
    }
    let mut registrations = Registrations::default();
    registrations.walk(Node::Program(program), file, content, names, &mut visit);
    // A later caller can change an already visited macro's namespace.
    // Keep its actions private until all callers agree. A second distinct
    // namespace makes the target unknown permanently, even around a cycle.
    let mut actions = HashMap::new();
    while let Some(key) = registrations.invoked.pop() {
        let Some(m) = registrations.macros.get(key) else {
            continue;
        };
        let body = m.body;
        let Some(mut group) = m.invocation.clone() else {
            continue;
        };
        group.dependency = group.dependency.or(m.declaration);
        let scope = Scope {
            routers: RouterBindings::macro_body(),
            group,
        };
        registrations
            .callbacks
            .insert(body.span().start.offset, Callback::Immediate);
        let sites = actions.entry(key).or_insert_with(Vec::new);
        sites.clear();
        registrations.walk(
            Node::Expression(body),
            scope,
            content,
            names,
            &mut |action| sites.push(action),
        );
    }
    for action in actions.into_values().flatten() {
        visit(action);
    }
}

pub(crate) fn emit_route_actions(
    program: &Program<'_>,
    route_file: bool,
    ctx: &mut ExtractionCtx<'_>,
) {
    // Skip PHPDoc tags and error suppression. A class can end in a PHP
    // Unicode escape, whose last source byte is a closing brace.
    let bytes = ctx.content.as_bytes();
    if !ctx.laravel
        || !memchr::memchr_iter(b'@', bytes).any(|i| {
            i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'_' | b'}' | 0x80..=0xff))
        })
        || !(ctx.content.contains("::") || ctx.content.contains("->"))
    {
        return;
    }
    visit_actions(
        program,
        ctx.content,
        ctx.resolved_names,
        route_file,
        |action| {
            if !is_method_name(action.method) {
                return;
            }
            let span = SymbolSpan {
                start: action.start,
                end: action.end,
                kind: SymbolKind::MemberAccess {
                    subject_text: SubjectText::owned(format!("\\{}", action.controller)),
                    member_name: crate::atom::atom(action.method),
                    is_static: true,
                    is_method_call: true,
                    docblock_ref: DocblockMemberRef::No,
                    is_array_callable: false,
                    is_nullsafe: false,
                    usage: crate::symbol_map::PropertyUse::Read,
                },
            };
            if let Some(dependency) = action.dependency {
                ctx.conditional_string_key_spans
                    .push(crate::symbol_map::ConditionalSpan::new(dependency, span));
            } else {
                ctx.spans.push(span);
            }
        },
    );
}

/// Recover the controller for a partially typed action that has no span yet.
pub(crate) fn route_action_at(
    content: &str,
    start: u32,
    names: Option<&OwnedResolvedNames>,
    route_file: bool,
    route_alias_shadowed: impl Fn() -> bool,
) -> Option<String> {
    crate::parser::with_parsed_program(content, "route_action_completion", |program, _| {
        let mut controller = None;
        visit_actions(program, content, names, route_file, |action| {
            if action.start == start && (action.dependency.is_none() || !route_alias_shadowed()) {
                controller = Some(action.controller);
            }
        });
        controller
    })
}

//! Where the Laravel router is reachable at a point in a route source.
//!
//! Route discovery (the route index and code lenses) and symbol extraction
//! (navigation and completion on string actions) walk route sources with
//! different walkers. Both ask this tracker which variables hold the router
//! and what a call chain starts from, so a reassignment, a shadowing
//! parameter or a by-reference capture changes what each of them sees in
//! the same way.

use std::cell::Cell;
use std::rc::Rc;

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::atom::bytes_to_str;
use crate::laravel::symbol_map::extraction::{is_laravel_container_expr, matches_laravel_facade};
use crate::util::strip_fqn_prefix;

#[derive(Clone)]
struct Binding<'a> {
    name: &'a str,
    /// The end offset of the write that stops the variable holding the
    /// router. A by-reference capture shares the cell with the binding it
    /// captured, so a write inside the callback ends both.
    until: Rc<Cell<u32>>,
}

impl<'a> Binding<'a> {
    fn new(name: &'a str) -> Self {
        Binding {
            name,
            until: Rc::new(Cell::new(u32::MAX)),
        }
    }
}

/// When the walker enters a callback, relative to where it is written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallbackRun {
    /// A route group callback: it runs at once and gets the router as its
    /// first parameter.
    Group,
    /// A callback run at once without the router, such as a closure invoked
    /// where it is written.
    Immediate,
    /// A callback some other code may run later, or never. A write through
    /// a by-reference capture cannot be placed, so it ends nothing outside.
    Deferred,
}

/// What a call chain on the router starts from.
pub(crate) enum RouterRoot<'n> {
    /// A class that resolves to the `Route` facade, by its resolved name.
    /// A bare `Route` is Laravel's global alias, which a project class of
    /// that name takes over, so the caller decides whether it counts.
    Facade(&'n str),
    /// A variable holding the router, or `$this` in a router macro.
    Bound,
    /// The router taken from the container.
    Container,
}

/// The variables holding the router in one function scope, and whether
/// `$this` is the router.
#[derive(Clone, Default)]
pub(crate) struct RouterBindings<'a> {
    vars: Vec<Binding<'a>>,
    this_is_router: bool,
}

impl<'a> RouterBindings<'a> {
    /// A route file: Laravel's `RouteFileRegistrar` requires it with
    /// `$router` in scope.
    pub(crate) fn route_file() -> Self {
        RouterBindings {
            vars: vec![Binding::new("router")],
            this_is_router: false,
        }
    }

    /// A router macro body: the closure is bound to the router and sees none
    /// of the caller's variables.
    pub(crate) fn macro_body() -> Self {
        RouterBindings {
            vars: Vec::new(),
            this_is_router: true,
        }
    }

    fn bind(&mut self, name: &'a str) {
        self.vars.retain(|var| var.name != name);
        self.vars.push(Binding::new(name));
    }

    /// Whether `var`, read where it is written, holds the router.
    pub(crate) fn holds(&self, var: &DirectVariable<'_>) -> bool {
        let name = variable_name(var);
        (self.this_is_router && name == "this")
            || self
                .vars
                .iter()
                .any(|binding| binding.name == name && var.span.start.offset < binding.until.get())
    }

    /// The bindings inside `callback`, a closure or arrow function. `None`
    /// for any other expression.
    ///
    /// A closure keeps the bindings its `use` clause captures, an arrow
    /// function every binding, and a parameter shadows a binding of the same
    /// name. A group callback's first parameter is the router.
    pub(crate) fn callback<'b>(
        &self,
        callback: &'b Expression<'b>,
        run: CallbackRun,
    ) -> Option<RouterBindings<'b>>
    where
        'a: 'b,
    {
        let (params, captures, is_static) = match callback {
            Expression::Closure(c) => {
                (&c.parameter_list, Some(&c.use_clause), c.r#static.is_some())
            }
            Expression::ArrowFunction(a) => (&a.parameter_list, None, a.r#static.is_some()),
            _ => return None,
        };
        let start = callback.span().start.offset;
        let mut child = RouterBindings {
            vars: Vec::new(),
            this_is_router: self.this_is_router && !is_static,
        };
        for var in &self.vars {
            if start >= var.until.get()
                || params
                    .parameters
                    .iter()
                    .any(|p| variable_name(&p.variable) == var.name)
            {
                continue;
            }
            let by_reference = match captures {
                None => false,
                Some(clause) => {
                    let Some(capture) = clause
                        .iter()
                        .flat_map(|c| c.variables.iter())
                        .find(|v| variable_name(&v.variable) == var.name)
                    else {
                        continue;
                    };
                    run != CallbackRun::Deferred && capture.ampersand.is_some()
                }
            };
            child.vars.push(if by_reference {
                var.clone()
            } else {
                Binding::new(var.name)
            });
        }
        if run == CallbackRun::Group
            && let Some(first) = params.parameters.first()
        {
            child.bind(variable_name(&first.variable));
        }
        Some(child)
    }

    /// The bindings a file included at `offset` starts with: the ones still
    /// live there. Offsets in the included file are its own, so the bindings
    /// start afresh.
    pub(crate) fn at_include(&self, offset: u32) -> Self {
        RouterBindings {
            vars: self
                .vars
                .iter()
                .filter(|var| offset < var.until.get())
                .map(|var| Binding::new(var.name))
                .collect(),
            this_is_router: self.this_is_router,
        }
    }

    /// End the bindings an assignment writes to. The walk can reach the
    /// assignment before its right side, which still sees the old value.
    ///
    /// `$router = $router->group(…)` keeps the router: `Router::group()`
    /// returns it.
    pub(crate) fn assign(&self, assignment: &Assignment<'_>) {
        if self.vars.is_empty() {
            return;
        }
        if let Expression::Variable(Variable::Direct(lhs)) = assignment.lhs
            && let Some((Expression::Variable(Variable::Direct(rhs)), false)) =
                super::route_groups::router_receiver(assignment.rhs)
            && lhs.name == rhs.name
        {
            return;
        }
        self.end(assignment.lhs, assignment.span().end.offset);
    }

    /// End the bindings a `foreach` writes its key and value to.
    pub(crate) fn foreach_target(&self, target: &ForeachTarget<'_>) {
        if self.vars.is_empty() {
            return;
        }
        let end = target.span().end.offset;
        match target {
            ForeachTarget::KeyValue(kv) => {
                self.end(kv.key, end);
                self.end(kv.value, end);
            }
            ForeachTarget::Value(v) => self.end(v.value, end),
        }
    }

    fn end(&self, target: &Expression<'_>, end: u32) {
        crate::parser::walk_nodes(Node::Expression(target), |node| {
            if let Node::Expression(expr) = node {
                match expr {
                    Expression::Variable(Variable::Direct(var)) => {
                        let name = variable_name(var);
                        if let Some(binding) = self.vars.iter().find(|b| b.name == name) {
                            binding.until.set(binding.until.get().min(end));
                        }
                    }
                    Expression::Array(_) | Expression::List(_) | Expression::Parenthesized(_) => {}
                    _ => return false,
                }
            }
            true
        });
    }

    /// What `root`, the start of a router call chain, is. `resolve` gives
    /// the fully qualified name a class identifier was resolved to.
    pub(crate) fn root<'n>(
        &self,
        root: &'n Expression<'n>,
        resolve: &impl Fn(&'n Identifier<'n>) -> Option<&'n str>,
    ) -> Option<RouterRoot<'n>> {
        match crate::parser::unwrap_parens(root) {
            Expression::Identifier(class) => {
                let name = resolve(class)?;
                matches_laravel_facade(name, "Route").then_some(RouterRoot::Facade(name))
            }
            Expression::Variable(Variable::Direct(var)) => {
                self.holds(var).then_some(RouterRoot::Bound)
            }
            expr => is_container_router(expr, resolve).then_some(RouterRoot::Container),
        }
    }

    /// What the call chain `expr` starts from, through any links. A
    /// `->name()` or registration verb along a chain that reaches the
    /// router is a route, not some other builder's method
    /// (`$query->name('x')->get()`).
    pub(crate) fn chain_root<'n>(
        &self,
        mut expr: &'n Expression<'n>,
        resolve: &impl Fn(&'n Identifier<'n>) -> Option<&'n str>,
    ) -> Option<RouterRoot<'n>> {
        loop {
            if is_container_router(expr, resolve) {
                return Some(RouterRoot::Container);
            }
            match expr {
                Expression::Call(Call::Method(mc)) => expr = mc.object,
                Expression::Parenthesized(p) => expr = p.expression,
                Expression::Call(Call::StaticMethod(sc)) => return self.root(sc.class, resolve),
                _ => return self.root(expr, resolve),
            }
        }
    }
}

fn variable_name<'a>(var: &DirectVariable<'a>) -> &'a str {
    bytes_to_str(var.name).trim_start_matches('$')
}

/// Whether `expr` takes the router out of the container: `app('router')`,
/// `$this->app['router']`, `$app->make(Router::class)`, or the `router`
/// property Lumen's application exposes (`$app->router`).
fn is_container_router<'n>(
    expr: &'n Expression<'n>,
    resolve: &impl Fn(&'n Identifier<'n>) -> Option<&'n str>,
) -> bool {
    match expr {
        Expression::Call(Call::Function(call)) => {
            matches!(call.function, Expression::Identifier(ident)
            if ["app", "resolve"].iter().any(|helper| {
                strip_fqn_prefix(bytes_to_str(ident.value())).eq_ignore_ascii_case(helper)
            })) && call
                .argument_list
                .arguments
                .first()
                .is_some_and(|arg| is_router_key(arg.value(), resolve))
        }
        Expression::Call(Call::Method(call)) => {
            matches!(&call.method, ClassLikeMemberSelector::Identifier(method)
                if method.value.eq_ignore_ascii_case(b"make")
                    || method.value.eq_ignore_ascii_case(b"makeWith"))
                && is_laravel_container_expr(call.object)
                && call
                    .argument_list
                    .arguments
                    .first()
                    .is_some_and(|arg| is_router_key(arg.value(), resolve))
        }
        Expression::ArrayAccess(access) => {
            is_laravel_container_expr(access.array) && is_router_key(access.index, resolve)
        }
        Expression::Access(Access::Property(access)) => {
            matches!(&access.property, ClassLikeMemberSelector::Identifier(property)
                if property.value.eq_ignore_ascii_case(b"router"))
                && is_laravel_container_expr(access.object)
        }
        _ => false,
    }
}

/// Whether `key` is a container key the router is bound under: the `router`
/// alias, or the class or contract it is registered as.
fn is_router_key<'n>(
    key: &'n Expression<'n>,
    resolve: &impl Fn(&'n Identifier<'n>) -> Option<&'n str>,
) -> bool {
    match key {
        Expression::Literal(Literal::String(literal)) => literal.value == Some(b"router"),
        Expression::Access(Access::ClassConstant(access)) => {
            matches!(&access.constant, ClassLikeConstantSelector::Identifier(constant)
                if constant.value.eq_ignore_ascii_case(b"class"))
                && matches!(access.class, Expression::Identifier(class)
                if resolve(class).is_some_and(|name| {
                    let name = name.trim_start_matches('\\');
                    name.eq_ignore_ascii_case("Illuminate\\Routing\\Router")
                        || name.eq_ignore_ascii_case("Illuminate\\Contracts\\Routing\\Registrar")
                }))
        }
        _ => false,
    }
}

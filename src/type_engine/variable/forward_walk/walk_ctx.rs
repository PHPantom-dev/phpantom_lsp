//! The context a forward walk carries: loaders, the enclosing class and
//! function, the source text, the per-walk settings every statement and
//! expression handler reads, and the walk's control-flow state.

use super::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;

use crate::inheritance::{AccessedMember, CallingScope};
use crate::php_type::PhpType;
use crate::type_engine::call_resolution::static_writes::StaticCallee;
use crate::type_engine::resolver::{
    FileCtx, Loaders, ResolutionCtx, VarResolutionCtx, WrittenNames,
};
use crate::types::{ClassInfo, ResolvedType};

/// The control-flow state of one forward walk.
///
/// Every copy of a walk's [`ForwardWalkCtx`] borrows the same one, so the
/// loops, `switch`es and closures the walk is inside of are tracked across
/// the copies it makes for a loop body or a closure.  A walk over a body
/// of its own (a callee read for its return type, a variable query) owns a
/// fresh one, so nothing the walk around it is doing changes its answer.
#[derive(Default)]
pub(crate) struct WalkFlow {
    /// Whether a loop walked once during a settling walk (see
    /// [`ForwardWalkCtx::settling`]) would have needed another walk to
    /// settle.  The loop making the settling walk reads it to know whether
    /// what the walk left is final; see [`WalkFlow::leaves_loop_unsettled`].
    pub(super) unsettled_loop: Cell<bool>,
    /// One frame per enclosing breakable structure (loop or `switch`),
    /// innermost last.  A `break`/`continue` writes the scope it leaves
    /// with into the frame its level names, and the structure that owns
    /// the frame folds those states into its own join.
    pub(super) exit_edges: RefCell<Vec<ExitEdges>>,
    /// One frame per closure body being walked for the states its
    /// `return`s leave with, innermost last.
    pub(super) return_edges: RefCell<Vec<ReturnFrame>>,
    /// One frame per `try` body being walked for the states an exception
    /// can leave it with, innermost last.
    pub(super) throw_edges: RefCell<Vec<ThrowFrame>>,
    /// The states `goto`s carry to their labels; see [`GotoEdges`].
    pub(super) gotos: RefCell<GotoEdges>,
    /// The values the `return`s of one body carry, when this walk reads a
    /// closure body for what it returns; see [`walk_closure_body_exits`].
    pub(super) return_values: Option<RefCell<ReturnValues>>,
    /// Byte ranges of the branches a decidable guard rules out, when this
    /// walk collects them (the diagnostic pass's walk of a file).
    pub(super) unreachable: Option<RefCell<Vec<(u32, u32)>>>,
    /// The classes `catch` clauses name and whether their `try` body can
    /// throw into them, when this walk collects them (alongside
    /// `unreachable`).
    pub(super) catch_types: Option<RefCell<Vec<CatchTypeReach>>>,
    /// The methods called on objects other than `$this`, when this walk
    /// reads a body for them.
    pub(super) object_calls: Option<RefCell<Vec<StaticCallee>>>,
    /// The values the property assignments this walk is for were last seen
    /// to assign; see [`AssignedValues`].
    pub(super) assigned_values: Option<AssignedValues>,
    /// The type of the receiver of the last link followed in each
    /// `->method()` chain, by where the chain starts, so that the next link
    /// is typed from it instead of from the start of the chain.
    pub(super) chain_receivers: RefCell<HashMap<u32, ExprTypes>>,
    /// The bodies read so far for what runs after a call in them; see
    /// [`static_reads`](super::static_reads).
    pub(super) body_orders: RefCell<Vec<std::rc::Rc<super::static_reads::BodyOrder>>>,
    /// The scopes the closures of the statement being walked are entered
    /// from.
    pub(super) reached: ReachedScopes,
}

impl WalkFlow {
    /// A walk that collects the branches it proves cannot run, and the
    /// `catch` clauses no exception can reach.
    pub(crate) fn collecting_unreachable() -> Self {
        Self {
            unreachable: Some(RefCell::default()),
            catch_types: Some(RefCell::default()),
            ..Self::default()
        }
    }

    /// A walk that collects the methods called on objects other than
    /// `$this`, in closures too.
    pub(crate) fn collecting_object_calls() -> Self {
        Self {
            object_calls: Some(RefCell::default()),
            ..Self::default()
        }
    }

    /// The methods the walk found called on objects other than `$this`,
    /// empty when it collected none.
    pub(crate) fn into_object_calls(self) -> Vec<StaticCallee> {
        self.object_calls
            .map(RefCell::into_inner)
            .unwrap_or_default()
    }

    /// The ranges the walk proved cannot run, and the classes `catch`
    /// clauses name, both empty when it collected none.
    pub(crate) fn into_unreachable(self) -> (Vec<(u32, u32)>, Vec<CatchTypeReach>) {
        (
            self.unreachable
                .map(RefCell::into_inner)
                .unwrap_or_default(),
            self.catch_types
                .map(RefCell::into_inner)
                .unwrap_or_default(),
        )
    }

    /// Run `walk`, a settling walk, and say whether a loop it walked once
    /// was left unsettled, so that a walk of the same code in full would
    /// type it differently.
    ///
    /// A settling walk inside another one reports to the outer one too.
    pub(crate) fn leaves_loop_unsettled(&self, walk: impl FnOnce()) -> bool {
        let outer = self.unsettled_loop.replace(false);
        walk();
        let unsettled = self.unsettled_loop.get();
        self.unsettled_loop.set(outer || unsettled);
        unsettled
    }
}

/// What a walk finds a chosen few property assignments to assign, so that
/// one walk of a body answers for all of them.
///
/// Each is known by its value's node in the syntax tree being walked.  A
/// loop body is walked until its types settle, so the last reading of a
/// value is the one that counts.
pub(crate) struct AssignedValues(RefCell<HashMap<*const (), Vec<ResolvedType>>>);

impl AssignedValues {
    pub(super) fn of<'e>(values: impl Iterator<Item = &'e Expression<'e>>) -> Self {
        Self(RefCell::new(
            values
                .map(|value| (Self::node(value), Vec::new()))
                .collect(),
        ))
    }

    fn node(value: &Expression<'_>) -> *const () {
        std::ptr::from_ref(value).cast()
    }

    /// Note that `value` was seen to be `types`, if it is one asked about.
    pub(super) fn record(&self, value: &Expression<'_>, types: &[ResolvedType]) {
        if let Some(seen) = self.0.borrow_mut().get_mut(&Self::node(value)) {
            *seen = types.to_vec();
        }
    }

    /// What `value` was last seen to be.
    pub(super) fn take(&self, value: &Expression<'_>) -> Vec<ResolvedType> {
        self.0
            .borrow_mut()
            .remove(&Self::node(value))
            .unwrap_or_default()
    }
}

/// Context for the forward walk.
///
/// Bundles the context that every statement/expression handler needs —
/// the class loader, function loader, current class info, source text,
/// etc.  The mutable `ScopeState` is passed separately as `&mut`; the
/// walk's control flow is the [`WalkFlow`] it borrows.
#[derive(Clone)]
pub(crate) struct ForwardWalkCtx<'a> {
    /// The file being walked.
    pub file: FileCtx<'a>,
    /// The class containing the method being analyzed (or a dummy for
    /// top-level functions).
    pub current_class: &'a ClassInfo,
    /// Byte offset of the cursor.  The walk stops when a statement's
    /// start offset reaches or exceeds this value.
    pub cursor_offset: u32,
    /// Cross-file loader callbacks (function loader, constant loader).
    pub loaders: Loaders<'a>,
    /// Shared cache of fully-resolved classes.
    pub resolved_class_cache: Option<&'a crate::virtual_members::ResolvedClassCache>,
    /// The `@return` type of the enclosing function/method, if known.
    /// Used for generator yield inference.
    pub enclosing_return_type: Option<PhpType>,
    /// Pre-computed top-level scope for resolving `global` variable imports.
    /// When a function body contains `global $x;`, the walker looks up
    /// `$x` in this map to seed the local scope with the top-level type.
    pub top_level_scope: Option<Locals>,
    /// Where the function or method whose body is being walked starts,
    /// docblock excluded.  A `global $x;` statement reads the `@global`
    /// tags of the docblock above it.
    pub declaration_start: Option<u32>,
    /// Whether the statement currently being walked sits lexically inside a
    /// loop body (`for`/`foreach`/`while`/`do-while`, at any nesting depth).
    ///
    /// The fixed-point walk re-walks a loop body a handful of times to
    /// converge, not once per actual runtime iteration, so a statement
    /// inside one runs a statically unknowable number of times. Array
    /// writes read this to decide whether a `[]` append may keep a tracked
    /// shape's precise arity (safe outside a loop, where it runs exactly
    /// once) or must widen straight to the collection type it is building
    /// (required inside one, or the shape would grow by one entry per
    /// re-walk instead of settling). See
    /// `array_shape_writes::merge_nested_array_write`.
    pub in_loop: bool,
    /// Whether this walk is one an enclosing loop (or a callback that may
    /// run any number of times) makes to find the types its body settles
    /// on, which a later walk of the same code replaces.
    ///
    /// A loop met in such a walk walks its own body once, as PHPStan does
    /// in a loop it is still settling, and reports through
    /// [`WalkFlow::unsettled_loop`] whether that was enough.  Its full walk
    /// comes in the enclosing loop's last walk.  So the body of a loop
    /// nested `n` deep is walked a number of times that grows with `n`,
    /// not one that is multiplied by every loop around it, and every loop
    /// still gets the walks it takes to settle.
    pub settling: bool,
    /// The bounded `@template` parameters of the function or method whose
    /// body is being walked and of the class around it, each mapped to its
    /// [`TemplateParam`](crate::php_type::TypeKind::TemplateParam) marker.
    /// An inline `@var` naming one of them is read through this, so an
    /// `@var array<T>` inside the body knows what its elements are.
    pub template_markers: Option<Arc<HashMap<String, PhpType>>>,
    /// Where the expression walk records the scope it reached the cursor
    /// with, while it walks the statement that holds the cursor; see
    /// [`CursorScope`].
    pub cursor_scope: Option<&'a CursorScope>,
    /// The span of the expression at the cursor whose value the walk is
    /// for, when it is for one rather than a variable; see
    /// [`CursorScope::for_walk`].
    pub value_span: Option<(u32, u32)>,
    /// The walk's control-flow state; see [`WalkFlow`].
    pub flow: &'a WalkFlow,
}

/// The scope at the cursor, as the expression walk found it.
///
/// A walk answering a question about one position (hover, completion,
/// go-to-definition) stops at the statement that holds the cursor, but the
/// cursor can sit deep inside that statement's expression: in the right
/// operand of `&&`, in a ternary arm, after a write the expression made
/// earlier.  The expression walk records the scope it evaluates each node
/// holding the cursor on, so what is left once the statement is walked is
/// the scope of the innermost one, and the statement walk answers from
/// that rather than from the scope around the statement.
///
/// A walk for the value of the expression at the cursor wants the scope
/// that expression starts on instead: what its own writes and the nodes
/// inside it see comes from walking it again from there.  Once the walk
/// enters the node with [`ForwardWalkCtx::value_span`], that scope is
/// kept.
#[derive(Default)]
pub(crate) struct CursorScope {
    scope: std::cell::RefCell<Option<ScopeState>>,
    value_span: Option<(u32, u32)>,
    value_reached: Cell<bool>,
}

impl CursorScope {
    /// The cursor scope for a walk with `ctx`.
    pub(crate) fn for_walk(ctx: &ForwardWalkCtx<'_>) -> Self {
        Self {
            value_span: ctx.value_span,
            ..Self::default()
        }
    }

    /// Record `scope` as the one at the cursor, when `expr` holds it.
    pub(crate) fn reached(&self, expr: &Expression<'_>, scope: &ScopeState, cursor: u32) {
        let span = expr.span();
        self.reached_span(span.start.offset, span.end.offset, scope, cursor);
    }

    /// [`Self::reached`] for a node whose span the caller already knows.
    pub(crate) fn reached_span(&self, start: u32, end: u32, scope: &ScopeState, cursor: u32) {
        if start <= cursor && cursor <= end {
            self.record(scope);
            if self.value_span == Some((start, end)) {
                self.value_reached.set(true);
            }
        }
    }

    /// Record `scope`, the one `expr` starts on, when `expr` is the
    /// expression whose value the walk is for.  For the paths that apply
    /// an expression without entering it through the expression walk.
    pub(crate) fn entered(&self, expr: &Expression<'_>, scope: &ScopeState) {
        let span = expr.span();
        if self.value_span == Some((span.start.offset, span.end.offset)) {
            self.record(scope);
            self.value_reached.set(true);
        }
    }

    /// Let the evaluation that follows replace the scope kept for the
    /// value at the cursor: a loop evaluates its head again after each walk
    /// of its body, and the last evaluation has the settled types.
    pub(crate) fn evaluating_again(&self) {
        self.value_reached.set(false);
    }

    /// Record `scope` as the one at the cursor.
    ///
    /// Kept out of line: the expression walk calls this at every level of
    /// a long `->method()` chain, and an inlined copy of the scope would
    /// grow every one of those frames.
    #[inline(never)]
    pub(crate) fn record(&self, scope: &ScopeState) {
        if !self.value_reached.get() {
            *self.scope.borrow_mut() = Some(scope.clone());
        }
    }

    /// The scope recorded last, if the walk reached the cursor.
    pub(crate) fn take(&self) -> Option<ScopeState> {
        self.scope.borrow_mut().take()
    }
}

impl<'a> ForwardWalkCtx<'a> {
    /// Note that code the walk may have evaluated before is evaluated
    /// again; see [`CursorScope::evaluating_again`].
    pub(crate) fn evaluating_again(&self) {
        if let Some(cursor_scope) = self.cursor_scope {
            cursor_scope.evaluating_again();
        }
    }

    /// The scope code at `scope` runs in: what a callee binds the closure
    /// being walked to (see [`ScopeState::bound_scope`]), else the walked
    /// class.
    pub(crate) fn calling_scope(&self, scope: Option<&ScopeState>) -> CallingScope<'a> {
        CallingScope::bound_to(
            self.current_class,
            scope.and_then(|scope| scope.bound_scope.as_deref()),
        )
    }

    /// The class declaring the private `member` an access on `class`
    /// reaches (see [`CallingScope::private_member_owner`]).
    pub(crate) fn private_member_owner(
        &self,
        class: &ClassInfo,
        member: AccessedMember<'_>,
        scope: Option<&ScopeState>,
    ) -> Option<ResolvedType> {
        self.calling_scope(scope).private_member_owner(
            class,
            member,
            self.file.class_loader,
            self.resolved_class_cache,
        )
    }

    /// The type a read of the property `prop_name` on `class` yields at
    /// `scope`, one written `Foo::$bar` when `through_class`.
    pub(crate) fn property_read_type(
        &self,
        class: &ClassInfo,
        prop_name: &str,
        through_class: bool,
        scope: &ScopeState,
    ) -> Option<PhpType> {
        let calling = self.calling_scope(Some(scope));
        let class_loader = self.file.class_loader;
        if through_class {
            crate::inheritance::resolve_static_property_read_type(
                class,
                prop_name,
                &calling,
                class_loader,
            )
        } else {
            crate::inheritance::resolve_property_read_type(class, prop_name, &calling, class_loader)
                .map(|read| {
                    super::join_assigned_to_inferred(
                        read,
                        self.file.backend,
                        class,
                        prop_name,
                        class_loader,
                    )
                })
        }
    }

    /// The class, with everything it inherits merged in, that a call to
    /// `method_name` on `class` takes the method from: `class` itself, unless
    /// the calling class reaches a private method of its own there (see
    /// [`Self::private_member_owner`]).  `through_class` says the call is
    /// written `Foo::method()`.
    pub(crate) fn method_owner(
        &self,
        class: &ClassInfo,
        method_name: &str,
        through_class: bool,
        scope: Option<&ScopeState>,
    ) -> Arc<ClassInfo> {
        let member = AccessedMember::method(method_name, through_class);
        self.private_member_owner(class, member, scope)
            .and_then(|owner| owner.class_info)
            .unwrap_or_else(|| {
                crate::virtual_members::resolve_class_fully_maybe_cached(
                    class,
                    self.file.class_loader,
                    self.resolved_class_cache,
                )
            })
    }

    /// A walk to `cursor_offset` of `file` inside `current_class`, with
    /// no loaders beyond the file's, no resolved-class cache and none of
    /// the per-body state (see [`Self::fresh`]).
    pub(crate) fn new(
        file: FileCtx<'a>,
        current_class: &'a ClassInfo,
        cursor_offset: u32,
        flow: &'a WalkFlow,
    ) -> Self {
        ForwardWalkCtx {
            file,
            current_class,
            cursor_offset,
            loaders: Loaders::default(),
            resolved_class_cache: None,
            enclosing_return_type: None,
            top_level_scope: None,
            declaration_start: None,
            in_loop: false,
            settling: false,
            template_markers: None,
            cursor_scope: None,
            value_span: None,
            flow,
        }
    }

    /// Type `hint` against this walk's classes: the classes it names, or
    /// the bare type string when it names none.
    ///
    /// See [`crate::type_engine::type_resolution::resolved_types_for_hint`].
    pub(crate) fn resolved_types_for(&self, hint: PhpType) -> Vec<ResolvedType> {
        crate::type_engine::type_resolution::resolved_types_for_hint(
            hint,
            &self.current_class.fqn(),
            self.file.all_classes,
            self.file.class_loader,
        )
    }

    /// How a class name written at the cursor reads.
    pub(in crate::type_engine) fn written_names(&self) -> WrittenNames<'a> {
        self.file
            .written_names(Some(self.current_class), self.cursor_offset)
    }

    /// Build a walk context from a variable-resolution context.
    ///
    /// Lets the expression resolvers reach the narrowing pipeline that lives
    /// on this side of the walk (ternary arms, short-circuit operands) rather
    /// than re-deriving narrowing from syntax on their own.
    pub(crate) fn from_var_ctx(
        ctx: &crate::type_engine::resolver::VarResolutionCtx<'a>,
        flow: &'a WalkFlow,
    ) -> ForwardWalkCtx<'a> {
        ForwardWalkCtx {
            enclosing_return_type: ctx.enclosing_return_type.clone(),
            top_level_scope: ctx.top_level_scope.clone(),
            ..Self::fresh_from_var_ctx(ctx, flow)
        }
    }

    /// Build a walk context for a body of its own from a
    /// variable-resolution context: the same file, classes, loaders and
    /// cursor, but none of the per-body state (see [`Self::fresh`]).
    pub(crate) fn fresh_from_var_ctx(
        ctx: &crate::type_engine::resolver::VarResolutionCtx<'a>,
        flow: &'a WalkFlow,
    ) -> ForwardWalkCtx<'a> {
        ForwardWalkCtx {
            loaders: ctx.loaders,
            resolved_class_cache: ctx.resolved_class_cache,
            value_span: ctx.value_at_cursor.map(|expr| {
                let span = expr.span();
                (span.start.offset, span.end.offset)
            }),
            ..Self::new(ctx.file, ctx.current_class, ctx.cursor_offset, flow)
        }
    }

    /// Return a copy of this context for walking a body of its own: no
    /// enclosing return type, top-level scope, declaration, template
    /// markers, cursor scope or value span, and not inside a loop.
    pub(crate) fn fresh(&self) -> ForwardWalkCtx<'a> {
        ForwardWalkCtx {
            enclosing_return_type: None,
            top_level_scope: None,
            declaration_start: None,
            in_loop: false,
            settling: false,
            template_markers: None,
            cursor_scope: None,
            value_span: None,
            ..*self
        }
    }

    /// Return a copy of this context with a different `cursor_offset`.
    ///
    /// Used by the two-pass loop strategy: pass 1 runs with
    /// `cursor_offset = u32::MAX` so the entire loop body is walked
    /// and all assignments are discovered, even those after the real
    /// cursor position.
    pub(crate) fn with_cursor_offset(&self, cursor_offset: u32) -> ForwardWalkCtx<'a> {
        ForwardWalkCtx {
            cursor_offset,
            ..self.clone()
        }
    }

    /// Return a copy of this context walking code that is repeated (see
    /// [`ForwardWalkCtx::in_loop`]).
    pub(crate) fn in_repeated_body(&self) -> ForwardWalkCtx<'a> {
        ForwardWalkCtx {
            in_loop: true,
            ..self.clone()
        }
    }

    /// Return a copy of this context for a settling walk (see
    /// [`ForwardWalkCtx::settling`]).
    pub(crate) fn for_settling_walk(&self) -> ForwardWalkCtx<'a> {
        ForwardWalkCtx {
            settling: true,
            ..self.clone()
        }
    }

    /// Return a copy of this context that records the scope at the cursor
    /// in `cursor_scope`, or records it nowhere.
    pub(crate) fn with_cursor_scope<'c>(
        &'c self,
        cursor_scope: Option<&'c CursorScope>,
    ) -> ForwardWalkCtx<'c> {
        ForwardWalkCtx {
            cursor_scope,
            ..self.clone()
        }
    }

    /// Return a copy of this context for walking the body of the
    /// declaration starting at `decl_start`, with that declaration's
    /// bounded templates as [`template_markers`](Self::template_markers)
    /// and its docblock's `@return` type as the
    /// [`enclosing_return_type`](Self::enclosing_return_type).
    /// The docblock's `@global` tags are read only when the body imports a
    /// global (see [`declaration_start`](Self::declaration_start)).
    pub(crate) fn for_declaration(&self, decl_start: u32) -> ForwardWalkCtx<'a> {
        use crate::type_engine::variable::resolution::{
            declaration_template_markers, declared_return_docblock_type,
        };
        let names = self.written_names();
        ForwardWalkCtx {
            template_markers: declaration_template_markers(
                self.current_class,
                self.file.content,
                decl_start as usize,
                &names,
            ),
            enclosing_return_type: declared_return_docblock_type(
                self.file.content,
                decl_start as usize,
            )
            .map(|ty| names.resolve_type(&ty)),
            top_level_scope: self.top_level_scope.clone(),
            declaration_start: Some(decl_start),
            ..*self
        }
    }

    /// Build a [`ResolutionCtx`](crate::type_engine::resolver::ResolutionCtx)
    /// from this walk context.
    ///
    /// Carries no variable resolver: it is for the resolutions that read
    /// the *declarations* around the walk (a constant behind a type
    /// operator, a class behind a name) rather than the values flowing
    /// through it.
    pub(crate) fn as_resolution_ctx(&self) -> ResolutionCtx<'_> {
        ResolutionCtx {
            function_loader: self.loaders.function_loader,
            resolved_class_cache: self.resolved_class_cache,
            ..ResolutionCtx::new(self.file, Some(self.current_class), self.cursor_offset)
        }
    }

    /// Build a [`VarResolutionCtx`] with a scope-based variable
    /// resolver.  Used by [`resolve_rhs_with_scope`] so that
    /// `resolve_rhs_expression` and its sub-functions read variable
    /// types from the forward walker's in-progress `ScopeState`
    /// instead of re-entering `resolve_variable_types`.
    ///
    /// The scope's proofs also say whether the body has a `$this` at all
    /// (see [`ScopeState::without_this`]).
    pub(crate) fn var_ctx_for_with_scope<'b>(
        &'b self,
        var_name: &'b str,
        cursor_offset: u32,
        scope_resolver: &'b dyn Fn(&str) -> Vec<ResolvedType>,
        scope_proofs: Option<ScopeProofs<'b>>,
    ) -> VarResolutionCtx<'b>
    where
        'a: 'b,
    {
        VarResolutionCtx {
            loaders: self.loaders,
            resolved_class_cache: self.resolved_class_cache,
            enclosing_return_type: self.enclosing_return_type.clone(),
            top_level_scope: self.top_level_scope.clone(),
            scope_var_resolver: Some(scope_resolver),
            without_this: scope_proofs.is_some_and(|proofs| proofs.without_this),
            scope_proofs,
            ..VarResolutionCtx::new(var_name, self.file, self.current_class, cursor_offset)
        }
    }
}

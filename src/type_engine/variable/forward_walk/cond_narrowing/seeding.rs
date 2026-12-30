use super::*;

/// Every plain variable `expr` names, each once, in source order.
pub(crate) fn variables_named_by(expr: &Expression<'_>) -> Vec<Atom> {
    struct NamedVariables;
    impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Vec<Atom>> for NamedVariables {
        crate::ast_walk::iterative_binary_walk!(Vec<Atom>);

        fn walk_in_expression(&self, node: &'ast Expression<'arena>, names: &mut Vec<Atom>) {
            if let Expression::Variable(Variable::Direct(dv)) = node {
                let name = atom(bytes_to_str(dv.name));
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    let mut named = Vec::new();
    mago_syntax::walker::Walker::walk_expression(&NamedVariables, expr, &mut named);
    named
}

/// Forget what the scope remembers about the calls `condition` makes,
/// before a loop tests it again.
///
/// Each test runs those calls afresh. The scope a loop re-tests in is the
/// one its body ran in, where the previous test narrowed them (`while
/// (next() !== null)` leaves `next()` non-null), and reading that back
/// would make the re-test agree with the test before it forever: the loop
/// would never exit, and nothing its body assigned would reach the code
/// after it.
pub(crate) fn forget_condition_calls(condition: &Expression<'_>, scope: &mut ScopeState) {
    struct CallKeys;
    impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Vec<String>> for CallKeys {
        crate::ast_walk::iterative_binary_walk!(Vec<String>);

        fn walk_in_expression(&self, node: &'ast Expression<'arena>, keys: &mut Vec<String>) {
            if let Expression::Call(_) = node
                && let Some(key) = condition_facts::expr_to_subject_key(node)
            {
                keys.push(key);
            }
        }
    }
    if scope.locals.compound_keys().next().is_none() {
        return;
    }
    let mut keys = Vec::new();
    mago_syntax::walker::Walker::walk_expression(&CallKeys, condition, &mut keys);
    for key in &keys {
        if scope.locals.contains_named(key) {
            scope.remove(key);
        }
    }
}

/// The scope keys `expr` can narrow: every variable it names that the
/// scope holds, and every compound key read through one of them.
///
/// Each narrowing extractor recognises its subject in the expression's own
/// syntax, so a key whose variable the expression never mentions is one no
/// extractor can match. Testing only these keeps the cost of a condition
/// proportional to the condition rather than to the scope, which at the top
/// level of a long script holds every variable assigned so far.
///
/// A compound key that is not rooted at a variable (`self::$cache`,
/// `Config::get()`) is always included, since its spelling names no
/// variable to look for.
pub(crate) fn scope_keys_named_by(expr: &Expression<'_>, scope: &ScopeState) -> Vec<Atom> {
    let named = variables_named_by(expr);

    let mut keys: Vec<Atom> = named
        .iter()
        .filter(|name| scope.locals.contains_key(name))
        .copied()
        .collect();
    for key in scope.locals.compound_keys() {
        let rooted_at = |name: &Atom| {
            key.strip_prefix(name.as_str())
                .is_some_and(|rest| !rest.starts_with(is_name_char))
        };
        if !key.starts_with('$') || named.iter().any(rooted_at) {
            keys.push(*key);
        }
    }
    keys
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii()
}

/// The subjects a condition can narrow: the scope keys it names
/// ([`scope_keys_named_by`]), the variables its checks name whether or not
/// the scope holds them yet (`if (!$x instanceof Foo) { return; }` on a
/// never-assigned `$x`), and its property-access keys (`$a->foo` from
/// `$a->foo instanceof Foo`).
pub(crate) fn condition_subject_keys(expr: &Expression<'_>, scope: &ScopeState) -> Vec<String> {
    let mut keys: Vec<String> = scope_keys_named_by(expr, scope)
        .iter()
        .map(|k| k.to_string())
        .collect();
    for key in collect_condition_var_names(expr)
        .into_iter()
        .chain(collect_condition_property_keys(expr))
    {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// Extract variable names referenced in instanceof / is_a / get_class
/// conditions.  This catches variables that are not yet in scope but
/// are used in guard clauses like `if (!$x instanceof Foo) { return; }`.
pub(crate) fn collect_condition_var_names(expr: &Expression<'_>) -> Vec<String> {
    let mut names = Vec::new();
    collect_condition_var_names_inner(expr, &mut names);
    names
}

/// Collect every variable a condition reads, in source order.
///
/// Unlike [`collect_condition_var_names`], which only picks out the subjects
/// of `instanceof`-shaped checks, this is the full set of candidates the
/// narrowing pipeline should consider — the equivalent of the `scope.locals`
/// key list `apply_condition_narrowing` walks when it has a live scope.
pub(crate) fn collect_condition_subject_vars(expr: &Expression<'_>, out: &mut Vec<String>) {
    let push = |name: String, out: &mut Vec<String>| {
        if !out.contains(&name) {
            out.push(name);
        }
    };
    match expr {
        Expression::Variable(Variable::Direct(dv)) => {
            push(bytes_to_str(dv.name).to_string(), out);
        }
        Expression::Parenthesized(inner) => collect_condition_subject_vars(inner.expression, out),
        Expression::UnaryPrefix(unary) => collect_condition_subject_vars(unary.operand, out),
        Expression::UnaryPostfix(unary) => collect_condition_subject_vars(unary.operand, out),
        Expression::Binary(bin) => {
            collect_condition_subject_vars(bin.lhs, out);
            collect_condition_subject_vars(bin.rhs, out);
        }
        Expression::Assignment(assignment) => {
            collect_condition_subject_vars(assignment.lhs, out);
            collect_condition_subject_vars(assignment.rhs, out);
        }
        Expression::Conditional(conditional) => {
            collect_condition_subject_vars(conditional.condition, out);
            if let Some(then) = conditional.then {
                collect_condition_subject_vars(then, out);
            }
            collect_condition_subject_vars(conditional.r#else, out);
        }
        Expression::Call(call) => {
            let args = match call {
                Call::Function(fc) => {
                    collect_condition_subject_vars(fc.function, out);
                    &fc.argument_list
                }
                Call::Method(mc) => {
                    collect_condition_subject_vars(mc.object, out);
                    &mc.argument_list
                }
                Call::NullSafeMethod(mc) => {
                    collect_condition_subject_vars(mc.object, out);
                    &mc.argument_list
                }
                Call::StaticMethod(sc) => &sc.argument_list,
            };
            for arg in args.arguments.iter() {
                collect_condition_subject_vars(arg.value(), out);
            }
        }
        Expression::Access(Access::Property(pa)) => collect_condition_subject_vars(pa.object, out),
        Expression::Access(Access::NullSafeProperty(pa)) => {
            collect_condition_subject_vars(pa.object, out);
        }
        Expression::ArrayAccess(aa) => {
            collect_condition_subject_vars(aa.array, out);
            collect_condition_subject_vars(aa.index, out);
        }
        Expression::Construct(Construct::Isset(isset)) => {
            for value in isset.values.iter() {
                collect_condition_subject_vars(value, out);
            }
        }
        Expression::Construct(Construct::Empty(empty)) => {
            collect_condition_subject_vars(empty.value, out);
        }
        _ => {}
    }
}

/// Whether a scope key is a synthetic key for an expression
/// (`$this->cache`, `$row["id"]`, `mb_strpos($s, $m)`) rather than a
/// plain variable.
pub(crate) fn is_synthetic_key(key: &str) -> bool {
    condition_facts::is_member_path_key(key) || condition_facts::is_call_key(key)
}

/// Remove the synthetic keys a loop's narrowing seeded, keeping the ones
/// `pre_loop` already held.
///
/// A key seeded inside the body holds only where the condition that
/// seeded it was true. One the scope already had before the loop (an
/// assignment like `$this->count = 0`) was carried through every walk of
/// the body and joined with what the body wrote, so it is the property's
/// type after the loop.
pub(crate) fn strip_loop_synthetic_keys(scope: &mut ScopeState, pre_loop: &ScopeState) {
    scope
        .locals
        .retain_compound(|key| !is_synthetic_key(key) || pre_loop.locals.contains_key(key));
    scope.assertions.retain_items(|c| {
        !is_synthetic_key(&c.subject) || pre_loop.locals.contains_key(&c.subject)
    });
}

/// Keep only the synthetic property/array access keys that *every*
/// surviving path out of a branching statement established a type for.
///
/// A key that only some paths carry is narrowing (or an assignment)
/// that holds inside one branch and says nothing about the others, so
/// the merged union would be an unsound claim about the program point
/// after the statement. A key every path carries is a genuine join:
/// each branch contributed its own truth, so the union is exactly the
/// type the property can have once the branches reconverge. That is
/// what makes the lazy-initialisation idiom resolve — the then-branch
/// assigns the concrete type and the implicit else path narrows to it
/// via the negated condition, so both agree.
pub(crate) fn retain_synthetic_keys_common_to_all(
    scope: &mut ScopeState,
    surviving: &[&ScopeState],
) {
    scope.locals.retain_compound(|key| {
        !is_synthetic_key(key) || surviving.iter().all(|s| s.locals.contains_key(key))
    });
}

/// Seed a synthetic scope entry for a compound key (property access
/// or array access) if it isn't already present.  Simple variable
/// names (no `->` or `["`) are skipped since they are already tracked.
pub(crate) fn seed_synthetic_key_if_needed(
    key: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    seed_synthetic_key(key, None, false, scope, ctx);
}

/// [`seed_synthetic_key_if_needed`] for a key written as `expr`.
///
/// An argument-less call whose conditional return type decides what it
/// returns is seeded with what `expr` resolves to, the same answer the
/// call gets when it is read without a seed, and left unseeded when the
/// call resolves to nothing. Without `expr`, every key is seeded with what
/// its declaration promises. With `only_deferred`, every key but such a
/// call is left to the text-based seeder.
fn seed_synthetic_key(
    key: &str,
    expr: Option<&Expression<'_>>,
    only_deferred: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Only seed compound keys (property access, array access, or a
    // static property).
    if !condition_facts::is_member_path_key(key) {
        return;
    }
    // A call key that carries arguments cannot be re-resolved from its
    // text — the arguments decide the return type.  Those are seeded from
    // the expression they were built from, by
    // [`seed_call_subject_keys`].
    if condition_facts::is_call_key_with_arguments(key) {
        return;
    }
    if scope.contains(key) {
        return;
    }

    if let Some(expr) = expr
        && is_conditional_call_key(key, scope, ctx)
    {
        let types = super::assignment::resolve_rhs_with_receivers_set(expr, scope, ctx);
        if !types.is_empty() {
            let bound = native_bound_of_value(expr, &types, scope, ctx);
            scope.set(key, types);
            scope.replace_native_bound(key, bound);
        }
        return;
    }
    if only_deferred {
        return;
    }
    let types = resolve_synthetic_key_type(key, scope, ctx);
    if !types.is_empty() && condition_facts::split_trailing_bracket(key).is_some() {
        scope.note_unproven_offset(key);
    }
    let bound = if types.iter().all(|rt| rt.type_string.is_mixed()) {
        None
    } else {
        declared_key_bound(key, scope, ctx)
    };
    scope.set(key, types);
    scope.replace_native_bound(key, bound);
}

/// Seed property/array-access subject keys that appear as arguments to a
/// call expression into the scope.
///
/// Used for assertion narrowing on non-variable subjects, e.g.
/// `assertInstanceOf(X::class, $view->component)` or a `@phpstan-assert`
/// helper invoked on `$arg->value`.  Each argument that resolves to a
/// compound subject key (property path or array access) is seeded with
/// its current type so the assertion narrowing loop can narrow it.
///
/// Returns whether the callee has assertion tags at all.
pub(crate) fn seed_assert_arg_subject_keys(
    expr: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let expr = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    let Expression::Call(call) = expr else {
        return false;
    };
    let argument_list = match call {
        Call::Function(fc) => &fc.argument_list,
        Call::Method(mc) => &mc.argument_list,
        Call::NullSafeMethod(mc) => &mc.argument_list,
        Call::StaticMethod(sc) => &sc.argument_list,
    };
    for arg in argument_list.arguments.iter() {
        let arg_expr = match arg {
            Argument::Positional(pos) => pos.value,
            Argument::Named(named) => named.value,
        };
        if let Some(key) = condition_facts::expr_to_subject_key(arg_expr)
            && condition_facts::is_member_path_key(&key)
        {
            seed_synthetic_key(&key, Some(arg_expr), false, scope, ctx);
        }
        // An argument that is itself a check (`assert($items[0] instanceof
        // Foo)`) carries its subject one level further down, so it is
        // seeded the same way an `if` condition's subject is.
        seed_property_keys_into_scope(arg_expr, scope, ctx);
    }

    // A tag can also name a path the call site never spells out —
    // `@phpstan-assert bool $this->resolved` on a method with no
    // arguments at all — so the tags themselves are read for subjects to
    // seed, not just the arguments.
    let snapshot = scope.locals.clone();
    let resolver =
        |vn: &str| -> Vec<ResolvedType> { snapshot.get_named(vn).cloned().unwrap_or_default() };
    let var_ctx = build_var_ctx("", ctx, &resolver);
    let Some(info) = condition_facts::extract_call_assertions(call, &var_ctx) else {
        return false;
    };
    let keys: Vec<String> = info
        .assertions
        .iter()
        .filter_map(|assertion| {
            condition_facts::assertion_subject_key(&assertion.param_name, &info)
        })
        .filter(|key| condition_facts::is_member_path_key(key))
        .collect();
    for key in keys {
        seed_synthetic_key_if_needed(&key, scope, ctx);
    }
    true
}

/// Whether `operator` is `&&`, `||`, `and` or `or`.
fn is_logical_connective(operator: &BinaryOperator<'_>) -> bool {
    matches!(
        operator,
        BinaryOperator::And(_)
            | BinaryOperator::LowAnd(_)
            | BinaryOperator::Or(_)
            | BinaryOperator::LowOr(_)
    )
}

/// The operands of a chain of logical connectives rooted at `bin`, left to
/// right, read down the chain's left spine in a loop: `a && b || c` nests
/// on the left and can be thousands of operators long, too deep to recurse
/// through one frame per operator.
fn logical_chain_operands<'b>(bin: &'b Binary<'b>) -> Vec<&'b Expression<'b>> {
    let mut operands = vec![bin.rhs];
    let mut leftmost = bin.lhs;
    while let Expression::Binary(inner) = leftmost
        && is_logical_connective(&inner.operator)
    {
        operands.push(inner.rhs);
        leftmost = inner.lhs;
    }
    operands.push(leftmost);
    operands.reverse();
    operands
}

/// The selector and the arms of a ternary, the short `a ?: b` having no
/// arm of its own between them.
fn ternary_parts<'b>(conditional: &'b Conditional<'b>) -> impl Iterator<Item = &'b Expression<'b>> {
    std::iter::once(conditional.condition)
        .chain(conditional.then)
        .chain(std::iter::once(conditional.r#else))
}

/// Collect property access keys (e.g. `$a->foo`) from conditions that
/// contain type guards or instanceof checks on property accesses.
/// These keys are injected into the scope so that narrowing applies.
pub(crate) fn collect_condition_property_keys(expr: &Expression<'_>) -> Vec<String> {
    let mut keys = Vec::new();
    collect_condition_property_keys_inner(expr, &mut keys);
    keys
}

pub(crate) fn collect_condition_property_keys_inner(expr: &Expression<'_>, keys: &mut Vec<String>) {
    match expr {
        // instanceof: `$a->foo instanceof Foo` or `$row["page"] instanceof Foo`
        Expression::Binary(bin) if bin.operator.is_instanceof() => {
            if let Some(key) = condition_facts::expr_to_subject_key(bin.lhs)
                && condition_facts::is_member_path_key(&key)
                && !keys.contains(&key)
            {
                keys.push(key);
            }
        }
        // Class identity: `get_class($a->foo) === Foo::class`, and the
        // `$a->foo::class` spelling of the same question, on either side
        // of the comparison.
        Expression::Binary(bin)
            if matches!(
                bin.operator,
                BinaryOperator::Identical(_)
                    | BinaryOperator::Equal(_)
                    | BinaryOperator::NotIdentical(_)
                    | BinaryOperator::NotEqual(_)
            ) =>
        {
            for side in [bin.lhs, bin.rhs] {
                if let Some(key) = condition_facts::class_identity_subject_key(side)
                    && condition_facts::is_member_path_key(&key)
                    && !keys.contains(&key)
                {
                    keys.push(key);
                }
            }
        }
        // Negation: `!is_string($a->foo)`, `!($a->foo instanceof Foo)`
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            collect_condition_property_keys_inner(prefix.operand, keys);
        }
        Expression::Parenthesized(p) => {
            collect_condition_property_keys_inner(p.expression, keys);
        }
        // Logical connectives
        Expression::Binary(bin) if is_logical_connective(&bin.operator) => {
            for operand in logical_chain_operands(bin) {
                collect_condition_property_keys_inner(operand, keys);
            }
        }
        // A ternary tested as a condition is a check of whichever arm ran.
        Expression::Conditional(conditional) => {
            for part in ternary_parts(conditional) {
                collect_condition_property_keys_inner(part, keys);
            }
        }
        // Checks on their first argument: `is_string($a->foo)`,
        // `is_a($a->foo, Foo::class)`, `in_array($a->foo, $list, true)`.
        Expression::Call(Call::Function(func_call)) => {
            if let Expression::Identifier(ident) = func_call.function {
                let is_type_guard =
                    condition_facts::narrows_first_argument(bytes_to_str(ident.value()));
                if is_type_guard && let Some(first_arg) = func_call.argument_list.arguments.first()
                {
                    let arg_expr = match first_arg {
                        Argument::Positional(pos) => pos.value,
                        Argument::Named(named) => named.value,
                    };
                    let arg_expr = condition_facts::strip_null_fallback(arg_expr);
                    if let Some(key) = condition_facts::expr_to_subject_key(arg_expr)
                        && condition_facts::is_member_path_key(&key)
                        && !keys.contains(&key)
                    {
                        keys.push(key);
                    }
                }
            }
        }
        // A bare truthy test names its subject and nothing else:
        // `$article->alt ? $article->alt : $article->title` and
        // `if ($row->id)` both prove the path is truthy, and no operator
        // is present for the arms above to match on.
        Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
        )
        | Expression::ArrayAccess(_) => {
            if let Some(key) = condition_facts::expr_to_subject_key(expr)
                && condition_facts::is_member_path_key(&key)
                && !keys.contains(&key)
            {
                keys.push(key);
            }
        }
        _ => {}
    }
}

/// Resolve the type of a property access key (e.g. `$a->foo`) or an
/// argument-less call key (`$a->foo()`) from the current scope and seed
/// it into the scope as a synthetic entry.  This allows subsequent
/// narrowing functions to find and narrow those expressions, and it is
/// what keeps a check against a wide type from discarding a narrower
/// declared one: seeded with `StringExpr`, an `instanceof Expr` guard
/// intersects down to `StringExpr` rather than replacing it.
pub(crate) fn seed_property_keys_into_scope(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    seed_call_subject_keys(condition, scope, ctx);

    let keys = collect_condition_property_keys(condition);
    if keys.is_empty() {
        return;
    }
    for key in &keys {
        // An array-access subject (`$items[0]`) is keyed and narrowed the
        // same way a property is, so both go through the seeder that knows
        // how to read an element type out of the base variable's type.
        // `seed_synthetic_key_if_needed` skips a key already seeded (e.g.
        // from a prior elseif condition).
        seed_synthetic_key_if_needed(key, scope, ctx);
    }
}

/// Seed the scope with the current type of every call the condition
/// tests, keyed under the call's own written form.
///
/// This is the counterpart of [`seed_synthetic_key_if_needed`] for the
/// calls that seeder cannot answer: `mb_strpos($slug, $marker)` cannot be
/// re-resolved from its key text the way `$this->handle` can, because the
/// arguments are what decide the return type, and `currentUser()` has no
/// receiver path to walk.  Resolving them here, from the expression, puts
/// the un-narrowed type in scope so the guard that follows has something
/// to narrow — and every later occurrence of the same call text then reads
/// the narrowed entry instead of asking the callee what it returns.
pub(crate) fn seed_call_subject_keys(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    match condition {
        Expression::Parenthesized(paren) => seed_call_subject_keys(paren.expression, scope, ctx),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            seed_call_subject_keys(prefix.operand, scope, ctx)
        }
        Expression::Binary(bin) if bin.operator.is_instanceof() => {
            seed_call_subject(bin.lhs, scope, ctx)
        }
        Expression::Binary(bin) if is_logical_connective(&bin.operator) => {
            for operand in logical_chain_operands(bin) {
                seed_call_subject_keys(operand, scope, ctx);
            }
        }
        Expression::Conditional(conditional) => {
            for part in ternary_parts(conditional) {
                seed_call_subject_keys(part, scope, ctx);
            }
        }
        // A comparison names its subject on whichever side is not the
        // value being compared against, and the narrowing extractors read
        // both, so both are offered here too.
        Expression::Binary(bin)
            if matches!(
                bin.operator,
                BinaryOperator::Identical(_)
                    | BinaryOperator::NotIdentical(_)
                    | BinaryOperator::Equal(_)
                    | BinaryOperator::NotEqual(_)
            ) =>
        {
            for (subject, value) in [(bin.lhs, bin.rhs), (bin.rhs, bin.lhs)] {
                if !leaves_constant_as_it_is(subject, value, scope, ctx) {
                    seed_call_subject(subject, scope, ctx);
                }
            }
        }
        // A bare truthy test on a call, and the argument of a type guard
        // or assertion helper written around one.
        Expression::Call(call) => {
            let argument_list = match call {
                Call::Function(fc) => &fc.argument_list,
                Call::Method(mc) => &mc.argument_list,
                Call::NullSafeMethod(mc) => &mc.argument_list,
                Call::StaticMethod(sc) => &sc.argument_list,
            };
            for argument in argument_list.arguments.iter() {
                seed_call_subject(condition_facts::argument_value(argument), scope, ctx);
            }
            seed_call_subject(condition, scope, ctx);
        }
        Expression::Construct(Construct::Isset(isset)) => {
            for value in isset.values.iter() {
                seed_call_subject(value, scope, ctx);
            }
        }
        Expression::Construct(Construct::Empty(empty)) => {
            seed_call_subject(empty.value, scope, ctx)
        }
        _ => {}
    }
}

/// Seed one expression under its call key, when it has one and the scope
/// does not already carry it.
///
/// `$m?->make(1)` and `$m->make(1)` share a key, and the plain spelling
/// only runs once `$m` is set, so the key holds what the call returns
/// then. A read through `?->` adds the short-circuit `null` back itself.
fn seed_call_subject(expr: &Expression<'_>, scope: &mut ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let Some(key) = condition_facts::expr_to_subject_key(expr) else {
        return;
    };
    if scope.contains(&key) {
        return;
    }
    // An argument-less call on a receiver is left to the text-based
    // seeder, unless a conditional return type decides what it returns:
    // that seeder can only answer with the declared union, so the call is
    // seeded here from the expression instead.
    // A constant's value is read off its declaration, which only the
    // expression locates: an unqualified name may be the namespace's.
    let is_constant = matches!(unwrap_parens(expr), Expression::ConstantAccess(_));
    if seeds_from_expression(&key) || is_constant {
        let mut types = super::assignment::resolve_rhs_with_receivers_set(expr, scope, ctx);
        if let Some(offset) = type_check_of_missing_offset(expr, scope) {
            let mut missing = scope.clone();
            missing.set(
                &offset,
                vec![ResolvedType::from_type_string(PhpType::null())],
            );
            ResolvedType::extend_unique(
                &mut types,
                super::assignment::resolve_rhs_with_receivers_set(expr, &missing, ctx),
            );
        }
        let bound = native_bound_of_value(expr, &types, scope, ctx);
        scope.set(&key, types);
        scope.replace_native_bound(&key, bound);
    } else if condition_facts::is_call_key(&key) {
        seed_synthetic_key(&key, Some(expr), true, scope, ctx);
    }
}

/// Whether comparing `subject` with `value` says nothing about `subject`, a
/// constant known to hold one value: both outcomes are possible, so it
/// holds that value in either.
///
/// Seeding it anyway would add a key for every label of a `switch` over
/// constants, which every condition and join after it then pays for.
fn leaves_constant_as_it_is(
    subject: &Expression<'_>,
    value: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    if !matches!(unwrap_parens(subject), Expression::ConstantAccess(_)) {
        return false;
    }
    let constant = super::assignment::resolve_rhs_with_receivers_set(subject, scope, ctx);
    if !is_one_known_value(&constant) {
        return false;
    }
    let compared = super::assignment::resolve_rhs_with_receivers_set(value, scope, ctx);
    !is_one_known_value(&compared) && !types_are_disjoint(&constant, &compared)
}

/// Whether `types` is a single scalar value (`5`, `'a'`, `true`, `null`).
fn is_one_known_value(types: &[ResolvedType]) -> bool {
    let [only] = types else {
        return false;
    };
    let ty = &only.type_string;
    matches!(ty.kind(), TypeKind::Literal(_)) || ty.is_true() || ty.is_false() || ty.is_null()
}

/// The array offset `expr` asks the type of (`is_null($a[$k])`,
/// `gettype($a[$k])`), when the array may lack it.
///
/// The answer such a call gives for the declared entry type leaves out the
/// one it gives for a missing key, which reads as `null`.
fn type_check_of_missing_offset(expr: &Expression<'_>, scope: &ScopeState) -> Option<String> {
    let Expression::Call(Call::Function(call)) = unwrap_parens(expr) else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    let name = crate::util::strip_fqn_prefix(bytes_to_str(ident.value()));
    if condition_facts::type_guard_kind_from_name(name).is_none()
        && !name.eq_ignore_ascii_case("gettype")
    {
        return None;
    }
    let argument = call.argument_list.arguments.first()?;
    let offset = condition_facts::expr_to_subject_key(condition_facts::argument_value(argument))?;
    offset_may_be_missing(&offset, scope).then_some(offset)
}

/// Whether a call key has to be seeded from the expression it was built
/// from rather than re-resolved from its own text by
/// [`resolve_synthetic_key_type`].
///
/// A key carrying arguments never re-resolves: the arguments are what
/// decide the return type, and the key text is all that survives. A bare
/// `currentUser()` or `Holder::make()` names everything needed to resolve
/// it, but the text-based resolver only knows how to walk a receiver path,
/// which neither has. What it does own is `$h->get()`, whose receiver the
/// walker's scope already holds, so that shape is left to it.
fn seeds_from_expression(key: &str) -> bool {
    condition_facts::is_call_key(key)
        && (condition_facts::is_call_key_with_arguments(key)
            || !condition_facts::is_member_path_key(key))
}

pub(crate) fn collect_condition_var_names_inner(expr: &Expression<'_>, names: &mut Vec<String>) {
    match expr {
        Expression::Binary(bin) if bin.operator.is_instanceof() => {
            if let Expression::Variable(Variable::Direct(dv)) = bin.lhs {
                let name = bytes_to_str(dv.name).to_string();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            collect_condition_var_names_inner(prefix.operand, names);
        }
        Expression::Parenthesized(p) => {
            collect_condition_var_names_inner(p.expression, names);
        }
        Expression::Binary(bin) if is_logical_connective(&bin.operator) => {
            for operand in logical_chain_operands(bin) {
                collect_condition_var_names_inner(operand, names);
            }
        }
        // is_a($var, ...), get_class($var) === ..., and the type checks
        // (`is_int($var)`), which prove a type outright where they hold.
        Expression::Call(Call::Function(func_call)) => {
            let func_name = match func_call.function {
                Expression::Identifier(ident) => bytes_to_str(ident.value()),
                _ => return,
            };
            if (matches!(
                crate::ci_map::fold(crate::util::strip_fqn_prefix(func_name)).as_ref(),
                "is_a"
                    | "is_subclass_of"
                    | "get_class"
                    | "class_exists"
                    | "interface_exists"
                    | "enum_exists"
                    | "trait_exists"
            ) || condition_facts::type_guard_kind_from_name(func_name).is_some())
                && let Some(first_arg) = func_call.argument_list.arguments.first()
            {
                let arg_expr = match first_arg {
                    Argument::Positional(pos) => pos.value,
                    Argument::Named(named) => named.value,
                };
                if let Expression::Variable(Variable::Direct(dv)) = arg_expr {
                    let name = bytes_to_str(dv.name).to_string();
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
        _ => {}
    }
}

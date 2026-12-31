//! Typing a call argument from its source text: class names, literals,
//! variables, property reads and array literals, for the call-site template
//! binding and conditional return types that receive arguments as text.

use crate::Backend;
use crate::atom::atom;
use crate::class_lookup::{is_class_keyword, is_self_or_static};
use crate::php_type::{PhpType, TypeKind};
use crate::text_scan::trim_php_trivia;
use crate::type_engine::resolver::ResolutionCtx;
use crate::type_engine::variable::array_shape_writes::normalize_array_key_type_keeping_literals;
use crate::type_engine::variable::iterable_elements::{IterableCtx, iteration_view};
use crate::type_engine::variable::rhs_resolution::{
    resolve_arg_iterable_raw_type, strip_array_literal,
};
use crate::types::ClassInfo;

use super::return_types::{
    branch_expression_type, literal_arg_type, resolve_call_return_hint, resolve_cast_type,
    resolve_chain_declared_return, resolve_expression_to_type, resolve_literal_type,
    resolve_operator_type, resolve_static_access_type, split_cast,
};

#[cfg(test)]
mod tests;

impl Backend {
    /// The type the global constant written as `name` at the cursor holds,
    /// or `None` when `name` is not a bare name or no such constant is
    /// declared.
    ///
    /// Asks the attached `Backend` (the same source `VarResolutionCtx`'s
    /// constant loader draws from) and infers the type from the value,
    /// mirroring the `Expression::ConstantAccess` branch of the AST-based RHS
    /// resolver.
    pub(in crate::type_engine) fn resolve_constant_name_text(
        name: &str,
        ctx: &ResolutionCtx<'_>,
    ) -> Option<PhpType> {
        let trimmed = name.trim();
        let is_constant_name = !trimmed.is_empty()
            && trimmed
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '\\')
            && !is_class_keyword(trimmed);
        if !is_constant_name {
            return None;
        }
        match ctx.file.lookup_constant_at(trimmed, ctx.cursor_offset) {
            None => None,
            Some(Some(value)) => super::global_constant_value_type(trimmed, &value, ctx),
            Some(None) => crate::resolution::environment_constant_type(
                crate::util::strip_fqn_prefix(trimmed),
                ctx.file.backend.map(|backend| backend.php_version()),
            ),
        }
    }

    /// Resolve an argument text string to a type name.
    ///
    /// Handles common patterns:
    /// - `ClassName::class` → `ClassName`
    /// - `new ClassName(…)` → `ClassName`
    /// - `$this` → the object's type at the cursor, with any narrowing
    /// - `self` / `static` → current class name
    /// - `$this->prop` → property type
    /// - `$var` → variable type via assignment scanning
    /// - `"hello"` / `'world'` → `string`
    /// - `42` / `-1` → `int`
    /// - `3.14` → `float`
    /// - `true` / `false` → `bool`
    /// - `null` → `null`
    /// - `[…]` → `array`
    /// - `EnumClass::Case` → `EnumClass`
    /// - `ClassName::CONSTANT` → constant's declared type
    pub(crate) fn resolve_arg_text_to_type(
        arg_text: &str,
        ctx: &ResolutionCtx<'_>,
    ) -> Option<PhpType> {
        let trimmed = arg_text.trim();
        if trimmed.eq_ignore_ascii_case("__DIR__") || trimmed.eq_ignore_ascii_case("__FILE__") {
            return Some(
                crate::type_engine::variable::rhs_resolution::file_magic_constant_type(
                    ctx.file.uri,
                    trimmed.eq_ignore_ascii_case("__DIR__"),
                ),
            );
        }

        // A closure literal or a first-class callable (`$this->build(...)`)
        // is a `Closure` with the signature it was written with, the same
        // type the AST resolver gives it, not the result of calling it.
        if let Some(params) =
            crate::completion::source::helpers::extract_closure_params_from_text(trimmed)
        {
            let params = params
                .into_iter()
                .map(|(name, hint)| crate::php_type::CallableParam {
                    name: Some(crate::atom::atom(&name)),
                    type_hint: hint
                        .map(|h| super::closure_returns::closure_text_hint(&h, trimmed, ctx))
                        .unwrap_or_else(PhpType::mixed),
                    optional: false,
                    variadic: false,
                    by_ref: false,
                    out_type: None,
                })
                .collect();
            let ret = Self::infer_closure_return_type(trimmed, ctx);
            return Some(PhpType::callable_spec("Closure", params, ret));
        }
        // A `??`, a ternary or a `match`, checked before anything that reads the text
        // as one term, which would take the whole expression for its first
        // or last operand.
        let unwrapped = crate::type_engine::type_ops::const_fold::strip_wrapping_parens(trimmed);
        if let Some(ty) = Self::resolve_narrowed_branches(unwrapped, ctx) {
            return Some(ty);
        }
        if let Some(ty) = branch_expression_type(unwrapped, &|operand| {
            Self::resolve_arg_text_to_type(operand, ctx)
        }) {
            return ty;
        }
        // A pipe into a first-class callable (`$x |> f(...)`) also ends in
        // `(...)`, but its value is what the callable returns.
        if trimmed.ends_with("(...)") && !super::return_types::contains_top_level_pipe(trimmed) {
            // A generic function's closure keeps its templates, so each
            // call to it binds them rather than their names leaking out.
            if let crate::type_engine::subject_expr::SubjectExpr::FunctionCall(ref name) =
                crate::type_engine::subject_expr::SubjectExpr::parse_callee(trimmed)
                && let Some(load) = ctx.function_loader
                && let Some(func) = load(name, 0)
                && !func.template_params.is_empty()
            {
                return Some(super::template_subs::generic_function_closure(&func));
            }
            let ret = crate::completion::source::helpers::resolve_first_class_callable_return_type(
                trimmed, ctx,
            );
            return Some(PhpType::callable_spec("Closure", Vec::new(), ret));
        }

        // ── Literal values ──────────────────────────────────────
        // An array literal carries the shape of what it holds, so a
        // template or conditional return keyed on that shape sees it the
        // same way it would through an assignment.
        if let Some(ty) = crate::type_engine::variable::rhs_resolution::infer_array_literal_type(
            trimmed,
            &|element| Self::resolve_arg_text_to_type(element, ctx),
        ) {
            return Some(ty);
        }
        if let Some(ty) = resolve_literal_type(trimmed) {
            return Some(ty);
        }

        // ── Casts ───────────────────────────────────────────────
        // `(object)` turns an array's shape into the object's, so its
        // operand is read. Every other cast names its own result:
        // `(string) $customer->id` is a `string` whatever the property
        // resolves to, so the cast answers before the operand is read.
        if let Some((keyword, operand)) = split_cast(trimmed)
            && keyword.eq_ignore_ascii_case("object")
        {
            return Some(
                crate::type_engine::variable::rhs_resolution::object_cast_type(
                    Self::resolve_arg_text_to_type(operand, ctx),
                ),
            );
        }
        if let Some(ty) = resolve_cast_type(trimmed) {
            return Some(ty);
        }

        // `ClassName::class` is exactly the class's name, as the expression
        // resolver types it. A template bound from such an argument still
        // sees the `class-string<T>` the literal reads as.
        if let Some(name) = trimmed.strip_suffix("::class")
            && !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '\\')
        {
            // self::class / static::class / parent::class resolve relative
            // to the class at the call site.
            let class_name = if crate::class_lookup::is_class_keyword(name) {
                ctx.file
                    .resolve_class_keyword(name, ctx.current_class)
                    .map(|fqn| atom(&fqn))
            } else {
                let resolved = ctx.written_names().resolve_class(name);
                Some(atom(resolved.strip_prefix('\\').unwrap_or(&resolved)))
            };
            // `static` is whichever subclass the call was made on, and a
            // trait's `self` whichever class uses the trait, which is only
            // one when a single class does.
            let names_one_class = !name.eq_ignore_ascii_case("static")
                && !(is_self_or_static(name)
                    && ctx.current_class.is_some_and(|c| {
                        c.kind == crate::types::ClassLikeKind::Trait
                            && class_name.is_some_and(|class| class == c.fqn())
                    }));
            return class_name.map(|class| {
                if names_one_class {
                    PhpType::class_name_literal(class)
                } else if name.eq_ignore_ascii_case("static") {
                    PhpType::class_string(Some(PhpType::static_type(class)))
                } else {
                    PhpType::class_string(Some(PhpType::named(class)))
                }
            });
        }

        if let Some(ty) = Self::resolve_constant_name_text(trimmed, ctx) {
            return Some(ty);
        }

        // Operators whose result is decided from their operands rather
        // than from source-text shape alone (`$a . $b`).
        // Checked before anything that reads the text as one term, which
        // would take the whole expression for its first or last operand.
        if let Some(ty) = resolve_operator_type(trimmed, ctx) {
            return Some(ty);
        }

        // `$n++` hands over the value from before the step.
        if let Some(operand) = trimmed
            .strip_suffix("++")
            .or_else(|| trimmed.strip_suffix("--"))
        {
            return Self::resolve_arg_text_to_type(operand, ctx);
        }

        // When the expression contains a `->` chain (e.g.
        // `Country::DK->value`, `new Decimal($x)->toFixed(2)`),
        // skip the static-access and new-expression shortcuts —
        // they would match the prefix and ignore the chain.
        // Let `resolve_expression_to_type` handle the full chain.
        let has_arrow_chain = trimmed.contains("->");

        // ClassName::Member — enum cases and class constants.
        // Enum cases resolve to the enum type; class constants
        // resolve to the constant's declared type hint.  Of the `->`
        // chains, it answers only a case's `->name` / `->value`.
        if let Some(ty) = resolve_static_access_type(trimmed, ctx) {
            return Some(ty);
        }

        if let Some(name) = crate::type_engine::subject_expr::anonymous_class_name(trimmed) {
            return ctx
                .file
                .all_classes
                .iter()
                .find(|class| class.name == name)
                .map(|class| PhpType::named(class.fqn()));
        }

        // new ClassName(…) → ClassName
        if !has_arrow_chain
            && let Some(class_name) =
                crate::completion::source::helpers::extract_new_expression_class(trimmed)
        {
            // `new $class(…)` builds whatever class the value names.
            if crate::type_engine::subject_expr::names_class_at_runtime(&class_name) {
                let built = crate::type_engine::resolver::resolve_target_classes_expr(
                    &crate::type_engine::subject_expr::SubjectExpr::NewExpr { class_name },
                    crate::AccessKind::Arrow,
                    ctx,
                );
                return (!built.is_empty())
                    .then(|| crate::types::ResolvedType::types_joined(&built));
            }
            let resolved_name = ctx.written_names().resolve_class(&class_name);
            return Some(PhpType::named(atom(
                resolved_name.strip_prefix('\\').unwrap_or(&resolved_name),
            )));
        }

        // `$this` is what a check narrowed it to or a closure binds it to
        // here, and nothing in a static method. A macro closure being typed
        // on its target class has no such surroundings to ask.
        if trimmed == "$this" && !ctx.preserve_static {
            return resolve_expression_to_type(trimmed, ctx);
        }

        // self / static → current class (or preserve the keyword when asked)
        if is_self_or_static(trimmed) {
            // Inside a trait, the class using it.
            let host = ctx.current_class.and_then(|c| ctx.file.trait_host(c));
            return host.as_deref().or(ctx.current_class).map(|c| {
                if ctx.preserve_static {
                    match trimmed {
                        "static" => PhpType::static_type(c.fqn()),
                        "$this" => PhpType::this_type(c.fqn()),
                        _ => PhpType::named(c.fqn()),
                    }
                } else {
                    PhpType::named(c.fqn())
                }
            });
        }

        // When preserve_static is set, try resolving method chains by
        // looking up the last method's declared return type directly.
        // This preserves $this/static and generics that the general
        // expression resolver would flatten to a bare class name.
        if ctx.preserve_static
            && trimmed.contains("->")
            && let Some(ty) = resolve_chain_declared_return(trimmed, ctx)
        {
            return Some(ty);
        }

        // General expression fallback: parse the argument text as a
        // SubjectExpr and try to resolve it to a type.  This handles
        // $var, $var->prop, $this->prop, $var->method(), method
        // chains, and any other expression pattern.
        if let Some(ty) = resolve_expression_to_type(trimmed, ctx) {
            return Some(ty);
        }

        // A call whose return type names no class (`$review->getRating()`
        // returning `int`) leaves the general resolver empty, because it
        // reports classes.  Read the call's return type from the same
        // resolution path so a template can still bind from it.
        if let Some(ty) = resolve_call_return_hint(trimmed, ctx) {
            return Some(ty);
        }

        // The general resolver only reports class-backed results, so a
        // property or variable holding a non-class type (`array<string,
        // Leaf>`) comes back empty.  Read the declared type directly so
        // template params can still bind from it.
        crate::type_engine::variable::rhs_resolution::resolve_arg_variable_raw_type(trimmed, ctx)
    }
}

/// Resolve the elements of an array literal argument to the type a template
/// bound through them takes.
///
/// `resolve_arg_text_to_type("[1, 2, 3]")` types the whole literal (as a
/// shape, or a bare `array` when an element cannot be typed), so callers
/// that need the element type itself (binding a template through an
/// array-like wrapper) unwrap the literal and resolve its elements.  A scalar
/// literal element stays a literal, as a scalar argument bound directly
/// does (`[1, 2]` binds `1|2`), and an empty literal has no element at all,
/// so it binds `never`.
///
/// A spread adds the values of the array it unpacks.
///
/// Returns `None` when `arg_text` is not an array literal, or an element
/// says nothing definite.
pub(crate) fn array_literal_element_type(
    arg_text: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let inner = strip_array_literal(arg_text.trim())?;
    let mut members: Vec<PhpType> = Vec::new();
    for elem in crate::text_scan::split_top_level_commas(inner) {
        let elem = trim_php_trivia(elem);
        if elem.is_empty() {
            continue;
        }
        let ty = if let Some(source) = elem.strip_prefix("...") {
            let source = spread_source_type(source, ctx)?;
            if source.is_empty_array_shape() {
                continue;
            }
            source.generalized_array().iterable_element_type()?
        } else {
            let value_text = match crate::text_scan::split_top_level_arrow(elem) {
                Some((_, value)) => trim_php_trivia(value),
                None => elem,
            };
            literal_arg_type(value_text)
                .or_else(|| Backend::resolve_arg_text_to_type(value_text, ctx))?
        };
        push_members(&mut members, &ty);
    }
    Some(union_or_never(members))
}

/// Resolve the keys of an array literal argument to the type a template
/// bound through them takes, the counterpart of
/// [`array_literal_element_type`].
///
/// Every element adds its key: `int` for one written without, the key PHP
/// stores for one written with, and for a spread the keys it copies. A key
/// that is not known may be any `array-key`. Scalar literal keys are widened
/// (`['a' => 1]` binds `string`), and an empty literal binds `never`.
///
/// Returns `None` when `arg_text` is not an array literal.
pub(crate) fn array_literal_key_type(arg_text: &str, ctx: &ResolutionCtx<'_>) -> Option<PhpType> {
    let inner = strip_array_literal(arg_text.trim())?;
    let any_key = || PhpType::named(atom("array-key"));
    let mut members: Vec<PhpType> = Vec::new();
    for elem in crate::text_scan::split_top_level_commas(inner) {
        let elem = trim_php_trivia(elem);
        if elem.is_empty() {
            continue;
        }
        let key = if let Some(source) = elem.strip_prefix("...") {
            match spread_source_type(source, ctx) {
                Some(source) if source.is_empty_array_shape() => continue,
                Some(source) => spread_key_type(&source.generalized_array()),
                None => None,
            }
        } else if let Some((key_text, _)) = crate::text_scan::split_top_level_arrow(elem) {
            let key_text = trim_php_trivia(key_text);
            literal_arg_type(key_text)
                .or_else(|| Backend::resolve_arg_text_to_type(key_text, ctx))
                .and_then(|key| normalize_array_key_type_keeping_literals(&key))
                .map(|key| key.widen_scalar_literals())
        } else {
            Some(PhpType::int())
        };
        match key {
            Some(key) if !key.is_array_key() => push_members(&mut members, &key),
            _ => return Some(any_key()),
        }
    }
    Some(union_or_never(members))
}

/// The type of the array or iterator a spread unpacks, `source` being the
/// text after its `...`, with an object read as what its class iterates as.
fn spread_source_type(source: &str, ctx: &ResolutionCtx<'_>) -> Option<PhpType> {
    let source = resolve_arg_iterable_raw_type(trim_php_trivia(source), ctx)?;
    let no_class = ClassInfo::default();
    Some(
        iteration_view(&source, &IterableCtx::from_resolution_ctx(ctx, &no_class))
            .unwrap_or(source),
    )
}

/// The keys spreading `source` copies: string keys stay what they are and
/// integer ones are renumbered. `None` when they may be any key.
fn spread_key_type(source: &PhpType) -> Option<PhpType> {
    if source.has_open_key_domain() {
        return None;
    }
    let keys = source.iterable_key_type()?;
    let mut copied: Vec<PhpType> = Vec::new();
    for key in keys.union_members() {
        if key.is_int_subtype() {
            push_members(&mut copied, &PhpType::int());
        } else if key.is_string_subtype() {
            push_members(&mut copied, &key.widen_scalar_literals());
        } else {
            return None;
        }
    }
    Some(union_or_never(copied))
}

/// Add each alternative of `ty` that `members` does not hold yet.
fn push_members(members: &mut Vec<PhpType>, ty: &PhpType) {
    for member in ty.union_members() {
        if !members.contains(member) {
            members.push(member.clone());
        }
    }
}

/// The union of `members`, or `never` when no element added any.
fn union_or_never(mut members: Vec<PhpType>) -> PhpType {
    match members.len() {
        0 => PhpType::open_never(),
        1 => members.swap_remove(0),
        _ => PhpType::union(members),
    }
}

/// Build an `array{key: type, ...}` shape from an array literal argument's
/// own keys and values.
///
/// `resolve_arg_text_to_type("['debug' => $x]")` collapses a literal with
/// an element it cannot type to the bare `array` keyword, which erases the
/// literal's own keys. A template bound directly to the whole argument (no
/// wrapping hint to unify against) needs those keys preserved so
/// `key-of<T>`/`value-of<T>` on the bound template can still project them
/// out, so an element nothing can type is recorded as `mixed` here.
///
/// Only keyed entries are recorded — a mixed literal's positional elements
/// are dropped, matching the AST-based array literal inference in
/// `raw_type_inference.rs`. Returns `None` when `arg_text` is not a
/// `[...]`/`array(...)` literal, or none of its entries have a literal
/// string/int key.
pub(crate) fn array_literal_shape_type(arg_text: &str, ctx: &ResolutionCtx<'_>) -> Option<PhpType> {
    array_literal_shape_type_with(arg_text, &|text| {
        Backend::resolve_arg_text_to_type(text, ctx)
    })
}

/// [`array_literal_shape_type`] with the values that are not scalar
/// literals resolved by `resolve_value`, for a caller that has an argument
/// resolver rather than a resolution context.
///
/// A value that is itself an array literal gets a shape of its own
/// (`[['a', 'b']]` is `array{array{'a', 'b'}}`).
pub(crate) fn array_literal_shape_type_with(
    arg_text: &str,
    resolve_value: &dyn Fn(&str) -> Option<PhpType>,
) -> Option<PhpType> {
    let trimmed = arg_text.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .or_else(|| {
            trimmed
                .strip_prefix("array(")
                .and_then(|s| s.strip_suffix(')'))
        })?
        .trim();
    if inner.is_empty() {
        return None;
    }

    let mut entries: Vec<crate::php_type::ShapeEntry> = Vec::new();
    // The key PHP gives the next element written without one: one past the
    // largest integer key so far.  Unknown once a key we cannot read (or a
    // spread) could have been an integer.
    let mut next_index: Option<i64> = Some(0);
    for elem in crate::text_scan::split_top_level_commas(inner) {
        let elem = trim_php_trivia(elem);
        if elem.is_empty() {
            continue;
        }
        let (key, value_text, unkeyed) = match crate::text_scan::split_top_level_arrow(elem) {
            Some((key_text, value)) => {
                let key = literal_array_key_text(trim_php_trivia(key_text));
                match key.as_deref().map(str::parse::<i64>) {
                    Some(Ok(int_key)) => {
                        next_index = next_index.map(|next| next.max(int_key.saturating_add(1)));
                    }
                    Some(Err(_)) => {}
                    None => next_index = None,
                }
                (key, trim_php_trivia(value), false)
            }
            None if elem.starts_with("...") => {
                next_index = None;
                (None, elem, false)
            }
            None => {
                let key = next_index.map(|index| index.to_string());
                next_index = next_index.map(|index| index.saturating_add(1));
                (key, elem, true)
            }
        };
        let Some(key) = key else {
            continue;
        };
        // Positional while it lands on the index a reader counting the
        // positional entries before it would expect, the way the AST's
        // array literal inference spells it.
        let positional_count = entries.iter().filter(|entry| entry.key.is_none()).count();
        let key = (!unkeyed || positional_count.to_string() != key).then_some(key);
        // `resolve_arg_text_to_type` widens a scalar literal to its base
        // type (`1` → `int`), which would leave `value-of<T>` over the
        // bound shape with the scalar rather than the literal the caller
        // wrote. Keep int/float/string literals precise; everything else
        // (`true`/`false`, `null`, variables, calls) resolves as before.
        let value_type =
            crate::type_engine::variable::rhs_resolution::infer_type_from_constant_value(
                value_text,
            )
            .filter(|ty| matches!(ty.kind(), TypeKind::Literal(_)))
            .or_else(|| array_literal_shape_type_with(value_text, resolve_value))
            .or_else(|| resolve_value(value_text))
            .unwrap_or_else(PhpType::mixed);
        entries.push(crate::php_type::ShapeEntry {
            key,
            value_type,
            optional: false,
        });
    }

    (!entries.is_empty()).then(|| PhpType::array_shape(entries))
}

/// Extract the literal key text of an array literal's key expression
/// (`'debug'`, `"verbose"`, `42`), unquoting string keys. Returns `None`
/// for any key that is not a literal (e.g. a constant or variable), since
/// those cannot be projected into a shape's key set.
fn literal_array_key_text(key_text: &str) -> Option<String> {
    if let Some(unquoted) = crate::text_scan::unquote_php_string(key_text) {
        return Some(unquoted.to_string());
    }
    let numeric = key_text.strip_prefix('-').unwrap_or(key_text);
    (!numeric.is_empty() && numeric.bytes().all(|b| b.is_ascii_digit()))
        .then(|| key_text.to_string())
}

//! Deciding a conditional return type against the source text of the
//! call's arguments: binding each argument to its parameter, and judging
//! the condition by the argument's literal form, the class it names, or its
//! resolved type.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::atom::atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::{ConditionalType, PhpType, ShapeParts, TypeKind, UndecidedReading};
use crate::text_scan::split_top_level_commas;
use crate::types::ParameterInfo;

use super::arg_form::{condition_result_from_text, literal_condition_result, type_category};
use super::without_args::try_resolve_with_template_default;
use super::{
    ConditionalClassContext, TemplateContext, VarClassStringResolver, absorb_held_alternatives,
    decide_nested, exclude_condition, meet_condition, resolve_self_keyword, this_condition_holds,
    type_condition_result, undecided_answer, union_branch_types,
};

/// Resolve a conditional return type using **textual** arguments extracted
/// from the source code (e.g. `"SessionManager::class"`).
///
/// `tpl` carries the template parameter defaults from the owning class.
///
/// When the conditional's subject (e.g. `TAsync`) is not a method parameter
/// but a class-level template parameter with a default value, the default
/// is used to evaluate the condition.
pub fn resolve_conditional_with_text_args_and_defaults(
    conditional: &PhpType,
    params: &[ParameterInfo],
    text_args: &str,
    var_resolver: VarClassStringResolver<'_>,
    class_ctx: ConditionalClassContext<'_>,
    class_loader: &ResolvedClassLoader<'_>,
    tpl: &TemplateContext<'_>,
) -> Option<PhpType> {
    TextArgs {
        params,
        text_args,
        var_resolver,
        class_ctx,
        class_loader,
        tpl,
        narrowed: None,
        defaulted: None,
        subs: tpl.subs,
    }
    .resolve(conditional)
}

/// A call whose conditional return type is decided against the source text
/// of its arguments, with everything needed to read that text.
#[derive(Clone, Copy)]
struct TextArgs<'a> {
    params: &'a [ParameterInfo],
    /// The raw text between the call's parentheses.
    text_args: &'a str,
    var_resolver: VarClassStringResolver<'a>,
    class_ctx: ConditionalClassContext<'a>,
    class_loader: &'a ResolvedClassLoader<'a>,
    tpl: &'a TemplateContext<'a>,
    /// The part of one parameter's argument type that an enclosing
    /// condition left for the branch being resolved, keyed by the
    /// parameter's index. `?User` against `$key is Model ? … : ($key is
    /// Arrayable ? … : …)` reaches the inner condition as `null` alone,
    /// since its `User` part took the outer then branch.
    narrowed: Option<(usize, &'a PhpType)>,
    /// The index of a parameter the call left out, whose text is its
    /// default, written where the callee is declared rather than at the
    /// call site.
    defaulted: Option<usize>,
    /// What the call bound its templates to, with any template an
    /// enclosing condition tested narrowed to the part of its binding
    /// that reaches the branch being resolved.
    subs: Option<&'a HashMap<String, PhpType>>,
}

/// What subject text writes for an argument it has no text for: one that
/// was passed, and is not the literal `null`.
const ELIDED_ARG: &str = "...";

/// What the arrays a call unpacks (`...$args`) hand one parameter.
enum SpreadArg {
    /// A value of this type.
    Value(PhpType),
    /// Something the arrays do not say enough about to type.
    Unknown,
    /// Nothing, so the parameter takes its default.
    Omitted,
}

impl TextArgs<'_> {
    /// What the call's unpacked arguments hand the parameter at
    /// `param_idx`, whose own argument text is `slot`. `None` when they do
    /// not reach it: they come after it, or a named argument fills it.
    fn spread_arg(&self, param_idx: usize, args: &[&str], slot: Option<&str>) -> Option<SpreadArg> {
        if slot.is_some_and(|text| text == ELIDED_ARG || !text.starts_with("...")) {
            return None;
        }
        let (first, spreads) = crate::call_args::text_arg_spreads(args)?;
        let offset = param_idx.checked_sub(first)?;
        let param = self.params.get(param_idx)?;
        if let Some((idx, ty)) = self.narrowed
            && idx == param_idx
        {
            return Some(SpreadArg::Value(ty.clone()));
        }
        Some(
            self.read_spreads(param, offset, &spreads)
                .unwrap_or(SpreadArg::Unknown),
        )
    }

    /// Match the entries of the unpacked arrays `spreads` to `param`, which
    /// sits `offset` places past the parameter the first of them lands on.
    /// `None` when an array cannot be read.
    fn read_spreads(
        &self,
        param: &ParameterInfo,
        mut offset: usize,
        spreads: &[&str],
    ) -> Option<SpreadArg> {
        let resolver = self.tpl.arg_type_resolver?;
        let (last, before) = spreads.split_last()?;
        // A variadic parameter also collects the string keys that name no
        // other parameter, which positions say nothing about.
        let readable = |shape: &ShapeParts<'_>| {
            shape.tail.is_none()
                && !(param.is_variadic && shape.positional_entries().count() < shape.entries.len())
        };
        // How many entries each array holds decides where the next begins.
        for spread in before {
            let array = resolver(spread)?;
            let shape = array.shape_parts().filter(|shape| {
                readable(shape) && shape.entries.iter().all(|entry| !entry.optional)
            })?;
            if let Some(entry) = shape.unpacked_entry(offset, param.bare_name()) {
                return Some(SpreadArg::Value(entry.value_type.clone()));
            }
            offset -= shape.positional_entries().count();
        }

        let array = resolver(last)?;
        let mut values = Vec::new();
        let mut may_omit = false;
        for member in array.union_members() {
            match member.shape_parts().filter(readable) {
                Some(shape) => {
                    // An optional entry left out moves the ones after it
                    // forward, so which of them lands here is not known.
                    if shape
                        .positional_entries()
                        .take(offset)
                        .any(|entry| entry.optional)
                    {
                        return None;
                    }
                    let entry = shape.unpacked_entry(offset, param.bare_name());
                    may_omit |= entry.is_none_or(|entry| entry.optional);
                    values.extend(entry.map(|entry| entry.value_type.clone()));
                }
                None => {
                    values.push(member.iterable_element_type()?);
                    may_omit = true;
                }
            }
        }
        if values.is_empty() {
            return Some(SpreadArg::Omitted);
        }
        // A call that leaves out a required parameter never returns.
        if may_omit && !param.is_required {
            let default = resolve_default_self_keyword(
                param.default_value.as_deref()?,
                self.class_ctx.declaring,
            );
            let resolve_default = self.tpl.default_type_resolver?;
            values.push(resolve_default(&default, self.class_ctx.namespace)?);
        }
        Some(SpreadArg::Value(PhpType::union(values)))
    }

    /// The resolved type of the argument `arg` bound to the parameter at
    /// `param_idx`, as narrowed by any enclosing condition on it.
    fn arg_type(&self, param_idx: usize, arg: &str) -> Option<PhpType> {
        match self.narrowed {
            Some((idx, ty)) if idx == param_idx => Some(ty.clone()),
            _ if self.defaulted == Some(param_idx) => self
                .tpl
                .default_type_resolver
                .and_then(|resolve| resolve(arg, self.class_ctx.namespace)),
            _ => self.tpl.arg_type_resolver.and_then(|resolve| resolve(arg)),
        }
    }

    /// Judge an argument of type `arg_ty`, holding a `mixed` one to the
    /// parameter's native type when that is what decides the condition.
    ///
    /// A call that returns at all was handed a value the native type
    /// accepts, so a `mixed` argument to an `array` parameter is an array
    /// there, and a truthy one (`non-empty-mixed`) a non-empty array.  A
    /// native type that leaves the condition open as well keeps the
    /// argument undecided as it was.
    fn judge_held_to_native(
        &self,
        param_idx: usize,
        arg_ty: &PhpType,
        judge: impl Fn(&PhpType) -> Option<bool>,
    ) -> Option<bool> {
        judge(arg_ty).or_else(|| {
            let truthy = arg_ty.is_named("non-empty-mixed");
            if !truthy && !arg_ty.is_mixed() {
                return None;
            }
            let native = self
                .params
                .get(param_idx)?
                .native_type_hint
                .as_ref()
                .filter(|native| !native.is_mixed())?;
            if truthy {
                judge(&native.truthy_type()?)
            } else {
                judge(native)
            }
        })
    }

    /// Resolve `conditional` against this call.
    fn resolve(&self, conditional: &PhpType) -> Option<PhpType> {
        let Self {
            params,
            text_args,
            class_ctx,
            class_loader,
            tpl,
            ..
        } = *self;
        let TypeKind::Conditional(cond) = conditional.kind() else {
            return Some(decide_nested(
                conditional,
                &|c| self.resolve(c),
                class_loader,
            ));
        };
        let target = cond.param.as_str();

        // `$this` names the receiver, not a parameter: decide the
        // condition against the resolved receiver type the caller
        // supplied (its class-level `@template` values already
        // substituted, e.g. by a preceding `@phpstan-self-out`) rather
        // than looking it up among `params`/`text_args`.
        if target.eq_ignore_ascii_case("$this") {
            let takes_then = tpl.this_type.and_then(|this_ty| {
                this_condition_holds(
                    this_ty,
                    &cond.condition,
                    cond.negated,
                    class_ctx.declaring,
                    class_loader,
                )
            });
            return self.branch(cond, takes_then);
        }

        // A constant the condition compares against (`T is
        // self::TYPE_STRING`) stands for its value, which is what the
        // subject is compared with.
        let with_values;
        let cond = match condition_constants_as_values(
            &cond.condition,
            class_ctx.declaring,
            class_loader,
            tpl,
        ) {
            Some(condition) => {
                with_values = ConditionalType {
                    condition,
                    ..(**cond).clone()
                };
                &with_values
            }
            None => &**cond,
        };

        // A subject that is a value the call site knows (`func_num_args()`,
        // `PHP_VERSION_ID`) rather than a parameter is judged as that value.
        if let Some(subject_ty) = self.call_value_subject(target) {
            let takes_then = type_condition_result(&subject_ty, &cond.condition, class_loader)
                .map(|holds| holds ^ cond.negated);
            return self.branch(cond, takes_then);
        }

        // Check if the conditional subject is a template parameter
        // with a default value (not a method $parameter).
        if !target.starts_with('$')
            && let Some(resolved) = try_resolve_with_template_default(
                target,
                cond.negated,
                &cond.condition,
                &cond.then_type,
                &cond.else_type,
                tpl.defaults,
                class_loader,
            )
        {
            return Some(resolved);
        }

        if let Some(decided) = self.template_condition(cond) {
            return decided;
        }

        // `T[0] is string` asks about an offset of what the argument
        // binding `T` holds, which is read off that argument's type.
        if !target.starts_with('$')
            && target.contains('[')
            && let Some(decided) = self.template_offset_condition(target, &cond.condition)
        {
            return self.branch(cond, Some(decided ^ cond.negated));
        }

        // A condition keyed on a `@template` parameter (`B is 0|1`) is
        // decided by the argument that binds it (`@param B $behavior`).
        let target = if target.starts_with('$') {
            target
        } else {
            tpl.bindings
                .iter()
                .find(|(template, _)| template.as_str() == target)
                .map_or(target, |(_, param)| param.as_str())
        };

        // A `$name` the signature does not declare has no argument to
        // decide it, so nothing is known and both branches remain.
        let Some(param_idx) = params
            .iter()
            .position(|p| p.name == target)
            .or_else(|| (!target.starts_with('$')).then_some(0))
        else {
            return self.undecided(cond);
        };
        let is_variadic = params
            .get(param_idx)
            .map(|p| p.is_variadic)
            .unwrap_or(false);

        // Split the textual arguments by comma (at depth 0), then bind
        // them to parameters by PHP's rules so a named argument resolves
        // to the parameter it targets rather than its ordinal slot.
        let args = split_top_level_commas(text_args);
        let bound_text = crate::call_args::bind_text_args_to_params(params, &args);
        let mut arg_text_owned = bound_text.get(param_idx).cloned().flatten();
        let mut spread_ty = None;
        match self.spread_arg(param_idx, &args, arg_text_owned.as_deref()) {
            // Whether a variadic parameter collects anything is all that is
            // asked of it, which an argument unpacked into it answers.
            Some(SpreadArg::Value(_) | SpreadArg::Unknown)
                if is_variadic && arg_text_owned.is_some() => {}
            Some(SpreadArg::Value(ty)) if target.starts_with('$') && !is_variadic => {
                // The value has no text of its own, so it is judged by its
                // type alone.
                arg_text_owned = Some("...[]".to_string());
                spread_ty = Some(ty);
            }
            Some(SpreadArg::Value(_) | SpreadArg::Unknown) => return self.undecided(cond),
            Some(SpreadArg::Omitted) => arg_text_owned = None,
            None => {}
        }
        // An omitted argument takes the parameter's declared default at
        // runtime, so the condition is decided against that default
        // rather than being left undecidable. The default's own
        // `self`/`static`/`parent` (e.g. `= self::SOME_CONST`) is
        // written in the method's declaring class, not the call site,
        // so it is resolved against `class_ctx.declaring` here, before
        // the text reaches any of the branches below.
        let default_text_resolved: Option<Cow<'_, str>> = arg_text_owned
            .is_none()
            .then(|| param_default_text(params.get(param_idx)))
            .flatten()
            .map(|text| resolve_default_self_keyword(text, class_ctx.declaring));
        let arg_text = arg_text_owned
            .as_deref()
            .or(default_text_resolved.as_deref());
        // The default's constants are the ones the callee's namespace
        // names, so its type is read there rather than at the call site.
        let reader = TextArgs {
            defaulted: default_text_resolved
                .is_some()
                .then_some(param_idx)
                .or(self.defaulted),
            narrowed: spread_ty
                .as_ref()
                .map(|ty| (param_idx, ty))
                .or(self.narrowed),
            ..*self
        };

        let condition = &cond.condition;

        // A condition naming a template no argument binds (`$status is
        // TStatus`) asks about a type the call never pins down, so either
        // branch may be taken. Read as a class name it would refute every
        // argument.
        if let TypeKind::Named(name) = condition.kind()
            && tpl.params.contains(name)
            && !tpl.bindings.iter().any(|(template, _)| template == name)
        {
            return self.undecided(cond);
        }

        // A variadic parameter passed nothing holds an empty array, which is
        // the value the condition tests (`$xs is array{}`).
        if is_variadic
            && arg_text_owned.is_none()
            && !condition.is_null()
            && !matches!(condition.kind(), TypeKind::ClassString(_))
        {
            let takes_then =
                type_condition_result(&PhpType::array_shape(Vec::new()), condition, class_loader)
                    .map(|holds| holds ^ cond.negated);
            return self.branch(cond, takes_then);
        }

        if matches!(condition.kind(), TypeKind::ClassString(_)) {
            let variadic_args = is_variadic.then(|| args.get(param_idx..).unwrap_or_default());
            reader.class_string_condition(cond, condition, param_idx, variadic_args, arg_text)
        } else if condition.is_null() {
            let variadic_passed = is_variadic.then_some(arg_text_owned.is_some());
            reader.null_condition(cond, condition, param_idx, arg_text, variadic_passed)
        } else if matches!(condition.kind(), TypeKind::Literal(_)) {
            // Value condition (`$format is 0`, `$flags is 15`). A literal
            // argument settles it outright; anything else is settled by
            // the argument's resolved type when that turns out to be a
            // literal of its own, which is how a named constant
            // (`pathinfo($p, PATHINFO_FILENAME)`) or a local holding one
            // decides the branch it really takes.
            reader.judged_condition(cond, condition, param_idx, arg_text, |arg_ty| {
                literal_condition_result(condition, arg_ty)
            })
        } else if let Some(parts) = class_const_condition_parts(condition) {
            reader.class_constant_condition(cond, parts, arg_text)
        } else {
            // IsType equivalent (`$x is string`, `$x is array|string`,
            // …), decided by the argument's resolved type when its text
            // is not a literal (e.g. a method-call chain that returns
            // `string`).
            reader.judged_condition(cond, condition, param_idx, arg_text, |arg_ty| {
                type_condition_result(arg_ty, condition, class_loader)
            })
        }
    }

    /// The value of a conditional subject that names neither a parameter nor
    /// a template but something the call site knows: the number of
    /// arguments `func_num_args()` counts, or a global constant
    /// (`PHP_VERSION_ID`).
    ///
    /// `None` for any other subject, and for a constant the resolver knows
    /// nothing about.
    fn call_value_subject(&self, target: &str) -> Option<PhpType> {
        if target == crate::php_type::FUNC_NUM_ARGS_SUBJECT {
            let args = split_top_level_commas(self.text_args);
            let mut count = 0usize;
            let mut spread = false;
            for arg in args
                .iter()
                .map(|arg| arg.trim())
                .filter(|arg| !arg.is_empty())
            {
                if arg.starts_with("...") && arg != ELIDED_ARG {
                    spread = true;
                } else {
                    count += 1;
                }
            }
            // An unpacked argument may supply any number of values.
            return Some(if spread {
                PhpType::int_range(count.to_string(), "max")
            } else {
                PhpType::literal_int(count.to_string())
            });
        }
        // Constants are conventionally written in capitals, which tells
        // them apart from a template (`T`, `TKey`) without a lookup that
        // would search every autoloaded file for a name that is not there.
        let name = target.strip_prefix('\\').unwrap_or(target);
        let looks_like_constant = name.len() > 1
            && name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'\\');
        if !looks_like_constant
            || self.tpl.params.iter().any(|t| t.as_str() == target)
            || self.tpl.defaults.is_some_and(|d| d.contains_key(target))
            || self.subs.is_some_and(|subs| subs.contains_key(target))
        {
            return None;
        }
        self.tpl.arg_type_resolver?(target).filter(|ty| !ty.is_mixed() && !ty.is_untyped())
    }

    /// The conditional's then branch when `takes_then` is `Some(true)`, its
    /// else branch when `Some(false)`, and the undecided answer when the
    /// condition could not be decided.
    fn branch(&self, cond: &ConditionalType, takes_then: Option<bool>) -> Option<PhpType> {
        match takes_then {
            Some(true) => self.resolve(&cond.then_type),
            Some(false) => self.resolve(&cond.else_type),
            None => self.undecided(cond),
        }
    }

    /// What the conditional answers when a resolver was consulted and could
    /// not pin the argument down: the call really may take either branch,
    /// so the answer is the conditional's [`UndecidedReading`] of them.
    fn undecided(&self, cond: &ConditionalType) -> Option<PhpType> {
        undecided_answer(cond, |branch| self.resolve(branch))
    }

    /// Decide an `is null` condition.
    ///
    /// The null (`then`) branch is taken when the parameter really holds
    /// null: no argument at all (so it falls back to a null default), an
    /// explicit `null`, or an argument whose resolved type is null. Any
    /// other type takes the else branch, and a type that may or may not be
    /// null (`?string`) leaves both branches open rather than committing to
    /// one the call may not take.
    ///
    /// `variadic_passed` is set for a variadic parameter, which has no
    /// single value to judge: it holds every trailing argument, so the only
    /// question the condition can be asking is whether any were passed. Its
    /// first argument's own type says nothing about that, and for the
    /// by-reference out-parameters this shape is used for (`sscanf($s,
    /// $fmt, $a, $b)`) that type is usually unresolvable anyway.
    fn null_condition(
        &self,
        cond: &ConditionalType,
        condition: &PhpType,
        param_idx: usize,
        arg_text: Option<&str>,
        variadic_passed: Option<bool>,
    ) -> Option<PhpType> {
        let resolver = self.tpl.arg_type_resolver;
        let judge = |arg_ty: &PhpType| type_condition_result(arg_ty, condition, self.class_loader);
        let mut undecided_ty = None;
        let is_null = match (variadic_passed, arg_text) {
            (Some(passed), _) => Some(!passed),
            (None, None) => Some(true),
            (None, Some(text)) if text.trim().is_empty() => Some(true),
            (None, Some(ELIDED_ARG)) => Some(false),
            (None, Some(text)) => condition_result_from_text(condition, text).or_else(|| {
                let arg_ty = self.arg_type(param_idx, text);
                let decided = arg_ty
                    .as_ref()
                    .and_then(|ty| self.judge_held_to_native(param_idx, ty, judge));
                if decided.is_none() {
                    undecided_ty = arg_ty;
                }
                decided.or_else(|| {
                    // With no resolver to consult, an argument that is
                    // not the literal `null` reads as non-null, which is
                    // what it usually is.
                    resolver.is_none().then_some(false)
                })
            }),
        };
        match (is_null, undecided_ty) {
            (None, Some(arg_ty)) => self.split_branches(cond, condition, param_idx, &arg_ty, judge),
            (is_null, _) => self.branch(cond, is_null.map(|is_null| is_null ^ cond.negated)),
        }
    }

    /// Decide a condition by the argument's syntactic form (a literal),
    /// else by `judge` on its resolved type when a resolver is available.
    fn judged_condition(
        &self,
        cond: &ConditionalType,
        condition: &PhpType,
        param_idx: usize,
        arg_text: Option<&str>,
        judge: impl Fn(&PhpType) -> Option<bool>,
    ) -> Option<PhpType> {
        let resolver = self.tpl.arg_type_resolver;
        let mut undecided_ty = None;
        let decided = arg_text.and_then(|arg| {
            condition_result_from_text(condition, arg).or_else(|| {
                let arg_ty = self.arg_type(param_idx, arg)?;
                let decided = self.judge_held_to_native(param_idx, &arg_ty, &judge);
                if decided.is_none() {
                    undecided_ty = Some(arg_ty);
                }
                decided
            })
        });
        match (decided, undecided_ty) {
            (Some(holds), _) => self.branch(cond, Some(holds ^ cond.negated)),
            (None, Some(arg_ty)) => self.split_branches(cond, condition, param_idx, &arg_ty, judge),
            // The condition is genuinely undecidable: the argument is an
            // expression whose type we could not pin down. When a resolver
            // was available (i.e. a real resolution context, not a bare
            // completion lookup), the true result is one of the two
            // branches, so return their union rather than committing to the
            // else branch — otherwise `Str::replace(…, $x->y())` would
            // resolve to `string[]` and falsely flag a `string` argument.
            (None, None) if arg_text.is_some() && resolver.is_some() => self.undecided(cond),
            (None, None) => self.resolve(&cond.else_type),
        }
    }

    /// Resolve a condition that `arg_ty` as a whole leaves open, by the
    /// members of `arg_ty` that each decide it.
    ///
    /// A union argument (`?User` against `$key is Model`) may hold members
    /// that settle the condition differently. Each branch is reached only by
    /// the members that can take it, so it is resolved with the argument
    /// narrowed to those, and a nested condition on the same parameter is
    /// judged against what is left rather than against the whole argument.
    fn split_branches(
        &self,
        cond: &ConditionalType,
        condition: &PhpType,
        param_idx: usize,
        arg_ty: &PhpType,
        judge: impl Fn(&PhpType) -> Option<bool>,
    ) -> Option<PhpType> {
        if cond.undecided == UndecidedReading::ElseBranch {
            return self.undecided(cond);
        }
        // A parameter declared as a bare template (`@param T $result`)
        // makes the template stand for the argument, so inside each branch
        // it stands for the part of its binding that reaches that branch:
        // `($result is false ? never : T)` handed `stdClass|false` answers
        // `stdClass`. With the call's bindings at hand, the template's whole
        // binding is split (another argument may have bound it as well),
        // otherwise the argument's part is all there is.
        let tested_template = self.params.get(param_idx).and_then(|param| {
            let hint = param.type_hint.as_ref()?;
            self.tpl
                .bindings
                .iter()
                .find(|(t, p)| *p == param.name && hint.is_named(t.as_str()))
                .map(|(t, _)| t.as_str())
        });
        let binding = tested_template.and_then(|t| self.subs?.get(t));
        let members: Vec<PhpType> = match arg_ty.kind() {
            TypeKind::Union(members) => members.to_vec(),
            TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
            // A template bound to a single type the condition leaves open
            // (`mixed` tested by `is array`) still reaches each branch only
            // with the part of it that branch admits.
            _ if binding.is_some() => vec![arg_ty.clone()],
            _ => return self.undecided(cond),
        };
        let verdicts: Vec<Option<bool>> = members
            .iter()
            .map(|m| judge(m).map(|holds| holds ^ cond.negated))
            .collect();
        if binding.is_none() && verdicts.iter().all(Option::is_none) {
            return self.undecided(cond);
        }
        let reaching = |takes_then: bool| -> Option<PhpType> {
            let reached: Vec<PhpType> = members
                .iter()
                .zip(&verdicts)
                .filter(|(_, verdict)| **verdict != Some(!takes_then))
                .map(|(member, _)| member.clone())
                .collect();
            match reached.len() {
                0 => None,
                1 => reached.into_iter().next(),
                _ => Some(PhpType::union(reached)),
            }
        };
        // A member of the binding the condition leaves open reaches the
        // then branch with the part of it the condition admits, and the
        // else branch with what is left.
        let template_part = |takes_then: bool, narrowed: &PhpType| -> Option<PhpType> {
            let Some(binding) = binding else {
                return Some(narrowed.clone());
            };
            let members: Vec<PhpType> = match binding.kind() {
                TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
                _ => binding.union_members().into_iter().cloned().collect(),
            };
            let admits = takes_then != cond.negated;
            let reached: Vec<PhpType> = members
                .into_iter()
                .filter_map(|m| match judge(&m) {
                    Some(holds) => (holds ^ cond.negated == takes_then).then_some(m),
                    None if admits => meet_condition(&m, condition, self.class_loader),
                    None => Some(exclude_condition(&m, condition, self.class_loader)),
                })
                .collect();
            (!reached.is_empty()).then(|| PhpType::union(reached).simplified())
        };
        let narrowed_branch = |takes_then: bool, branch: &PhpType| {
            let narrowed = reaching(takes_then)?;
            let Some(template) = tested_template else {
                return TextArgs {
                    narrowed: Some((param_idx, &narrowed)),
                    ..*self
                }
                .resolve(branch);
            };
            let part = template_part(takes_then, &narrowed)?;
            let subs = self.subs.map(|subs| {
                let mut subs = subs.clone();
                subs.insert(template.to_string(), part.clone());
                subs
            });
            let resolved = TextArgs {
                narrowed: Some((param_idx, &narrowed)),
                subs: subs.as_ref(),
                ..*self
            }
            .resolve(branch)?;
            let local = HashMap::from([(template.to_string(), part)]);
            Some(resolved.substitute(&local))
        };
        let reaches = |takes_then: bool| verdicts.iter().any(|v| *v != Some(!takes_then));
        match (reaches(true), reaches(false)) {
            (true, false) => narrowed_branch(true, &cond.then_type),
            (false, true) => narrowed_branch(false, &cond.else_type),
            _ => {
                let both = union_branch_types(
                    narrowed_branch(true, &cond.then_type),
                    narrowed_branch(false, &cond.else_type),
                );
                // A benevolent argument was never pinned to one shape
                // either, so a conditional that is lenient about an
                // undecided argument stays lenient about this one.
                if cond.undecided == UndecidedReading::BenevolentBothBranches
                    && arg_ty.is_benevolent()
                {
                    both.map(PhpType::benevolent)
                } else {
                    both
                }
            }
        }
    }

    /// Decide a condition that tests a template the call bound (`T is
    /// non-falsy-string`) or tests an argument against one (`$maybeint is
    /// T`), by what the call bound it to.
    ///
    /// Each alternative of the tested type is judged on its own, and one the
    /// condition leaves open reaches both branches: the then branch with the
    /// part of it the condition admits, the else branch with what is left.
    /// Inside each branch a tested template stands for the part that reached
    /// it, and a template the condition names stands for its binding.
    ///
    /// `None` when the condition is not over a bound template, leaving it to
    /// the paths that read the argument behind it.
    fn template_condition(&self, cond: &ConditionalType) -> Option<Option<PhpType>> {
        let subs = self.subs?;
        // `class-string<T>` asks which class `T` names, which the
        // class-string path reads off the argument.
        if matches!(cond.condition.kind(), TypeKind::ClassString(_)) {
            return None;
        }
        let is_bound = |name: &str| {
            subs.contains_key(name) && self.tpl.bindings.iter().any(|(t, _)| t == name)
        };
        let named: Vec<&str> = self
            .tpl
            .params
            .iter()
            .filter(|t| cond.condition.references_any_name(std::slice::from_ref(*t)))
            .map(|t| t.as_str())
            .collect();
        if !named.iter().all(|t| is_bound(t)) {
            return None;
        }
        let condition = cond.condition.substitute(subs);
        // Inside either branch a template the condition names stands for
        // what the call bound it to, the binding the condition was judged by.
        let named_subs: HashMap<String, PhpType> = named
            .iter()
            .filter_map(|t| Some((t.to_string(), subs.get(*t)?.clone())))
            .collect();
        let target = cond.param.as_str();
        let (subject, tested) = if let Some((operand, inner)) = type_operator_subject(target) {
            // `value-of<T> is string` asks about the values of what `T`
            // was bound to, not about that binding itself.
            if !is_bound(inner) {
                return None;
            }
            let binding = subs.get(inner)?;
            match type_category(binding) {
                Some("array") => {}
                // A value that is no array has no keys or values for the
                // condition to hold of.
                Some(_) => {
                    let taken = if cond.negated {
                        &cond.then_type
                    } else {
                        &cond.else_type
                    };
                    return Some(self.resolve(taken).map(|ty| ty.substitute(&named_subs)));
                }
                None => return Some(self.undecided(cond)),
            }
            let evaluated = operand.substitute(subs);
            if matches!(evaluated.kind(), TypeKind::KeyOf(_) | TypeKind::ValueOf(_)) {
                return Some(self.undecided(cond));
            }
            (evaluated, None)
        } else if !target.starts_with('$') {
            if !is_bound(target) {
                return None;
            }
            (subs.get(target)?.clone(), Some(target))
        } else {
            if named.is_empty() {
                return None;
            }
            let param_idx = self.params.iter().position(|p| p.name == target)?;
            let args = split_top_level_commas(self.text_args);
            let bound_text = crate::call_args::bind_text_args_to_params(self.params, &args);
            let slot = bound_text.get(param_idx).cloned().flatten();
            match self.spread_arg(param_idx, &args, slot.as_deref()) {
                Some(SpreadArg::Value(ty)) => (ty, None),
                Some(SpreadArg::Unknown) => return Some(self.undecided(cond)),
                Some(SpreadArg::Omitted) => return None,
                None => {
                    let arg = slot?;
                    // A literal argument is its own value, which its text
                    // says more exactly than its resolved type.
                    if let Some(holds) = condition_result_from_text(&condition, &arg) {
                        let taken = if holds ^ cond.negated {
                            &cond.then_type
                        } else {
                            &cond.else_type
                        };
                        return Some(self.resolve(taken).map(|ty| ty.substitute(&named_subs)));
                    }
                    (self.arg_type(param_idx, &arg)?, None)
                }
            }
        };
        let members: Vec<PhpType> = match subject.kind() {
            TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
            _ => subject.union_members().into_iter().cloned().collect(),
        };
        let mut then_parts = Vec::new();
        let mut else_parts = Vec::new();
        for member in members {
            match type_condition_result(&member, &condition, self.class_loader) {
                Some(holds) if holds ^ cond.negated => then_parts.push(member),
                Some(_) => else_parts.push(member),
                None => {
                    if cond.undecided == UndecidedReading::ElseBranch {
                        return Some(self.undecided(cond));
                    }
                    let admitted = meet_condition(&member, &condition, self.class_loader);
                    let rest = exclude_condition(&member, &condition, self.class_loader);
                    let (then_part, else_part) = if cond.negated {
                        (Some(rest), admitted)
                    } else {
                        (admitted, Some(rest))
                    };
                    then_parts.extend(then_part);
                    else_parts.extend(else_part);
                }
            }
        }

        let branch = |parts: Vec<PhpType>, ty: &PhpType| -> Option<PhpType> {
            let reached = PhpType::union(parts).simplified();
            let mut local = named_subs.clone();
            let resolved = match tested {
                Some(t) => {
                    local.insert(t.to_string(), reached.clone());
                    let mut inner = subs.clone();
                    inner.insert(t.to_string(), reached);
                    TextArgs {
                        subs: Some(&inner),
                        ..*self
                    }
                    .resolve(ty)
                }
                None => self.resolve(ty),
            }?;
            Some(resolved.substitute(&local))
        };
        Some(match (then_parts.is_empty(), else_parts.is_empty()) {
            (false, true) => branch(then_parts, &cond.then_type),
            (true, false) => branch(else_parts, &cond.else_type),
            (false, false) => union_branch_types(
                branch(then_parts, &cond.then_type),
                branch(else_parts, &cond.else_type),
            )
            .map(|both| {
                let members: Vec<PhpType> = both.union_members().into_iter().cloned().collect();
                absorb_held_alternatives(&members, self.class_loader)
            }),
            (true, true) => return None,
        })
    }

    /// Decide a condition whose subject is an offset of a template parameter
    /// (`T[0] is string`), or `None` when it cannot be decided.
    ///
    /// Only a template bound directly by one argument (`@param T $bar`) is
    /// read: that argument's type is what `T` stands for, and the offset is
    /// evaluated on it.  An array literal argument contributes its own
    /// shape, which is the one thing an offset can be read from.
    fn template_offset_condition(&self, subject: &str, condition: &PhpType) -> Option<bool> {
        let parsed = PhpType::try_parse(subject)?;
        let TypeKind::IndexAccess(base, index) = parsed.kind() else {
            return None;
        };
        let TypeKind::Named(tpl_name) = base.kind() else {
            return None;
        };
        let resolver = self.tpl.arg_type_resolver?;
        let param_name = self
            .tpl
            .bindings
            .iter()
            .find(|(template, _)| template == tpl_name)
            .map(|(_, param)| param)?;
        let param_idx = self.params.iter().position(|p| p.name == *param_name)?;
        let binds_directly = self.params[param_idx]
            .type_hint
            .as_ref()
            .is_some_and(|hint| hint.unwrap_nullable().is_named(tpl_name));
        if !binds_directly {
            return None;
        }
        let args = split_top_level_commas(self.text_args);
        let bound = crate::call_args::bind_text_args_to_params(self.params, &args);
        let slot = bound.get(param_idx)?.as_deref();
        let arg_ty = match self.spread_arg(param_idx, &args, slot) {
            Some(SpreadArg::Value(ty)) => ty,
            Some(SpreadArg::Unknown | SpreadArg::Omitted) => return None,
            None => {
                crate::type_engine::call_resolution::array_literal_shape_type_with(slot?, resolver)
                    .or_else(|| resolver(slot?))?
            }
        };
        let subject_ty = crate::php_type::evaluate_index_access(&arg_ty, index);
        if matches!(subject_ty.kind(), TypeKind::IndexAccess(..)) {
            return None;
        }
        type_condition_result(&subject_ty, condition, self.class_loader)
    }

    /// Decide a class-constant condition (e.g. `$mode is
    /// PDO::FETCH_ASSOC`): the then-branch is taken when the bound argument
    /// is the same class constant.
    fn class_constant_condition(
        &self,
        cond: &ConditionalType,
        (cond_class, cond_const): (&str, &str),
        arg_text: Option<&str>,
    ) -> Option<PhpType> {
        let matched = arg_text
            .and_then(|arg| arg.trim().rsplit_once("::"))
            .is_some_and(|(arg_class, arg_const)| {
                class_const_matches(
                    cond_class,
                    cond_const,
                    arg_class.trim(),
                    arg_const.trim(),
                    self.class_ctx.calling,
                )
            });
        self.branch(cond, Some(matched ^ cond.negated))
    }

    /// Decide a `class-string` condition (`$type is class-string<Bound>`)
    /// against the class or classes the argument names.
    ///
    /// `variadic_args` holds every argument a variadic parameter collects,
    /// and is `None` for any other parameter, which `arg_text` describes.
    fn class_string_condition(
        &self,
        cond: &ConditionalType,
        condition: &PhpType,
        param_idx: usize,
        variadic_args: Option<&[&str]>,
        arg_text: Option<&str>,
    ) -> Option<PhpType> {
        let Self {
            var_resolver,
            class_ctx,
            class_loader,
            tpl,
            ..
        } = *self;
        // Extract the bound type from `class-string<Bound>`, if any.
        // When a bound is present AND resolves to a real class (not
        // a template parameter like `T`), the conditional checks
        // whether the argument class is a subtype of the bound
        // (e.g. `$type is class-string<FormFlowTypeInterface>`).
        //
        // When the bound is a template parameter (e.g. `T` from
        // `@template T of object`), any `::class` literal satisfies
        // the condition and the template param is substituted with
        // the concrete class name — this is the existing behavior.
        //
        // We distinguish the two by checking whether the bound name
        // is one of the method/function's own `@template` parameter
        // names (`tpl.params`), not by resolving it as a class:
        // `class_loader` resolution below determines whether a
        // *concrete* bound exists in the project, but a bare
        // template name like `T` would never appear there anyway,
        // so membership in `tpl.params` is the only reliable signal
        // for which case we're in.
        let class_string_bound_name: Option<&str> = match condition.kind() {
            TypeKind::ClassString(Some(inner)) => match inner.kind() {
                TypeKind::Named(name) => Some(name.as_str()),
                _ => None,
            },
            _ => None,
        };

        let bound_is_template = class_string_bound_name
            .is_some_and(|name| tpl.params.iter().any(|tp| tp.as_str() == name));

        // For concrete bounds, try to resolve the bound class.
        // `None` = no bound or template param (permissive)
        // `Some(resolved)` = concrete class (strict subtype check)
        // `Some(sentinel)` = unresolvable concrete name (always
        //   fails the subtype check, forcing the else branch)
        let concrete_class_string_bound: Option<String> = if bound_is_template {
            None
        } else {
            class_string_bound_name.map(|name| {
                if let Some(cls) = class_loader(Fqn::new(name)) {
                    cls.fqn().to_string()
                } else {
                    // Concrete class that can't be resolved
                    // (cross-file name resolution failure).
                    // Use a sentinel that will never match,
                    // forcing the else branch.  This is the
                    // safe default: we can't verify the
                    // subtype relationship, so we fall back
                    // to the broader return type.
                    "!!unresolvable_bound!!".to_string()
                }
            })
        };

        // Helper: check whether a resolved class name satisfies the
        // concrete class-string bound.  Returns `true` when there is
        // no concrete bound (bare `class-string` or template param
        // bound — any class satisfies it) or the class is a subtype
        // of the bound.
        let satisfies_bound = |resolved_name: &str| -> bool {
            match concrete_class_string_bound {
                None => true,
                Some(ref bound) => {
                    crate::class_lookup::is_subtype_of_names(resolved_name, bound, class_loader)
                }
            }
        };

        // Helper: choose the correct branch based on whether the
        // bound is satisfied and the `negated` flag.
        let choose_branch =
            |bound_satisfied: bool| self.branch(cond, Some(bound_satisfied ^ cond.negated));

        // Helper: when the class-string bound is itself a template
        // parameter (not a concrete class to subtype-check), the
        // condition is definitionally satisfied and `then_type`
        // must have the template substituted with the resolved
        // class(es) rather than being discarded wholesale — this
        // preserves surrounding structure like `T&MockInterface`
        // instead of collapsing it to bare `T`. The substituted
        // branch can itself be a conditional (`(B is 0|1 ? C :
        // C|null)`), so it is resolved in turn. A bare `class-string`
        // binds nothing, so any class the argument names just takes the
        // then branch.
        // A template another argument binds (`@param T $default`) is
        // already pinned down, so the condition asks whether the class
        // named is that one rather than binding it afresh.
        let bound_elsewhere = class_string_bound_name
            .filter(|_| bound_is_template)
            .filter(|name| {
                tpl.bindings
                    .iter()
                    .any(|(t, p)| t.as_str() == *name && p.as_str() != cond.param.as_str())
            })
            .and_then(|name| self.subs?.get(name));
        let substitute_bound = |resolved_ty: PhpType| -> Option<PhpType> {
            if let Some(bound_to) = bound_elsewhere
                && !crate::class_lookup::is_subtype_of_typed(&resolved_ty, bound_to, class_loader)
            {
                return choose_branch(false);
            }
            match class_string_bound_name {
                Some(bound_name) if bound_is_template => {
                    let subs =
                        std::collections::HashMap::from([(bound_name.to_string(), resolved_ty)]);
                    self.resolve(&cond.then_type.substitute(&subs))
                }
                _ => choose_branch(true),
            }
        };

        // For variadic class-string parameters, collect class
        // names from ALL arguments at and after param_idx and
        // form a union type (e.g. `A|B` from `A::class, B::class`).
        if let Some(variadic_args) = variadic_args {
            let mut class_names: Vec<String> = Vec::new();
            for arg in variadic_args {
                let trimmed = arg.trim();
                if let Some(class_name) = extract_class_name_from_text(trimmed) {
                    let class_name = class_ctx.resolve_written(&class_name, class_loader);
                    if !class_names.contains(&class_name) {
                        class_names.push(class_name);
                    }
                } else if trimmed.starts_with('$')
                    && let Some(resolver) = var_resolver
                {
                    for name in resolver(trimmed) {
                        let name = resolved_class_fqn(&name, class_loader);
                        if !class_names.contains(&name) {
                            class_names.push(name);
                        }
                    }
                }
            }
            if !class_names.is_empty() {
                // When a bound exists, check all collected classes.
                // If any fails the bound check, fall through to the
                // else branch rather than returning a wrong type.
                let all_satisfy = class_names.iter().all(|n| satisfies_bound(n));
                if !all_satisfy {
                    return choose_branch(false);
                }

                return substitute_bound(named_or_union(class_names));
            }
            return self.resolve(&cond.else_type);
        }

        // Check if the argument text matches `X::class`.  An omitted
        // argument already reads back as its `Foo::class` default, so
        // `app()` resolves the same as `app(Foo::class)`.
        let resolved = arg_text
            .and_then(extract_class_name_from_text)
            .map(|class_name| class_ctx.resolve_written(&class_name, class_loader))
            .or_else(|| arg_text.and_then(|text| class_named_by_quoted_string(text, class_loader)));
        if let Some(resolved) = resolved {
            // When a bound exists, verify the class is a subtype
            // before taking the then-branch.  E.g. for
            // `($type is class-string<FormFlowTypeInterface> ? FormFlowInterface : FormInterface)`
            // with `ImageUploadFormType::class`: if `ImageUploadFormType`
            // does NOT implement `FormFlowTypeInterface`, return
            // `FormInterface` (else branch), not the class name.
            if concrete_class_string_bound.is_some() {
                return choose_branch(satisfies_bound(&resolved));
            }

            return substitute_bound(PhpType::named(atom(&resolved)));
        }
        // Any other argument (a variable, a property, a method's return, a
        // class constant) is judged by its resolved type: a
        // `class-string<Foo>` names `Foo` just as `Foo::class` does. The
        // type is read before the classes a variable names, since only the
        // type still says that a `class-string<T>` of the caller's own
        // template names `T` rather than the classes `T`'s bound allows.
        let arg_ty = arg_text.and_then(|arg| self.arg_type(param_idx, arg));
        if let Some((inner, has_other)) = arg_ty.as_ref().and_then(class_string_inner_classes) {
            let named = if concrete_class_string_bound.is_some() {
                let all_satisfy = inner.iter().all(|ty| match ty.kind() {
                    TypeKind::Named(name) => satisfies_bound(name.as_str()),
                    _ => false,
                });
                choose_branch(all_satisfy)
            } else {
                substitute_bound(PhpType::union(inner).simplified())
            };
            // A value that names no class at all (the `null` of a
            // `class-string<Foo>|null`) takes the other branch.
            return if has_other {
                union_branch_types(named, self.branch(cond, Some(cond.negated)))
            } else {
                named
            };
        }
        // A variable whose value names classes some other way (a string
        // literal spelling the name) is read for the classes it names.
        if let Some(arg) = arg_text
            && let trimmed = arg.trim()
            && trimmed.starts_with('$')
            && let Some(resolver) = var_resolver
        {
            let names = resolver(trimmed);
            if !names.is_empty() {
                let names: Vec<String> = names
                    .into_iter()
                    .map(|n| resolved_class_fqn(&n, class_loader))
                    .collect();

                // When a bound exists, check all resolved names.
                if concrete_class_string_bound.is_some() {
                    let all_satisfy = names.iter().all(|n| satisfies_bound(n));
                    return choose_branch(all_satisfy);
                }

                return substitute_bound(named_or_union(names));
            }
        }
        // A bare `class-string` names some class without saying which, so
        // what it instantiates is an `object`.
        if concrete_class_string_bound.is_none()
            && arg_ty.is_some_and(|ty| matches!(ty.kind(), TypeKind::ClassString(None)))
        {
            return substitute_bound(PhpType::named(atom("object")));
        }
        // Argument isn't a ::class literal or resolvable variable → try else branch
        self.resolve(&cond.else_type)
    }
}

/// The source text of a parameter's declared default value.
///
/// An omitted argument takes this value at runtime, so a conditional keyed on
/// that parameter is decided against the default rather than being treated as
/// undecidable.
fn param_default_text(param: Option<&ParameterInfo>) -> Option<&str> {
    param?.default_value.as_deref()
}

/// `condition` with each constant it names (`$flag is
/// PREG_SPLIT_NO_EMPTY`, `T is self::TYPE_STRING`) replaced by the
/// constant's value, which is what an argument is compared against. `None`
/// when it names none.
///
/// A name that loads as a class is a class, and a name the resolver cannot
/// read as a literal value is left as written. `self`, `static` and
/// `parent` in a class constant name `declaring`, the class whose docblock
/// the condition was written in.
fn condition_constants_as_values(
    condition: &PhpType,
    declaring: Option<&str>,
    class_loader: &ResolvedClassLoader<'_>,
    tpl: &TemplateContext<'_>,
) -> Option<PhpType> {
    let resolve = tpl.arg_type_resolver?;
    let is_value = |ty: &PhpType| {
        ty.as_literal().is_some()
            || ty.is_true()
            || ty.is_false()
            || ty.is_null()
            || ty.as_enum_case().is_some()
    };
    let members = condition.union_members();
    let mut changed = false;
    let values: Vec<PhpType> = members
        .iter()
        .map(|&member| {
            let value = if let Some((class, constant)) = class_const_condition_parts(member) {
                // The class was written in the callee's docblock, so it is
                // read fully qualified rather than against the call site's
                // namespace. A name that does not resolve that way keeps
                // the constant as written, for the textual comparison.
                let class =
                    resolve_self_keyword(class, declaring).map_or(Cow::Borrowed(class), Cow::Owned);
                let class = class.trim_start_matches('\\');
                resolve(&format!("\\{class}::{constant}")).filter(is_value)
            } else {
                match member.kind() {
                    TypeKind::Named(name)
                        if !member.is_keyword()
                            && !tpl.params.contains(name)
                            && class_loader(Fqn::new(name)).is_none() =>
                    {
                        global_constant_value(name, tpl).filter(is_value)
                    }
                    _ => None,
                }
            };
            changed |= value.is_some();
            value.unwrap_or_else(|| member.clone())
        })
        .collect();
    if !changed {
        return None;
    }
    Some(match <[PhpType; 1]>::try_from(values) {
        Ok([single]) => single,
        Err(values) => PhpType::union(values),
    })
}

/// The type of the global constant `name`, a resolved name read out of a
/// condition, stands for.
///
/// The docblock reader qualifies a bare name as a class of the namespace it
/// was written in, but PHP reads an undeclared constant there as the global
/// one, so the last segment is read as written in the rest of the name.
fn global_constant_value(name: &str, tpl: &TemplateContext<'_>) -> Option<PhpType> {
    let absolute = name.trim_start_matches('\\');
    match (absolute.rsplit_once('\\'), tpl.default_type_resolver) {
        (Some((namespace, short)), Some(resolve)) => resolve(short, Some(namespace)),
        _ => tpl.arg_type_resolver?(&format!("\\{absolute}")),
    }
}

/// A single resolved class name, or a union of them when more than one
/// branch contributed a name.
///
/// `names` must be non-empty; a lone entry is returned bare rather than
/// wrapped in a one-member union.
fn named_or_union(names: Vec<String>) -> PhpType {
    let mut names = names.into_iter();
    let first = PhpType::named(atom(&names.next().expect("names is non-empty")));
    let rest: Vec<PhpType> = names.map(|n| PhpType::named(atom(n.as_ref()))).collect();
    if rest.is_empty() {
        first
    } else {
        let mut members = vec![first];
        members.extend(rest);
        PhpType::union(members)
    }
}

/// The classes a resolved argument type names as `class-string<X>`, and
/// whether it also holds a value that cannot be a string (the `null` of
/// `class-string<X>|null`). `None` unless every other member is such a
/// class-string.
///
/// Stricter than the template-binding unwrap: a bare `class-string` names
/// no class to decide a bound against, and an object or plain `string`
/// argument is not a class-string at all.
fn class_string_inner_classes(ty: &PhpType) -> Option<(Vec<PhpType>, bool)> {
    let mut inner: Vec<PhpType> = Vec::new();
    let mut has_other = false;
    let mut push = |member: &PhpType| match member.kind() {
        TypeKind::ClassString(Some(class)) => {
            if !inner.contains(class) {
                inner.push(class.clone());
            }
            Some(())
        }
        // A value that cannot be a string names no class.
        _ if matches!(
            type_category(member),
            Some("null" | "int" | "float" | "bool" | "array")
        ) =>
        {
            has_other = true;
            Some(())
        }
        _ => None,
    };
    match ty.kind() {
        TypeKind::Union(members) => {
            for member in members {
                push(member)?;
            }
        }
        TypeKind::Nullable(member) => {
            push(member)?;
            push(&PhpType::null())?;
        }
        _ => push(ty)?,
    }
    (!inner.is_empty()).then_some((inner, has_other))
}

/// Rewrite a leading `self::`/`static::`/`parent::` in a parameter default's
/// source text to `declaring_class_name`.
///
/// A default like `self::EXCEPTION_ON_INVALID_REFERENCE` is written inside
/// the method that declares the parameter, so `self` names that class, not
/// whichever class the omitted argument is read back against downstream.
///
/// The class is written fully qualified: the text is read back as source at
/// the call site, where an unprefixed `Vendor\Container` would be qualified
/// against the caller's namespace.
fn resolve_default_self_keyword<'a>(
    text: &'a str,
    declaring_class_name: Option<&str>,
) -> Cow<'a, str> {
    let Some((class_part, rest)) = text.trim().split_once("::") else {
        return Cow::Borrowed(text);
    };
    match resolve_self_keyword(class_part.trim(), declaring_class_name) {
        Some(resolved) => Cow::Owned(format!("\\{}::{rest}", resolved.trim_start_matches('\\'))),
        None => Cow::Borrowed(text),
    }
}

/// Extract a class name from textual `X::class` syntax.
///
/// Matches strings like `"SessionManager::class"`, `"\\App\\Foo::class"`,
/// returning the class name portion (`"SessionManager"`, `"\\App\\Foo"`).
fn extract_class_name_from_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let name = trimmed.strip_suffix("::class")?;
    if name.is_empty() {
        return None;
    }
    // Validate that it looks like a class name (identifiers and backslashes).
    if name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '\\')
    {
        Some(name.to_string())
    } else {
        None
    }
}

/// If `condition` is a class-constant reference such as `PDO::FETCH_ASSOC`,
/// return its `(class, constant)` parts.
///
/// PHPStan conditional return types use class constants as the compared
/// type, e.g. `@return ($mode is PDO::FETCH_ASSOC ? ... : ...)`. The type
/// parser represents such a member reference as a `Raw`/`Named` variant
/// whose payload contains `::`. Wildcard members (`Foo::*`, used by
/// `int-mask-of<Foo::*>`) and the `::class` pseudo-constant are not real
/// class constants and return `None`.
pub(super) fn class_const_condition_parts(condition: &PhpType) -> Option<(&str, &str)> {
    let raw = match condition.kind() {
        TypeKind::Raw(s) => s,
        TypeKind::Named(s) => s.as_str(),
        _ => return None,
    };
    let (class, member) = raw.rsplit_once("::")?;
    if class.is_empty() || member.is_empty() || member.contains('*') || member == "class" {
        return None;
    }
    Some((class, member))
}

/// Whether an argument referring to the class constant `(arg_class,
/// arg_const)` matches the condition's `(cond_class, cond_const)`.
///
/// Constant names must match exactly; class names are compared on their
/// short (namespace-stripped) form, case-insensitively, which mirrors
/// PHP's case-insensitive class-name resolution. `self`/`static`/`parent`
/// in the argument are resolved against `calling_class_name` first.
fn class_const_matches(
    cond_class: &str,
    cond_const: &str,
    arg_class: &str,
    arg_const: &str,
    calling_class_name: Option<&str>,
) -> bool {
    if arg_const != cond_const {
        return false;
    }
    let arg_class = resolve_self_keyword(arg_class, calling_class_name)
        .unwrap_or_else(|| arg_class.to_string());
    let cond_short = crate::util::short_name(cond_class.trim_start_matches('\\'));
    let arg_short = crate::util::short_name(arg_class.trim_start_matches('\\'));
    arg_short.eq_ignore_ascii_case(cond_short)
}

/// The class a plain string argument names, when it names one at all.
///
/// PHP accepts a string wherever a `class-string` is expected, so
/// `$container->make('App\Services\Clock')` is as much a class-string call as
/// `make(Clock::class)` is; in a Laravel project the loader also answers for
/// the container keys service providers bind (`make('sentry')`).  The class
/// has to actually resolve: an ordinary string argument must keep falling
/// through to the conditional's else branch rather than being read as the name
/// of a class that does not exist.
///
/// A string names a class by its FQN at runtime, whatever namespace the call
/// is written in, so it is looked up as a resolved name.
fn class_named_by_string(name: &str, class_loader: &ResolvedClassLoader<'_>) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    class_loader(Fqn::new(name)).map(|cls| cls.fqn().to_string())
}

/// [`class_named_by_string`] for the text-argument path, where the argument is
/// still the quoted source text.
fn class_named_by_quoted_string(
    arg_text: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<String> {
    let name = crate::util::unescape_php_string_literal(arg_text.trim())?;
    class_named_by_string(&name, class_loader)
}

/// The FQN of the class a resolved `name` names, or `name` itself when no
/// class loads.
fn resolved_class_fqn(name: &str, class_loader: &ResolvedClassLoader<'_>) -> String {
    class_loader(Fqn::new(name))
        .map(|cls| cls.fqn().to_string())
        .unwrap_or_else(|| name.to_string())
}

/// A conditional subject that is `key-of<T>` or `value-of<T>`, as the
/// operator type and the name of the template it is applied to.
fn type_operator_subject(target: &str) -> Option<(PhpType, &str)> {
    let lower = target.get(..9).map(str::to_ascii_lowercase)?;
    if !lower.starts_with("key-of<") && !lower.starts_with("value-of<") {
        return None;
    }
    let inner = target[target.find('<')? + 1..].strip_suffix('>')?.trim();
    let operand = PhpType::parse(target);
    matches!(operand.kind(), TypeKind::KeyOf(_) | TypeKind::ValueOf(_)).then_some((operand, inner))
}

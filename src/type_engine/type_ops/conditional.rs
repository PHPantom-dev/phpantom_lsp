//! PHPStan conditional return type resolution.
//!
//! This module contains the free functions that resolve PHPStan conditional
//! return type annotations to concrete type strings.  These annotations
//! allow a function's return type to depend on the type or value of a
//! parameter at the call site.
//!
//! Two resolution paths are supported:
//!
//! - **Text-based** ([`text_args`],
//!   [`resolve_conditional_with_text_args_and_defaults`]): the main path,
//!   taking the raw argument text between the call's parentheses. Callers
//!   that hold a parsed `ArgumentList` extract each argument's source text
//!   from it, so an assignment (`$var = func(…)`) and an inline call
//!   (`func(A::class)->method()`) decide their conditions identically.
//! - **No-args** ([`without_args`], [`resolve_conditional_without_args`]):
//!   used when no arguments were provided (or none were preserved); walks
//!   the conditional tree deciding each condition against the parameter's
//!   declared default.
//!
//! This module holds what both share: the call's template and class
//! context, and deciding whether a resolved type satisfies a condition.
//!
//! Both decide an omitted argument by that declared default, since that is
//! the value the parameter takes at runtime.

use std::borrow::Cow;
use std::collections::HashMap;

use mago_syntax::cst::*;

use crate::atom::atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::{PhpType, TypeKind, entries_with_keys};
use crate::types::ParameterInfo;

mod arg_form;
pub(in crate::type_engine) mod refinements;
mod text_args;
mod without_args;

use arg_form::{
    combine_union_results, condition_category, literal_condition_result, type_category,
};

pub use text_args::resolve_conditional_with_text_args_and_defaults;
pub use without_args::{
    ThisContext, resolve_conditional_from_values, resolve_conditional_without_args_and_defaults,
};
pub(crate) use without_args::{receiver_type_for_condition, resolve_conditional_without_args};

/// Groups template-related context for conditional return type resolution.
///
/// This bundles the class-level template defaults and the method/function-level
/// template parameter names into a single value, keeping function signatures
/// under clippy's 7-argument limit.
pub struct TemplateContext<'a> {
    /// Class-level template parameter defaults (e.g. from `@template TAsync = false`).
    pub defaults: Option<&'a HashMap<String, PhpType>>,
    /// Method/function-level `@template` parameter names.
    /// Used to distinguish template parameters (e.g. `T`) from concrete class
    /// names (e.g. `FormFlowTypeInterface`) in `class-string<Bound>` conditions.
    pub params: &'a [crate::atom::Atom],
    /// Method/function-level `@template` parameter bindings, as
    /// `(template name, parameter name)` pairs from `@param B $invalidBehavior`.
    ///
    /// A condition keyed on a template parameter (`B is 0|1`) is really keyed
    /// on the argument that binds it, so this is what routes the condition to
    /// the parameter it decides against.
    pub bindings: &'a [(crate::atom::Atom, crate::atom::Atom)],
    /// Optional resolver mapping an argument's source text to its resolved
    /// [`PhpType`].
    ///
    /// Used to evaluate `is <Type>` conditions (e.g. `$subject is string`)
    /// when the argument is not a syntactic literal but an expression whose
    /// type can still be resolved (a method-call chain like `$obj->toHtml()`,
    /// a property access, a variable, etc.). Without it, such arguments fall
    /// through to the else branch even when their real type would satisfy the
    /// condition.
    pub arg_type_resolver: ArgTypeResolver<'a>,
    /// Resolves the source text of an omitted argument's default, which
    /// was written in the callee's declaration rather than at the call
    /// site, given the namespace it was written in
    /// ([`ConditionalClassContext::namespace`]).  `None` leaves a default
    /// that is not a literal undecided.
    pub default_type_resolver: DefaultTypeResolver<'a>,
    /// The receiver's own resolved type, with its class-level `@template`
    /// parameters already substituted (e.g. `Builder<true, false>`).
    ///
    /// Feeds a condition keyed on `$this` (`@return ($this is self<true,
    /// true> ? void : never)` after a `@phpstan-self-out`): the receiver
    /// is not an argument, so it has no place in `params`/`text_args`,
    /// and this is where the condition's subject comes from instead.
    /// `None` leaves such a condition undecided.
    pub this_type: Option<&'a PhpType>,
    /// What the call's arguments bound its `@template` parameters to, each
    /// already held to its `of` bound.
    ///
    /// A condition naming a template (`$maybeint is T`, `T is
    /// non-falsy-string`) is judged against this rather than against the
    /// template's name, and the branch it picks narrows the template to the
    /// part of its binding that reaches it. `None` leaves such a condition
    /// to be decided by the argument behind the template alone.
    pub subs: Option<&'a HashMap<String, PhpType>>,
}

/// Callback that resolves an argument's source text (e.g. `"$obj->toHtml()"`)
/// to its [`PhpType`], or `None` when the type cannot be determined.
pub type ArgTypeResolver<'a> = Option<&'a dyn Fn(&str) -> Option<PhpType>>;

/// Callback that resolves source text written in another file's namespace
/// (the first argument's), such as a parameter default, to its
/// [`PhpType`].  The parser already spelled the classes and the constants
/// with one meaning in it fully qualified, so only an unqualified constant
/// depends on the namespace: that namespace's constant when one is
/// declared, the global one otherwise.
pub type DefaultTypeResolver<'a> = Option<&'a dyn Fn(&str, Option<&str>) -> Option<PhpType>>;

impl<'a> TemplateContext<'a> {
    pub fn with_params(params: &'a [crate::atom::Atom]) -> Self {
        Self {
            defaults: None,
            params,
            bindings: &[],
            arg_type_resolver: None,
            default_type_resolver: None,
            this_type: None,
            subs: None,
        }
    }
}

/// Callback that resolves a variable name (e.g. `"$requestType"`) to the
/// class names it holds as class-string values (e.g. from match expression
/// arms like `match (...) { 'a' => A::class, 'b' => B::class }`).
///
/// Returns an empty `Vec` when the variable cannot be resolved or does not
/// hold class-string values.
pub(crate) type VarClassStringResolver<'a> = Option<&'a dyn Fn(&str) -> Vec<String>>;

/// The two distinct classes involved in resolving `self`/`static`/`parent`
/// during conditional return type resolution.
///
/// `calling` is the class enclosing the call expression: what `self::class`
/// means when it appears in a call-site argument. `declaring` is the class
/// that declares the method being called: what `self` means in that
/// method's own source, including a parameter's default value (`=
/// self::SOME_CONST`) which is written there, not at the call site. These
/// differ whenever the call sits outside the declaring class, so a single
/// class name cannot serve both roles.  `declaring` is the class's FQN.
///
/// `written_class` resolves a class a call-site argument names as written
/// (`Foo::class`) by the call site's imports and namespace.  Every other
/// name the conditional reads (its own types, a class-string a variable
/// holds) is already resolved, and the class loader it is handed looks
/// names up as such.  Without it, a written name goes through that loader
/// too.
///
/// `namespace` is the one the callee's parameter defaults were written in,
/// which an omitted argument's default is read in (see
/// [`TemplateContext::default_type_resolver`]).
#[derive(Clone, Copy, Default)]
pub struct ConditionalClassContext<'a> {
    pub calling: Option<&'a str>,
    pub declaring: Option<&'a str>,
    pub written_class: Option<&'a dyn Fn(&str) -> String>,
    pub namespace: Option<&'a str>,
}

impl ConditionalClassContext<'_> {
    /// The FQN of a class a call-site argument names as written, with
    /// `self`/`static`/`parent` meaning the calling class.
    fn resolve_written(&self, name: &str, class_loader: &ResolvedClassLoader<'_>) -> String {
        if let Some(calling) = resolve_self_keyword(name, self.calling) {
            return crate::names::resolve_name_via_loader(&calling, class_loader);
        }
        match self.written_class {
            Some(resolve) => resolve(name),
            None => crate::names::resolve_name_via_loader(name, class_loader),
        }
    }
}

/// Whether a `($this is C ? …)` conditional takes its then branch for the
/// receiver type `this_ty`, `self` in the condition naming `declaring`.
/// `None` when the receiver type cannot decide it.
fn this_condition_holds(
    this_ty: &PhpType,
    condition: &PhpType,
    negated: bool,
    declaring: Option<&str>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<bool> {
    if let Some(satisfied) = enum_case_condition_holds(this_ty, condition, declaring) {
        return Some(satisfied ^ negated);
    }
    let condition = match declaring {
        Some(declaring) => Cow::Owned(condition.replace_bare_self(declaring)),
        None => Cow::Borrowed(condition),
    };
    let satisfied = if condition.is_null() {
        this_ty.is_null()
    } else {
        type_condition_result(this_ty, &condition, class_loader)?
    };
    Some(satisfied ^ negated)
}

/// Whether a receiver narrowed to enum cases is the case a `($this is
/// self::A ? …)` condition names, `self` and `static` naming `declaring`.
///
/// `None` when the condition names no case of the receiver's enum, or when
/// the receiver may still be a case the condition does not settle (a member
/// that is the whole enum).
fn enum_case_condition_holds(
    this_ty: &PhpType,
    condition: &PhpType,
    declaring: Option<&str>,
) -> Option<bool> {
    let text = match condition.kind() {
        TypeKind::Raw(text) => text.as_ref(),
        TypeKind::Named(name) => name.as_str(),
        _ => return None,
    };
    let (class, case) = text.rsplit_once("::")?;
    let class = class.strip_prefix('\\').unwrap_or(class);
    let class = if class.eq_ignore_ascii_case("self") || class.eq_ignore_ascii_case("static") {
        declaring?
    } else {
        class
    };
    let mut held = None;
    for member in this_ty.union_members() {
        let (enum_name, member_case) = member.as_enum_case()?;
        if !enum_name.eq_ignore_ascii_case(class) {
            return None;
        }
        let is_case = member_case == case;
        if held.is_some_and(|h| h != is_case) {
            return None;
        }
        held = Some(is_case);
    }
    held
}

/// Whether a value of `arg_ty` satisfies `condition`, for callers outside
/// this module that need to walk a conditional's branches themselves.
pub(crate) fn condition_holds_for_type(
    arg_ty: &PhpType,
    condition: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<bool> {
    type_condition_result(arg_ty, condition, class_loader)
}

/// Decide whether an argument of resolved type `arg_ty` satisfies a type
/// `condition`.
///
/// Returns `Some(true)` when the resolved type clearly satisfies the
/// condition, `Some(false)` when it clearly cannot (a mutually-exclusive
/// category, e.g. a `Closure` argument against `array|string`), and `None`
/// when it cannot be proven either way (`mixed`, an unresolved type, or a
/// mixed union). The caller uses `None` to fall back to a union of both
/// branches rather than committing to the wrong one.
fn type_condition_result(
    arg_ty: &PhpType,
    condition: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<bool> {
    if arg_ty.is_mixed() || arg_ty.is_untyped() {
        return None;
    }
    // `array-key` is `int|string`, and is judged as that union on either
    // side: no category of its own names it.
    let is_array_key =
        |t: &PhpType| matches!(t.kind(), TypeKind::Named(n) if n.eq_ignore_ascii_case("array-key"));
    if is_array_key(arg_ty) || is_array_key(condition) {
        let array_key = PhpType::union(vec![PhpType::int(), PhpType::string()]);
        let pick = |t: &PhpType| {
            if is_array_key(t) {
                array_key.clone()
            } else {
                t.clone()
            }
        };
        return type_condition_result(&pick(arg_ty), &pick(condition), class_loader);
    }
    // An `iterable` is an array or a `Traversable`, which only a condition
    // that is itself `iterable` holds for both.
    if let Some(as_union) = iterable_as_union(arg_ty)
        && iterable_as_union(condition).is_none()
    {
        return type_condition_result(&as_union, condition, class_loader);
    }
    // A truthy value may be of any type, so only a condition every truthy
    // value meets (or none does) is settled by it.
    if arg_ty.is_named("non-empty-mixed") {
        return match condition.truthiness() {
            Some(false) => Some(false),
            _ if condition.is_mixed() || condition.is_named("non-empty-mixed") => Some(true),
            _ => None,
        };
    }
    if let (TypeKind::Callable(arg), TypeKind::Callable(cond)) = (arg_ty.kind(), condition.kind()) {
        return callable_condition_result(arg, cond, class_loader);
    }
    // A condition naming a literal value (`$invalidBehavior is 0|1`) compares
    // values, not types, so it is settled by the argument's own value.
    if matches!(condition.kind(), TypeKind::Literal(_)) {
        return literal_condition_result(condition, arg_ty);
    }
    // `is true` / `is false` name one boolean value, so only an argument
    // narrowed to a value of its own settles them: a plain `bool` really may
    // be either. A value outside `bool` altogether is neither.
    if condition.is_true() || condition.is_false() {
        if arg_ty.is_true() || arg_ty.is_false() {
            return Some(condition.is_true() == arg_ty.is_true());
        }
        // A union or nullable argument is judged member by member below.
        if !matches!(arg_ty.kind(), TypeKind::Union(_) | TypeKind::Nullable(_)) {
            return match type_category(arg_ty) {
                Some("bool") | None => None,
                Some(_) => Some(false),
            };
        }
    }
    // Argument union: satisfied only when every member matches, refuted only
    // when every member is refuted, otherwise indeterminate. It is split
    // before the condition, as a nullable one is, so `''|null` is judged
    // against all of `null|''` rather than failing `null` and `''` each as a
    // whole.
    if let TypeKind::Union(members) = arg_ty.kind() {
        let results: Vec<Option<bool>> = members
            .iter()
            .map(|m| type_condition_result(m, condition, class_loader))
            .collect();
        return if results.iter().all(|r| *r == Some(true)) {
            Some(true)
        } else if results.iter().all(|r| *r == Some(false)) {
            Some(false)
        } else {
            None
        };
    }
    // A nullable argument is the union of its inner type and `null`, and has
    // to be judged as one: read whole, `?string` would answer an `is null`
    // condition as a plain string and commit to a branch the call may not
    // take.
    if let TypeKind::Nullable(inner) = arg_ty.kind() {
        let inner_result = type_condition_result(inner, condition, class_loader);
        let null_result = type_condition_result(&PhpType::null(), condition, class_loader);
        return match (inner_result, null_result) {
            (Some(inner), Some(null)) if inner == null => Some(inner),
            _ => None,
        };
    }
    // Condition union (`array|string`): satisfied when any member matches,
    // refuted only when every member is refuted.
    if let TypeKind::Union(members) = condition.kind() {
        return combine_union_results(
            members
                .iter()
                .map(|member| type_condition_result(arg_ty, member, class_loader)),
        );
    }
    // An enum case is one value of its enum: another case of the same enum
    // refutes it, as does anything that is no instance of the enum.
    if let Some((cond_enum, cond_case)) = condition.as_enum_case() {
        let same_enum = |name: &str| {
            name.trim_start_matches('\\')
                .eq_ignore_ascii_case(cond_enum.trim_start_matches('\\'))
        };
        if let Some((arg_enum, arg_case)) = arg_ty.as_enum_case() {
            return Some(same_enum(arg_enum) && arg_case == cond_case);
        }
        if arg_ty.base_name().is_some_and(same_enum) {
            return None;
        }
    }
    if condition.shape_parts().is_some() && type_category(arg_ty) == Some("array") {
        return shape_condition_result(arg_ty, condition, class_loader);
    }
    if let Some(keyword) = refinements::cross_category_keyword(condition) {
        return refinements::keyword_condition_result(arg_ty, keyword);
    }
    match (type_category(arg_ty), condition_category(condition)) {
        // `is non-empty-array` asks about the entries, which every array
        // type shares the category of: only a type that promises an entry
        // holds it, and only `array{}` refutes it.
        (Some("array"), Some("array")) if condition.is_provably_non_empty() => {
            if arg_ty.is_provably_non_empty() {
                Some(true)
            } else if arg_ty.is_empty_array_shape() {
                Some(false)
            } else {
                None
            }
        }
        (Some("array"), Some("array")) => {
            refinements::array_condition_result(arg_ty, condition, class_loader)
                .unwrap_or(Some(true))
        }
        (Some("int"), Some("int")) => refinements::int_condition_result(arg_ty, condition),
        (Some("string"), Some("string")) => refinements::string_condition_result(arg_ty, condition),
        (Some(arg_cat), Some(cond_cat)) => Some(arg_cat == cond_cat),
        // A condition that names no scalar category names a class, which the
        // class hierarchy decides (`$id is Arrayable`).
        (Some(arg_cat), None) => class_condition_result(arg_ty, arg_cat, condition, class_loader),
        _ => None,
    }
}

/// `iterable<K, V>` spelled as the `array<K, V>|Traversable<K, V>` it
/// stands for. `None` for any other type.
fn iterable_as_union(ty: &PhpType) -> Option<PhpType> {
    let is_iterable = |name: &str| name.eq_ignore_ascii_case("iterable");
    let (array, traversable) = match ty.kind() {
        TypeKind::Named(name) if is_iterable(name) => {
            (PhpType::array(), PhpType::named(atom("Traversable")))
        }
        TypeKind::Generic(generic) if is_iterable(&generic.name) => (
            PhpType::generic("array", generic.args.to_vec()),
            PhpType::generic("Traversable", generic.args.to_vec()),
        ),
        _ => return None,
    };
    Some(PhpType::union(vec![array, traversable]))
}

/// Decide an `is array{…}` condition against an array argument, entry by
/// entry.
///
/// A key the condition requires that a sealed argument lacks, or holds with
/// a value outside the condition's, refutes it, and so does a key a sealed
/// condition does not allow. A key the argument may or may not hold (an
/// optional entry, or one its unsealed tail might supply) leaves the check
/// open, as does an array whose keys are not known one by one.
fn shape_condition_result(
    arg_ty: &PhpType,
    condition: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<bool> {
    let cond = condition.shape_parts()?;
    if cond.entries.is_empty() && cond.tail.is_none() && arg_ty.is_provably_non_empty() {
        return Some(false);
    }
    let tail_admits_anything = |tail: Option<(&PhpType, &PhpType)>| {
        tail.is_some_and(|(key, value)| key.is_array_key() && value.is_mixed())
    };
    let Some(arg) = arg_ty.shape_parts() else {
        // Only a condition that names nothing holds for any array at all.
        return (cond.entries.is_empty() && !cond.is_list && tail_admits_anything(cond.tail))
            .then_some(true);
    };
    let cond_entries: Vec<_> = entries_with_keys(cond.entries).collect();
    let arg_entries: Vec<_> = entries_with_keys(arg.entries).collect();
    let mut all_hold = true;
    let mut refuted = false;
    let mut note = |result: Option<bool>| match result {
        Some(true) => {}
        Some(false) => refuted = true,
        None => all_hold = false,
    };

    // A sealed `array{}` has no keys to break a list with.
    let arg_is_list = arg.is_list || (arg.entries.is_empty() && arg.tail.is_none());
    if cond.is_list && !arg_is_list {
        note(None);
    }
    for (key, entry) in &cond_entries {
        let Some((_, arg_entry)) = arg_entries.iter().find(|(arg_key, _)| arg_key == key) else {
            // A sealed argument lacks the key outright; an unsealed one may
            // still hold it among the entries its tail allows.
            note(if arg.tail.is_some() {
                None
            } else {
                Some(entry.optional)
            });
            continue;
        };
        let value = if entry.value_type.is_mixed() {
            Some(true)
        } else {
            type_condition_result(&arg_entry.value_type, &entry.value_type, class_loader)
        };
        note(match (value, arg_entry.optional, entry.optional) {
            // Absent, the key satisfies an optional entry of the condition
            // and fails a required one, whatever the value would have been.
            (Some(false), true, true) | (Some(true), true, false) => None,
            (value, _, _) => value,
        });
    }
    for (key, arg_entry) in &arg_entries {
        if cond_entries.iter().any(|(cond_key, _)| cond_key == key) {
            continue;
        }
        let allowed = match cond.tail {
            None => Some(false),
            Some(tail) if tail_admits_anything(Some(tail)) => Some(true),
            Some((tail_key, tail_value)) => {
                let key_ok = if tail_key.is_array_key() {
                    Some(true)
                } else {
                    type_condition_result(
                        &crate::php_type::shape_key_type(key),
                        tail_key,
                        class_loader,
                    )
                };
                let value_ok = if tail_value.is_mixed() {
                    Some(true)
                } else {
                    type_condition_result(&arg_entry.value_type, tail_value, class_loader)
                };
                match (key_ok, value_ok) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                }
            }
        };
        // An entry the argument may leave out is no proof against the
        // condition.
        note(match allowed {
            Some(false) if arg_entry.optional => None,
            allowed => allowed,
        });
    }
    if arg.tail.is_some() && !tail_admits_anything(cond.tail) {
        note(None);
    }

    if refuted {
        Some(false)
    } else {
        all_hold.then_some(true)
    }
}

/// `conditional` with the call's own template bindings substituted into
/// every condition that is a callable signature (`$callback is Closure():
/// T`), so the argument's signature is compared against what `T` was bound
/// to.  Subjects, branches, and every other condition are left as written:
/// a `class-string<T>` condition relies on `T` still naming the template.
pub(crate) fn bind_callable_condition_templates(
    conditional: &PhpType,
    subs: &HashMap<String, PhpType>,
) -> Option<PhpType> {
    let TypeKind::Conditional(c) = conditional.kind() else {
        return None;
    };
    let condition = matches!(c.condition.kind(), TypeKind::Callable(_))
        .then(|| c.condition.substitute(subs))
        .filter(|bound| *bound != c.condition);
    let then_type = bind_callable_condition_templates(&c.then_type, subs);
    let else_type = bind_callable_condition_templates(&c.else_type, subs);
    if condition.is_none() && then_type.is_none() && else_type.is_none() {
        return None;
    }
    Some(PhpType::conditional_type(
        crate::php_type::ConditionalType {
            param: c.param,
            negated: c.negated,
            condition: condition.unwrap_or_else(|| c.condition.clone()),
            then_type: then_type.unwrap_or_else(|| c.then_type.clone()),
            else_type: else_type.unwrap_or_else(|| c.else_type.clone()),
            undecided: c.undecided,
        },
    ))
}

/// Decide an `is Closure(…): R` condition against a callable argument's own
/// signature (`fn (): Item => …` against `Closure(): Item`).
///
/// Holds when the argument accepts every parameter the condition passes
/// and returns a subtype of what it promises. An argument that needs more
/// parameters than the condition passes refutes it; anything short of a
/// proven fit is left undecided, since the signatures may still overlap.
fn callable_condition_result(
    arg: &crate::php_type::CallableType,
    cond: &crate::php_type::CallableType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<bool> {
    let is_closure = |kind: &str| kind.eq_ignore_ascii_case("Closure");
    if is_closure(&cond.kind) && !is_closure(&arg.kind) {
        return None;
    }
    let required = arg
        .params
        .iter()
        .filter(|p| !p.optional && !p.variadic)
        .count();
    if required > cond.params.len() {
        return Some(false);
    }
    let params_fit = cond.params.iter().zip(arg.params.iter()).all(|(c, a)| {
        a.type_hint.is_mixed()
            || crate::class_lookup::is_subtype_of_typed(&c.type_hint, &a.type_hint, class_loader)
    });
    let returns_fit = match (&cond.return_type, &arg.return_type) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(c), Some(a)) => crate::class_lookup::is_subtype_of_typed(a, c, class_loader),
    };
    (params_fit && returns_fit).then_some(true)
}

/// Decide an `is <ClassName>` condition (`$id is Arrayable`, `$items is
/// Collection<int, T>`) against the argument's resolved type.
///
/// Returns `Some(true)` when the argument's type is a subtype of the class the
/// condition names, `Some(false)` when no value of that type can be an
/// instance of it, and `None` when the argument's *declared* type is broader
/// than what it may hold at runtime, so either branch is still reachable.
fn class_condition_result(
    arg_ty: &PhpType,
    arg_category: &str,
    condition: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<bool> {
    let cond_name = condition.base_name()?;
    // A scalar, an array or null is never an instance of a class.
    if arg_category != "object" {
        return Some(false);
    }
    if crate::class_lookup::is_subtype_of_typed(arg_ty, condition, class_loader) {
        return Some(true);
    }
    // Beyond that the hierarchy has to be readable for the failed check to
    // mean anything: an unindexed class refutes nothing.
    let arg_name = arg_ty.base_name()?;
    let (Some(arg_class), Some(cond_class)) = (
        class_loader(Fqn::new(arg_name)),
        class_loader(Fqn::new(cond_name)),
    ) else {
        return None;
    };
    // The same class with type arguments that provably don't line up in
    // either direction (`Builder<true, false>` against `Builder<true,
    // true>`): template arguments are invariant, so no value of the
    // argument's type is an instance of the condition's. Without this the
    // class check below would see a class that is trivially "a subtype of
    // itself" and leave the condition open.
    if let (TypeKind::Generic(arg_generic), TypeKind::Generic(cond_generic)) =
        (arg_ty.kind(), condition.kind())
        && arg_class.fqn() == cond_class.fqn()
        && arg_generic.args.len() == cond_generic.args.len()
        && arg_generic
            .args
            .iter()
            .zip(cond_generic.args.iter())
            .any(|(a, c)| {
                !crate::class_lookup::is_subtype_of_typed(a, c, class_loader)
                    && !crate::class_lookup::is_subtype_of_typed(c, a, class_loader)
            })
    {
        return Some(false);
    }
    // The condition names a subtype of the argument's declared type, so the
    // value handed over may well be one of them.
    if crate::class_lookup::is_subtype_of_names(cond_name, arg_name, class_loader) {
        return None;
    }
    // Two unrelated classes are mutually exclusive, since PHP gives a class a
    // single parent chain. An unrelated *interface* is not: a subclass of the
    // argument's class may implement it, which only a final class rules out.
    if cond_class.kind == crate::types::ClassLikeKind::Interface && !arg_class.is_final_for_types()
    {
        return None;
    }
    Some(false)
}

/// `ty` with every conditional inside it (a union or intersection member, a
/// generic argument, a shape value, …) replaced by what `decide` makes of
/// it.
///
/// `false|($output is 'ARRAY_A' ? array<…> : \WP_Term)` decides its
/// conditional against the call like a conditional that is the whole type
/// does, and the result is simplified so the decided branch merges with the
/// members around it: `($display is true ? void : string)|null` taking its
/// then branch is `void|null`, and an intersection's decided members absorb
/// their supertypes. A conditional `decide` cannot settle reads as the
/// union of its branches.
fn decide_nested(
    ty: &PhpType,
    decide: &dyn Fn(&PhpType) -> Option<PhpType>,
    class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    if !ty.contains_conditional() {
        return ty.clone();
    }
    let decided = ty.map_children(&|child| {
        decide(child).unwrap_or_else(|| child.conditionals_as_branch_unions())
    });
    meet_intersected_unions(&decided, class_loader).simplified()
}

/// `ty` with every intersection that has a union among its members
/// distributed over it, and each combination met.
///
/// Two decided conditionals intersected (`(array|\WP_Term) &
/// (\WP_Term|\WP_Error|null)`) leave an intersection of unions, and only
/// the values both sides share remain: `WP_Term&WP_Term` is `WP_Term`, and
/// a pair no value satisfies (`array&WP_Term`, `WP_Term&null`, two classes
/// neither of which extends the other) drops out.
fn meet_intersected_unions(ty: &PhpType, class_loader: &ResolvedClassLoader<'_>) -> PhpType {
    let ty = ty.map_children(&|child| meet_intersected_unions(child, class_loader));
    let TypeKind::Intersection(members) = ty.kind() else {
        return ty;
    };
    if !members
        .iter()
        .any(|m| matches!(m.kind(), TypeKind::Union(_) | TypeKind::Nullable(_)))
    {
        return ty;
    }
    let mut met = vec![PhpType::mixed()];
    let null = PhpType::null();
    for member in members {
        let alternatives = match member.kind() {
            TypeKind::Nullable(inner) => vec![inner, &null],
            _ => member.union_members(),
        };
        met = met
            .iter()
            .flat_map(|a| alternatives.iter().filter_map(|b| meet(a, b, class_loader)))
            .collect();
    }
    match met.len() {
        0 => PhpType::never(),
        1 => met.pop().unwrap(),
        _ => PhpType::union(met),
    }
}

/// `ty` with every intersection member another member narrows dropped:
/// `UnitEnum&BackedEnum` is `BackedEnum`.
///
/// For a type a substitution just built, where a template bound to a class
/// lands beside the class the template was intersected with.  Members
/// neither of which holds the other (`P&I`, a class and an interface) both
/// stay.  A template (`T&BackedEnum`) is not the class its bound names, nor
/// is a name no class answers to known to be a class, so neither is
/// compared.
pub(crate) fn drop_intersected_supertypes(
    ty: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    let ty = ty.map_children(&|child| drop_intersected_supertypes(child, class_loader));
    let TypeKind::Intersection(members) = ty.kind() else {
        return ty;
    };
    let comparable = |member: &PhpType| {
        !matches!(member.raw_kind(), TypeKind::TemplateParam(..))
            && !member.is_mixed()
            && !member.is_untyped()
            && member
                .base_name()
                .is_none_or(|name| class_loader(Fqn::new(name)).is_some())
    };
    let narrows = |narrower: &PhpType, wider: &PhpType| {
        comparable(narrower)
            && comparable(wider)
            && type_condition_result(narrower, wider, class_loader) == Some(true)
    };
    let kept: Vec<PhpType> = members
        .iter()
        .enumerate()
        .filter(|(index, member)| {
            !members.iter().enumerate().any(|(other_index, other)| {
                other_index != *index
                    && narrows(other, member)
                    // Of two members that hold each other, the first stays.
                    && (other_index < *index || !narrows(member, other))
            })
        })
        .map(|(_, member)| member.clone())
        .collect();
    if kept.len() == members.len() {
        return ty;
    }
    match <[PhpType; 1]>::try_from(kept) {
        Ok([only]) => only,
        Err(kept) => PhpType::intersection(kept),
    }
}

/// The values `a` and `b` share: the narrower of the two when one holds the
/// other, `None` when they share none, and `a&b` when that is unknown.
fn meet(a: &PhpType, b: &PhpType, class_loader: &ResolvedClassLoader<'_>) -> Option<PhpType> {
    if a.is_mixed() {
        return Some(b.clone());
    }
    if b.is_mixed() {
        return Some(a.clone());
    }
    if a.is_untyped() || b.is_untyped() {
        return Some(PhpType::intersection(vec![a.clone(), b.clone()]));
    }
    let a_in_b = type_condition_result(a, b, class_loader);
    if a_in_b == Some(true) {
        return Some(a.clone());
    }
    let b_in_a = type_condition_result(b, a, class_loader);
    if b_in_a == Some(true) {
        return Some(b.clone());
    }
    // A name no class answers to may be a template parameter still unbound,
    // which may stand for a scalar as well as an instance.
    let unknown_class = |t: &PhpType| {
        !t.is_object()
            && type_category(t) == Some("object")
            && t.base_name()
                .is_some_and(|name| class_loader(Fqn::new(name)).is_none())
    };
    if (a_in_b == Some(false) || b_in_a == Some(false)) && !unknown_class(a) && !unknown_class(b) {
        return None;
    }
    Some(PhpType::intersection(vec![a.clone(), b.clone()]))
}

/// `subs` with every binding its template's `of` bound does not admit
/// replaced, the way PHPStan infers a bounded template: a binding the bound
/// holds stands, a union keeps the alternatives the bound holds, and
/// anything else (`mixed` for `T of bool|string|int`, `stdClass` for `T of
/// int<0, max>`) leaves the template its bound.
pub(crate) fn template_subs_within_bounds(
    mut subs: HashMap<String, PhpType>,
    bounds: &crate::atom::AtomMap<PhpType>,
    class_loader: &ResolvedClassLoader<'_>,
) -> HashMap<String, PhpType> {
    // Every template the call bound counts, not only the bounded ones:
    // `T as Promise<TPromise>|TReturn` names two templates with no bound.
    let mut templates: Vec<crate::atom::Atom> = bounds.keys().copied().collect();
    templates.extend(subs.keys().map(|name| crate::atom::atom(name)));
    for (name, bound) in bounds {
        // `mixed` admits every binding, and a bound over another template
        // (`T of array<K>`) is not known until that one is, so the binding
        // stands.
        if bound.is_mixed() || bound.references_any_name(&templates) {
            continue;
        }
        let Some(bound_to) = subs.get_mut(name.as_str()) else {
            continue;
        };
        let within = |ty: &PhpType| type_condition_result(ty, bound, class_loader) == Some(true);
        if within(bound_to) {
            continue;
        }
        let kept: Vec<PhpType> = bound_to
            .union_members()
            .into_iter()
            .filter(|member| within(member))
            .cloned()
            .collect();
        *bound_to = if kept.is_empty() {
            bound.clone()
        } else {
            PhpType::union(kept)
        };
    }
    subs
}

/// The values of `ty` that satisfy `condition`, for a `ty` the condition
/// leaves open: `string` tested by `non-falsy-string` is `non-falsy-string`,
/// and `mixed` tested by `int` is `int`. `None` when they share none.
fn meet_condition(
    ty: &PhpType,
    condition: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    let met: Vec<PhpType> = condition
        .union_members()
        .into_iter()
        .filter_map(|member| {
            meet_arrays(ty, member, class_loader).unwrap_or_else(|| meet(ty, member, class_loader))
        })
        .collect();
    (!met.is_empty()).then(|| absorb_held_alternatives(&met, class_loader))
}

/// The union of `members` without the alternatives another one already
/// holds: `list<int>|array<int>` is `array<int>`.
pub(super) fn absorb_held_alternatives(
    members: &[PhpType],
    class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    let held = |a: &PhpType, b: &PhpType| type_condition_result(a, b, class_loader) == Some(true);
    let kept: Vec<PhpType> = members
        .iter()
        .enumerate()
        .filter(|(i, member)| {
            // Of two alternatives that hold each other, the first stays.
            !members.iter().enumerate().any(|(j, other)| {
                *i != j && held(member, other) && (j < *i || !held(other, member))
            })
        })
        .map(|(_, member)| member.clone())
        .collect();
    PhpType::union(kept).simplified()
}

/// The values two array types share, entry by entry: `list<mixed>` and
/// `array<int<0, max>>` share `list<int<0, max>>`.
///
/// The outer `None` means the rule does not apply (either side is not an
/// array, or is a shape, whose entries [`meet`] judges as a whole); the
/// inner `None` means they share no array.
pub(crate) fn meet_arrays(
    a: &PhpType,
    b: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Option<PhpType>> {
    let is_plain_array =
        |t: &PhpType| type_category(t) == Some("array") && t.shape_parts().is_none();
    if !is_plain_array(a) || !is_plain_array(b) {
        return None;
    }
    let is_list = |t: &PhpType| match t.kind() {
        TypeKind::Named(name) => crate::php_type::is_list_name(name),
        TypeKind::Generic(generic) => crate::php_type::is_list_name(&generic.name),
        _ => false,
    };
    // Alternative by alternative, so `array<object>` and
    // `array<stdClass|string>` share `array<stdClass>`.
    let part = |x: Option<PhpType>, y: Option<PhpType>| -> Option<PhpType> {
        let (x, y) = (
            x.unwrap_or_else(PhpType::mixed),
            y.unwrap_or_else(PhpType::mixed),
        );
        meet_values(&x, &y, class_loader)
    };
    let Some(value) = part(a.iterable_element_type(), b.iterable_element_type()) else {
        return Some(None);
    };
    // `array<V>` and `V[]` leave their keys open, although reading one out
    // calls them `int`, so only a key type the array names narrows.
    let named_key = |t: &PhpType| {
        if t.has_open_key_domain() {
            None
        } else {
            t.iterable_key_type()
        }
    };
    let array = if is_list(a) || is_list(b) {
        PhpType::list(value)
    } else {
        match (named_key(a), named_key(b)) {
            (None, None) => PhpType::generic_array_val(value),
            (a_key, b_key) => {
                let Some(key) = part(a_key, b_key) else {
                    return Some(None);
                };
                PhpType::generic_array(key, value)
            }
        }
    };
    Some(Some(
        if a.is_provably_non_empty() || b.is_provably_non_empty() {
            array.non_empty_array_form()
        } else {
            array
        },
    ))
}

/// The values two sealed array shapes share, entry by entry: an entry
/// either one requires is required, holding what both allow under its key,
/// and an entry only one of them lists has to be optional there, since the
/// other holds no such key. `array{string, string}` and `array{0?:
/// non-falsy-string, 1?: non-falsy-string}` share `array{non-falsy-string,
/// non-falsy-string}`.
///
/// The outer `None` means the rule does not apply (either side is not a
/// sealed shape); the inner `None` means they share no array.
pub(crate) fn meet_shapes(
    a: &PhpType,
    b: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Option<PhpType>> {
    let (Some(a_parts), Some(b_parts)) = (a.shape_parts(), b.shape_parts()) else {
        return None;
    };
    if a_parts.tail.is_some() || b_parts.tail.is_some() {
        return None;
    }
    let explicit = crate::type_engine::variable::array_func_rules::explicit_key_shape_entries;
    let (a_entries, b_entries) = (explicit(a)?, explicit(b)?);
    let canonical = |key: &Option<String>| -> Option<String> {
        let key = key.as_deref()?;
        Some(
            crate::php_type::canonical_int_key(key)
                .map(|index| index.to_string())
                .unwrap_or_else(|| key.to_string()),
        )
    };
    let mut entries = Vec::with_capacity(a_entries.len());
    for entry in &a_entries {
        let key = canonical(&entry.key)?;
        match b_entries
            .iter()
            .find(|other| canonical(&other.key).as_deref() == Some(key.as_str()))
        {
            Some(other) => {
                let optional = entry.optional && other.optional;
                match meet_values(&entry.value_type, &other.value_type, class_loader) {
                    Some(value) => entries.push(crate::php_type::ShapeEntry {
                        key: entry.key.clone(),
                        value_type: value,
                        optional,
                    }),
                    // No value both allow, so neither holds the key.
                    None if optional => {}
                    None => return Some(None),
                }
            }
            None if entry.optional => {}
            None => return Some(None),
        }
    }
    let only_b_requires = b_entries.iter().any(|other| {
        !other.optional
            && !a_entries
                .iter()
                .any(|entry| canonical(&entry.key) == canonical(&other.key))
    });
    if only_b_requires {
        return Some(None);
    }
    // A list keeps its keys in order from `0`, which an entry dropped from
    // the middle would break. Keys in that order are the positions PHP
    // gives entries written without one, which is how they print.
    let keys_in_order = entries
        .iter()
        .enumerate()
        .all(|(index, entry)| canonical(&entry.key) == Some(index.to_string()));
    if keys_in_order {
        for entry in &mut entries {
            entry.key = None;
        }
    }
    Some(Some(
        if (a_parts.is_list || b_parts.is_list) && keys_in_order {
            PhpType::list_shape(entries)
        } else {
            PhpType::array_shape(entries)
        },
    ))
}

/// The values an unsealed shape and an array spelled by its key and value
/// types share: `array{1: mixed, ...}` and `non-empty-array<int<0, max>|string,
/// mixed>` share `array{1: mixed, ...<int<0, max>|string, mixed>}`.
///
/// Reading the unsealed shape as the array it widens to would answer with
/// the generic array whenever that falls inside the widened one, which loses
/// the keys the shape lists.
///
/// The outer `None` means the rule does not apply (neither side is unsealed,
/// or the other side is not such an array); the inner `None` means they
/// share no array: the shape requires a key the other cannot hold.
pub(crate) fn meet_unsealed_shape(
    a: &PhpType,
    b: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Option<PhpType>> {
    let (unsealed, other) = match (a.as_unsealed_shape(), b.as_unsealed_shape()) {
        (Some(unsealed), None) => (unsealed, b),
        (None, Some(unsealed)) => (unsealed, a),
        _ => return None,
    };
    if type_category(other) != Some("array")
        || other.shape_parts().is_some()
        || !matches!(
            other.kind(),
            TypeKind::Named(_) | TypeKind::Generic(_) | TypeKind::Array(_)
        )
    {
        return None;
    }
    let other_is_list = match other.kind() {
        TypeKind::Named(name) => crate::php_type::is_list_name(name),
        TypeKind::Generic(generic) => crate::php_type::is_list_name(&generic.name),
        _ => false,
    };
    let is_list = unsealed.shape.is_list_shape();
    if other_is_list && !is_list {
        return None;
    }
    let TypeKind::ArrayShape(entries, _) = unsealed.shape.kind() else {
        return None;
    };
    let keys = crate::php_type::runtime_shape_keys(entries)?;
    let other_value = other.iterable_element_type().unwrap_or_else(PhpType::mixed);
    let other_key = (!other.has_open_key_domain())
        .then(|| other.iterable_key_type())
        .flatten();
    let mut met: Vec<crate::php_type::ShapeEntry> = Vec::with_capacity(entries.len());
    for (entry, key) in entries.iter().zip(&keys) {
        let key_held = match &other_key {
            Some(other_key) => crate::php_type::shape_key_literal(key)?.is_subtype_of(other_key),
            None => true,
        };
        let value = key_held
            .then(|| meet_values(&entry.value_type, &other_value, class_loader))
            .flatten();
        match value {
            Some(value_type) => met.push(crate::php_type::ShapeEntry {
                value_type,
                ..entry.clone()
            }),
            // An entry the other array cannot hold is one the shared array
            // lacks, which a required entry cannot. A list that lacks one
            // lacks every entry after it too, which is not spelled here.
            None if entry.optional && !is_list => {}
            None if entry.optional => return None,
            None => return Some(None),
        }
    }
    let key = match &other_key {
        Some(other_key) if !is_list => match meet_values(&unsealed.key, other_key, class_loader) {
            Some(key) => key,
            None => return Some(Some(PhpType::array_shape(met))),
        },
        _ => unsealed.key.clone(),
    };
    let shape = if is_list {
        PhpType::list_shape(met)
    } else {
        PhpType::array_shape(met)
    };
    Some(Some(
        match meet_values(&unsealed.value, &other_value, class_loader) {
            Some(value) => PhpType::unsealed_shape(shape, key, value),
            None => shape,
        },
    ))
}

/// The values `a` and `b` share, alternative by alternative, or `None`
/// when they share none. The narrower of the two when one holds the other.
pub(crate) fn meet_values(
    a: &PhpType,
    b: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if a.is_subtype_of(b) {
        return Some(a.clone());
    }
    if b.is_subtype_of(a) {
        return Some(b.clone());
    }
    let mut met: Vec<PhpType> = Vec::new();
    for x in a.union_members() {
        for y in b.union_members() {
            let shared = meet_shapes(x, y, class_loader)
                .or_else(|| meet_unsealed_shape(x, y, class_loader))
                .or_else(|| meet_arrays(x, y, class_loader))
                .unwrap_or_else(|| meet(x, y, class_loader));
            if let Some(shared) = shared
                && !met.contains(&shared)
            {
                met.push(shared);
            }
        }
    }
    (!met.is_empty()).then(|| PhpType::union(met))
}

/// The values of `ty` left once those satisfying `condition` are taken out,
/// for a `ty` the condition leaves open.
///
/// Only a value that changes how the rest is spelled is taken out: `''`
/// leaves a `string` a `non-empty-string`. Anything else keeps `ty` whole,
/// which is never wrong, only less precise.
fn exclude_condition(
    ty: &PhpType,
    condition: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    let excludes_empty_string = condition.union_members().into_iter().any(|member| {
        member
            .as_literal()
            .and_then(crate::php_type::LiteralValue::string_content)
            .is_some_and(|content| content.is_empty())
    });
    if excludes_empty_string
        && type_category(ty) == Some("string")
        && let Some(non_empty) = meet(ty, &PhpType::non_empty_string(), class_loader)
    {
        return non_empty;
    }
    ty.clone()
}

/// What `cond` answers when its condition cannot be decided, with each
/// branch it names resolved by `resolve`.
fn undecided_answer(
    cond: &crate::php_type::ConditionalType,
    resolve: impl Fn(&PhpType) -> Option<PhpType>,
) -> Option<PhpType> {
    use crate::php_type::UndecidedReading;
    match cond.undecided {
        UndecidedReading::ElseBranch => resolve(&cond.else_type),
        UndecidedReading::BothBranches => {
            union_branch_types(resolve(&cond.then_type), resolve(&cond.else_type))
        }
        UndecidedReading::BenevolentBothBranches => {
            union_branch_types(resolve(&cond.then_type), resolve(&cond.else_type))
                .map(PhpType::benevolent)
        }
    }
}

/// Union two optional branch types produced by an undecidable conditional,
/// dropping duplicates and any branch that could not be resolved.
fn union_branch_types(a: Option<PhpType>, b: Option<PhpType>) -> Option<PhpType> {
    // `never` adds nothing to a union, so beside a branch that says nothing
    // it says nothing either: the call may still return.
    match (&a, &b) {
        (None, Some(only)) | (Some(only), None) if only.is_never() => return None,
        (Some(never), Some(_)) if never.is_never() => return b,
        (Some(_), Some(never)) if never.is_never() => return a,
        _ => {}
    }
    let mut members: Vec<PhpType> = Vec::new();
    let mut push = |ty: PhpType| match ty.kind() {
        TypeKind::Union(inner) => {
            for m in inner {
                if !members.contains(m) {
                    members.push(m.clone());
                }
            }
        }
        _ => {
            if !members.contains(&ty) {
                members.push(ty);
            }
        }
    };
    if let Some(t) = a {
        push(t);
    }
    if let Some(t) = b {
        push(t);
    }
    match members.len() {
        0 => None,
        1 => members.into_iter().next(),
        _ => Some(PhpType::union(members).simplified()),
    }
}

/// Recursively evaluate any nested [`TypeKind::Conditional`] nodes inside a
/// type against textual call-site arguments, replacing each with the type of
/// its winning branch.
///
/// A method's return type can embed a conditional inside a generic wrapper,
/// e.g. Laravel's `Collection::groupBy` returns
/// `static<($groupBy is array|string ? array-key : …), static<…>>`. The
/// top-level conditional resolvers only handle a return type that is *itself*
/// a conditional; this walker reaches conditionals nested inside `Generic`,
/// `Union`, `Array`, and shape positions so they never survive raw into a
/// resolved variable type (where they would later be compared against a
/// call argument and printed unevaluated).
///
/// When a conditional cannot be resolved to an informative type it collapses
/// to `mixed` rather than remaining a raw conditional.
pub fn evaluate_nested_conditionals_text(
    ty: &PhpType,
    params: &[ParameterInfo],
    text_args: &str,
    var_resolver: VarClassStringResolver<'_>,
    class_ctx: ConditionalClassContext<'_>,
    class_loader: &ResolvedClassLoader<'_>,
    tpl: &TemplateContext<'_>,
) -> PhpType {
    let recurse = |inner: &PhpType| {
        evaluate_nested_conditionals_text(
            inner,
            params,
            text_args,
            var_resolver,
            class_ctx,
            class_loader,
            tpl,
        )
    };
    match ty.raw_kind() {
        TypeKind::Conditional(_) => {
            let resolved = resolve_conditional_with_text_args_and_defaults(
                ty,
                params,
                text_args,
                var_resolver,
                class_ctx,
                class_loader,
                tpl,
            )
            .unwrap_or_else(|| PhpType::named(atom("mixed")));
            // Template-default resolution hands back the winning branch
            // without recursing into it, so the branch may itself be a
            // conditional (e.g. `TGroupKey is \UnitEnum ? … : (TGroupKey is
            // \Stringable ? … : …)`). Keep collapsing until none remains.
            // The `resolved != *ty` guard prevents a non-terminating loop on
            // a conditional that cannot be reduced further; such a residual
            // conditional collapses to `mixed` rather than surviving raw.
            if !resolved.contains_conditional() {
                resolved
            } else if resolved != *ty {
                recurse(&resolved)
            } else {
                PhpType::named(atom("mixed"))
            }
        }
        _ => ty.map_children(&recurse),
    }
}

/// If `name` is `"self"`, `"static"`, or `"parent"`, substitute the
/// calling-site class name so that the resolved type is concrete rather
/// than relative to the method-owner class. Returns `None` for any other
/// name.
fn resolve_self_keyword(name: &str, calling_class_name: Option<&str>) -> Option<String> {
    match name {
        "self" | "static" | "parent" => calling_class_name.map(|n| n.to_string()),
        _ => None,
    }
}

/// Extract the class name from an `X::class` expression, as written
/// (`self`, `static` and `parent` included).
pub(crate) fn extract_class_string_from_expr(expr: &Expression<'_>) -> Option<String> {
    match crate::parser::class_fetch_target(expr)? {
        Expression::Identifier(class_ident) => {
            Some(crate::atom::bytes_to_str(class_ident.value()).to_string())
        }
        Expression::Self_(_) => Some("self".to_string()),
        Expression::Static(_) => Some("static".to_string()),
        Expression::Parent(_) => Some("parent".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

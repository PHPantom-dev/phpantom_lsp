//! Return-type rules for the array-producing and element-extracting
//! standard library functions.
//!
//! The rules themselves live here, independent of where the call's
//! arguments come from.  Two callers reach a call expression from
//! opposite directions and both need the same answers:
//!
//! * the AST walker, when the call is an assignment right-hand side and
//!   a parsed `ArgumentList` is in hand (see
//!   [`super::raw_type_inference`]), and
//! * the text-driven call resolver, when the call appears inline (as a
//!   subject, an array-access base, or another call's argument) and only
//!   the raw argument source text is available (see
//!   `type_engine::call_resolution`).
//!
//! [`ArrayFuncArgs`] is the seam between the two: each caller answers
//! the handful of questions the rules ask about an argument, and the
//! rules stay in one place so a fix to `array_map`'s element type
//! reaches every consumer.

use crate::php_type::{KeyOrder, LiteralValue, PhpType, ShapeEntry, TypeKind, is_array_like_name};

use super::{ARRAY_ELEMENT_FUNCS, ARRAY_PRESERVING_FUNCS};

mod callable;
mod column;
mod fill;
mod filter;
mod flip;
mod key_case;
mod keys;
mod map;
mod merge;
mod range;
mod slice;
mod splice;
mod totals;

use column::array_column_type;
use fill::{array_combine_type, array_fill_keys_type, array_fill_type, array_pad_type};
use filter::{
    callback_guard_names, filter_callback_narrowing, filter_callback_type, filter_element_type,
    filter_shape_type, filtered_container,
};
use flip::array_flip_type;
use key_case::array_change_key_case_type;
use keys::{
    keys_or_values_list, list_keys, literal_array_key, literal_key_union, renumbered_list,
    renumbered_shape_entries, shape_end_key_type, shape_key_alternatives, shape_keys_type,
    shape_values_list, shape_with_implicit_keys,
};
use map::array_map_type;
use merge::{array_intersect_key_type, array_merge_type, array_replace_type, replace_family_type};
use slice::{array_chunk_type, array_reverse_type, array_slice_type};
use totals::{array_arithmetic_type, min_max_type};

pub(crate) use callable::named_callable_callee;
pub(in crate::type_engine) use callable::{
    callable_invocation_arrow, callable_string_function_name,
};
pub(crate) use filter::with_element_type;
pub(crate) use keys::array_key_domain;
pub(in crate::type_engine) use keys::{explicit_key_shape_entries, position_slots};
pub(in crate::type_engine) use map::array_map_padded_values;
pub(in crate::type_engine) use splice::{SpliceLength, array_splice_leaves};

/// Argument access needed by the array-function return-type rules.
pub(crate) trait ArrayFuncArgs {
    /// The unflattened type of the argument at `index` (e.g.
    /// `list<User>`), or `None` when it cannot be resolved.
    fn arg_raw_type(&self, index: usize) -> Option<PhpType>;

    /// The argument at `index` when it is written as a `true` or `false`
    /// literal, `None` for every other expression (including one that
    /// merely *resolves* to a bool).
    fn bool_literal(&self, index: usize) -> Option<bool>;

    /// Whether an argument was written at `index`.
    ///
    /// Distinguishes an omitted argument from one that is present but
    /// unresolvable, which [`arg_raw_type`](Self::arg_raw_type) cannot:
    /// both come back as `None`. `array_filter($a)` and
    /// `array_filter($a, $cb)` differ only in this.
    fn has_arg(&self, index: usize) -> bool;

    /// Whether the argument at `index` is unpacked with `...`.
    ///
    /// A spread holds the values for *several* parameters rather than one,
    /// so its own type describes a different level of nesting than the rules
    /// expect: `array_merge(...$arrays)` passes a `list<list<T>>` where the
    /// rule reads a `list<T>`. A rule that walks the argument list has to
    /// decline as soon as it sees one.
    fn is_spread(&self, index: usize) -> bool;

    /// Whether the argument at `index` is written as `name: value`.
    ///
    /// The accessors here are positional, so a named argument may stand
    /// for a different parameter than its index suggests: in
    /// `number_format($n, 2, thousands_separator: '')` index 2 is the
    /// thousands separator, not the decimal one.
    fn is_named(&self, index: usize) -> bool;

    /// The return type the callback at `index` declares: the `: T` hint of
    /// an inline closure or arrow function, or the declared return of the
    /// function a callable string names (`'intval'`).  `None` when the
    /// argument is neither, or declares no return type.
    fn callback_declared_return_type(&self, index: usize) -> Option<PhpType>;

    /// What calling the callback at `index` with arguments of
    /// `param_types` returns: the type inferred from the body of a closure
    /// or arrow function with its parameters seeded to them in order, or
    /// the result of calling the function or method a callable string, an
    /// array callable or a first-class callable names with them.
    fn callback_inferred_return_type(
        &self,
        index: usize,
        param_types: &[PhpType],
    ) -> Option<PhpType>;

    /// Whether `inferred` is a subtype of `declared`, following the class
    /// hierarchy rather than just the two types' structure.
    ///
    /// A closure's real return type is the intersection of what it declares
    /// and what its body produces (PHPStan's `intersectButNotNever`), which
    /// for a hierarchy pair is simply the narrower of the two.
    fn narrows(&self, inferred: &PhpType, declared: &PhpType) -> bool;

    /// Whether the callback at `index` names a function or method (a
    /// callable string, an array callable or a first-class callable)
    /// rather than spelling out a closure.  What calling it returns is then
    /// the answer of the call pipeline, which already starts from the
    /// declared return type.
    fn callback_names_callable(&self, index: usize) -> bool {
        let _ = index;
        false
    }

    /// What calling a value of type `callable` with arguments of
    /// `param_types` returns, when the type itself says what is called: an
    /// array callable (`array{Maker, 'item'}`), a callable string, or an
    /// object with an `__invoke()` method.
    fn callable_value_return_type(
        &self,
        callable: &PhpType,
        param_types: &[PhpType],
    ) -> Option<PhpType> {
        let _ = (callable, param_types);
        None
    }

    /// Whether the arguments at `a` and `b` are the same variable, so they
    /// hold the same value.
    fn same_arg_expression(&self, a: usize, b: usize) -> bool {
        let _ = (a, b);
        false
    }

    /// The argument at `index` written as a bare constant name or integer
    /// literal (`ARRAY_FILTER_USE_KEY`, `2`), with any namespace prefix
    /// stripped.  `None` for any other expression.
    fn arg_atom_text(&self, index: usize) -> Option<String>;

    /// `subject` narrowed to the values that make the closure or arrow
    /// function at `index` accept them (or, when `passes` is false,
    /// reject them) through its `param_index`th parameter: `never` when it
    /// can do so for none of them.  `None` when the callback asserts
    /// nothing about it.
    fn callback_param_narrowing(
        &self,
        index: usize,
        param_index: usize,
        subject: &PhpType,
        passes: bool,
    ) -> Option<PhpType>;

    /// What the `@phpstan-assert-if-true` / `-if-false` tags (or a
    /// `($p is T ? true : false)` return) of the named callable at `index`
    /// (a callable string, a first-class callable, an invokable object)
    /// say about a `subject` handed to its `param_index`th parameter: the
    /// part a `true` result keeps (`None` when none) and whether it can
    /// return `false` for it. `None` when the callable asserts nothing
    /// about that parameter.
    fn callback_assertion_split(
        &self,
        index: usize,
        param_index: usize,
        subject: &PhpType,
    ) -> Option<(Option<PhpType>, bool)> {
        let _ = (index, param_index, subject);
        None
    }

    /// Split `subject` by the type-check function `guard` into the values
    /// it accepts (`None` when none pass) and whether it can reject any.
    /// `None` when `guard` is not a type check.
    fn guard_split(&self, guard: &str, subject: &PhpType) -> Option<(Option<PhpType>, bool)> {
        crate::type_engine::type_ops::condition_facts::split_type_by_guard_name(
            guard, subject, None,
        )
    }

    /// The part of `ty` that can be falsy, or `None` when none of it can.
    /// A caller that can load classes also keeps the ones whose objects
    /// can be falsy by inheritance.
    fn falsy_part(&self, ty: &PhpType) -> Option<PhpType> {
        ty.falsy_type()
    }

    /// What reading the instance property `name` off an object of type
    /// `object` gives from where the call is written, or `None` when the
    /// object's class cannot be loaded.
    fn object_property(&self, object: &PhpType, name: &str) -> Option<ObjectProperty> {
        let _ = (object, name);
        None
    }

    /// The string an object of type `object` converts to, read from its
    /// class's `__toString()`: `never` when the class is known to have
    /// none (the conversion throws), `None` when the class cannot be
    /// loaded or a subclass might add one.
    fn object_string_conversion(&self, object: &PhpType) -> Option<PhpType> {
        let _ = object;
        None
    }

    /// `ty` with each object member replaced by the `iterable<K, V>` its
    /// class iterates as (see
    /// [`iteration_view`](super::iterable_elements::iteration_view)), or
    /// `None` when no member needs it or classes cannot be loaded.
    fn iteration_view(&self, ty: &PhpType) -> Option<PhpType> {
        let _ = ty;
        None
    }
}

/// What [`ArrayFuncArgs::object_property`] finds, the way PHPStan's
/// `ArrayColumnHelper` reads an object row.
pub(crate) enum ObjectProperty {
    /// The property is there and readable, holding this.
    Readable(PhpType),
    /// No object of the class has a property the caller can read under
    /// that name: the class is final and lacks it (or hides it without
    /// magic to read it through).
    Missing,
    /// A subclass instance may have a readable property of this type
    /// (a `protected` one read from outside a non-final class).
    MaybeReadable(PhpType),
    /// Nothing is known: a non-final class may grow the property, a
    /// `private` one may be shadowed, or `__isset()`/`__get()` decide.
    Unknown,
}

/// A call's arguments with the one at `index` replaced by `ty`, so a rule
/// for one value can run over each entry of an array argument.
struct SwappedArg<'a> {
    args: &'a dyn ArrayFuncArgs,
    index: usize,
    ty: PhpType,
}

impl ArrayFuncArgs for SwappedArg<'_> {
    fn arg_raw_type(&self, index: usize) -> Option<PhpType> {
        if index == self.index {
            Some(self.ty.clone())
        } else {
            self.args.arg_raw_type(index)
        }
    }
    fn bool_literal(&self, index: usize) -> Option<bool> {
        (index != self.index)
            .then(|| self.args.bool_literal(index))
            .flatten()
    }
    fn has_arg(&self, index: usize) -> bool {
        self.args.has_arg(index)
    }
    fn is_spread(&self, index: usize) -> bool {
        self.args.is_spread(index)
    }
    fn is_named(&self, index: usize) -> bool {
        self.args.is_named(index)
    }
    fn callback_declared_return_type(&self, index: usize) -> Option<PhpType> {
        self.args.callback_declared_return_type(index)
    }
    fn callback_inferred_return_type(
        &self,
        index: usize,
        param_types: &[PhpType],
    ) -> Option<PhpType> {
        self.args.callback_inferred_return_type(index, param_types)
    }
    fn narrows(&self, inferred: &PhpType, declared: &PhpType) -> bool {
        self.args.narrows(inferred, declared)
    }
    fn callback_names_callable(&self, index: usize) -> bool {
        index != self.index && self.args.callback_names_callable(index)
    }
    fn callable_value_return_type(
        &self,
        callable: &PhpType,
        param_types: &[PhpType],
    ) -> Option<PhpType> {
        self.args.callable_value_return_type(callable, param_types)
    }
    fn same_arg_expression(&self, a: usize, b: usize) -> bool {
        a != self.index && b != self.index && self.args.same_arg_expression(a, b)
    }
    fn falsy_part(&self, ty: &PhpType) -> Option<PhpType> {
        self.args.falsy_part(ty)
    }
    fn object_property(&self, object: &PhpType, name: &str) -> Option<ObjectProperty> {
        self.args.object_property(object, name)
    }
    fn arg_atom_text(&self, index: usize) -> Option<String> {
        (index != self.index)
            .then(|| self.args.arg_atom_text(index))
            .flatten()
    }
    fn callback_param_narrowing(
        &self,
        index: usize,
        param_index: usize,
        subject: &PhpType,
        passes: bool,
    ) -> Option<PhpType> {
        self.args
            .callback_param_narrowing(index, param_index, subject, passes)
    }
    fn callback_assertion_split(
        &self,
        index: usize,
        param_index: usize,
        subject: &PhpType,
    ) -> Option<(Option<PhpType>, bool)> {
        self.args
            .callback_assertion_split(index, param_index, subject)
    }
    fn iteration_view(&self, ty: &PhpType) -> Option<PhpType> {
        self.args.iteration_view(ty)
    }
}

/// For known array-producing functions, resolve the **raw output type**
/// (e.g. `list<User>`) from the input arguments.
///
/// Element-extracting functions are handled by
/// [`array_func_element_type`], which the caller consults first.
pub(crate) fn array_func_raw_type(func_name: &str, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    // A fully-qualified call (`\array_filter($a)`) carries the leading
    // separator in its identifier text, while every table below is keyed on
    // the bare name.  Normalising here covers both the AST and the
    // text-driven caller at once.
    let func_name = func_name.trim_start_matches('\\');

    // A template narrowed to an array (`T&list<int>`) is rearranged on its
    // array side. Like PHPStan, the result is still the template where
    // the function keeps the keys in their meaning: a reversed or sliced
    // array, and the values of a list, which are the list itself.
    if !args.is_spread(0)
        && !args.is_named(0)
        && let Some(input) = args.arg_raw_type(0)
        && let Some((array, rest)) = input.split_array_intersection()
    {
        let keeps_template = func_name.eq_ignore_ascii_case("array_reverse")
            || func_name.eq_ignore_ascii_case("array_slice")
            || (func_name.eq_ignore_ascii_case("array_values") && array.is_known_list());
        let swapped = SwappedArg {
            args,
            index: 0,
            ty: array.clone(),
        };
        let result = array_func_raw_type(func_name, &swapped)?;
        return Some(if keeps_template {
            PhpType::rejoin_array_intersection(result, &rest)
        } else {
            result
        });
    }

    if let Some(decided) = decided_type_check(func_name, args) {
        return Some(decided);
    }

    // `array_merge` appends every argument instead of rearranging one, so
    // the result describes all of them together rather than just the first.
    if func_name.eq_ignore_ascii_case("array_merge") {
        return array_merge_type(args);
    }

    if func_name.eq_ignore_ascii_case("array_fill")
        && let Some(filled) = array_fill_type(args)
    {
        return Some(filled);
    }

    if func_name.eq_ignore_ascii_case("array_keys")
        && let Some(keys) = shape_keys_type(args)
    {
        return Some(keys);
    }

    if func_name.eq_ignore_ascii_case("array_values")
        && let Some(values) = shape_values_list(args)
    {
        return Some(values);
    }

    if ((func_name.eq_ignore_ascii_case("array_keys") && !args.has_arg(1))
        || func_name.eq_ignore_ascii_case("array_values"))
        && let Some(list) = keys_or_values_list(args, func_name.eq_ignore_ascii_case("array_keys"))
    {
        return Some(list);
    }

    if func_name.eq_ignore_ascii_case("array_column") {
        return array_column_type(args);
    }

    if func_name.eq_ignore_ascii_case("str_split") || func_name.eq_ignore_ascii_case("mb_str_split")
    {
        return str_split_type(args, func_name.eq_ignore_ascii_case("mb_str_split"));
    }

    if func_name.eq_ignore_ascii_case("array_reverse") {
        return array_reverse_type(args);
    }

    if func_name.eq_ignore_ascii_case("array_slice") {
        return array_slice_type(args, true);
    }

    // `array_splice()` returns the entries it removes, which is the slice
    // its offset and length name with the int keys renumbered.
    if func_name.eq_ignore_ascii_case("array_splice") {
        return array_slice_type(args, false);
    }

    if func_name.eq_ignore_ascii_case("array_count_values") {
        return array_count_values_type(args);
    }

    if func_name.eq_ignore_ascii_case("array_change_key_case") {
        return array_change_key_case_type(args);
    }

    if func_name.eq_ignore_ascii_case("array_flip")
        && let Some(flipped) = array_flip_type(args)
    {
        return Some(flipped);
    }

    if func_name.eq_ignore_ascii_case("array_pad") {
        return array_pad_type(args);
    }

    if func_name.eq_ignore_ascii_case("array_intersect_key")
        && let Some(intersected) = array_intersect_key_type(args)
    {
        return Some(intersected);
    }

    if func_name.eq_ignore_ascii_case("array_replace") {
        return array_replace_type(args);
    }

    if func_name.eq_ignore_ascii_case("array_combine") {
        return array_combine_type(args);
    }

    if func_name.eq_ignore_ascii_case("array_fill_keys")
        && let Some(filled) = array_fill_keys_type(args)
    {
        return Some(filled);
    }

    if let Some(replaced) = replace_family_type(func_name, args) {
        return Some(replaced);
    }

    // A shape the filter can decide entry by entry keeps its keys and its
    // per-entry types instead of collapsing into the container it describes.
    if func_name.eq_ignore_ascii_case("array_filter")
        && let Some(filtered) = filter_shape_type(args)
    {
        return Some(filtered);
    }

    // Type-preserving functions: output array has same element type.
    if ARRAY_PRESERVING_FUNCS
        .iter()
        .any(|f| f.eq_ignore_ascii_case(func_name))
    {
        // Every one of these rearranges the array (reorders, renumbers,
        // drops or chunks entries), so a constant shape does not survive
        // the call and is generalized to the container it describes.
        let raw = args.arg_raw_type(0)?.generalized_array();
        // A bare `array` holds any value under any key, which is still what
        // a filter callback narrows: `array_filter($a, 'is_string',
        // ARRAY_FILTER_USE_KEY)` keeps the string keys.
        if func_name.eq_ignore_ascii_case("array_filter")
            && args.has_arg(1)
            && let TypeKind::Named(name) = raw.kind()
            && is_array_like_name(name.as_str())
            && !name.eq_ignore_ascii_case("iterable")
            && let Some(filtered) = filter_callback_type(
                &filtered_container(&PhpType::generic(name.as_str(), vec![PhpType::mixed()])),
                args,
            )
        {
            return Some(filtered);
        }
        // Only a parameterised iterable carries an element type worth
        // preserving; a bare `array`/`iterable` is a `Named` kind with no
        // value argument to extract, so the rule declines and the stub's
        // own return type stands.
        //
        // `skip_scalar` must stay off here. It asks "is the element
        // non-scalar", which is not the question: a `list<string>` is
        // every bit as worth preserving as a `list<User>`, and answering
        // it with `true` silently dropped every scalar-element array back
        // to a bare `array`.
        if raw.extract_value_type(false).is_some() {
            // `array_filter($a)` with no callback keeps exactly the
            // members that survive a truthiness test, so the element type
            // drops `null`, `false`, `0`, `''` and friends. With a
            // callback the kept members are whatever it approves of, which
            // says nothing about their type.
            if func_name.eq_ignore_ascii_case("array_filter") {
                let raw = filtered_container(&raw);
                if !args.has_arg(1) {
                    return Some(filter_element_type(&raw).unwrap_or(raw));
                }
                // A callback decides which entries survive, so what it
                // asserts about the value or the key it is handed
                // describes the result.
                return Some(filter_callback_type(&raw, args).unwrap_or(raw));
            }
            // Dropping duplicates keeps the first of each, under its key, so
            // a list's keys may have gaps after it.
            if func_name.eq_ignore_ascii_case("array_unique")
                && let Some((form, _, value)) = generic_array_parts(&raw)
                && form.is_list()
            {
                let array = PhpType::generic_array(list_keys(&raw), value);
                return Some(if form.is_non_empty() {
                    array.non_empty_array_form()
                } else {
                    array
                });
            }
            // Comparing with a second array can drop any entry, the first
            // one included: the result may be empty, and a list's keys
            // may have gaps.
            let lower = func_name.to_ascii_lowercase();
            let compares = [
                "array_diff",
                "array_udiff",
                "array_intersect",
                "array_uintersect",
            ]
            .iter()
            .any(|prefix| lower.starts_with(prefix));
            if compares
                && args.has_arg(1)
                && let Some((form, key, value)) = generic_array_parts(&raw)
            {
                return Some(if form.is_list() {
                    PhpType::generic_array(list_keys(&raw), value)
                } else {
                    PhpType::generic(form.name(false), key.into_iter().chain([value]).collect())
                });
            }
            return Some(raw);
        }
    }

    if func_name.eq_ignore_ascii_case("array_chunk") {
        return array_chunk_type(args);
    }

    // `range` builds its elements from the bounds rather than from an array
    // it was handed, and a single fractional bound makes the whole range
    // fractional. That is a question about every argument at once, which the
    // conditional return type in `stub_patches` cannot ask.
    if func_name.eq_ignore_ascii_case("range") {
        return range::range_type(args);
    }

    // Splitting a string always leaves at least one piece, so the pointer
    // idiom `end(explode('/', $path))` is a `string`.  Only a negative
    // `$limit`, which drops pieces from the end, can leave none; an empty
    // separator throws rather than returning.  Mirrors PHPStan's
    // `ExplodeFunctionDynamicReturnTypeExtension`.
    if func_name.eq_ignore_ascii_case("explode") {
        let keeps_all = !args.has_arg(2)
            || args
                .arg_raw_type(2)
                .is_some_and(|limit| limit.is_subtype_of(&PhpType::parse("int<0, max>")));
        let pieces = PhpType::string();
        return Some(if keeps_all {
            PhpType::generic("non-empty-list", vec![pieces])
        } else {
            PhpType::list(pieces)
        });
    }

    if func_name.eq_ignore_ascii_case("array_map") {
        return array_map_type(args);
    }

    // iterator_to_array: converts an iterator to an array, preserving
    // key and value types.  `iterator_to_array($iter)` where `$iter`
    // is `Iterator<int, Foo>` produces `array<int, Foo>`.  When only
    // a value type is available (single generic param), produces
    // `array<Foo>`.
    if func_name.eq_ignore_ascii_case("iterator_to_array") {
        let raw = args.arg_raw_type(0)?;
        let raw = args.iteration_view(&raw).unwrap_or(raw);
        let val = raw
            .iterable_element_type()
            .map(|value| value.widen_scalar_literals());
        // `preserve_keys: false` renumbers the result, so the key type
        // the iterator declared no longer describes it.
        if args.bool_literal(1) == Some(false) {
            return Some(val.map_or_else(PhpType::array, PhpType::list));
        }
        let key = raw
            .iterable_key_type()
            .and_then(|key| super::array_shape_writes::normalize_array_key_type(&key));
        return match (key, val) {
            (Some(k), Some(v)) => Some(PhpType::generic_array(k, v)),
            // An iterator that names only its values (`Iterator<Foo>`,
            // `iterable<Foo>`) may yield any key.
            (None, Some(v)) => Some(PhpType::generic("array", vec![v])),
            _ => Some(PhpType::array()),
        };
    }

    None
}

/// For known array functions, resolve the **element type**
/// (e.g. `User`) of the output.
///
/// This only covers true element-extracting functions (`array_pop`,
/// `current`, …) that return a single element.  Array-producing
/// functions like `array_map` and `iterator_to_array` are handled
/// exclusively by [`array_func_raw_type`], which preserves the
/// container type (e.g. `list<User>`).  Returning the element type here
/// would lose the array wrapper and break downstream consumers that
/// need to walk bracket segments (e.g. `$result[0]->`).
pub(in crate::type_engine) fn array_func_element_type(
    func_name: &str,
    args: &dyn ArrayFuncArgs,
) -> Option<PhpType> {
    // See the matching note in [`array_func_raw_type`]: `\array_pop($a)`
    // reaches here spelled with its leading separator.
    let func_name = func_name.trim_start_matches('\\');

    if func_name.eq_ignore_ascii_case("array_find")
        && let Some(found) = array_find_type(args)
    {
        return Some(found);
    }

    // `array_find_key()` over a shape finds one of its keys, or nothing.
    if func_name.eq_ignore_ascii_case("array_find_key") {
        let keys = shape_key_alternatives(&args.arg_raw_type(0)?)?
            .into_iter()
            .flatten()
            .map(|(key, _)| key);
        return Some(PhpType::union(vec![
            literal_key_union(keys)?,
            PhpType::null(),
        ]));
    }

    if ARRAY_ELEMENT_FUNCS
        .iter()
        .any(|f| f.eq_ignore_ascii_case(func_name))
    {
        // A scalar element is the honest answer for `array_pop(list<string>)`
        // just as `User` is for `list<User>`, so the element type is read
        // without `skip_scalar`.
        let raw = args.arg_raw_type(0)?;
        return element_or_sentinel(func_name, &raw);
    }

    // `array_sum`/`array_product` are declared `int|float` because the
    // result follows PHP's numeric promotion, but an all-`int` array can
    // only sum to an `int`. The element type decides it, which is why this
    // cannot be expressed as a `@template` on the stub: `array<TValue>` with
    // `@return TValue` would answer `string` for `array_sum(list<string>)`
    // rather than the `int|float` PHP actually produces.
    // `max`/`min` hand back one of the values they were given, which the
    // stub can only spell as `mixed`.
    if func_name.eq_ignore_ascii_case("max") || func_name.eq_ignore_ascii_case("min") {
        return min_max_type(args, func_name.eq_ignore_ascii_case("max"));
    }

    if func_name.eq_ignore_ascii_case("count") || func_name.eq_ignore_ascii_case("sizeof") {
        return count_type(args);
    }

    // The key readers are stubbed `TKey|null` because an empty array has no
    // key to report. An argument that proves it has entries rules that out.
    if func_name.eq_ignore_ascii_case("array_key_first")
        || func_name.eq_ignore_ascii_case("array_key_last")
        || func_name.eq_ignore_ascii_case("key")
    {
        let raw = args.arg_raw_type(0)?;
        if !func_name.eq_ignore_ascii_case("key")
            && let Some(key) =
                shape_end_key_type(&raw, func_name.eq_ignore_ascii_case("array_key_first"))
        {
            return Some(key);
        }
        return raw
            .is_provably_non_empty()
            .then(|| array_key_domain(&raw))
            .flatten();
    }

    let product = func_name.eq_ignore_ascii_case("array_product");
    if product || func_name.eq_ignore_ascii_case("array_sum") {
        return array_arithmetic_type(&args.arg_raw_type(0)?, product);
    }

    None
}

/// What an element function hands back for `raw`: an element, or the
/// `false` / `null` it returns when there is no element to give.
///
/// The pointer readers answer `false` and the removers and finders answer
/// `null`.  `reset()`, `end()`, `current()` and the removers only miss on an
/// empty array, so an argument that proves it has entries rules the sentinel
/// out; `next()` and `prev()` can step off either end of any array, and
/// `array_find()` can match nothing, so they always keep it.
fn element_or_sentinel(func_name: &str, raw: &PhpType) -> Option<PhpType> {
    let (sentinel, always) = match func_name.to_ascii_lowercase().as_str() {
        "reset" | "end" | "current" => (PhpType::false_(), false),
        "next" | "prev" => (PhpType::false_(), true),
        "array_find" => (PhpType::null(), true),
        _ => (PhpType::null(), false),
    };
    if matches!(
        raw.kind(),
        TypeKind::ArrayShape(..) | TypeKind::ListShape(_)
    ) && raw
        .shape_entries()
        .is_some_and(|entries| entries.is_empty())
    {
        return Some(sentinel);
    }
    // A remover takes the entry at its end of the shape: the first one
    // certainly present, or any optional one before it.
    let from_front = if func_name.eq_ignore_ascii_case("array_shift") {
        Some(true)
    } else if func_name.eq_ignore_ascii_case("array_pop") {
        Some(false)
    } else {
        None
    };
    if let Some(from_front) = from_front
        && let TypeKind::ArrayShape(entries, order) = raw.kind()
    {
        let (mut values, present) = if *order == KeyOrder::Unknown {
            // Any entry of a shape that does not know its key order can be
            // the one at the end.
            (
                entries
                    .iter()
                    .map(|entry| entry.value_type.clone())
                    .collect(),
                entries.iter().any(|entry| !entry.optional),
            )
        } else if from_front {
            leading_entry_values(entries.iter())
        } else {
            leading_entry_values(entries.iter().rev())
        };
        if !present {
            values.push(sentinel);
        }
        return Some(PhpType::join_runtime_value_types(values));
    }
    let element = raw.iterable_element_type()?;
    if element.is_mixed() || (!always && raw.is_provably_non_empty()) {
        return Some(element);
    }
    let mut members: Vec<PhpType> = element.union_members().into_iter().cloned().collect();
    members.push(sentinel);
    Some(PhpType::union(members))
}

/// A type check (`is_int()`, `is_string()`, …) whose argument's type
/// already decides it: `true` when every value passes, `false` when none
/// does, `None` when the answer depends on the value.
fn decided_type_check(func_name: &str, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if args.is_spread(0) {
        return None;
    }
    let subject = args.arg_raw_type(0)?;
    let (accepted, may_reject) = args.guard_split(func_name, &subject)?;
    match accepted {
        None => Some(PhpType::false_()),
        Some(_) if !may_reject => Some(PhpType::true_()),
        Some(_) => None,
    }
}

/// What `array_find()` returns when its callback narrows the value it is
/// handed: the accepted part of each element, or `null` when nothing
/// matches. `None` when the callback says nothing about the value.
///
/// Over a shape whose entries a type-check callback (`'is_int'`) decides one
/// by one, the search stops at the first entry certainly accepted, so later
/// entries cannot be found and the result is not `null`.
fn array_find_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let raw = args.arg_raw_type(0)?;
    if let Some(entries) = explicit_key_shape_entries(&raw)
        && let Some(guards) = callback_guard_names(args, 1)
    {
        let mut values: Vec<PhpType> = Vec::new();
        let mut found = false;
        for entry in &entries {
            let mut certain = !entry.optional;
            for guard in &guards {
                let (accepted, may_reject) = args.guard_split(guard, &entry.value_type)?;
                certain &= accepted.is_some() && !may_reject;
                if let Some(accepted) = accepted
                    && !values.contains(&accepted)
                {
                    values.push(accepted);
                }
            }
            if certain {
                found = true;
                // In a shape that does not know its key order, an entry
                // listed later may come first.
                if !raw.has_unknown_key_order() {
                    break;
                }
            }
        }
        if !found {
            values.push(PhpType::null());
        }
        return Some(PhpType::join_runtime_value_types(values));
    }
    let element = raw.iterable_element_type()?;
    let narrowed = filter_callback_narrowing(args, 0, &element)?;
    let mut members: Vec<PhpType> = narrowed.union_members().into_iter().cloned().collect();
    members.push(PhpType::null());
    Some(PhpType::union(members))
}

/// The values of `entries` up to and including the first one that is
/// certainly present, and whether there was one.
fn leading_entry_values<'a>(entries: impl Iterator<Item = &'a ShapeEntry>) -> (Vec<PhpType>, bool) {
    let mut values: Vec<PhpType> = Vec::new();
    for entry in entries {
        values.push(entry.value_type.clone());
        if !entry.optional {
            return (values, true);
        }
    }
    (values, false)
}

/// How many pieces a literal `str_split()` folds into a shape.
const MAX_SPLIT_PIECES: usize = 64;

/// `str_split()` and (`multibyte`) `mb_str_split()`: the string in chunks
/// of `$length` bytes or characters. Since PHP 8.2 the empty string gives
/// `[]`, so every chunk is non-empty.
fn str_split_type(args: &dyn ArrayFuncArgs, multibyte: bool) -> Option<PhpType> {
    let length = if args.has_arg(1) {
        args.arg_raw_type(1)
            .and_then(|t| t.as_literal().and_then(LiteralValue::parse_i64))
    } else {
        Some(1)
    };
    // Another encoding counts characters differently.
    let utf8 = !args.has_arg(2)
        || args
            .arg_raw_type(2)
            .and_then(|t| t.as_literal()?.string_content().map(|c| c.into_owned()))
            .is_some_and(|encoding| {
                encoding.eq_ignore_ascii_case("UTF-8") || encoding.eq_ignore_ascii_case("UTF8")
            });
    let subject = args.arg_raw_type(0)?;
    if let Some(length) = length.filter(|&n| n >= 1)
        && (!multibyte || utf8)
        && let Some(texts) = subject
            .union_members()
            .into_iter()
            .map(|member| Some(member.as_literal()?.string_content()?.into_owned()))
            .collect::<Option<Vec<String>>>()
    {
        let mut shapes: Vec<PhpType> = Vec::new();
        for text in &texts {
            let pieces: Vec<String> = if multibyte {
                let chars: Vec<char> = text.chars().collect();
                chars
                    .chunks(length as usize)
                    .map(|chunk| chunk.iter().collect())
                    .collect()
            } else {
                text.as_bytes()
                    .chunks(length as usize)
                    .map(|chunk| std::str::from_utf8(chunk).ok().map(str::to_string))
                    .collect::<Option<_>>()?
            };
            if pieces.len() > MAX_SPLIT_PIECES {
                return None;
            }
            let shape = PhpType::array_shape(
                pieces
                    .iter()
                    .map(|piece| ShapeEntry {
                        key: None,
                        value_type: PhpType::literal_string_value(piece),
                        optional: false,
                    })
                    .collect(),
            );
            if !shapes.contains(&shape) {
                shapes.push(shape);
            }
        }
        return Some(PhpType::union(shapes));
    }
    let list = PhpType::list(PhpType::non_empty_string());
    Some(if subject.is_subtype_of(&PhpType::non_empty_string()) {
        list.non_empty_array_form()
    } else {
        list
    })
}

/// The generic array forms a key-preserving function reads apart.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ArrayForm {
    Array,
    NonEmptyArray,
    List,
    NonEmptyList,
}

impl ArrayForm {
    fn is_list(self) -> bool {
        matches!(self, ArrayForm::List | ArrayForm::NonEmptyList)
    }

    fn is_non_empty(self) -> bool {
        matches!(self, ArrayForm::NonEmptyArray | ArrayForm::NonEmptyList)
    }

    fn name(self, non_empty: bool) -> &'static str {
        match (self.is_list(), non_empty) {
            (true, true) => "non-empty-list",
            (true, false) => "list",
            (false, true) => "non-empty-array",
            (false, false) => "array",
        }
    }
}

/// A generic array as its form, its written key type (`None` for the
/// implicit one of `array<V>` and `V[]`) and its value type.
fn generic_array_parts(ty: &PhpType) -> Option<(ArrayForm, Option<PhpType>, PhpType)> {
    match ty.kind() {
        TypeKind::Generic(generic) => {
            let form = match generic.name.to_ascii_lowercase().as_str() {
                "array" => ArrayForm::Array,
                "non-empty-array" => ArrayForm::NonEmptyArray,
                "list" => ArrayForm::List,
                "non-empty-list" => ArrayForm::NonEmptyList,
                _ => return None,
            };
            match generic.args.as_slice() {
                [value] => Some((form, None, value.clone())),
                [key, value] if !form.is_list() => Some((form, Some(key.clone()), value.clone())),
                _ => None,
            }
        }
        TypeKind::Array(element) => Some((ArrayForm::Array, None, element.clone())),
        TypeKind::Named(name) => {
            let form = match name.to_ascii_lowercase().as_str() {
                "array" => ArrayForm::Array,
                "non-empty-array" => ArrayForm::NonEmptyArray,
                "list" => ArrayForm::List,
                "non-empty-list" => ArrayForm::NonEmptyList,
                _ => return None,
            };
            Some((form, None, PhpType::mixed()))
        }
        _ => None,
    }
}

/// `array_count_values()`: how often each int and string value occurs,
/// keyed by the value. PHP skips (with a warning) every other value, so an
/// array of only those counts nothing.
fn array_count_values_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let input = args.arg_raw_type(0)?;
    let (values, non_empty) = match input.kind() {
        TypeKind::ArrayShape(entries, _) => {
            let counted = |value: &PhpType| value.is_int_subtype() || value.is_string_subtype();
            let non_empty = entries
                .iter()
                .any(|entry| !entry.optional && counted(&entry.value_type));
            let values: Vec<PhpType> = entries.iter().map(|e| e.value_type.clone()).collect();
            (PhpType::union(values), non_empty)
        }
        _ => {
            let (form, _, value) = generic_array_parts(&input)?;
            (value, form.is_non_empty())
        }
    };
    let mut kept: Vec<PhpType> = Vec::new();
    let mut dropped = false;
    for member in values.union_members() {
        if member.is_int_subtype() || member.is_string_subtype() {
            kept.push(member.clone());
        } else if member.is_mixed() || member.is_array_key() || member.is_named_ci("scalar") {
            return None;
        } else {
            dropped = true;
        }
    }
    if kept.is_empty() {
        return Some(PhpType::array_shape(Vec::new()));
    }
    let key = super::array_shape_writes::normalize_array_key_type_keeping_literals(
        &PhpType::union(kept),
    )?;
    let non_empty = non_empty && (!dropped || matches!(input.kind(), TypeKind::ArrayShape(..)));
    let name = if non_empty {
        "non-empty-array"
    } else {
        "array"
    };
    Some(PhpType::generic(
        name,
        vec![key, PhpType::int_range("1", "max")],
    ))
}

/// `count($array)` of an array whose size its type fixes: the number of
/// entries of a shape, or the range its alternatives and optional entries
/// span.
/// `None` for anything else, which keeps the stub's `int<0, max>`.
///
/// A mode other than a written `COUNT_NORMAL` may count recursively, which
/// adds the entries of nested arrays, so it gives the shape's size only
/// when no entry can hold one.
fn count_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if args.is_spread(0) || args.is_named(0) || args.is_spread(1) || args.is_named(1) {
        return None;
    }
    let recursive =
        args.has_arg(1) && !matches!(args.arg_atom_text(1).as_deref(), Some("COUNT_NORMAL" | "0"));
    let raw = args.arg_raw_type(0)?;
    // The fewest and the most entries each alternative holds, the most
    // unbounded for an array that may hold any number.
    let mut sizes: Vec<(usize, Option<usize>)> = Vec::new();
    for member in raw.union_members() {
        // An unsealed shape holds the entries it requires and any number
        // beyond them.
        if let Some(parts) = member.shape_parts()
            && let Some((_, tail_value)) = parts.tail
        {
            if recursive
                && (!is_never_an_array(tail_value)
                    || parts
                        .entries
                        .iter()
                        .any(|entry| !is_never_an_array(&entry.value_type)))
            {
                return None;
            }
            let required = parts.entries.iter().filter(|entry| !entry.optional).count();
            sizes.push((required, None));
            continue;
        }
        if let TypeKind::ArrayShape(entries, _) = member.kind() {
            if recursive
                && entries
                    .iter()
                    .any(|entry| !is_never_an_array(&entry.value_type))
            {
                return None;
            }
            let required = entries.iter().filter(|entry| !entry.optional).count();
            sizes.push((required, Some(entries.len())));
        } else if member.is_array_like() && !member.is_object_like() {
            sizes.push((usize::from(member.is_provably_non_empty()), None));
        } else {
            return None;
        }
    }
    let min = sizes.iter().map(|(min, _)| *min).min()?;
    let max = sizes
        .iter()
        .map(|(_, max)| *max)
        .try_fold(0, |most, max| max.map(|max| most.max(max)));
    match max {
        Some(max) if max == min => Some(PhpType::literal_int(min.to_string())),
        Some(max) => Some(PhpType::int_range(min.to_string(), max.to_string())),
        // An array that may be empty and may hold any number of entries
        // counts what the stub already says.
        None if min == 0 => None,
        None => Some(PhpType::int_range(min.to_string(), "max")),
    }
}

/// Whether no value of `ty` is an array, so a recursive `count()` skips it.
pub(in crate::type_engine) fn is_never_an_array(ty: &PhpType) -> bool {
    ty.union_members().iter().all(|member| {
        member.is_int_subtype()
            || member.is_string_subtype()
            || member.is_float()
            || matches!(member.as_literal(), Some(LiteralValue::Float(_)))
            || member.is_bool()
            || member.is_true()
            || member.is_false()
            || member.is_null()
            // `count()` does not look inside an object, `Countable` or not.
            || (member.is_object_like() && !member.is_array_like() && !member.is_iterable())
    })
}

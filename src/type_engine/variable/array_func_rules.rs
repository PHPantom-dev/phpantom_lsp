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

use crate::php_type::{
    KeyOrder, LiteralValue, PhpType, ShapeEntry, TypeKind, canonical_int_key, is_array_like_name,
};

use super::{ARRAY_ELEMENT_FUNCS, ARRAY_PRESERVING_FUNCS};

mod column;
mod filter;
mod map;
mod merge;
mod range;
mod slice;
mod splice;

use column::array_column_type;
use filter::{
    callback_guard_names, filter_callback_narrowing, filter_callback_type, filter_element_type,
    filter_shape_type, filtered_container,
};
use map::array_map_type;
use merge::{array_intersect_key_type, array_merge_type, array_replace_type, replace_family_type};
use slice::{array_chunk_type, array_reverse_type, array_slice_type};

pub(crate) use filter::with_element_type;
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
    fn same_arg_expression(&self, a: usize, b: usize) -> bool {
        a != self.index && b != self.index && self.args.same_arg_expression(a, b)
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

/// How many alternatives an `array_sum()`/`array_product()` total may carry
/// while a shape is worked through entry by entry.
const MAX_TOTAL_ALTERNATIVES: usize = 32;

/// `array_sum()` / `array_product()`: the total of the array's values, worked
/// out with the arithmetic `+` / `*` performs, so the declared `int|float`
/// narrows as far as the values decide it. `None` for an array whose values
/// say nothing the declared type does not.
fn array_arithmetic_type(raw: &PhpType, product: bool) -> Option<PhpType> {
    // An array nobody typed the elements of decides neither half, and the
    // sum is then exactly what adding two `mixed` values is: the pair,
    // benevolent, because it is a gap in what the code said rather than a
    // value measured to be two things. Enforcing both halves reported
    // `array_sum($bytes)` handed to an `int` parameter as a mismatch on code
    // that is fine. PHPStan reaches the same answer by summing the element
    // type with itself.
    let undecided = || {
        Some(PhpType::benevolent(PhpType::union(vec![
            PhpType::int(),
            PhpType::float(),
        ])))
    };
    let mut results: Vec<PhpType> = Vec::new();
    for array in raw.union_members() {
        let total = if matches!(
            array.kind(),
            TypeKind::ArrayShape(..) | TypeKind::ListShape(_)
        ) {
            shape_total(array, product)?
        } else {
            let Some(element) = array.iterable_element_type() else {
                return undecided();
            };
            if element.union_members().iter().any(|m| m.is_mixed()) {
                return undecided();
            }
            element_total(&element, array.is_provably_non_empty(), product)?
        };
        if !results.contains(&total) {
            results.push(total);
        }
    }
    (!results.is_empty()).then(|| PhpType::union(results))
}

/// The total of a shape, each entry combined with the running total one
/// alternative at a time (so `array{1, 2|3.4}` sums to `3|4.4`), an optional
/// entry counted both present and absent.
fn shape_total(shape: &PhpType, product: bool) -> Option<PhpType> {
    use super::rhs_resolution::{ArithmeticOpKind, infer_arithmetic_result_type};
    use crate::types::ResolvedType;

    let (op, identity) = if product {
        (ArithmeticOpKind::Multiplication, "1")
    } else {
        (ArithmeticOpKind::Addition, "0")
    };
    let mut totals = vec![PhpType::literal_int(identity)];
    for entry in shape.shape_entries()? {
        let mut next: Vec<PhpType> = Vec::new();
        if entry.optional {
            next.clone_from(&totals);
        }
        for value in entry.value_type.union_members() {
            let value = [ResolvedType::from_type_string(value.clone())];
            for total in &totals {
                let total = [ResolvedType::from_type_string(total.clone())];
                let combined = infer_arithmetic_result_type(&total, &value, op);
                for member in combined.union_members() {
                    if !next.contains(member) {
                        next.push(member.clone());
                    }
                }
            }
        }
        if next.len() > MAX_TOTAL_ALTERNATIVES {
            return None;
        }
        totals = next;
    }
    Some(PhpType::union(totals))
}

/// The total of an array known only by its element type.
///
/// A sum of integers stays on the side of zero its elements are on: adding
/// any number of `int<1, max>` gives `int<0, max>`, or `int<1, max>` when
/// there is at least one. An array that may be empty sums to `0`, which an
/// all-`float` array otherwise never produces. A product of integers is an
/// integer and a product of floats a float.
fn element_total(element: &PhpType, non_empty: bool, product: bool) -> Option<PhpType> {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    let mut ints: Vec<IntInterval> = Vec::new();
    let mut has_float = false;
    for member in element.union_members() {
        if member.is_float() || member.is_float_subtype() {
            has_float = true;
        } else {
            ints.push(IntInterval::of_operand(member)?);
        }
    }
    let mut parts: Vec<PhpType> = Vec::new();
    if product {
        if has_float && !ints.is_empty() {
            return None;
        }
        parts.push(if has_float {
            PhpType::float()
        } else {
            PhpType::int()
        });
        return Some(PhpType::union(parts));
    }
    if ints.is_empty() {
        if !non_empty {
            parts.push(PhpType::literal_int("0"));
        }
    } else {
        let hull = IntInterval::hull_of(&ints);
        let edge = |bound: Option<i64>, toward_zero: bool| match bound {
            Some(bound) if toward_zero => Some(if non_empty { bound } else { 0 }),
            _ => None,
        };
        parts.push(
            IntInterval {
                min: edge(hull.min, hull.min.is_some_and(|min| min >= 0)),
                max: edge(hull.max, hull.max.is_some_and(|max| max <= 0)),
            }
            .into_type(),
        );
    }
    if has_float {
        parts.push(PhpType::float());
    }
    Some(PhpType::union(parts))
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

/// What `array_find()` returns when its callback narrows the value it is
/// handed: the accepted part of each element, or `null` when nothing
/// matches. `None` when the callback says nothing about the value.
///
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

/// The function a callable string names (`'intval'`, `"\\strlen"`), with
/// any leading namespace separator stripped.
///
/// PHP resolves a callable string against the global namespace, ignoring
/// the calling file's `use` table, so the name needs no further
/// qualification. Returns `None` for anything that is not a plain quoted
/// name: a `'Foo::bar'` string or a `[$obj, 'method']` pair names a method,
/// which the callers here do not resolve.
pub(in crate::type_engine) fn callable_string_function_name(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .or_else(|| {
            trimmed
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
        })?;
    let name = inner.trim_start_matches('\\');
    let is_name = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '\\');
    is_name.then_some(name)
}

/// An arrow function that passes its `arity` parameters on to the callable
/// written as `callback`, so a callback that names a function or method
/// instead of spelling out a closure can be resolved as the call it stands
/// for: `'strval'` becomes `fn ($a) => \strval($a)`, `[$this, 'm']`
/// becomes `fn ($a) => $this->m($a)`, `self::m(...)` becomes
/// `fn ($a) => self::m($a)`.
///
/// `None` for a closure literal and any other expression, including a
/// variable holding a callable.
pub(in crate::type_engine) fn callable_invocation_arrow(
    callback: &str,
    arity: usize,
) -> Option<String> {
    let callee = named_callable_callee(callback)?;
    let params: Vec<String> = (0..arity).map(|i| format!("$__phpantom_cb{i}")).collect();
    let params = params.join(", ");
    Some(format!("fn ({params}) => {callee}({params})"))
}

/// The callee a callable that names a function or method is called through,
/// as source text: `'strval'` is `\strval`, `[$this, 'm']` is `$this->m`,
/// `self::m(...)` is `self::m`.
///
/// `None` for a closure literal and any other expression, including a
/// variable holding a callable.
pub(crate) fn named_callable_callee(callback: &str) -> Option<String> {
    // A string callable may write its namespace separators escaped
    // (`'App\\make'`), which name the same function.
    let unescape = |name: &str| name.replace(r"\\", r"\");
    let callback = callback.trim();
    if let Some(prefix) = callback.strip_suffix("(...)") {
        // A closure literal invoked as a first-class callable is not a
        // name, and neither is anything `new` builds.
        if prefix.trim_start().starts_with(['(', '[']) {
            return None;
        }
        Some(prefix.trim_end().to_string())
    } else if let Some(name) = callable_string_function_name(callback) {
        Some(format!(r"\{}", unescape(name).trim_start_matches('\\')))
    } else if let Some((class, method)) = callable_string_static_method(callback) {
        Some(format!(
            r"\{}::{method}",
            unescape(class).trim_start_matches('\\')
        ))
    } else {
        array_callable_callee(callback)
    }
}

/// The class and method a `'Class::method'` callable string names.
fn callable_string_static_method(text: &str) -> Option<(&str, &str)> {
    let inner = text
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .or_else(|| {
            text.strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
        })?;
    let (class, method) = inner.split_once("::")?;
    let class = class.trim_start_matches('\\');
    let is_ident = |s: &str, allow_sep: bool| {
        !s.is_empty()
            && !s.starts_with(|c: char| c.is_ascii_digit())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || (allow_sep && c == '\\'))
    };
    (is_ident(class, true) && is_ident(method, false)).then_some((class, method))
}

/// The callee an array callable (`[$obj, 'method']`, `[Foo::class,
/// 'method']`, `['Foo', 'method']`, `[__CLASS__, 'method']`) calls,
/// written so a call can be appended: `$obj->method`, `Foo::method`.
fn array_callable_callee(text: &str) -> Option<String> {
    let inner = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .or_else(|| {
            let rest = text
                .get(..5)?
                .eq_ignore_ascii_case("array")
                .then(|| &text[5..])?;
            rest.trim_start()
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
        })?;
    let parts = crate::text_scan::split_top_level_commas(inner);
    let parts: Vec<&str> = parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect();
    let [receiver, method] = parts.as_slice() else {
        return None;
    };
    let method = callable_string_function_name(method).filter(|m| !m.contains('\\'))?;
    let is_var = |s: &str| {
        s.strip_prefix('$').is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    };
    if is_var(receiver) {
        return Some(format!("{receiver}->{method}"));
    }
    if receiver.eq_ignore_ascii_case("__CLASS__") {
        return Some(format!("self::{method}"));
    }
    if let Some(class) = receiver
        .strip_suffix("::class")
        .filter(|class| !class.is_empty() && !class.contains(['$', '(', ' ']))
    {
        return Some(format!("{class}::{method}"));
    }
    let class = callable_string_function_name(receiver)?.replace(r"\\", r"\");
    Some(format!(r"\{}::{method}", class.trim_start_matches('\\')))
}

/// A single array shape's entries with every key spelled out, the
/// positional ones numbered the way PHP numbers them (one past the
/// largest integer key so far).
///
/// `None` for anything but a single shape: a union of shapes, a nullable
/// one, or a generic array has no one entry list to walk.
pub(in crate::type_engine) fn explicit_key_shape_entries(ty: &PhpType) -> Option<Vec<ShapeEntry>> {
    let TypeKind::ArrayShape(entries, _) = ty.kind() else {
        return None;
    };
    let mut next_index: i64 = 0;
    Some(
        entries
            .iter()
            .map(|entry| {
                let key = match &entry.key {
                    Some(key) => {
                        if let Some(n) = canonical_int_key(key) {
                            next_index = next_index.max(n + 1);
                        }
                        key.clone()
                    }
                    None => {
                        let key = next_index.to_string();
                        next_index += 1;
                        key
                    }
                };
                ShapeEntry {
                    key: Some(key),
                    ..entry.clone()
                }
            })
            .collect(),
    )
}

/// The positions of an array shape whose keys may come in any order (see
/// [`KeyOrder`]), as entries keyed `0, 1, 2, …`: any of the shape's
/// entries can sit at any of them, so each holds `value` of every entry.
/// The positions up to the number of required entries are filled, the
/// others may be.
///
/// A function that renumbers the keys only sees the values by position, so
/// it reads these in place of the entries.
pub(in crate::type_engine) fn position_slots(
    entries: &[ShapeEntry],
    value: impl Fn(&ShapeEntry) -> PhpType,
) -> Vec<ShapeEntry> {
    let required = entries.iter().filter(|entry| !entry.optional).count();
    let any = PhpType::join_runtime_value_types(entries.iter().map(value).collect());
    (0..entries.len())
        .map(|position| ShapeEntry {
            key: Some(position.to_string()),
            value_type: any.clone(),
            optional: position >= required,
        })
        .collect()
}

/// [`explicit_key_shape_entries`] as a function that renumbers every key
/// sees them: a shape whose keys may come in any order gives its
/// [`position_slots`].
fn renumbered_shape_entries(ty: &PhpType) -> Option<Vec<ShapeEntry>> {
    let entries = explicit_key_shape_entries(ty)?;
    Some(if ty.has_unknown_key_order() {
        position_slots(&entries, |entry| entry.value_type.clone())
    } else {
        entries
    })
}

/// How many distinct keys a key union read off a shape may carry.
///
/// A literal array with more entries than this is a data table rather than
/// a set of cases a caller tells apart, and the union's pairwise absorption
/// is quadratic in its member count.
const MAX_KEY_ALTERNATIVES: usize = 32;

/// The keys of every alternative of an array-shape type, each as the
/// literal PHP stores it and paired with whether its entry is optional.
///
/// `None` unless every alternative is a single array shape whose keys can be
/// spelled as literals. A class-constant key other than `Foo::class` only
/// records the constant's name, not the value it stands for.
fn shape_key_alternatives(ty: &PhpType) -> Option<Vec<Vec<(PhpType, bool)>>> {
    ty.union_members()
        .into_iter()
        .map(|member| {
            explicit_key_shape_entries(member)?
                .into_iter()
                .map(|entry| {
                    let literal = crate::php_type::shape_key_literal(entry.key.as_deref()?)?;
                    Some((literal, entry.optional))
                })
                .collect()
        })
        .collect()
}

/// The union of `members`, or `None` when there are none or too many.
fn literal_key_union(members: impl IntoIterator<Item = PhpType>) -> Option<PhpType> {
    let mut distinct: Vec<PhpType> = Vec::new();
    for member in members {
        if !distinct.contains(&member) {
            if distinct.len() == MAX_KEY_ALTERNATIVES {
                return None;
            }
            distinct.push(member);
        }
    }
    match distinct.len() {
        0 => None,
        1 => distinct.pop(),
        _ => Some(PhpType::union(distinct)),
    }
}

/// `array_keys()` of an array shape, keeping the literal keys.
///
/// Without a search value every key comes back in order, so a shape whose
/// entries are all present gives a shape of its keys. A search value keeps
/// only some of them, and an optional entry leaves the position of every
/// later key open, so either gives a list of the possible keys instead.
fn shape_keys_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let input = args.arg_raw_type(0)?;
    let members = input.union_members();
    let alternatives = shape_key_alternatives(&input)?;
    let searched = args.has_arg(1);
    let mut results: Vec<PhpType> = Vec::new();
    for (member, keys) in members.iter().zip(alternatives) {
        let result = if keys.is_empty() {
            PhpType::array_shape(Vec::new())
        } else if !searched && member.has_unknown_key_order() {
            // Each position holds any of the keys.
            let any_key = literal_key_union(keys.iter().map(|(key, _)| key.clone()))?;
            let entries: Vec<ShapeEntry> = keys
                .iter()
                .map(|(_, optional)| ShapeEntry {
                    key: None,
                    value_type: any_key.clone(),
                    optional: *optional,
                })
                .collect();
            renumbered_list(&position_slots(&entries, |entry| entry.value_type.clone()))
        } else if !searched && keys.iter().all(|(_, optional)| !optional) {
            PhpType::array_shape(
                keys.into_iter()
                    .map(|(key, _)| ShapeEntry {
                        key: None,
                        value_type: key,
                        optional: false,
                    })
                    .collect(),
            )
        } else {
            PhpType::list(literal_key_union(keys.into_iter().map(|(key, _)| key))?)
        };
        if !results.contains(&result) {
            results.push(result);
        }
    }
    match results.len() {
        1 => results.pop(),
        _ => Some(PhpType::union(results)),
    }
}

/// `array_key_first()` (`first`) or `array_key_last()` of an array shape.
///
/// The answer is the key of the first entry from that end that is certainly
/// present, or of any optional entry before it. A shape whose entries may
/// all be missing may be empty, which answers `null`.
fn shape_end_key_type(raw: &PhpType, first: bool) -> Option<PhpType> {
    let mut keys: Vec<PhpType> = Vec::new();
    let members = raw.union_members();
    for (member, mut alternative) in members.iter().zip(shape_key_alternatives(raw)?) {
        // Any key of a shape that does not know their order can be at
        // either end.
        let unordered = member.has_unknown_key_order();
        if !first {
            alternative.reverse();
        }
        let mut present = false;
        for (key, optional) in alternative {
            keys.push(key);
            if !optional {
                present = true;
                if !unordered {
                    break;
                }
            }
        }
        if !present {
            keys.push(PhpType::null());
        }
    }
    literal_key_union(keys)
}

/// The shape key a literal int or string is stored under, with a decimal
/// integer string cast to the integer the way PHP casts an array key.
fn literal_array_key(ty: &PhpType) -> Option<String> {
    match ty.as_literal()? {
        literal @ LiteralValue::Int(_) => Some(literal.parse_i64()?.to_string()),
        literal @ LiteralValue::String(_) => {
            let content = literal.string_content()?;
            if let Some(n) = canonical_int_key(&content) {
                return Some(n.to_string());
            }
            // A key spelled like a class constant would be read back as one.
            (!content.contains("::")).then(|| content.into_owned())
        }
        LiteralValue::Float(_) => None,
    }
}

/// `entries`, all int-keyed, renumbered from zero in order.
///
/// With every entry there this is the same shape keyed `0, 1, 2, …`. An
/// optional entry leaves which value lands at each later position open:
/// position `k` holds any entry that has at most `k` required entries
/// before it, and is there for certain only when more than `k` entries are
/// required.
fn renumbered_list(entries: &[ShapeEntry]) -> PhpType {
    if entries.iter().all(|e| !e.optional) {
        return PhpType::array_shape(
            entries
                .iter()
                .map(|e| ShapeEntry {
                    key: None,
                    value_type: e.value_type.clone(),
                    optional: false,
                })
                .collect(),
        );
    }
    let mut required_before = Vec::with_capacity(entries.len());
    let mut required = 0;
    for entry in entries {
        required_before.push(required);
        required += usize::from(!entry.optional);
    }
    let positions = (0..entries.len()).map(|k| {
        let candidates: Vec<PhpType> = (k..entries.len())
            .filter(|&j| required_before[j] <= k)
            .map(|j| entries[j].value_type.clone())
            .collect();
        ShapeEntry {
            key: Some(k.to_string()),
            value_type: PhpType::union(candidates),
            optional: required <= k,
        }
    });
    PhpType::list_shape(positions.collect())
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

/// `array_keys($array)` (`keys`) or `array_values($array)` of a generic
/// array: a list of its keys or values, non-empty when the array is. A
/// list's keys count up from zero.
fn keys_or_values_list(args: &dyn ArrayFuncArgs, keys: bool) -> Option<PhpType> {
    if args.is_spread(0) || args.is_named(0) {
        return None;
    }
    let input = args.arg_raw_type(0)?;
    let (form, key, value) = generic_array_parts(&input)?;
    let element = if keys {
        if form.is_list() {
            list_keys(&input)
        } else {
            match key {
                // `array-key` already names what a key can be.
                Some(key) if key.is_array_key() => key,
                Some(key) => {
                    super::array_shape_writes::normalize_array_key_type_keeping_literals(&key)?
                }
                None => return None,
            }
        }
    } else {
        value
    };
    // A bare `list` stays bare; PHPStan spells the values of a bare `array`
    // out as `list<mixed>`.
    let list = if element.is_mixed() && form.is_list() && matches!(input.kind(), TypeKind::Named(_))
    {
        PhpType::named(crate::atom::atom("list"))
    } else {
        PhpType::list(element)
    };
    Some(if form.is_non_empty() {
        list.non_empty_array_form()
    } else {
        list
    })
}

/// `array_values()` of a shape, or a union of shapes: each one's entries
/// renumbered from zero, a position after an optional entry taking every
/// value that can land there.
fn shape_values_list(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if args.is_spread(0) || args.is_named(0) {
        return None;
    }
    let input = args.arg_raw_type(0)?;
    let lists = input
        .union_members()
        .iter()
        .map(|member| renumbered_shape_entries(member).map(|entries| renumbered_list(&entries)))
        .collect::<Option<Vec<_>>>()?;
    Some(PhpType::union(lists))
}

/// The keys of a list: `0, 1, 2, …`, as far as it is known to reach.
fn list_keys(list: &PhpType) -> PhpType {
    list.list_key_type()
        .cloned()
        .unwrap_or_else(|| PhpType::int_range("0", "max"))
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

/// `CASE_LOWER` and `CASE_UPPER`.
const CASE_LOWER: i64 = 0;
const CASE_UPPER: i64 = 1;

/// `array_change_key_case()`: the same entries with every string key
/// lower- or upper-cased.
///
/// A mode that may be either gives the keys of both. `None` when two keys
/// of a shape would collide, or the input is not an array this reads.
fn array_change_key_case_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let modes: Vec<i64> = if args.has_arg(1) {
        match args.arg_atom_text(1).as_deref() {
            Some("CASE_LOWER") => vec![CASE_LOWER],
            Some("CASE_UPPER") => vec![CASE_UPPER],
            _ => match args
                .arg_raw_type(1)
                .as_ref()
                .and_then(|t| t.as_literal()?.parse_i64())
            {
                Some(mode @ (CASE_LOWER | CASE_UPPER)) => vec![mode],
                _ => vec![CASE_LOWER, CASE_UPPER],
            },
        }
    } else {
        vec![CASE_LOWER]
    };
    let input = args.arg_raw_type(0)?;
    if let TypeKind::ArrayShape(..) = input.kind() {
        let entries = explicit_key_shape_entries(&input)?;
        if let [mode] = modes.as_slice() {
            let mut changed: Vec<ShapeEntry> = Vec::with_capacity(entries.len());
            for entry in entries {
                let key = entry.key.as_deref()?;
                let key = if canonical_int_key(key).is_some() {
                    key.to_string()
                } else {
                    change_case(key, *mode)
                };
                if changed
                    .iter()
                    .any(|e| e.key.as_deref() == Some(key.as_str()))
                {
                    return None;
                }
                changed.push(ShapeEntry {
                    key: Some(key),
                    ..entry
                });
            }
            return Some(shape_with_implicit_keys(changed));
        }
        let non_empty = entries.iter().any(|entry| !entry.optional);
        let mut keys: Vec<PhpType> = Vec::new();
        for entry in &entries {
            let key = crate::php_type::shape_key_literal(entry.key.as_deref()?)?;
            for &mode in &modes {
                let changed = change_key_type_case(&key, mode)?;
                if !keys.contains(&changed) {
                    keys.push(changed);
                }
            }
        }
        let values =
            PhpType::join_runtime_value_types(entries.into_iter().map(|e| e.value_type).collect());
        let name = if non_empty {
            "non-empty-array"
        } else {
            "array"
        };
        return Some(PhpType::generic(
            name,
            vec![literal_key_union(keys)?, values],
        ));
    }
    let (form, key, value) = generic_array_parts(&input)?;
    let Some(key) = key else {
        return Some(input);
    };
    let mut keys: Vec<PhpType> = Vec::new();
    for &mode in &modes {
        let changed = if let [_] = modes.as_slice() {
            change_key_type_case(&key, mode)?
        } else {
            unknown_case_key_type(&key)?
        };
        if !keys.contains(&changed) {
            keys.push(changed);
        }
    }
    Some(PhpType::generic(
        form.name(form.is_non_empty()),
        vec![PhpType::union(keys), value],
    ))
}

fn change_case(key: &str, mode: i64) -> String {
    // PHP changes the case of ASCII letters only.
    if mode == CASE_UPPER {
        key.to_ascii_uppercase()
    } else {
        key.to_ascii_lowercase()
    }
}

/// A key type with its strings in the case `mode` asks for: a literal is
/// recased, and any other string keeps its emptiness but takes the case.
fn change_key_type_case(key: &PhpType, mode: i64) -> Option<PhpType> {
    let case = if mode == CASE_UPPER {
        "uppercase-string"
    } else {
        "lowercase-string"
    };
    let members: Vec<PhpType> = key
        .union_members()
        .into_iter()
        .map(|member| {
            if member.is_int_subtype() {
                return Some(member.clone());
            }
            if let Some(content) = member.as_literal().and_then(|l| l.string_content()) {
                return Some(PhpType::literal_string_value(change_case(&content, mode)));
            }
            if member.is_array_key() {
                return Some(PhpType::union(vec![
                    PhpType::int(),
                    PhpType::named(crate::atom::atom(case)),
                ]));
            }
            if !member.is_string_subtype() {
                return None;
            }
            let mut parts: Vec<PhpType> = string_emptiness(member).into_iter().collect();
            parts.push(PhpType::named(crate::atom::atom(case)));
            Some(if parts.len() == 1 {
                parts.pop()?
            } else {
                PhpType::intersection(parts)
            })
        })
        .collect::<Option<_>>()?;
    Some(PhpType::union(members))
}

/// A key type whose strings may come out in either case: a literal gives
/// both spellings, and any other string keeps only its emptiness.
fn unknown_case_key_type(key: &PhpType) -> Option<PhpType> {
    let mut members: Vec<PhpType> = Vec::new();
    for member in key.union_members() {
        if member.is_int_subtype() || member.is_array_key() {
            members.push(member.clone());
        } else if member.as_literal().is_some() {
            for mode in [CASE_LOWER, CASE_UPPER] {
                members.push(change_key_type_case(member, mode)?);
            }
        } else if member.is_string_subtype() {
            members.push(string_emptiness(member).unwrap_or_else(PhpType::string));
        } else {
            return None;
        }
    }
    Some(PhpType::union(members))
}

/// `non-falsy-string` or `non-empty-string` when a string type promises
/// it, which changing the case of its letters keeps.
fn string_emptiness(ty: &PhpType) -> Option<PhpType> {
    let names = ["non-falsy-string", "truthy-string", "non-empty-string"];
    let has = |name: &str| match ty.kind() {
        TypeKind::Named(n) => {
            n.eq_ignore_ascii_case(name)
                || (name == "non-empty-string"
                    && (n.eq_ignore_ascii_case("non-empty-lowercase-string")
                        || n.eq_ignore_ascii_case("non-empty-uppercase-string")))
        }
        TypeKind::Intersection(members) => members
            .iter()
            .any(|m| matches!(m.kind(), TypeKind::Named(n) if n.eq_ignore_ascii_case(name))),
        _ => false,
    };
    if has(names[0]) || has(names[1]) {
        Some(PhpType::named(crate::atom::atom("non-falsy-string")))
    } else if has(names[2]) {
        Some(PhpType::non_empty_string())
    } else {
        None
    }
}

/// `array_pad($array, $length, $value)`: the array with `$value` added as
/// needed, under new int keys. A length other than zero always leaves an
/// entry.
fn array_pad_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let input = args.arg_raw_type(0)?;
    let pad = args.arg_raw_type(2)?;
    let (form, key, value) = generic_array_parts(&input.generalized_array())?;
    let non_zero = args.arg_raw_type(1).is_some_and(|length| {
        length
            .union_members()
            .into_iter()
            .all(|member| member.is_subtype_of(&PhpType::parse("positive-int|negative-int")))
    });
    let value = PhpType::join_runtime_value_types(vec![value, pad]);
    let non_empty = form.is_non_empty() || non_zero;
    if form.is_list() {
        return Some(PhpType::generic(form.name(non_empty), vec![value]));
    }
    let key = key.unwrap_or_else(|| PhpType::union(vec![PhpType::int(), PhpType::string()]));
    let key = PhpType::join_runtime_value_types(vec![key, PhpType::int()]);
    Some(PhpType::generic(form.name(non_empty), vec![key, value]))
}

/// How many alternative pairs of shapes `array_combine()` folds before it
/// falls back to the arrays' element types.
const MAX_COMBINED_SHAPES: usize = 16;

/// `array_combine($keys, $values)`: each value under the key at the same
/// position.
///
/// Two constant arrays give a shape for every pair of their alternatives
/// whose lengths agree; PHP throws a `ValueError` for any other pair, so
/// none agreeing gives `never`. Anything else gives an array keyed by what
/// `$keys` holds.
fn array_combine_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let keys = args.arg_raw_type(0)?;
    let values = args.arg_raw_type(1)?;
    if keys.is_mixed() || values.is_mixed() {
        return Some(PhpType::array());
    }
    let shape_entries = |ty: &PhpType| -> Option<Vec<Vec<ShapeEntry>>> {
        ty.union_members()
            .into_iter()
            .map(|member| match member.kind() {
                TypeKind::ArrayShape(entries, order) if entries.iter().all(|e| !e.optional) => {
                    // The keys and values pair up by position.
                    Some(match order {
                        KeyOrder::Listed => entries.to_vec(),
                        KeyOrder::Unknown => {
                            position_slots(entries, |entry| entry.value_type.clone())
                        }
                    })
                }
                _ => None,
            })
            .collect()
    };
    if let (Some(key_shapes), Some(value_shapes)) = (shape_entries(&keys), shape_entries(&values))
        && key_shapes.len() * value_shapes.len() <= MAX_COMBINED_SHAPES
        && let Some(combined) = combine_shapes(&key_shapes, &value_shapes, args)
    {
        return Some(combined);
    }
    let key = fill_key_type(&keys.iterable_element_type()?, args)?;
    if key.is_never() {
        return None;
    }
    let value = values.iterable_element_type()?;
    let name = if keys.is_provably_non_empty() {
        "non-empty-array"
    } else {
        "array"
    };
    Some(PhpType::generic(name, vec![key, value]))
}

/// One shape per pair of key and value alternatives of the same length, or
/// `None` when a key cannot be read as one literal. A pair with a key that
/// cannot be converted to one (an object without `__toString()`) throws,
/// and contributes nothing.
fn combine_shapes(
    key_shapes: &[Vec<ShapeEntry>],
    value_shapes: &[Vec<ShapeEntry>],
    args: &dyn ArrayFuncArgs,
) -> Option<PhpType> {
    let mut results: Vec<PhpType> = Vec::new();
    for keys in key_shapes {
        'pairs: for values in value_shapes
            .iter()
            .filter(|values| values.len() == keys.len())
        {
            let mut combined: Vec<ShapeEntry> = Vec::new();
            for (key, value) in keys.iter().zip(values) {
                let key = fill_key_type(&key.value_type, args)?;
                if key.is_never() {
                    continue 'pairs;
                }
                let key = literal_array_key(&key)?;
                match combined.iter_mut().find(|e| e.key.as_deref() == Some(&key)) {
                    Some(existing) => existing.value_type = value.value_type.clone(),
                    None => combined.push(ShapeEntry {
                        key: Some(key),
                        value_type: value.value_type.clone(),
                        optional: false,
                    }),
                }
            }
            let shape = shape_with_implicit_keys(combined);
            if !results.contains(&shape) {
                results.push(shape);
            }
        }
    }
    Some(if results.is_empty() {
        PhpType::never()
    } else {
        PhpType::union(results)
    })
}

/// `array_fill_keys($keys, $value)`: `$value` under each of the keys.
///
/// A constant array of keys gives a shape, one per alternative of a union
/// of shapes, with a key optional when its entry is or when the entry may
/// hold one of several keys. A key that is not one literal (an object
/// whose `__toString()` returns a plain `string`) gives the generic array
/// keyed by what the keys convert to.
fn array_fill_keys_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let keys = args.arg_raw_type(0)?;
    let value = args.arg_raw_type(1)?;
    if keys
        .union_members()
        .iter()
        .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
        && let Some(shapes) = keys
            .union_members()
            .into_iter()
            .map(|member| fill_keys_shape(member, &value, args))
            .collect::<Option<Vec<_>>>()
    {
        let mut unique: Vec<PhpType> = Vec::with_capacity(shapes.len());
        for shape in shapes {
            if !unique.contains(&shape) {
                unique.push(shape);
            }
        }
        return Some(PhpType::union(unique));
    }
    let (form, _, element) = generic_array_parts(&keys.generalized_array())?;
    let key = fill_key_type(&element, args)?;
    if key.is_never() {
        return None;
    }
    let name = if form.is_non_empty() || keys.is_provably_non_empty() {
        "non-empty-array"
    } else {
        "array"
    };
    Some(PhpType::generic(name, vec![key, value]))
}

fn fill_keys_shape(keys: &PhpType, value: &PhpType, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, _) = keys.kind() else {
        return None;
    };
    let mut filled: Vec<ShapeEntry> = Vec::new();
    for entry in entries.iter() {
        let members = entry.value_type.union_members();
        let optional = entry.optional || members.len() > 1;
        for member in members {
            let key = fill_key_type(member, args)?;
            // A key that cannot be converted throws; when it is the only
            // thing the entry can hold, so does the whole call.
            if key.is_never() {
                if !optional {
                    return Some(PhpType::never());
                }
                continue;
            }
            let key = literal_array_key(&key)?;
            match filled.iter_mut().find(|e| e.key.as_deref() == Some(&key)) {
                Some(existing) => existing.optional &= optional,
                None => filled.push(ShapeEntry {
                    key: Some(key),
                    value_type: value.clone(),
                    optional,
                }),
            }
        }
    }
    Some(shape_with_implicit_keys(filled))
}

/// The key `array_fill_keys()` stores a value of type `ty` under: an int
/// as itself, anything else as the string it converts to, which PHP then
/// stores as an int when it is a decimal integer, and an object as what
/// its `__toString()` returns. `never` when no member can be converted,
/// `None` for a type whose string form cannot be told.
fn fill_key_type(ty: &PhpType, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let members: Vec<PhpType> = ty
        .union_members()
        .into_iter()
        .map(|member| {
            if member.is_int_subtype() {
                return Some(vec![member.clone()]);
            }
            if member.is_true() {
                return Some(vec![PhpType::literal_int("1")]);
            }
            if member.is_false() || member.is_null() {
                return Some(vec![PhpType::literal_string_value("")]);
            }
            if member.is_bool() {
                return Some(vec![
                    PhpType::literal_string_value(""),
                    PhpType::literal_int("1"),
                ]);
            }
            if let Some(value) = member.as_literal().and_then(|l| l.parse_f64()) {
                // Small values print the same in Rust as in PHP; larger
                // ones switch to PHP's exponent form.
                if !value.is_finite() || value.abs() >= 1e15 {
                    return None;
                }
                let text = format!("{value}");
                return Some(vec![match canonical_int_key(&text) {
                    Some(n) => PhpType::literal_int(n.to_string()),
                    None => PhpType::literal_string_value(text),
                }]);
            }
            if member.is_float_subtype() {
                return Some(vec![
                    crate::type_engine::type_ops::int_interval::float_string_form(),
                ]);
            }
            if member.is_string_subtype() {
                return super::array_shape_writes::normalize_array_key_type_keeping_literals(
                    member,
                )
                .map(|key| vec![key]);
            }
            let converted = args.object_string_conversion(member)?;
            if converted.is_never() {
                return Some(Vec::new());
            }
            super::array_shape_writes::normalize_array_key_type_keeping_literals(&converted)
                .map(|key| vec![key])
        })
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();
    if members.is_empty() {
        return Some(PhpType::never());
    }
    Some(PhpType::join_runtime_value_types(members))
}

/// An array shape over `entries`, written positionally when they are the
/// required `0, 1, 2, …` a positional shape stands for.
fn shape_with_implicit_keys(mut entries: Vec<ShapeEntry>) -> PhpType {
    let sequential = entries.iter().enumerate().all(|(i, entry)| {
        !entry.optional && entry.key.as_deref().and_then(canonical_int_key) == Some(i as i64)
    });
    if sequential {
        for entry in &mut entries {
            entry.key = None;
        }
    }
    PhpType::array_shape(entries)
}

/// The type of `max()`/`min()`'s result.
///
/// PHP gives the function two shapes: handed a single iterable it compares
/// the entries and returns one of them, and handed several values it
/// compares those. Either way the result is one of the values that went in,
/// so the answer is a member of what was passed rather than a new type.
///
/// Returns `None` as soon as one argument cannot be resolved, since a union
/// missing a member would be narrower than the call can promise.
fn min_max_type(args: &dyn ArrayFuncArgs, want_max: bool) -> Option<PhpType> {
    if !args.has_arg(1) {
        let iterable = args.arg_raw_type(0)?;
        // Every number a literal array holds is known, so the one that
        // comes out is too: for a union of such arrays, one per array.
        let shape_extreme = |member: &PhpType| match member.kind() {
            TypeKind::ArrayShape(entries, _) if entries.iter().all(|entry| !entry.optional) => {
                extreme_number(entries.iter().map(|entry| &entry.value_type), want_max)
            }
            _ => None,
        };
        let mut extremes: Vec<PhpType> = Vec::new();
        for member in iterable.union_members() {
            let Some(extreme) = shape_extreme(member) else {
                return iterable.iterable_element_type();
            };
            if !extremes.contains(&extreme) {
                extremes.push(extreme);
            }
        }
        return match extremes.len() {
            0 => iterable.iterable_element_type(),
            1 => extremes.pop(),
            _ => Some(PhpType::union(extremes)),
        };
    }

    let mut raw_args = Vec::new();
    let mut index = 0;
    while args.has_arg(index) {
        let raw = args.arg_raw_type(index)?;
        if args.is_spread(index) {
            // A spread hands over its entries as arguments of their own.
            // A literal array's are known one by one; otherwise each is one
            // of the element type.
            match raw.kind() {
                TypeKind::ArrayShape(entries, _) if entries.iter().all(|entry| !entry.optional) => {
                    raw_args.extend(entries.iter().map(|entry| entry.value_type.clone()));
                }
                _ => raw_args.push(raw.iterable_element_type()?),
            }
        } else {
            raw_args.push(raw);
        }
        index += 1;
    }
    if let Some(extreme) = extreme_number(raw_args.iter(), want_max) {
        return Some(extreme);
    }
    if let Some(extreme) = extreme_int_range(&raw_args, want_max) {
        return Some(extreme);
    }

    let mut members = Vec::new();
    for raw in &raw_args {
        let widened = widen_non_bool_scalar_literals(raw);
        for member in widened.union_members() {
            if !members.contains(member) {
                members.push(member.clone());
            }
        }
    }
    match members.len() {
        0 => None,
        1 => members.pop(),
        _ => Some(PhpType::union(members)),
    }
}

/// `array_fill($start, $count, $value)`: `$count` copies of `$value`, so
/// the entries are exactly the value's type, written-out value included.
/// Counting from `0` makes it a list, and a `$count` that cannot be `0`
/// leaves it non-empty.
/// How many entries a literal `array_fill()` builds into a shape; a longer
/// one is a table, typed as a list of the value.
const MAX_FILLED_ENTRIES: i64 = 64;

fn array_fill_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    if (0..3).any(|index| args.is_spread(index) || args.is_named(index)) {
        return None;
    }
    let value = args.arg_raw_type(2)?;
    let start = args
        .arg_raw_type(0)
        .and_then(|start| start.as_literal().and_then(LiteralValue::parse_i64));
    // A literal start and count give the shape itself, its keys counting
    // up from the start (from a negative one too, since PHP 8).
    if let Some(start) = start
        && let Some(count) = args
            .arg_raw_type(1)
            .and_then(|count| count.as_literal().and_then(LiteralValue::parse_i64))
    {
        // PHP throws when a key would pass `PHP_INT_MAX`.
        if count > 0 && start.checked_add(count - 1).is_none() {
            return Some(PhpType::never());
        }
        if (0..=MAX_FILLED_ENTRIES).contains(&count) {
            let entries = (0..count)
                .map(|i| ShapeEntry {
                    key: Some((start + i).to_string()),
                    value_type: value.clone(),
                    optional: false,
                })
                .collect();
            return Some(shape_with_implicit_keys(entries));
        }
    }
    let count = args
        .arg_raw_type(1)
        .and_then(|count| IntInterval::of_int(&count));
    // PHP 8 throws on a negative count.
    if count.is_some_and(|count| count.max.is_some_and(|max| max < 0)) {
        return Some(PhpType::never());
    }
    let from_zero = start == Some(0);
    let filled = if from_zero {
        PhpType::list(value)
    } else {
        PhpType::generic_array(PhpType::int(), value)
    };
    let non_empty = count.is_some_and(|count| count.min.is_some_and(|min| min >= 1));
    Some(if non_empty {
        filled.non_empty_array_form()
    } else {
        filled
    })
}

/// The largest (or smallest) of `values` when every one is an `int` or
/// `float` literal. `None` when any is not, or there are none.
fn extreme_number<'a>(
    values: impl Iterator<Item = &'a PhpType>,
    want_max: bool,
) -> Option<PhpType> {
    let mut best: Option<(f64, &PhpType)> = None;
    for value in values {
        let n = match value.as_literal()? {
            literal @ LiteralValue::Int(_) => literal.parse_i64()? as f64,
            literal @ LiteralValue::Float(_) => literal.parse_f64()?,
            LiteralValue::String(_) => return None,
        };
        let better = best.is_none_or(|(b, _)| if want_max { n > b } else { n < b });
        if better {
            best = Some((n, value));
        }
    }
    best.map(|(_, value)| value.clone())
}

/// The range `max()` (or `min()`) of integer arguments lands in, so
/// `max(1, $n)` is `int<1, max>` for an `int $n`. `None` when any argument
/// may be something other than an integer.
fn extreme_int_range(args: &[PhpType], want_max: bool) -> Option<PhpType> {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    // `null` compares below every int but zero, so once another argument
    // is at least one it can never be `max()`'s answer.
    let null_loses = want_max
        && args.iter().any(|arg| {
            arg.union_members()
                .into_iter()
                .map(IntInterval::of_int)
                .collect::<Option<Vec<_>>>()
                .is_some_and(|members| {
                    IntInterval::hull_of(&members)
                        .min
                        .is_some_and(|min| min >= 1)
                })
        });
    let mut intervals = args.iter().map(|arg| {
        let mut members = Vec::new();
        for member in arg.union_members() {
            let member = match member.kind() {
                TypeKind::Nullable(inner) if null_loses => inner,
                _ => member,
            };
            if null_loses && member.is_null() {
                continue;
            }
            members.push(IntInterval::of_int(member)?);
        }
        (!members.is_empty()).then(|| IntInterval::hull_of(&members))
    });
    let first = intervals.next()??;
    // A `None` bound is unbounded, so on the side the extreme moves
    // towards it wins, and on the other side it loses.
    let toward = |a: Option<i64>, b: Option<i64>| {
        a.zip(b)
            .map(|(a, b)| if want_max { a.max(b) } else { a.min(b) })
    };
    let away = |a: Option<i64>, b: Option<i64>| match (a, b) {
        (Some(a), Some(b)) => Some(if want_max { a.max(b) } else { a.min(b) }),
        (bound, None) | (None, bound) => bound,
    };
    let extreme = intervals.try_fold(first, |acc, interval| {
        let interval = interval?;
        Some(if want_max {
            IntInterval {
                min: away(acc.min, interval.min),
                max: toward(acc.max, interval.max),
            }
        } else {
            IntInterval {
                min: toward(acc.min, interval.min),
                max: away(acc.max, interval.max),
            }
        })
    })?;
    Some(extreme.into_type())
}

/// Widen literal `int`/`float`/`string` members the way
/// [`PhpType::widen_scalar_literals`] does, but leave `true`/`false` alone.
///
/// `widen_scalar_literals` folds both halves of a boolean literal into
/// `bool` because it targets a mutable-collection boundary (an array
/// element, a stored property) where tracking which exact literal arrived
/// stops being useful. `max()`/`min()` hand back one of their arguments
/// verbatim instead of storing it, so a lone `false` argument (`int|false`
/// from `filemtime()`) must stay `false` rather than degrade to `bool`: a
/// later `!== false` check or `?:` fallback depends on the narrower type.
fn widen_non_bool_scalar_literals(ty: &PhpType) -> PhpType {
    match ty.kind() {
        TypeKind::Literal(value) => match &**value {
            LiteralValue::Int(_) => PhpType::int(),
            LiteralValue::Float(_) => PhpType::float(),
            LiteralValue::String(_) => PhpType::string(),
        },
        TypeKind::Union(members) => {
            PhpType::union(members.iter().map(widen_non_bool_scalar_literals).collect())
        }
        TypeKind::Nullable(inner) => PhpType::nullable(widen_non_bool_scalar_literals(inner)),
        _ => ty.clone(),
    }
}

/// The key type an array-like carries, as a domain a caller may report
/// verbatim.
///
/// [`PhpType::iterable_key_type`] answers `int` for the shapes that name
/// only a value type (`array<T>`, `T[]`, bare `array`), which is the useful
/// guess for iteration but an over-claim for anything reporting a key back
/// to the user. Those come back as `None` here so the caller can decline
/// rather than invent an `int` the argument never promised.
pub(crate) fn array_key_domain(ty: &PhpType) -> Option<PhpType> {
    (!ty.has_open_key_domain())
        .then(|| ty.iterable_key_type())
        .flatten()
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

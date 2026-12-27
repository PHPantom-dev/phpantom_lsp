//! The array `array_map()` returns.

use crate::php_type::{PhpType, ShapeEntry, TypeKind};

use super::{ArrayFuncArgs, array_key_domain};

/// The type `array_map` returns, built the way PHPStan's
/// `ArrayMapFunctionReturnTypeExtension` builds it.
///
/// The callback is called with the element type of every array it is
/// handed. A single array keeps its keys (and a shape its entries); several
/// are zipped into a fresh list, as long as the longest of them. A `null`
/// callback hands a single array back unchanged and zips several into
/// tuples, padding the shorter ones with `null`.
pub(super) fn array_map_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if !args.has_arg(1) {
        return None;
    }
    let count = (1..).take_while(|&index| args.has_arg(index)).count();
    // A spread hands over an unknown number of arrays at once.
    let spread = (1..=count).any(|index| args.is_spread(index));
    let arrays: Vec<Option<PhpType>> = (1..=count)
        .map(|index| {
            (!args.is_spread(index))
                .then(|| args.arg_raw_type(index))
                .flatten()
        })
        .collect();
    let single = count == 1 && !spread;
    let input = arrays.first().cloned().flatten();

    if is_null_callback(args) {
        if single {
            return input;
        }
        if spread {
            return None;
        }
        return Some(array_map_zip(args, &arrays));
    }

    if single
        && let Some(mapped) = input
            .as_ref()
            .and_then(|input| array_map_shape(args, input))
    {
        return Some(mapped);
    }
    let seeds: Vec<PhpType> = if spread {
        Vec::new()
    } else {
        let seeds = arrays.iter().map(array_map_seed).collect();
        match arrays.iter().cloned().collect::<Option<Vec<PhpType>>>() {
            Some(known) => array_map_padded_values(seeds, &known),
            None => seeds,
        }
    };
    let element = array_map_value(array_map_element_type(args, &seeds, single));
    let (container, non_empty) = if single {
        (
            array_map_container(element, input.as_ref()),
            input.as_ref().is_some_and(PhpType::is_provably_non_empty),
        )
    } else {
        (
            PhpType::list(element),
            arrays.iter().flatten().any(PhpType::is_provably_non_empty),
        )
    };
    Some(if non_empty {
        container.non_empty_array_form()
    } else {
        container
    })
}

/// The values `array_map` hands its callback from `arrays`, one per array:
/// `values[i]` is the value type of `arrays[i]`.
///
/// With several arrays the callback runs once per entry of the longest,
/// and an array that has run out passes `null`. Each array whose largest
/// size falls short of the longest array's largest size gets `null` added.
/// Comparing the largest sizes, not the smallest, keeps `array_map($cb, $a,
/// $a)` from padding whatever sizes `$a` may have. Only when every array's
/// size is known: two general arrays may well have the same length.
pub(in crate::type_engine) fn array_map_padded_values(
    mut values: Vec<PhpType>,
    arrays: &[PhpType],
) -> Vec<PhpType> {
    if arrays.len() < 2 || values.len() != arrays.len() {
        return values;
    }
    let Some(max_sizes) = arrays
        .iter()
        .map(largest_array_size)
        .collect::<Option<Vec<usize>>>()
    else {
        return values;
    };
    let longest = max_sizes.iter().copied().max().unwrap_or(0);
    for (value, size) in values.iter_mut().zip(max_sizes) {
        if size < longest {
            *value = PhpType::union(vec![value.clone(), PhpType::null()]);
        }
    }
    values
}

/// The most entries an array of type `ty` can hold, when every alternative
/// is a sealed shape.
fn largest_array_size(ty: &PhpType) -> Option<usize> {
    let mut largest = None;
    for member in ty.union_members() {
        let TypeKind::ArrayShape(entries, _) = member.kind() else {
            return None;
        };
        largest = largest.max(Some(entries.len()));
    }
    largest
}

/// What `array_map` hands its callback from `array`: each entry's value,
/// or `mixed` when the array is unknown.
fn array_map_seed(array: &Option<PhpType>) -> PhpType {
    array
        .as_ref()
        .and_then(PhpType::iterable_element_type)
        .unwrap_or_else(PhpType::mixed)
}

/// Whether `array_map`'s callback is written as `null`.
fn is_null_callback(args: &dyn ArrayFuncArgs) -> bool {
    args.arg_atom_text(0)
        .is_some_and(|atom| atom.eq_ignore_ascii_case("null"))
        || args.arg_raw_type(0).is_some_and(|ty| ty.is_null())
}

/// `array_map(null, $a, $b, …)`: a list of tuples, one entry from each
/// array. Arrays that may differ in length pad the shorter ones with
/// `null`, so each slot can be `null` unless every array is known to have
/// the same size, either from its type or by being the same variable.
fn array_map_zip(args: &dyn ArrayFuncArgs, arrays: &[Option<PhpType>]) -> PhpType {
    let sizes: Vec<Option<usize>> = arrays
        .iter()
        .map(|array| array.as_ref().and_then(exact_shape_size))
        .collect();
    let same_size = sizes.iter().all(|size| size.is_some() && *size == sizes[0])
        || (1..arrays.len()).all(|offset| args.same_arg_expression(1, offset + 1));
    let entries = arrays
        .iter()
        .map(|array| {
            let value = array_map_seed(array);
            ShapeEntry {
                key: None,
                value_type: if same_size {
                    value
                } else {
                    PhpType::union(vec![value, PhpType::null()])
                },
                optional: false,
            }
        })
        .collect();
    let list = PhpType::list(PhpType::list_shape(entries));
    if arrays.iter().flatten().any(PhpType::is_provably_non_empty) {
        list.non_empty_array_form()
    } else {
        list
    }
}

/// The number of entries a sealed shape with no optional entries holds.
fn exact_shape_size(ty: &PhpType) -> Option<usize> {
    if ty.as_unsealed_shape().is_some() {
        return None;
    }
    let entries = ty.shape_entries()?;
    entries
        .iter()
        .all(|entry| !entry.optional)
        .then_some(entries.len())
}

/// The container `array_map` returns around `element` for a single array
/// `input`.
fn array_map_container(element: PhpType, input: Option<&PhpType>) -> PhpType {
    let Some(input) = input.map(PhpType::generalized_array) else {
        return PhpType::list(element);
    };
    // A `list` input keeps its `0, 1, 2, …` keys, which is more than the
    // `array<int, T>` its key type alone would say.
    if is_list_type(&input) {
        return PhpType::list(element);
    }
    // Keys are carried over untouched, so an input that never named its key
    // type produces a result that cannot name one either. Answering
    // `array<int, T>` (or `list<T>`) here would invent the `0, 1, 2, …` an
    // `array<T>` input never promised, and the invention then contradicts
    // whatever the caller assigns the result to.
    match array_key_domain(&input) {
        Some(key) => PhpType::generic_array(key, element),
        None => PhpType::generic_array_val(element),
    }
}

/// `array_map` over a single shape: every key survives and each value
/// becomes what the callback returns for it, so `array{c: string}` maps to
/// `array{c: T}` and a `list{…}` keeps its arity.
///
/// A short shape hands the callback each entry's own value, literals and
/// all, so `array_map(fn ($k) => ['k' => $k], ['a', 'b'])` keeps `'a'` and
/// `'b'`. In a longer one, entries whose values widen to the same type
/// share one callback inference, so a long homogeneous literal costs no
/// more than a list.
fn array_map_shape(args: &dyn ArrayFuncArgs, input: &PhpType) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, _) = input.kind() else {
        return None;
    };
    let exact = entries.len() <= MAX_EXACT_MAPPED_ENTRIES;
    let mut mapped_by_seed: Vec<(PhpType, PhpType)> = Vec::new();
    let mut mapped = Vec::with_capacity(entries.len());
    for entry in entries.iter() {
        let seed = if exact {
            entry.value_type.clone()
        } else {
            entry.value_type.widen_scalar_literals()
        };
        let value = match mapped_by_seed.iter().find(|(s, _)| *s == seed) {
            Some((_, value)) => value.clone(),
            None => {
                let value = array_map_value(array_map_element_type(
                    args,
                    std::slice::from_ref(&seed),
                    true,
                ));
                mapped_by_seed.push((seed, value.clone()));
                value
            }
        };
        mapped.push(ShapeEntry {
            value_type: value,
            ..entry.clone()
        });
    }
    Some(if matches!(input.raw_kind(), TypeKind::ListShape(_)) {
        PhpType::list_shape(mapped)
    } else {
        PhpType::array_shape(mapped)
    })
}

/// How many entries a shape may have for `array_map` to run the callback
/// over each one's exact value.
const MAX_EXACT_MAPPED_ENTRIES: usize = 16;

/// A callback result as the value `array_map` stores: a `void` callback's
/// missing return read as the `null` it produces.
fn array_map_value(result: PhpType) -> PhpType {
    if result.is_void() {
        return PhpType::null();
    }
    result
}

/// Whether `ty` promises the sequential integer keys a `list` has.
fn is_list_type(ty: &PhpType) -> bool {
    match ty.raw_kind() {
        TypeKind::Named(name) => crate::php_type::is_list_name(name.as_str()),
        TypeKind::Generic(g) => crate::php_type::is_list_name(g.name.as_str()),
        TypeKind::ListShape(_) => true,
        TypeKind::Union(members) => members.iter().all(is_list_type),
        _ => false,
    }
}

/// What `array_map`'s callback returns when it is handed `seeds`, one
/// value per array.
///
/// Strategy:
/// 0. A callback that names a function or method returns what calling it
///    with `seeds` does.
/// 1. If the callback (first arg) declares its return type (a closure or
///    arrow function's hint, or the declared return of the function or
///    method it names), use that, narrowed by what calling it with `seeds`
///    produces, since a callback may declare a supertype of what it
///    produces (`fn (X $p): MethodReflection => $p->getTransformedMethod()`
///    really returns the `ExtendedMethodReflection` the body hands back).
/// 2. Otherwise what calling the callback with `seeds` produces.
/// 3. Otherwise what the callback's own type says calling it returns (a
///    `callable(…): T` or `Closure(…): T` value, a value naming the
///    function or method it calls, or every member of a union of them).
/// 4. Otherwise, for a single array, assume the callback passes its
///    element through, and `mixed` failing that.
fn array_map_element_type(args: &dyn ArrayFuncArgs, seeds: &[PhpType], single: bool) -> PhpType {
    if args.callback_names_callable(0)
        && let Some(returned) = args.callback_inferred_return_type(0, seeds)
    {
        return returned;
    }
    if let Some(declared) = args.callback_declared_return_type(0)
        && !declared.is_untyped()
    {
        let narrowed = args
            .callback_inferred_return_type(0, seeds)
            .filter(|inferred| args.narrows(inferred, &declared));
        return narrowed.unwrap_or(declared);
    }

    if let Some(inferred) = args.callback_inferred_return_type(0, seeds) {
        return inferred;
    }

    if let Some(returned) = args
        .arg_raw_type(0)
        .as_ref()
        .and_then(|callable| callable_union_return_type(args, callable, seeds))
    {
        return returned;
    }

    // Final fallback: assume the callback passes its element through. That
    // only holds for element types a callback is unlikely to convert; a
    // scalar element says nothing about the result, and `array_map('intval',
    // $strings)` would be reported as `list<string>` on the strength of an
    // input the callback exists to change.
    match seeds {
        [element] if single && !element.is_scalar_leaf() && !element.is_mixed() => element.clone(),
        _ => PhpType::mixed(),
    }
}

/// What calling a value of type `callable` with `seeds` returns: the
/// declared return of a `callable(…): T` or `Closure(…): T`, what the
/// function or method the value names returns, or the union of every
/// member's for a union of them. `None` when any member leaves it open.
fn callable_union_return_type(
    args: &dyn ArrayFuncArgs,
    callable: &PhpType,
    seeds: &[PhpType],
) -> Option<PhpType> {
    let returns = callable
        .union_members()
        .iter()
        .filter(|member| !member.is_null())
        .map(|member| match member.callable_return_type() {
            Some(ty) => (!ty.is_untyped() && !ty.is_mixed()).then(|| ty.clone()),
            None => args.callable_value_return_type(member, seeds),
        })
        .collect::<Option<Vec<_>>>()?;
    (!returns.is_empty()).then(|| PhpType::union(returns))
}

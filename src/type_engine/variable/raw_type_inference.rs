//! Array literal inference and array function helpers.
//!
//! These are utility helpers that support the forward-walking variable
//! resolver in [`super::forward_walk`] and the foreach/destructuring
//! resolution module.

use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::array_func_rules::{ArrayFuncArgs, array_func_element_type, array_func_raw_type};

use crate::atom::{atom, bytes_to_str, literal_bytes_to_str};
use crate::class_lookup::Fqn;
use crate::parser::extract_hint_type;
use crate::php_type::PhpType;

use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::type_ops::condition_facts;
use crate::type_engine::variable::resolution::VarQuery;
use crate::types::ResolvedType;

/// Infer the raw PHPStan-style type for an array literal (`[…]` or
/// `array(…)`) from its keys and value expressions.
///
/// The literal is built the way PHP builds it, one element at a time: a
/// constant key sets that entry (a repeated key overwrites the earlier one
/// in place), a value takes the next free integer key, and a spread copies
/// its source's entries across, keeping string keys and renumbering integer
/// keys onto the end. While every element's keys are known the result is a
/// shape. A spread of an array of unknown length leaves the entries written
/// beside it known, and makes the shape an unsealed one; a runtime key turns
/// it into `array<K, V>`/`list<T>`.
pub(in crate::type_engine) fn infer_array_literal_raw_type<'b>(
    elements: impl Iterator<Item = &'b ArrayElement<'b>>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let mut builder = LiteralBuilder::default();
    for elem in elements {
        match elem {
            ArrayElement::KeyValue(kv) => {
                builder.non_empty = true;
                let value_type = infer_element_type(kv.value, ctx).unwrap_or_else(PhpType::mixed);
                match extract_array_key_text(kv.key) {
                    Some(key_text) => {
                        builder.set_key(key_text, value_type);
                    }
                    None => {
                        let key_type = dynamic_key_type(kv.key, ctx);
                        // A key that resolves to one literal (`Foo::class`,
                        // a constant) names its entry as surely as one
                        // written out.
                        match super::array_shape_writes::literal_write_key(&key_type) {
                            Some(Ok(key_text)) => {
                                builder.set_key(key_text, value_type);
                            }
                            Some(Err(index)) => {
                                builder.set_key(index.to_string(), value_type);
                            }
                            None if let Some(keys) = string_key_alternatives(&key_type) => {
                                builder.set_one_of_keys(keys, key_type, value_type);
                            }
                            // A key that is not a literal has no name to
                            // record, and naming the entry after the key's
                            // *type* would invent a shape field nobody wrote.
                            // The whole literal falls back to `array<K, V>`
                            // instead.
                            None => {
                                builder.loosen();
                                builder.is_list = false;
                                push_unique(&mut builder.key_types, key_type);
                                push_unique(&mut builder.types, value_type);
                            }
                        }
                    }
                }
            }
            ArrayElement::Value(v) => {
                // A positional shape must keep one entry per element to
                // preserve arity, so an unresolvable element becomes
                // `mixed`. The `list<T>` fallback ignores it instead.
                builder.non_empty = true;
                let resolved = infer_element_type(v.value, ctx);
                builder.append(resolved);
            }
            ArrayElement::Variadic(v) => {
                let raw = super::iterable_elements::resolve_expression_type(v.value, ctx);
                builder.spread(raw.as_ref());
            }
            ArrayElement::Missing(_) => {}
        }
    }

    // A literal whose every entry is known is recorded as that shape, so
    // that integer-literal indexing (`$pair[1]`) and list destructuring
    // select the element at that position and out-of-bounds indices are
    // known to be absent. `[]` is `array{}` for the same reason: a bare
    // `array` would not say it is empty, and a later write's result could
    // not absorb it when branches rejoin.
    //
    // Entries written beside a spread of unknown length are still known one
    // by one, so they are kept as an unsealed shape with the spread's keys
    // and values as its tail. With nothing written beside it, the tail is
    // the whole array and the plain `array<K, V>`/`list<T>` says it.
    //
    // A literal laid out more than one way, by a spread whose size varies,
    // keeps the entries every layout has and marks the rest optional.
    if let Some(layouts) = builder.exact.take() {
        let exact = merge_layouts(layouts);
        let positional = exact.iter().all(|(_, entry)| entry.key.is_none());
        let within_limit = !positional || exact.len() <= MAX_POSITIONAL_SHAPE_LEN;
        match builder.tail.take() {
            None if within_limit => {
                let entries = exact.into_iter().map(|(_, entry)| entry).collect();
                return Some(if builder.unordered {
                    PhpType::unordered_array_shape(entries)
                } else if builder.is_list && !positional {
                    // Only a merge of layouts spells out a list's keys, to
                    // mark the entries some layouts lack.
                    PhpType::list_shape(entries)
                } else {
                    PhpType::array_shape(entries)
                });
            }
            Some(tail) if within_limit && !exact.is_empty() => {
                let entries = exact.into_iter().map(|(_, entry)| entry).collect();
                let shape = if builder.is_list {
                    PhpType::list_shape(entries)
                } else if builder.unordered {
                    PhpType::unordered_array_shape(entries)
                } else {
                    PhpType::array_shape(entries)
                };
                let value = join_alternatives(tail.values, MAX_ELEMENT_ALTERNATIVES)
                    .unwrap_or_else(PhpType::mixed);
                return Some(PhpType::unsealed_shape(
                    shape,
                    join_key_types(tail.keys),
                    value,
                ));
            }
            _ => {}
        }
    }
    builder.loose_type()
}

/// Maximum number of positional entries to record as a tuple-style shape.
/// Beyond this the array is almost certainly a homogeneous collection
/// rather than a fixed-arity tuple, so it is widened to `list<T>` to avoid
/// unbounded shape growth.
const MAX_POSITIONAL_SHAPE_LEN: usize = 32;

/// The shape an array literal builds when every key and value in it is
/// written out, `value_type` typing each value.
///
/// This is the shape [`infer_array_literal_raw_type`] records for the same
/// literal, for a caller with no scope to resolve the elements against: a
/// comparison against `[null]` pins its subject to `array{null}`. `None`
/// when an element is a spread or has a key that is not a literal, when
/// `value_type` cannot type a value, and for a literal too long to be worth
/// a shape.
pub(in crate::type_engine) fn written_array_literal_type<'b>(
    elements: &[ArrayElement<'b>],
    value_type: impl Fn(&'b Expression<'b>) -> Option<PhpType>,
) -> Option<PhpType> {
    if elements.len() > MAX_POSITIONAL_SHAPE_LEN {
        return None;
    }
    let mut builder = LiteralBuilder::default();
    for elem in elements {
        match elem {
            ArrayElement::KeyValue(kv) => {
                let key_text = extract_array_key_text(kv.key)?;
                builder.set_key(key_text, value_type(kv.value)?);
            }
            ArrayElement::Value(v) => builder.append(Some(value_type(v.value)?)),
            ArrayElement::Variadic(_) => return None,
            ArrayElement::Missing(_) => {}
        }
    }
    let layout = builder.exact?.into_iter().next()?;
    Some(PhpType::array_shape(
        layout.entries.into_iter().map(|(_, entry)| entry).collect(),
    ))
}

/// Maximum number of distinct alternatives to keep in the element union
/// before falling back to the base scalar types. A literal array that names
/// more distinct values than this is a data table rather than a set of
/// alternatives worth reasoning about, and the union's pairwise absorption
/// is quadratic in its member count.
const MAX_ELEMENT_ALTERNATIVES: usize = 32;

/// The entries of an array literal beyond the ones known one by one, once
/// a spread of unknown length has put some there.
#[derive(Default)]
struct LiteralTail {
    keys: Vec<PhpType>,
    values: Vec<PhpType>,
}

/// Maximum number of ways a literal's entries may be laid out, one per size
/// the spreads in it may have, before it stops being tracked as a shape.
/// Each spread multiplies the count, so this keeps a literal of several
/// such spreads from growing without bound.
const MAX_LITERAL_LAYOUTS: usize = 8;

/// One way an array literal's entries may have landed.
#[derive(Clone)]
struct LiteralLayout {
    /// The entries alongside the runtime key each lands on.
    entries: Vec<(String, crate::php_type::ShapeEntry)>,
    /// The integer key the next positional element takes.
    next_index: i64,
}

impl LiteralLayout {
    /// Whether writing the entry at `position` leaves the order of the
    /// entries open: one that may be absent keeps its place or lands after
    /// the entries that follow it.
    fn is_order_open(&self, position: usize) -> bool {
        self.entries[position].1.optional && position + 1 < self.entries.len()
    }
}

/// The array an array literal builds, as far as its elements so far go.
struct LiteralBuilder {
    /// The ways the literal's entries may have landed, while every one of
    /// them is known: one, unless a spread whose size varies left the keys
    /// of what follows it one of several. `None` once an element's keys are
    /// not known.
    exact: Option<Vec<LiteralLayout>>,
    /// The entries a spread of unknown length added beside `exact`. Once
    /// there are some, which integer key comes next is no longer known, so
    /// a positional element joins them rather than `exact`.
    tail: Option<LiteralTail>,
    /// The key and value types every element contributes, for when the
    /// literal is not a shape.
    key_types: Vec<PhpType>,
    types: Vec<PhpType>,
    /// Whether a spread copied values whose type is not known.
    unknown_values: bool,
    /// Whether every key is one PHP numbered in order, making the literal a
    /// list.
    is_list: bool,
    /// Whether the entries landed in an order that is not known.
    unordered: bool,
    /// Whether an element is written out, rather than copied by a spread that
    /// may copy none.
    non_empty: bool,
}

impl Default for LiteralBuilder {
    fn default() -> Self {
        LiteralBuilder {
            exact: Some(vec![LiteralLayout {
                entries: Vec::new(),
                next_index: 0,
            }]),
            tail: None,
            key_types: Vec::new(),
            types: Vec::new(),
            unknown_values: false,
            is_list: true,
            unordered: false,
            non_empty: false,
        }
    }
}

impl LiteralBuilder {
    /// Write `value_type` under the constant key `key_text`.
    fn set_key(&mut self, key_text: String, value_type: PhpType) {
        self.is_list = false;
        let index = crate::php_type::canonical_int_key(&key_text);
        match index {
            Some(index) => self.push_key(PhpType::literal_int(index.to_string()), PhpType::int),
            None => self.push_key(PhpType::literal_string_value(&key_text), PhpType::string),
        }
        push_unique(&mut self.types, value_type.clone());
        let Some(layouts) = self.exact.as_mut() else {
            return;
        };
        let runtime_key = index.map_or(key_text.clone(), |index| index.to_string());
        for layout in layouts {
            if let Some(index) = index {
                layout.next_index = layout.next_index.max(index.saturating_add(1));
            }
            match layout
                .entries
                .iter()
                .position(|(key, _)| *key == runtime_key)
            {
                // PHP keeps an overwritten key where it was, and one that
                // was not there after all lands at the end.
                Some(position) => {
                    self.unordered |= layout.is_order_open(position);
                    let existing = &mut layout.entries[position].1;
                    existing.value_type = value_type.clone();
                    existing.optional = false;
                }
                None => layout.entries.push((
                    runtime_key.clone(),
                    crate::php_type::ShapeEntry {
                        key: Some(key_text.clone()),
                        value_type: value_type.clone(),
                        optional: false,
                    },
                )),
            }
        }
    }

    /// Write `value_type` under the string key `key`, or leave the key as it
    /// was: an entry already there holds either value, and one that is not
    /// becomes optional.
    fn set_optional_key(&mut self, key: &str, value_type: &PhpType) {
        self.is_list = false;
        let Some(layouts) = self.exact.as_mut() else {
            return;
        };
        for layout in layouts {
            if let Some(position) = layout.entries.iter().position(|(k, _)| k == key) {
                self.unordered |= layout.is_order_open(position);
                let existing = &mut layout.entries[position].1;
                existing.value_type = PhpType::join_runtime_value_types(vec![
                    existing.value_type.clone(),
                    value_type.clone(),
                ]);
                continue;
            }
            // An earlier spread of unknown length may have set the key.
            let mut values = vec![value_type.clone()];
            if let Some(tail) = &self.tail
                && tail.keys.iter().any(|ty| string_key_may_match(ty, key))
            {
                values.extend(tail.values.iter().cloned());
            }
            layout.entries.push((
                key.to_string(),
                crate::php_type::ShapeEntry {
                    key: Some(key.to_string()),
                    value_type: PhpType::join_runtime_value_types(values),
                    optional: true,
                },
            ));
        }
    }

    /// Record a key written out as `literal`, or as its `base` type once
    /// there are more literal keys than are worth listing.
    fn push_key(&mut self, literal: PhpType, base: fn() -> PhpType) {
        let key = if self.key_types.len() < MAX_ELEMENT_ALTERNATIVES {
            literal
        } else {
            base()
        };
        push_unique(&mut self.key_types, key);
    }

    /// Write a value under the next free integer key.
    fn append(&mut self, value_type: Option<PhpType>) {
        // After a spread of unknown length or a runtime key, which index
        // comes next is not known.
        match self.exact.as_ref() {
            Some(layouts) if self.tail.is_none() => {
                for layout in layouts {
                    let key = if self.key_types.len() < MAX_ELEMENT_ALTERNATIVES {
                        PhpType::literal_int(layout.next_index.to_string())
                    } else {
                        PhpType::int()
                    };
                    push_unique(&mut self.key_types, key);
                }
            }
            _ => push_unique(&mut self.key_types, PhpType::int()),
        }
        if let Some(tail) = self.tail.as_mut() {
            push_unique(&mut tail.keys, PhpType::int());
            push_unique(
                &mut tail.values,
                value_type.clone().unwrap_or_else(PhpType::mixed),
            );
        } else if let Some(layouts) = self.exact.as_mut() {
            for layout in layouts {
                // Positional while it lands on the index a reader counting
                // the positional entries before it would expect. Once an
                // explicit integer key has moved the index along, it is
                // spelled out.
                let positional_count = layout
                    .entries
                    .iter()
                    .filter(|(_, entry)| entry.key.is_none())
                    .count();
                let positional = usize::try_from(layout.next_index) == Ok(positional_count);
                layout.entries.push((
                    layout.next_index.to_string(),
                    crate::php_type::ShapeEntry {
                        key: (!positional).then(|| layout.next_index.to_string()),
                        value_type: value_type.clone().unwrap_or_else(PhpType::mixed),
                        optional: false,
                    },
                ));
                layout.next_index = layout.next_index.saturating_add(1);
            }
        }
        if let Some(value_type) = value_type {
            push_unique(&mut self.types, value_type);
        }
    }

    /// Copy the entries of a spread `...$source` across, `source` being what
    /// the spread resolved to.
    fn spread(&mut self, source: Option<&PhpType>) {
        // The listed entries of an unsealed shape are copied like a sealed
        // shape's. A list's come first, ahead of the rest of the list. Any
        // other shape's tail may put integer keys between the listed ones, so
        // those are renumbered after it, while the string keys go first: the
        // tail holds none of them.
        if let Some(unsealed) = source.and_then(PhpType::as_unsealed_shape) {
            if unsealed.shape.is_list_shape() {
                self.spread(Some(&unsealed.shape));
                self.spread(Some(&PhpType::list(unsealed.value.clone())));
                return;
            }
            let tail = PhpType::generic_array(unsealed.key.clone(), unsealed.value.clone());
            if let Some(entries) = merged_spread_entries(&unsealed.shape) {
                self.unordered |= leaves_string_keys_unordered(&unsealed.shape);
                let (listed, renumbered): (SpreadEntries, SpreadEntries) =
                    entries.into_iter().partition(|entry| entry.key.is_some());
                let listed_keys: Vec<String> = listed
                    .iter()
                    .filter_map(|entry| entry.key.clone())
                    .collect();
                self.copy_entries(listed);
                self.spread_unknown_length(Some(&tail), &listed_keys);
                self.copy_entries(renumbered);
            } else {
                self.spread_unknown_length(Some(&tail), &[]);
                self.spread_unknown_length(Some(&unsealed.shape), &[]);
            }
            return;
        }
        if let Some(source) = source {
            if let Some(entries) = spread_union_entries(source) {
                self.unordered |= leaves_string_keys_unordered(source);
                self.copy_entries(entries);
                return;
            }
            // How many integer keys the source holds decides where a later
            // element lands, unless there are none or a spread of unknown
            // length has left that open already.
            if let Some(entries) = merged_spread_entries(source)
                && (self.tail.is_some() || entries.iter().all(|entry| entry.key.is_some()))
            {
                self.unordered |= leaves_string_keys_unordered(source);
                self.copy_entries(entries);
                return;
            }
            if self.tail.is_none()
                && let Some(layouts) = self.exact.as_ref()
                && let Some(sources) =
                    spread_layouts(source, MAX_LITERAL_LAYOUTS / layouts.len().max(1))
            {
                self.unordered |= leaves_string_keys_unordered(source);
                self.spread_layouts(sources);
                return;
            }
        }
        self.spread_unknown_length(source, &[]);
    }

    /// Copy the entries of a spread that are not known one by one across.
    /// `absent` are the string keys the source is known not to hold.
    fn spread_unknown_length(&mut self, source: Option<&PhpType>, absent: &[String]) {
        let key_type = source.and_then(PhpType::iterable_key_type);
        // Integer keys are renumbered onto the end, so only the string keys
        // keep what they are.
        let copied_key = match &key_type {
            Some(key) if key.is_int_subtype() => PhpType::int(),
            Some(key) if key.is_string_subtype() => key.clone(),
            _ => array_key_type(),
        };
        if !copied_key.is_int_subtype() {
            self.is_list = false;
        }
        push_unique(&mut self.key_types, copied_key.clone());
        // A spread copies values the source already knows, so its element
        // type carries over as written, the same as a value element beside
        // it.
        let elem = source.and_then(PhpType::iterable_element_type);
        match &elem {
            Some(elem) => push_unique(&mut self.types, elem.clone()),
            None => self.unknown_values = true,
        }
        let Some(layouts) = self.exact.as_mut() else {
            return;
        };
        let elem = elem.unwrap_or_else(PhpType::mixed);
        // A string key the source may hold overwrites the entry written
        // under it, which is then one or the other.
        if !copied_key.is_int_subtype() {
            let entries = layouts.iter_mut().flat_map(|layout| &mut layout.entries);
            for (runtime_key, entry) in entries {
                if crate::php_type::canonical_int_key(runtime_key).is_none()
                    && !absent.contains(runtime_key)
                    && string_key_may_match(&copied_key, runtime_key)
                {
                    entry.value_type = PhpType::join_runtime_value_types(vec![
                        entry.value_type.clone(),
                        elem.clone(),
                    ]);
                }
            }
        }
        let tail = self.tail.get_or_insert_default();
        push_unique(&mut tail.keys, copied_key);
        push_unique(&mut tail.values, elem);
    }

    /// Copy the entries of a spread whose every entry is known across, in
    /// order.
    fn copy_entries(&mut self, entries: SpreadEntries) {
        for entry in entries {
            match entry.key {
                Some(key) if entry.optional => {
                    self.push_key(PhpType::literal_string_value(&key), PhpType::string);
                    push_unique(&mut self.types, entry.value_type.clone());
                    self.set_optional_key(&key, &entry.value_type);
                }
                Some(key) => self.set_key(key, entry.value_type),
                None => self.append(Some(entry.value_type)),
            }
        }
    }

    /// Copy across a spread that holds the entries of any one of `sources`,
    /// each way the literal may be laid out so far becoming one per source.
    fn spread_layouts(&mut self, sources: Vec<SpreadEntries>) {
        let Some(layouts) = self.exact.take() else {
            return;
        };
        let mut spread = Vec::with_capacity(layouts.len() * sources.len());
        for layout in layouts {
            for entries in &sources {
                let mut copy = LiteralBuilder {
                    exact: Some(vec![layout.clone()]),
                    is_list: self.is_list,
                    ..LiteralBuilder::default()
                };
                copy.copy_entries(entries.clone());
                self.is_list &= copy.is_list;
                self.unordered |= copy.unordered;
                for key in copy.key_types {
                    push_unique(&mut self.key_types, key);
                }
                for value in copy.types {
                    push_unique(&mut self.types, value);
                }
                spread.extend(copy.exact.into_iter().flatten());
            }
        }
        self.exact = Some(spread);
    }

    /// Write `value_type` under one of the string keys `keys`, not known
    /// which: each that is not there yet may now be, and each that is may
    /// now hold the value.
    fn set_one_of_keys(&mut self, keys: Vec<String>, key_type: PhpType, value_type: PhpType) {
        self.is_list = false;
        push_unique(&mut self.key_types, key_type);
        push_unique(&mut self.types, value_type.clone());
        for key in &keys {
            self.set_optional_key(key, &value_type);
        }
    }

    /// Stop tracking the literal as a shape.
    fn loosen(&mut self) {
        self.exact = None;
        self.tail = None;
    }

    /// The literal as `array<K, V>`, or `list<T>` when its keys are.
    fn loose_type(self) -> Option<PhpType> {
        if self.types.is_empty() {
            return None;
        }
        // Preserved literals need absorbing against their siblings, so that a
        // list written as `[$stringVar, 'yes', 'no']` is `list<string>` rather
        // than `list<string|'yes'|'no'>`.
        let value_type = if self.unknown_values {
            PhpType::mixed()
        } else {
            join_alternatives(self.types, MAX_ELEMENT_ALTERNATIVES)?
        };
        let array = if self.is_list {
            PhpType::list(value_type)
        } else {
            PhpType::generic_array(join_key_types(self.key_types), value_type)
        };
        Some(if self.non_empty {
            array.non_empty_array_form()
        } else {
            array
        })
    }
}

/// One entry a spread copies.
#[derive(Clone, PartialEq)]
struct SpreadEntry {
    /// The string key the spread keeps, or `None` for an integer key, which
    /// it renumbers.
    key: Option<String>,
    value_type: PhpType,
    /// Whether the source may lack the entry.
    optional: bool,
}

/// The entries a spread copies, in order.
type SpreadEntries = Vec<SpreadEntry>;

/// The entries a spread of `source` copies, in order, when `source` is a
/// shape whose every entry is known to be there: `Some(key)` for a string
/// key, which the spread keeps, and `None` for an integer key, which it
/// renumbers.
pub(in crate::type_engine) fn spread_entries(
    source: &PhpType,
) -> Option<Vec<(Option<String>, PhpType)>> {
    let crate::php_type::TypeKind::ArrayShape(entries, _) = source.kind() else {
        return None;
    };
    let keys = crate::php_type::runtime_shape_keys(entries)?;
    let mut copied: Vec<(Option<String>, PhpType)> = entries
        .iter()
        .zip(keys)
        .map(|(entry, key)| {
            // A class-constant key other than `Foo::class` is stored as its
            // spelling, which says nothing about the key it evaluates to.
            if entry.optional || crate::php_type::is_opaque_shape_key(&key) {
                return None;
            }
            let key = crate::php_type::canonical_int_key(&key)
                .is_none()
                .then_some(key);
            Some((key, entry.value_type.clone()))
        })
        .collect::<Option<_>>()?;
    // The integer keys of a shape that does not know their order are
    // renumbered in an order that is not known either, so each position
    // holds any of their values.
    if source.has_unknown_key_order() {
        let renumbered: Vec<PhpType> = copied
            .iter()
            .filter(|(key, _)| key.is_none())
            .map(|(_, value)| value.clone())
            .collect();
        if renumbered.len() > 1 {
            let any = PhpType::join_runtime_value_types(renumbered);
            for (_, value) in copied.iter_mut().filter(|(key, _)| key.is_none()) {
                *value = any.clone();
            }
        }
    }
    Some(copied)
}

/// Whether spreading `source` copies several string keys in an order that
/// is not known.
fn leaves_string_keys_unordered(source: &PhpType) -> bool {
    source.union_members().iter().any(|member| {
        member.has_unknown_key_order()
            && member.shape_entries().is_some_and(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry.key.as_deref())
                    .filter(|key| crate::php_type::canonical_int_key(key).is_none())
                    .nth(1)
                    .is_some()
            })
    })
}

/// [`spread_entries`] for a union of shapes that all spread onto the same
/// keys (`$b ? [1, 2] : [3, 4]`): each key holds what any alternative has
/// there.  `None` when the alternatives' keys differ, which leaves the
/// spread's size or keys unknown.
fn spread_union_entries(source: &PhpType) -> Option<SpreadEntries> {
    let members = source.union_members();
    let (first, rest) = members.split_first()?;
    let mut entries = spread_entries(first)?;
    for member in rest {
        let other = spread_entries(member)?;
        if other.len() != entries.len() {
            return None;
        }
        for ((key, value), (other_key, other_value)) in entries.iter_mut().zip(other) {
            if *key != other_key {
                return None;
            }
            *value = PhpType::join_runtime_value_types(vec![value.clone(), other_value]);
        }
    }
    Some(
        entries
            .into_iter()
            .map(|(key, value_type)| SpreadEntry {
                key,
                value_type,
                optional: false,
            })
            .collect(),
    )
}

/// The entries a shape lists, as a spread copies them, the ones it may lack
/// marked optional. `None` for anything but a shape whose keys are known.
fn listed_spread_entries(shape: &PhpType) -> Option<SpreadEntries> {
    let crate::php_type::TypeKind::ArrayShape(entries, _) = shape.kind() else {
        return None;
    };
    let keys = crate::php_type::runtime_shape_keys(entries)?;
    entries
        .iter()
        .zip(keys)
        .map(|(entry, key)| {
            // As in `spread_entries`, such a key is not known.
            if crate::php_type::is_opaque_shape_key(&key) {
                return None;
            }
            Some(SpreadEntry {
                key: crate::php_type::canonical_int_key(&key)
                    .is_none()
                    .then_some(key),
                value_type: entry.value_type.clone(),
                optional: entry.optional,
            })
        })
        .collect()
}

/// Every entry spreading `source`, a shape or a union of them, may copy:
/// each string key once, holding what any alternative has there and optional
/// when one may lack it, and the integer-keyed entries of all of them.
fn merged_spread_entries(source: &PhpType) -> Option<SpreadEntries> {
    let members = source.union_members();
    let (first, rest) = members.split_first()?;
    let mut merged = listed_spread_entries(first)?;
    for member in rest {
        let other = listed_spread_entries(member)?;
        for entry in merged.iter_mut().filter(|entry| entry.key.is_some()) {
            entry.optional |= !other.iter().any(|candidate| candidate.key == entry.key);
        }
        for mut entry in other {
            let existing = merged
                .iter_mut()
                .find(|existing| entry.key.is_some() && existing.key == entry.key);
            if let Some(existing) = existing {
                existing.value_type = PhpType::join_runtime_value_types(vec![
                    existing.value_type.clone(),
                    entry.value_type,
                ]);
                existing.optional |= entry.optional;
            } else {
                entry.optional |= entry.key.is_some();
                merged.push(entry);
            }
        }
    }
    Some(merged)
}

/// The ways spreading `source` may lay its entries out, one per size it may
/// have: each alternative of a union, and each choice of the optional
/// integer keys a shape lists. An optional string key moves no other entry,
/// so it stays optional in each. `None` for anything but a union of shapes,
/// and when there would be more than `max_layouts` of them.
fn spread_layouts(source: &PhpType, max_layouts: usize) -> Option<Vec<SpreadEntries>> {
    let mut layouts: Vec<SpreadEntries> = Vec::new();
    for member in source.union_members() {
        let entries = listed_spread_entries(member)?;
        let may_shift = |entry: &SpreadEntry| entry.optional && entry.key.is_none();
        let optional_count = entries.iter().filter(|entry| may_shift(entry)).count();
        if optional_count >= usize::BITS as usize || 1usize << optional_count > max_layouts {
            return None;
        }
        for present in 0..1usize << optional_count {
            let mut optional_index = 0;
            let mut layout = Vec::with_capacity(entries.len());
            for entry in &entries {
                let mut entry = entry.clone();
                if may_shift(&entry) {
                    let kept = present & (1 << optional_index) != 0;
                    optional_index += 1;
                    if !kept {
                        continue;
                    }
                    entry.optional = false;
                }
                layout.push(entry);
            }
            // As in `spread_entries`, a position holds any of the values
            // when the order they are renumbered in is not known.
            if member.has_unknown_key_order() {
                let renumbered = layout.iter().filter(|entry| entry.key.is_none());
                let values: Vec<PhpType> =
                    renumbered.map(|entry| entry.value_type.clone()).collect();
                if values.len() > 1 {
                    let any = PhpType::join_runtime_value_types(values);
                    for entry in layout.iter_mut().filter(|entry| entry.key.is_none()) {
                        entry.value_type = any.clone();
                    }
                }
            }
            if !layouts.contains(&layout) {
                if layouts.len() == max_layouts {
                    return None;
                }
                layouts.push(layout);
            }
        }
    }
    Some(layouts)
}

/// One shape for the ways an array literal may be laid out: an entry every
/// layout has is required, one only some have is optional, and each holds
/// what any layout has there. With more than one layout every key is spelled
/// out, since which entries are there no longer follows from their order.
fn merge_layouts(mut layouts: Vec<LiteralLayout>) -> Vec<(String, crate::php_type::ShapeEntry)> {
    if layouts.len() <= 1 {
        return layouts
            .pop()
            .map(|layout| layout.entries)
            .unwrap_or_default();
    }
    let mut merged: Vec<(String, crate::php_type::ShapeEntry)> = Vec::new();
    for layout in &layouts {
        for (runtime_key, entry) in &layout.entries {
            match merged.iter_mut().find(|(key, _)| key == runtime_key) {
                Some((_, existing)) => {
                    existing.value_type = PhpType::join_runtime_value_types(vec![
                        existing.value_type.clone(),
                        entry.value_type.clone(),
                    ]);
                    existing.optional |= entry.optional;
                }
                None => merged.push((
                    runtime_key.clone(),
                    crate::php_type::ShapeEntry {
                        key: Some(entry.key.clone().unwrap_or_else(|| runtime_key.clone())),
                        value_type: entry.value_type.clone(),
                        optional: entry.optional,
                    },
                )),
            }
        }
    }
    for (runtime_key, entry) in &mut merged {
        entry.optional |= !layouts
            .iter()
            .all(|layout| layout.entries.iter().any(|(key, _)| key == runtime_key));
    }
    merged
}

/// Whether a key of type `key_type` may be the string `key`: any string
/// key may be, unless every alternative is a literal naming another one.
fn string_key_may_match(key_type: &PhpType, key: &str) -> bool {
    key_type
        .union_members()
        .into_iter()
        .any(|member| match member.as_literal() {
            Some(literal) => literal
                .string_content()
                .is_none_or(|content| content == key),
            None => !member.is_int_subtype(),
        })
}

/// Collapse a set of alternatives into one type, or `None` when empty.
fn join_alternatives(mut types: Vec<PhpType>, max_alternatives: usize) -> Option<PhpType> {
    if types.is_empty() {
        return None;
    }
    if types.iter().any(|t| t.as_literal().is_some()) {
        if types.len() > max_alternatives {
            types = types.iter().map(PhpType::widen_scalar_literals).collect();
        }
        return Some(PhpType::join_runtime_value_types(types));
    }
    if types.len() == 1 {
        return types.into_iter().next();
    }
    Some(PhpType::union(types))
}

/// Append `ty` unless an equal member is already recorded.
fn push_unique(types: &mut Vec<PhpType>, ty: PhpType) {
    if !types.contains(&ty) {
        types.push(ty);
    }
}

/// The `array-key` pseudo-type, used where a key is neither known to be
/// `int` nor `string`.
fn array_key_type() -> PhpType {
    PhpType::named(atom("array-key"))
}

/// Collapse the key types an array literal's entries contribute.
///
/// `array-key` covers every legal key, so one unplaceable key makes the
/// whole union `array-key` rather than leaving the redundant
/// `array-key|string` a plain union would produce.
fn join_key_types(key_types: Vec<PhpType>) -> PhpType {
    if key_types.iter().any(PhpType::is_array_key) {
        return array_key_type();
    }
    // The keys written out are literals, which a runtime key of their base
    // type absorbs, and which widen once there are too many to list.
    if key_types.iter().any(|t| t.as_literal().is_some()) {
        return join_alternatives(key_types, MAX_ELEMENT_ALTERNATIVES)
            .unwrap_or_else(array_key_type);
    }
    // Unlike a value union, the alternatives here are worth keeping as
    // written: a `Foo::class` key is a `class-string<Foo>`, and widening it
    // to `string` costs a `array<class-string, …>` parameter its match.
    if key_types.is_empty() {
        array_key_type()
    } else {
        PhpType::union(key_types)
    }
}

/// The type an array takes on for a key PHP evaluates at runtime.
///
/// PHP coerces every array key to `int` or `string`, so anything that does
/// not resolve to one of those (`mixed`, a union spanning both, a value the
/// walker could not place) is reported as `array-key`.
fn dynamic_key_type<'b>(key: &'b Expression<'b>, ctx: &VarResolutionCtx<'_>) -> PhpType {
    let is_key = |ty: &PhpType| ty.is_int_subtype() || ty.is_string_subtype();
    match infer_element_type(key, ctx) {
        Some(resolved) if is_key(&resolved) => resolved,
        // A bool, a float or `null` is cast to the key PHP stores.
        Some(resolved) => {
            super::array_shape_writes::normalize_array_key_type_keeping_literals(&resolved)
                .filter(is_key)
                .unwrap_or_else(array_key_type)
        }
        None => array_key_type(),
    }
}

/// How many string literals a key may be one of and still name optional
/// shape entries.
const MAX_KEY_ALTERNATIVES: usize = 8;

/// The string keys a key resolved to a union of string literals may be,
/// each spelled the way a shape records it. `None` for anything else,
/// including a union with an integer member, which would leave the next
/// free integer key unknown.
fn string_key_alternatives(key_type: &PhpType) -> Option<Vec<String>> {
    let members = key_type.union_members();
    if members.len() < 2 || members.len() > MAX_KEY_ALTERNATIVES {
        return None;
    }
    members
        .iter()
        .map(|member| super::array_shape_writes::literal_write_key(member)?.ok())
        .collect()
}

/// The name a constant array key contributes to an array shape, or `None`
/// when the key is only known at runtime.
///
/// PHP coerces a non-string, non-int key before using it, so the booleans
/// and `null` land on the `1`, `0` and `''` keys they index at runtime
/// rather than on a key named after the type they were written as.
fn extract_array_key_text<'b>(key: &'b Expression<'b>) -> Option<String> {
    match key {
        Expression::Literal(Literal::String(s)) => {
            // `value` is the unquoted content; fall back to unquoting `raw`,
            // which is also where a value that is not UTF-8 (`"\x8b"`) lands.
            Some(
                s.value
                    .and_then(literal_bytes_to_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        crate::text_scan::unquote_php_string(bytes_to_str(s.raw))
                            .unwrap_or(bytes_to_str(s.raw))
                            .to_string()
                    }),
            )
        }
        _ => condition_facts::array_index_literal_key(key),
    }
}

/// Infer the type of a single array element value expression.
///
/// A scalar literal keeps its exact value here. The array's contents are
/// fully known at the point the literal is written, so `[1, 1.5, '123']`
/// records `1|1.5|'123'` and a read off it can still be proven `numeric`.
/// Precision is given up where the array is *mutated* inside a loop
/// instead: a push or keyed write there widens before it reaches
/// [`merge_push_type`] and friends, because a value arriving on every pass
/// says the array is being built up rather than written out.
///
/// [`merge_push_type`]: super::array_shape_writes::merge_push_type
fn infer_element_type<'b>(
    value: &'b Expression<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    if let Some(recorded) = ctx.recorded_expr_type(value) {
        return (!recorded.is_empty()).then(|| crate::types::ResolvedType::types_joined(recorded));
    }
    match value {
        // ── Nested array literals ──
        Expression::Array(arr) => infer_array_literal_raw_type(arr.elements.iter(), ctx)
            .or_else(|| Some(PhpType::array())),
        Expression::LegacyArray(arr) => infer_array_literal_raw_type(arr.elements.iter(), ctx)
            .or_else(|| Some(PhpType::array())),
        Expression::Instantiation(_) | Expression::Call(_) => {
            // Resolve call return type via the unified pipeline.
            super::iterable_elements::resolve_expression_type(value, ctx)
        }
        Expression::Variable(Variable::Direct(dv)) => {
            let var_text = bytes_to_str(dv.name).to_string();
            let offset = value.span().start.offset as usize;
            // A `[$x]` written inside a ternary branch or `match` arm whose
            // condition proved something about `$x` builds an array of what
            // was proven, not of the type `$x` had before the test.  The
            // scope entry below still describes the statement as a whole.
            if let Some(narrowed) = ctx.arm_narrowed(&var_text) {
                return Some(crate::types::ResolvedType::types_joined(narrowed));
            }
            // When a scope variable resolver is available (i.e. we are
            // inside the forward walker), read the variable's type
            // directly from the in-progress ScopeState instead of
            // calling the full resolution pipeline which would trigger
            // a recursive method-body walk.
            //
            // The scope comes before the docblock because it is the only
            // one of the two that knows where the literal is written: a
            // `[$x]` inside `if (!is_array($x))` builds an array of the
            // narrowed `$x`, while the `@param array<T>|T $x` the
            // docblock states describes `$x` at the top of the function
            // and would put the ruled-out array arm back in the element.
            let scope_type = ctx.scope_var_resolver.and_then(|resolver| {
                let prefixed = if var_text.starts_with('$') {
                    var_text.clone()
                } else {
                    format!("${}", var_text)
                };
                let from_scope = resolver(&prefixed);
                (!from_scope.is_empty())
                    .then(|| crate::types::ResolvedType::types_joined(&from_scope))
            });
            if let Some(t) = scope_type {
                return Some(t);
            }
            // Inside the forward walker the scope above was the only
            // answer on offer: running the full pipeline here would walk the
            // enclosing body all over again.
            if ctx.scope_var_resolver.is_some() {
                return None;
            }
            // Outside the walker the full pipeline (parameter type hints,
            // `@param`/`@var` docblocks, assignments, foreach bindings)
            // answers this, and it goes first because it reads the same
            // annotations *and* the narrowing that holds where the literal
            // is written.  A `[$n]` under `if (is_int($n))` builds
            // `array{int}`, not the `int|float` the annotation states for
            // the assignment above it.
            let current_class = ctx
                .file
                .all_classes
                .iter()
                .find(|c| c.fqn() == ctx.current_class.fqn())
                .map(|c| c.as_ref());
            crate::type_engine::variable::resolution::resolve_variable_php_type(VarQuery {
                current_class,
                ..ctx.var_query(&var_text, offset as u32)
            })
        }
        // ── Parenthesized ──
        Expression::Parenthesized(p) => infer_element_type(p.expression, ctx),
        // ── Property access, method calls on objects, etc. ──
        // Delegate to the unified pipeline which resolves property
        // type hints and method return types through the class
        // hierarchy.
        _ => super::iterable_elements::resolve_expression_type(value, ctx),
    }
}

/// [`ArrayFuncArgs`] over a parsed argument list.
struct AstArrayFuncArgs<'a, 'ast, 'ctx> {
    args: &'a ArgumentList<'ast>,
    ctx: &'a VarResolutionCtx<'ctx>,
}

impl ArrayFuncArgs for AstArrayFuncArgs<'_, '_, '_> {
    fn arg_raw_type(&self, index: usize) -> Option<PhpType> {
        let expr = super::resolution::nth_arg_expr(self.args, index)?;
        super::resolution::resolve_arg_raw_type(expr, self.ctx)
    }

    fn bool_literal(&self, index: usize) -> Option<bool> {
        match super::resolution::nth_arg_expr(self.args, index)? {
            Expression::Literal(Literal::True(_)) => Some(true),
            Expression::Literal(Literal::False(_)) => Some(false),
            _ => None,
        }
    }

    fn has_arg(&self, index: usize) -> bool {
        super::resolution::nth_arg_expr(self.args, index).is_some()
    }

    fn is_spread(&self, index: usize) -> bool {
        matches!(
            self.args.arguments.iter().nth(index),
            Some(Argument::Positional(pos)) if pos.ellipsis.is_some()
        )
    }

    fn is_named(&self, index: usize) -> bool {
        matches!(
            self.args.arguments.iter().nth(index),
            Some(Argument::Named(_))
        )
    }

    fn callback_declared_return_type(&self, index: usize) -> Option<PhpType> {
        // A written `: ReturnType` carries the file's own spelling of the
        // class (`Support\Pen` behind a `use App\Support;`), and it is
        // compared against types that arrived fully qualified, so the
        // spelling is canonicalised on the way out.
        let expr = super::resolution::nth_arg_expr(self.args, index)?;
        let qualify = |ty: PhpType| {
            super::closure_resolution::bind_closure_signature_type(
                self.ctx.written_names().resolve_hint(&ty),
                || Some(expr.span().end.offset),
                &self.ctx.as_resolution_ctx(),
            )
        };
        match expr {
            Expression::Closure(closure) => closure
                .return_type_hint
                .as_ref()
                .map(|rth| qualify(extract_hint_type(&rth.hint))),
            Expression::ArrowFunction(arrow) => arrow
                .return_type_hint
                .as_ref()
                .map(|rth| qualify(extract_hint_type(&rth.hint))),
            // `array_map('intval', $xs)` names its callback instead of
            // spelling it out; the named function's own return type is what
            // the call produces.
            Expression::Literal(Literal::String(s)) => {
                let name =
                    super::array_func_rules::callable_string_function_name(bytes_to_str(s.raw))?;
                (self.ctx.loaders.function_loader?)(name, 0)?.return_type
            }
            // `array_map(Row::fromCache(...), $rows)` hands over the method
            // itself, so its declared return is what each element becomes.
            Expression::PartialApplication(pa) => {
                crate::type_engine::variable::rhs_resolution::first_class_callable_return_type(
                    pa, expr, self.ctx,
                )
            }
            _ => None,
        }
    }

    fn callback_inferred_return_type(
        &self,
        index: usize,
        param_types: &[PhpType],
    ) -> Option<PhpType> {
        let expr = super::resolution::nth_arg_expr(self.args, index)?;
        if matches!(expr, Expression::Closure(_) | Expression::ArrowFunction(_)) {
            return infer_callback_return_type(expr, param_types, self.ctx);
        }
        // A named callable is resolved as the call it stands for, through
        // the same call pipeline as any other.
        let span = expr.span();
        let text = self
            .ctx
            .file
            .content
            .get(span.start.offset as usize..span.end.offset as usize)?;
        let invocation =
            super::array_func_rules::callable_invocation_arrow(text, param_types.len())?;
        crate::Backend::infer_callable_invocation_type(
            &invocation,
            param_types,
            &self.ctx.as_resolution_ctx(),
        )
    }

    fn callback_names_callable(&self, index: usize) -> bool {
        super::resolution::nth_arg_expr(self.args, index).is_some_and(|expr| {
            matches!(
                expr,
                Expression::Literal(Literal::String(_))
                    | Expression::PartialApplication(_)
                    | Expression::Array(_)
                    | Expression::LegacyArray(_)
            )
        })
    }

    fn callable_value_return_type(
        &self,
        callable: &PhpType,
        param_types: &[PhpType],
    ) -> Option<PhpType> {
        crate::Backend::infer_callable_value_return_type(
            callable,
            param_types,
            &self.ctx.as_resolution_ctx(),
        )
    }

    fn same_arg_expression(&self, a: usize, b: usize) -> bool {
        let name = |index: usize| match super::resolution::nth_arg_expr(self.args, index) {
            Some(Expression::Variable(Variable::Direct(dv))) => Some(dv.name),
            _ => None,
        };
        name(a).is_some_and(|a| name(b) == Some(a))
    }

    fn arg_atom_text(&self, index: usize) -> Option<String> {
        match super::resolution::nth_arg_expr(self.args, index)? {
            Expression::ConstantAccess(ca) => {
                Some(crate::util::strip_fqn_prefix(bytes_to_str(ca.name.value())).to_string())
            }
            Expression::Literal(Literal::Integer(i)) => Some(bytes_to_str(i.raw).to_string()),
            _ => None,
        }
    }

    fn callback_param_narrowing(
        &self,
        index: usize,
        param_index: usize,
        subject: &PhpType,
        passes: bool,
    ) -> Option<PhpType> {
        let expr = super::resolution::nth_arg_expr(self.args, index)?;
        super::callback_narrowing::narrow_callback_param(
            expr,
            param_index,
            subject,
            passes,
            Some(&self.ctx.file.class_loader),
            &self.ctx.written_names(),
        )
    }

    fn narrows(&self, inferred: &PhpType, declared: &PhpType) -> bool {
        crate::class_lookup::is_subtype_of_typed(inferred, declared, self.ctx.file.class_loader)
    }

    fn callback_assertion_split(
        &self,
        index: usize,
        param_index: usize,
        subject: &PhpType,
    ) -> Option<(Option<PhpType>, bool)> {
        use crate::type_engine::type_ops::condition_facts::{
            callable_assertions, split_by_assertions,
        };
        let expr = super::resolution::nth_arg_expr(self.args, index)?;
        let (assertions, parameters) = callable_assertions(expr, self.ctx)?;
        let param = parameters.get(param_index)?;
        split_by_assertions(
            &assertions,
            &param.name,
            subject,
            self.ctx.file.class_loader,
        )
    }

    fn guard_split(&self, guard: &str, subject: &PhpType) -> Option<(Option<PhpType>, bool)> {
        crate::type_engine::type_ops::condition_facts::split_type_by_guard_name(
            guard,
            subject,
            Some(&self.ctx.file.class_loader),
        )
    }

    fn falsy_part(&self, ty: &PhpType) -> Option<PhpType> {
        crate::type_engine::type_ops::condition_facts::falsy_part(ty, self.ctx.file.class_loader)
    }

    fn object_property(
        &self,
        object: &PhpType,
        name: &str,
    ) -> Option<super::array_func_rules::ObjectProperty> {
        object_property_from_scope(object, name, self.ctx)
    }

    fn iteration_view(&self, ty: &PhpType) -> Option<PhpType> {
        super::iterable_elements::iteration_view(
            ty,
            &super::iterable_elements::IterableCtx::from_var_ctx(self.ctx),
        )
    }

    fn object_string_conversion(&self, object: &PhpType) -> Option<PhpType> {
        let class_name = object.class_name()?;
        let class = crate::class_lookup::find_or_load_resolved(
            class_name.trim_start_matches('\\'),
            self.ctx.file.all_classes,
            self.ctx.file.class_loader,
        )?;
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            &class,
            self.ctx.file.class_loader,
            self.ctx.resolved_class_cache,
        );
        match resolved.get_method_ci("__toString") {
            // An override may only narrow the return, so the declared one
            // holds for a subclass too.
            Some(method) => Some(
                method
                    .return_type
                    .clone()
                    .or_else(|| method.native_return_type.clone())
                    .filter(|ty| ty.is_string_subtype())
                    .unwrap_or_else(PhpType::string),
            ),
            None if class.is_final_for_types() || object.is_exact_class() => Some(PhpType::never()),
            None => None,
        }
    }
}

/// [`ArrayFuncArgs::object_property`] read from the class the call is
/// written in: a `private` property is readable from its own class, a
/// `protected` one from the declaring class's family.
fn object_property_from_scope(
    object: &PhpType,
    name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Option<super::array_func_rules::ObjectProperty> {
    use super::array_func_rules::ObjectProperty;
    use crate::types::Visibility;
    let class_name = object.class_name()?;
    let class = crate::class_lookup::find_or_load_resolved(
        class_name.trim_start_matches('\\'),
        ctx.file.all_classes,
        ctx.file.class_loader,
    )?;
    // A subclass instance may declare what the class hides from here.
    let exact = class.is_final_for_types() || object.is_exact_class();
    let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
        &class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let Some(property) = resolved.get_property(name).filter(|p| !p.is_static) else {
        return Some(if exact {
            ObjectProperty::Missing
        } else {
            ObjectProperty::Unknown
        });
    };
    let value = || {
        property
            .type_hint
            .clone()
            .or_else(|| property.native_type_hint.clone())
            .unwrap_or_else(PhpType::mixed)
    };
    let current = ctx.current_class;
    let readable = match property.visibility {
        Visibility::Public => true,
        Visibility::Private => current.fqn() == class.fqn(),
        Visibility::Protected => {
            // The merged class no longer says which ancestor declared the
            // property, so the scope is checked against the whole family.
            current.fqn() == class.fqn()
                || crate::class_lookup::is_subtype_of(
                    current,
                    class.fqn().as_str(),
                    ctx.file.class_loader,
                )
                || crate::class_lookup::is_subtype_of(
                    &class,
                    current.fqn().as_str(),
                    ctx.file.class_loader,
                )
        }
    };
    if readable {
        return Some(ObjectProperty::Readable(value()));
    }
    if resolved.has_method("__isset") && resolved.has_method("__get") {
        return Some(ObjectProperty::Unknown);
    }
    Some(if exact {
        ObjectProperty::Missing
    } else if property.visibility == Visibility::Private {
        ObjectProperty::Unknown
    } else {
        ObjectProperty::MaybeReadable(value())
    })
}

/// For known array-producing functions, resolve the **raw output type**
/// (e.g. `list<User>`) from the input arguments.
///
/// Used by foreach and destructuring resolution so that iterating over
/// `array_filter(...)` etc. preserves element types.  Element-extracting
/// functions are handled by [`resolve_array_func_element_type`], which the
/// caller consults first.
pub(in crate::type_engine) fn resolve_array_func_raw_type(
    func_name: &str,
    args: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    array_func_raw_type(func_name, &AstArrayFuncArgs { args, ctx })
}

/// For known array functions, resolve the **element type**
/// (e.g. `User`) of the output.
///
/// Used by `resolve_rhs_expression` so that `$item = array_pop($users)`
/// resolves `$item` to `User`.
pub(in crate::type_engine) fn resolve_array_func_element_type(
    func_name: &str,
    args: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    array_func_element_type(func_name, &AstArrayFuncArgs { args, ctx })
}

/// The literal or refined `string` a string builtin returns for these
/// arguments.
///
/// See [`super::string_func_rules`] for which functions it covers and why
/// the narrower answer matters.
pub(in crate::type_engine) fn resolve_string_func_return_type(
    func_name: &str,
    args: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    if !super::string_func_rules::is_builtin_string_function(
        func_name,
        ctx.function_loader(),
        args.span().start.offset,
    ) {
        return None;
    }
    super::string_func_rules::string_func_return_type(func_name, &AstArrayFuncArgs { args, ctx })
}

/// Extract per-argument source text from a parsed `ArgumentList`.
///
/// Returns one `String` per argument by walking the AST nodes and
/// extracting their spans. This avoids serialising the argument list
/// to a flat string and then re-splitting with `split_top_level_commas`.
pub(crate) fn extract_arg_texts_from_ast(
    argument_list: &mago_syntax::cst::ArgumentList<'_>,
    content: &str,
) -> Vec<String> {
    argument_list
        .arguments
        .iter()
        .map(|arg| {
            let value_span = match arg {
                mago_syntax::cst::argument::Argument::Positional(pos) => pos.value.span(),
                mago_syntax::cst::argument::Argument::Named(named) => named.value.span(),
            };
            let start = value_span.start.offset as usize;
            let end = value_span.end.offset as usize;
            let value = if end <= content.len() {
                &content[start..end]
            } else {
                ""
            };
            // Preserve the `name:` prefix for named arguments so that
            // downstream argument binding (`bind_text_args_to_params`) can
            // route them to the parameter they target rather than their
            // source-order slot. Without it, `f(b: 1, a: 2)` would bind `a`
            // to the value `1` and misresolve conditional return types and
            // template parameters that key on `a`.
            match arg {
                mago_syntax::cst::argument::Argument::Named(named) => {
                    let name = crate::atom::bytes_to_str(named.name.value);
                    format!("{name}: {value}")
                }
                // A spread keeps its `...`, as it is written in the source the
                // text-driven caller splits, so a variadic parameter takes the
                // array's elements rather than the array.
                mago_syntax::cst::argument::Argument::Positional(pos) if pos.ellipsis.is_some() => {
                    format!("...{value}")
                }
                mago_syntax::cst::argument::Argument::Positional(_) => value.to_string(),
            }
        })
        .collect()
}

/// Infer the return type of a callback (arrow function or closure) with
/// its parameters seeded, in order, to `param_types`.
///
/// For arrow functions: resolves `arrow.expression` directly.
/// For closures: what every way out of the body carries, read by walking
/// it (see [`closure_body_type`]).
///
/// [`closure_body_type`]: crate::type_engine::variable::rhs_resolution::closure_body_type
fn infer_callback_return_type(
    callback_expr: &Expression<'_>,
    param_types: &[PhpType],
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let arrow = match callback_expr {
        Expression::ArrowFunction(arrow) => arrow,
        Expression::Closure(closure) => {
            return crate::type_engine::variable::rhs_resolution::closure_body_type(
                callback_expr,
                closure,
                param_types,
                ctx,
            );
        }
        _ => return None,
    };
    let body_expr = arrow.expression;

    // Build a scope resolver that maps each callback parameter to the
    // value it is handed.  Include ClassInfo when available so that
    // property access resolution can find the class members.
    //
    // A union element type seeds one entry per alternative rather than one
    // entry holding the whole union: two instantiations of the same class
    // (`Builder<A>|Builder<B>`) resolve to one class, and a single entry
    // could only carry the union as its type string, leaving a `@return T`
    // on that class with no instantiation to substitute from.
    let seed_member = |ty: &PhpType| -> ResolvedType {
        match ty
            .base_name()
            .and_then(|name| (ctx.file.class_loader)(Fqn::new(name)))
        {
            Some(cls) => ResolvedType::from_both_arc(ty.clone(), cls),
            None => ResolvedType::from_type_string(ty.clone()),
        }
    };
    // A callback that takes no parameters ignores what it is handed, but
    // its body still decides the result.
    let seeded: Vec<(String, Vec<ResolvedType>)> = arrow
        .parameter_list
        .parameters
        .iter()
        .zip(param_types)
        .map(|(param, ty)| {
            let resolved = match ty.kind() {
                crate::php_type::TypeKind::Union(members) => {
                    members.iter().map(seed_member).collect()
                }
                _ => vec![seed_member(ty)],
            };
            (bytes_to_str(param.variable.name).to_string(), resolved)
        })
        .collect();

    // The rest is captured from the scope around the callback, `$this`
    // included: a closure around it may be bound to another object.  A
    // parameter hides the outer variable of its name, and what a check
    // proved about a path through that one.
    let is_param_read = |key: &str| {
        arrow.parameter_list.parameters.iter().any(|param| {
            let name = bytes_to_str(param.variable.name);
            key == name || condition_facts::key_reads_variable(key, name)
        })
    };
    let scope_resolver = |var: &str| -> Vec<ResolvedType> {
        if let Some((_, types)) = seeded.iter().find(|(name, _)| name == var) {
            return types.clone();
        }
        if is_param_read(var) {
            return Vec::new();
        }
        crate::type_engine::variable::rhs_resolution::resolve_var_types(var, ctx, ctx.cursor_offset)
    };

    // Create a synthetic context with the scope resolver.  A static arrow
    // function has no `$this`, and neither does one written where there is
    // none.
    let body_offset = body_expr.span().start.offset;
    let infer_ctx = VarResolutionCtx {
        loaders: ctx.loaders,
        resolved_class_cache: ctx.resolved_class_cache,
        scope_var_resolver: Some(&scope_resolver),
        without_this: arrow.r#static.is_some() || ctx.without_this,
        ..VarResolutionCtx::new("", ctx.file, ctx.current_class, body_offset)
    };

    super::iterable_elements::resolve_expression_type(body_expr, &infer_ctx)
}

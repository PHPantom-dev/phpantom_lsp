//! What a type says about a value's truthiness, and the types a value is
//! narrowed to once its truthiness, emptiness, or nullness is known.

use super::*;

/// The truthiness of a named type, bare or with type arguments.
///
/// A class instance is truthy, except for the built-in classes that overload
/// the conversion: a zero `GMP` or `BcMath\Number` and an empty
/// `SimpleXMLElement` are falsy.  A class name is always truthy: no class is
/// called `''` or `'0'`.  A `non-empty-string` is not: `'0'` is non-empty
/// and falsy.
fn named_truthiness(name: &str) -> Option<bool> {
    let name = name.strip_prefix('\\').unwrap_or(name);
    match name.to_ascii_lowercase().as_str() {
        "gmp" | "bcmath\\number" | "simplexmlelement" | "simplexmliterator" => None,
        "object" | "non-falsy-string" | "truthy-string" | "non-empty-array" | "non-empty-list"
        | "positive-int" | "negative-int" | "non-zero-int" | "callable" | "closure"
        | "class-string" | "interface-string" | "trait-string" | "enum-string"
        | "non-empty-mixed" => Some(true),
        other if is_keyword_type(other) => None,
        _ => Some(true),
    }
}

impl PhpType {
    /// Return the non-null part of a type.
    ///
    /// For a union like `User|null`, returns `Some(Named("User"))`.
    /// For `User|Admin|null`, returns `Some(Union([Named("User"), Named("Admin")]))`.
    /// For a type that doesn't contain `null`, returns `None`.
    /// For bare `null`, returns `None`.
    ///
    /// This extracts the non-null part from a union type.
    pub fn non_null_type(&self) -> Option<PhpType> {
        match self.kind() {
            TypeKind::Nullable(inner) => Some(inner.clone()),
            TypeKind::Union(members) => {
                let non_null: Vec<&PhpType> = members.iter().filter(|m| !m.is_null()).collect();
                match non_null.len() {
                    0 => None,
                    1 => Some(non_null[0].clone()),
                    _ => Some(
                        PhpType::union(non_null.into_iter().cloned().collect())
                            .with_benevolence_of(self),
                    ),
                }
            }
            // Not a union or nullable — no null to strip.
            _ => None,
        }
    }

    /// Whether every value of this type is truthy, or none of them is.
    ///
    /// `None` for the types that span both (`string` holds `''`, `int`
    /// holds `0`, `array` holds `[]`), which leaves a caller reasoning
    /// about a truthiness test undecided rather than guessing.
    ///
    /// This is a single atomic member's truthiness: a union or nullable
    /// spans its members and is therefore undecided.
    pub fn truthiness(&self) -> Option<bool> {
        // A `void` result reads as `null` at runtime.
        if self.is_null() || self.is_void() || self.is_false() {
            return Some(false);
        }
        if self.is_true() {
            return Some(true);
        }
        match self.kind() {
            // PHP's own cast-to-bool rules, read off the literal's value
            // rather than its source text: `''` and `'0'` are the only falsy
            // strings, so `'0.0'` and `' '` are truthy.  A number the parsers
            // cannot read is one no `0` spelling produces, so it counts as
            // truthy rather than leaving the whole branch undecided.
            TypeKind::Literal(value) => Some(match value.as_ref() {
                LiteralValue::String(_) => value
                    .string_content()
                    .is_none_or(|text| !text.is_empty() && text != "0"),
                LiteralValue::Int(_) => value.parse_i64().is_none_or(|value| value != 0),
                LiteralValue::Float(_) => value.parse_f64().is_none_or(|value| value != 0.0),
            }),
            TypeKind::Named(name) => named_truthiness(name),
            // `0` is the one falsy integer, so a range is truthy when it
            // leaves it out and falsy when it is nothing else.
            TypeKind::IntRange(min, max) => {
                let bound = |b: &crate::atom::Atom| b.parse::<i64>().ok();
                let (min, max) = (bound(min), bound(max));
                if min.is_some_and(|min| min > 0) || max.is_some_and(|max| max < 0) {
                    Some(true)
                } else {
                    (min == Some(0) && max == Some(0)).then_some(false)
                }
            }
            // `class-string<Foo>` names a class and `Collection<int>` is an
            // instance of one, so each is truthy whatever its arguments.
            TypeKind::Generic(generic) => named_truthiness(&generic.name),
            TypeKind::ClassString(_) | TypeKind::InterfaceString(_) => Some(true),
            // An object shape or an intersection is an object, which is
            // truthy.  A shape with at least one required field is
            // a non-empty array, and so is one that promises one of its
            // optional fields is there; an empty one (`array{}`) is falsy,
            // and one whose keys are all optional may be either.
            TypeKind::Intersection(_) | TypeKind::ObjectShape(_) => Some(true),
            TypeKind::ArrayShape(..) => {
                let entries = self.shape_entries()?;
                if self.is_non_empty_shape() || entries.iter().any(|entry| !entry.optional) {
                    Some(true)
                } else {
                    entries.is_empty().then_some(false)
                }
            }
            _ => None,
        }
    }

    /// Return the part of a type that can be truthy.
    ///
    /// For `string|false` returns `Some(Named("string"))`, for `?User`
    /// `Some(Named("User"))`, and for `null`, `false`, or `?false` `None`,
    /// since nothing those describe survives a truthiness check.
    ///
    /// Members that are *always* falsy are dropped and `bool` keeps only
    /// its `true` half, which is the subset a truthy `if ($x)` branch
    /// narrows a variable to. Refinements a truthy test could also justify
    /// but that PHP has no plain spelling for are left alone: `int` stays
    /// `int` rather than becoming a range excluding `0`.
    pub fn truthy_type(&self) -> Option<PhpType> {
        match self.kind() {
            TypeKind::Nullable(inner) => inner.truthy_type(),
            // Each member is stripped by recursing rather than by checking
            // only whether the member as a whole is certainly falsy: a
            // `?int` member sitting inside a wider union (`?int|?bool`,
            // built by merging several properties into one array's value
            // type) is not certainly falsy on its own, so a shallow check
            // would leave its `null` in place while a bare `?int` handed to
            // this function directly loses it via the `Nullable` arm above.
            // Recursing makes every member go through the exact same rule
            // regardless of what else shares the union with it.
            TypeKind::Union(members) => {
                let truthy: Vec<PhpType> =
                    members.iter().filter_map(PhpType::truthy_type).collect();
                match truthy.len() {
                    0 => None,
                    1 => truthy.into_iter().next(),
                    _ => Some(PhpType::union(truthy)),
                }
            }
            _ if self.truthiness() == Some(false) => None,
            // A `bool` that survives a truthy test can only have been
            // `true`, and keeping it as `bool` makes the check
            // unfalsifiable: a variable seeded `false` and reassigned in
            // one branch would go on carrying its falsy half for the rest
            // of the scope.
            _ if self.is_bool() => Some(PhpType::true_()),
            // `[]` is the only falsy array, so an array that survives a
            // truthy test has at least one entry.  Carrying that in the
            // type is what lets a later `foreach` know its body runs.
            _ if self.is_array_like() => Some(self.non_empty_array_form()),
            // A truthy value of any type is what `non-empty-mixed` names.
            _ if self.is_mixed() => Some(PhpType::non_empty_mixed()),
            // `''` and `'0'` are the falsy strings, so a string that
            // survives is neither.
            TypeKind::Named(name) => Some(match name.as_str() {
                "string" | "non-empty-string" => PhpType::non_falsy_string(),
                "lowercase-string" | "non-empty-lowercase-string" => PhpType::intersection(vec![
                    PhpType::lowercase_string(),
                    PhpType::non_falsy_string(),
                ]),
                "uppercase-string" | "non-empty-uppercase-string" => PhpType::intersection(vec![
                    PhpType::uppercase_string(),
                    PhpType::non_falsy_string(),
                ]),
                "literal-string" | "non-empty-literal-string" => PhpType::intersection(vec![
                    PhpType::literal_string(),
                    PhpType::non_falsy_string(),
                ]),
                _ => self.clone(),
            }),
            _ => Some(self.clone()),
        }
    }

    /// Return the part of a type that can be falsy.
    ///
    /// The mirror of [`Self::truthy_type`], for the branch an `if ($x)`
    /// skips rather than the one it enters. Members that are *always*
    /// truthy are dropped and the rest keep only their falsy values: `bool`
    /// becomes `false`, `int` becomes `0`, `string` becomes `''|'0'`, an
    /// array that may be empty becomes `array{}`, and `mixed` becomes the
    /// fixed set of every falsy value.  `None` comes back when nothing the
    /// type describes could have been falsy.
    pub fn falsy_type(&self) -> Option<PhpType> {
        let mut falsy = Vec::new();
        self.push_falsy_members(&mut falsy);
        match falsy.len() {
            0 => None,
            1 => falsy.pop(),
            _ => Some(PhpType::union(falsy)),
        }
    }

    /// Append this type's falsy members to `out`.
    ///
    /// The unions and nullables a type is built from are flattened on the
    /// way, so [`Self::union`] is handed one list of atoms and can
    /// deduplicate the `null` that every nullable member contributes:
    /// `?int|?string` is falsy as `int|null|string`, not as a union with
    /// the same `null` in it twice.
    fn push_falsy_members(&self, out: &mut Vec<PhpType>) {
        match self.kind() {
            // `null` is falsy, so it survives whatever the inner type does.
            TypeKind::Nullable(inner) => {
                inner.push_falsy_members(out);
                out.push(PhpType::null());
            }
            TypeKind::Union(members) => {
                for member in members.iter() {
                    member.push_falsy_members(out);
                }
            }
            _ if self.truthiness() == Some(true) => {}
            _ if self.is_bool() => out.push(PhpType::false_()),
            _ if self.is_mixed() => {
                out.extend([
                    PhpType::literal_int("0"),
                    PhpType::literal_float("0.0"),
                    PhpType::literal_string_value(""),
                    PhpType::literal_string_value("0"),
                    PhpType::array_shape(Vec::new()),
                    PhpType::false_(),
                    PhpType::null(),
                ]);
            }
            TypeKind::IntRange(min, max) => {
                let bound = |b: &Atom| b.parse::<i64>().ok();
                let above_min = bound(min).is_none_or(|min| min <= 0);
                let below_max = bound(max).is_none_or(|max| max >= 0);
                if above_min && below_max {
                    out.push(PhpType::literal_int("0"));
                }
            }
            TypeKind::Named(name) => with_keyword_lowercase(name, |lower| match lower {
                "int" | "integer" | "non-negative-int" | "non-positive-int" => {
                    out.push(PhpType::literal_int("0"));
                }
                "float" | "double" => out.push(PhpType::literal_float("0.0")),
                "string" => {
                    out.push(PhpType::literal_string_value(""));
                    out.push(PhpType::literal_string_value("0"));
                }
                "non-empty-string" | "numeric-string" => {
                    out.push(PhpType::literal_string_value("0"));
                }
                "numeric" => out.extend([
                    PhpType::literal_int("0"),
                    PhpType::literal_float("0.0"),
                    PhpType::literal_string_value("0"),
                ]),
                "array-key" => out.extend([
                    PhpType::literal_int("0"),
                    PhpType::literal_string_value(""),
                    PhpType::literal_string_value("0"),
                ]),
                "scalar" => out.extend([
                    PhpType::literal_int("0"),
                    PhpType::literal_float("0.0"),
                    PhpType::literal_string_value(""),
                    PhpType::literal_string_value("0"),
                    PhpType::false_(),
                ]),
                _ if self.is_array_like() => out.push(PhpType::array_shape(Vec::new())),
                _ => out.push(self.clone()),
            }),
            // `[]` is the only falsy array, whatever the array was declared
            // to hold.
            _ if self.is_array_like() => out.push(PhpType::array_shape(Vec::new())),
            _ => out.push(self.clone()),
        }
    }

    /// Whether `members` between them hold every falsy value.
    ///
    /// `non-empty-mixed` is every value but the falsy ones, so beside
    /// members that make up the rest it is `mixed` again: the join of the
    /// two sides of an `if ($x)` on a `mixed` subject.
    pub fn hold_every_falsy_value<'a>(members: impl Iterator<Item = &'a PhpType> + Clone) -> bool {
        let Some(falsy) = PhpType::mixed().falsy_type() else {
            return false;
        };
        falsy
            .union_members()
            .into_iter()
            .all(|value| members.clone().any(|member| value.is_subtype_of(member)))
    }

    /// The non-empty counterpart of an array type: `array<K, V>` becomes
    /// `non-empty-array<K, V>` and `list<T>` becomes `non-empty-list<T>`.
    /// The `T[]` slice spelling is sugar for `array<T>` and refines the
    /// same way, and a shape whose entries are all optional promises one of
    /// them is there (`non-empty-array{…}`).
    ///
    /// Everything else comes back unchanged, including a shape that
    /// requires an entry already, the empty shape (which holds none to
    /// promise), and a type that is non-empty by name already.
    pub fn non_empty_array_form(&self) -> PhpType {
        // An unsealed shape answers `kind()` with its widened `array<K, V>`,
        // and refining that would drop the entries it lists.
        if self.as_unsealed_shape().is_some() {
            return self.clone();
        }
        match self.kind() {
            TypeKind::ArrayShape(entries, _) if !entries.is_empty() => {
                PhpType::non_empty_shape(self.clone())
            }
            TypeKind::Named(name) if name == "array" => PhpType::named(atom("non-empty-array")),
            TypeKind::Named(name) if name == "list" => PhpType::named(atom("non-empty-list")),
            TypeKind::Generic(generic) if generic.name == "array" => {
                PhpType::generic_atom(atom("non-empty-array"), generic.args.clone())
            }
            TypeKind::Generic(generic) if generic.name == "list" => {
                PhpType::generic_atom(atom("non-empty-list"), generic.args.clone())
            }
            TypeKind::Array(element) => {
                PhpType::generic_atom(atom("non-empty-array"), vec![element.clone()])
            }
            _ => self.clone(),
        }
    }

    /// The array type a `non-empty-*` one refines: `non-empty-array<K, V>`
    /// becomes `array<K, V>` and `non-empty-list<T>` becomes `list<T>`, the
    /// reverse of [`non_empty_array_form`](Self::non_empty_array_form).
    ///
    /// Everything else comes back unchanged.
    pub fn possibly_empty_array_form(&self) -> PhpType {
        if self.as_unsealed_shape().is_some() {
            return self.clone();
        }
        if let TypeKind::NonEmptyShape(shape) = self.raw_kind() {
            return shape.clone();
        }
        match self.kind() {
            TypeKind::Named(name) if name == "non-empty-array" => PhpType::named(atom("array")),
            TypeKind::Named(name) if name == "non-empty-list" => PhpType::named(atom("list")),
            TypeKind::Generic(generic) if generic.name == "non-empty-array" => {
                PhpType::generic_atom(atom("array"), generic.args.clone())
            }
            TypeKind::Generic(generic) if generic.name == "non-empty-list" => {
                PhpType::generic_atom(atom("list"), generic.args.clone())
            }
            _ => self.clone(),
        }
    }

    /// Whether this type promises at least one entry.
    ///
    /// An optional entry (`array{a?: int}`) can be the only one there is,
    /// so a shape only counts once one of its entries is required or it
    /// promises one of them is there, and a union only counts once every
    /// member does.
    pub fn is_provably_non_empty(&self) -> bool {
        match self.kind() {
            TypeKind::Named(name) => is_non_empty_array_name(name.as_str()),
            TypeKind::Generic(generic) => is_non_empty_array_name(generic.name.as_str()),
            TypeKind::ArrayShape(..) => {
                self.is_non_empty_shape()
                    || self
                        .shape_entries()
                        .is_some_and(|entries| entries.iter().any(|entry| !entry.optional))
            }
            TypeKind::Union(members) => members.iter().all(PhpType::is_provably_non_empty),
            _ => false,
        }
    }

    /// The type left behind after `unset($var[$key])` (or an element unset
    /// off a nested array-access chain) removes one entry.
    ///
    /// `key` is the literal key being removed, when known (an integer key
    /// spelled in decimal) — `None` for a dynamic key (`unset($arr[$i])`). A non-array-like type (an
    /// `ArrayAccess` object routes through `offsetUnset` instead of real
    /// array mutation) comes back unchanged.
    ///
    /// A shape drops the matching entry outright when the key is known,
    /// since that key provably no longer exists. A dynamic key could have
    /// removed any one of the shape's entries, so every entry becomes
    /// optional instead — none of them is provably still there. Either way
    /// a shape that loses its only required entries is no longer provably
    /// non-empty, which is what lets a following `foreach` know its body
    /// might not run. Losing an entry also breaks a list's sequential-key
    /// promise, so a list shape is demoted to a plain array shape. The
    /// shape remembers the index its next append writes, which removing the
    /// entry that set it does not lower.
    ///
    /// A `non-empty-array`/`non-empty-list` (tracked by name, not by
    /// entries) loses that promise unconditionally: removing any one
    /// element could have emptied it out entirely. A `list<T>` that may
    /// have lost an entry leaves a gap in its keys, so it becomes
    /// `array<int, T>`.
    pub fn after_element_unset(&self, key: Option<&str>) -> PhpType {
        match self.kind() {
            TypeKind::Nullable(inner) => PhpType::nullable(inner.after_element_unset(key)),
            TypeKind::Union(members) => {
                PhpType::union(members.iter().map(|m| m.after_element_unset(key)).collect())
            }
            // A list has no string keys, so removing one leaves it as it was.
            TypeKind::Named(name)
                if key.is_some_and(is_string_key) && is_list_name(name.as_str()) =>
            {
                self.clone()
            }
            TypeKind::Generic(generic)
                if key.is_some_and(is_string_key) && is_list_name(generic.name.as_str()) =>
            {
                self.clone()
            }
            // A key type that names the removed key as a literal no longer
            // holds it; one left with no keys at all is the empty array.
            TypeKind::Generic(generic)
                if matches!(generic.name.as_str(), "array" | "non-empty-array")
                    && let [key_type, value_type] = generic.args.as_slice()
                    && let Some(key) = key
                    && let Some(remaining) = key_type_without_literal(key_type, key) =>
            {
                match remaining {
                    Some(remaining) => PhpType::generic_array(remaining, value_type.clone()),
                    None => PhpType::array_shape(Vec::new()),
                }
            }
            TypeKind::Named(name) if name == "non-empty-array" => PhpType::named(atom("array")),
            // A truthy value that was an array may have lost its only entry.
            TypeKind::Named(name) if name == "non-empty-mixed" => PhpType::mixed(),
            TypeKind::Named(name) if is_list_name(name.as_str()) => {
                PhpType::generic_array(PhpType::int(), PhpType::mixed())
            }
            TypeKind::Generic(generic) if generic.name == "non-empty-array" => {
                PhpType::generic_atom(atom("array"), generic.args.clone())
            }
            TypeKind::Generic(generic) if is_list_name(generic.name.as_str()) => {
                PhpType::generic_array(
                    PhpType::int(),
                    generic.args.first().cloned().unwrap_or_else(PhpType::mixed),
                )
            }
            TypeKind::ArrayShape(entries, order) => {
                // A positional entry is addressed by its index, which only
                // stays the same once it is spelled out: removing an earlier
                // entry (or making it optional) would otherwise renumber it.
                let runtime_keys = super::shape_keys::runtime_shape_keys(entries);
                let updated: Vec<ShapeEntry> = match (key, runtime_keys) {
                    (Some(key), Some(runtime_keys)) => {
                        let Some(removed) = runtime_keys.iter().position(|k| k == key) else {
                            return self.clone();
                        };
                        entries
                            .iter()
                            .zip(runtime_keys)
                            .enumerate()
                            .filter(|(slot, _)| *slot != removed)
                            .map(|(slot, (entry, runtime_key))| {
                                let mut entry = entry.clone();
                                if slot > removed {
                                    entry.key = Some(runtime_key);
                                }
                                entry
                            })
                            .collect()
                    }
                    (Some(key), None) => entries
                        .iter()
                        .filter(|entry| entry.key.as_deref() != Some(key))
                        .cloned()
                        .collect(),
                    (None, runtime_keys) => entries
                        .iter()
                        .enumerate()
                        .map(|(slot, entry)| {
                            let mut entry = entry.clone();
                            entry.optional = true;
                            if let Some(runtime_keys) = &runtime_keys {
                                entry.key = Some(runtime_keys[slot].clone());
                            }
                            entry
                        })
                        .collect(),
                };
                // PHP keeps the array's next free index, so an append after
                // the removal lands where it would have before it.
                let shape = PhpType::array_shape_ordered(updated, *order);
                match self.next_free_index() {
                    Some(next) => PhpType::with_next_index(shape, next),
                    None => shape,
                }
            }
            _ => self.clone(),
        }
    }
}

impl PhpType {
    /// This `array<K, V>` or `non-empty-array<K, V>` once a check proved it
    /// does not hold the key `key` (spelled the way
    /// [`PhpType::after_element_unset`] receives it): `K` loses the literal
    /// that names it. `None` when this is not such an array or `K` names no
    /// such literal, and for a `non-empty-array` that would have no keys left.
    pub fn without_key_literal(&self, key: &str) -> Option<PhpType> {
        let TypeKind::Generic(generic) = self.kind() else {
            return None;
        };
        let [key_type, value_type] = generic.args.as_slice() else {
            return None;
        };
        match (
            generic.name.as_str(),
            key_type_without_literal(key_type, key)?,
        ) {
            ("array", None) => Some(PhpType::array_shape(Vec::new())),
            (name @ ("array" | "non-empty-array"), Some(remaining)) => Some(PhpType::generic_atom(
                atom(name),
                vec![remaining, value_type.clone()],
            )),
            _ => None,
        }
    }
}

/// `key_type` without the literal member that names the array key `key`
/// (spelled the way [`PhpType::after_element_unset`] receives it): `Some`
/// of the members left, `Some(None)` when none are, and `None` when no
/// member is that literal.
fn key_type_without_literal(key_type: &PhpType, key: &str) -> Option<Option<PhpType>> {
    let members = key_type.union_members();
    let names_key = |member: &PhpType| match member.as_literal() {
        Some(LiteralValue::Int(raw)) => raw
            .parse::<i64>()
            .is_ok_and(|value| value.to_string() == key),
        Some(literal @ LiteralValue::String(_)) => {
            literal.string_content().is_some_and(|content| {
                if super::shape_keys::is_decimal_int_array_key(&content) {
                    content
                        .parse::<i64>()
                        .is_ok_and(|value| value.to_string() == key)
                } else {
                    content == key
                }
            })
        }
        _ => false,
    };
    if !members.iter().any(|member| names_key(member)) {
        return None;
    }
    let remaining: Vec<PhpType> = members
        .into_iter()
        .filter(|member| !names_key(member))
        .cloned()
        .collect();
    Some((!remaining.is_empty()).then(|| PhpType::union(remaining)))
}

/// Whether an array key, as [`PhpType::after_element_unset`] receives it,
/// is a string key rather than an integer one.
fn is_string_key(key: &str) -> bool {
    !super::shape_keys::is_decimal_int_array_key(key)
}

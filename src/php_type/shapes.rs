//! Reading and joining array and object shapes.

use super::runtime_join::is_runtime_value_subtype;

use super::*;

impl PhpType {
    /// This shape as the generic array it describes, when it reaches an
    /// integer key past every one the shapes among `before` reach, or
    /// `None`. A union widens each of its shapes that does.
    ///
    /// A value that keeps lengthening a shape from one pass to the next
    /// (`$a = [...$a, $x]` in a loop, or a callback whose return feeds its
    /// own parameter) lengthens it as many times as it runs, which nothing
    /// counts: the shape the passes end on would claim the array holds at
    /// most as many entries as there were passes. A shape whose integer keys
    /// stay put holds what each pass writes into them, which it keeps
    /// saying. Only a shape grows, so `before` holding none widens nothing.
    pub(crate) fn widen_lengthened_shape(&self, before: &[&PhpType]) -> Option<PhpType> {
        if let TypeKind::Union(members) = self.kind() {
            let widened: Vec<Option<PhpType>> = members
                .iter()
                .map(|member| member.widen_lengthened_shape(before))
                .collect();
            if widened.iter().all(Option::is_none) {
                return None;
            }
            return Some(PhpType::union(
                members
                    .iter()
                    .zip(widened)
                    .map(|(member, widened)| widened.unwrap_or_else(|| member.clone()))
                    .collect(),
            ));
        }
        // The highest integer key a sealed shape lists, `Some(None)` for a
        // shape that lists none, and `None` for anything else.
        let max_int_key = |shape: &PhpType| -> Option<Option<i64>> {
            if shape.as_unsealed_shape().is_some() {
                return None;
            }
            let TypeKind::ArrayShape(entries, _) = shape.kind() else {
                return None;
            };
            let keys = runtime_shape_keys(entries)?;
            Some(keys.iter().filter_map(|key| canonical_int_key(key)).max())
        };
        let reached = max_int_key(self)??;
        let mut reached_before = None;
        for array in before {
            for member in array.union_members() {
                if let Some(max) = max_int_key(member) {
                    reached_before = reached_before.max(Some(max));
                }
            }
        }
        if reached_before?.is_some_and(|max| max >= reached) {
            return None;
        }
        let entries = self.shape_entries()?;
        if !self.is_list_shape() && entries.iter().any(|entry| entry.key.is_some()) {
            // Integer keys that reach higher on every pass keep reaching
            // higher, from the lowest one listed: `$a[$n + 1] = …` over
            // `[0 => …]` writes `int<0, max>`, not any `int`.
            if let Some(keys) = runtime_shape_keys(entries)
                && let Some(lowest) = keys
                    .iter()
                    .map(|key| canonical_int_key(key))
                    .collect::<Option<Vec<i64>>>()
                    .and_then(|keys| keys.into_iter().min())
                && let Some(value) = self.iterable_element_type()
            {
                return Some(PhpType::generic_array(
                    PhpType::int_range(lowest.to_string(), "max"),
                    value,
                ));
            }
            return Some(self.generalized_array());
        }
        let value = self.iterable_element_type()?;
        let non_empty = entries.iter().any(|entry| !entry.optional);
        Some(PhpType::generic_atom(
            crate::atom::atom(if non_empty { "non-empty-list" } else { "list" }),
            vec![value],
        ))
    }

    /// Look up the value type for a specific key in an array shape.
    ///
    /// Given a parsed `array{name: string, user: User}` and key `"user"`,
    /// returns `Some(&PhpType::named("User"))`.
    ///
    /// For positional (unkeyed) entries like `array{User, Address}`, a
    /// numeric string key (e.g. `"0"`, `"1"`) matches the entry at that
    /// index position. This mirrors PHPStan's behaviour where positional
    /// entries implicitly have numeric keys.
    ///
    /// Also handles nullable shapes (`?array{…}`) by delegating to the
    /// inner type.
    ///
    /// Returns `None` if this is not an array shape or the key is not found.
    pub fn shape_value_type(&self, key: &str) -> Option<&PhpType> {
        self.shape_entry(key).map(|entry| &entry.value_type)
    }

    /// The shape entry `key` addresses, which [`shape_value_type`] reads the
    /// value type off.
    ///
    /// A caller that has to know whether the entry may be absent (an offset
    /// read of a missing key is `null`, an argument for it is not required)
    /// needs the entry itself rather than just its type.
    ///
    /// [`shape_value_type`]: PhpType::shape_value_type
    pub fn shape_entry(&self, key: &str) -> Option<&ShapeEntry> {
        if let Some(unsealed) = self.as_unsealed_shape() {
            return unsealed.shape.shape_entry(key);
        }
        match self.kind() {
            TypeKind::ArrayShape(entries, _) => {
                // First try an exact key match (handles named and explicit
                // numeric keys like `array{0: User, 1: Address}`).
                if let Some(entry) = entries.iter().find(|e| e.key.as_deref() == Some(key)) {
                    return Some(entry);
                }
                // Fall back to positional index matching: if the key is a
                // valid numeric index, match the Nth positional (unkeyed)
                // entry. This handles `array{User, Address}` where the
                // entries have `key: None`.
                if let Ok(idx) = key.parse::<usize>() {
                    let mut positional_idx = 0usize;
                    for entry in entries {
                        if entry.key.is_none() {
                            if positional_idx == idx {
                                return Some(entry);
                            }
                            positional_idx += 1;
                        }
                    }
                }
                None
            }
            TypeKind::Nullable(inner) => inner.shape_entry(key),
            // `array<string, mixed>&array{at: Carbon}` holds the entry its
            // shape member lists; the other members only bound the rest.
            TypeKind::Union(members) | TypeKind::Intersection(members) => {
                members.iter().find_map(|m| m.shape_entry(key))
            }
            _ => None,
        }
    }

    /// Look up the value type for a specific key in an array shape,
    /// returning an owned `PhpType`.
    ///
    /// Unlike [`shape_value_type`](Self::shape_value_type), this method
    /// accounts for optional entries: when a key is marked optional
    /// (`key?: type`), the returned type is wrapped in `Nullable` so
    /// that downstream narrowing can strip `null` when the key is
    /// known to be present.
    ///
    /// Returns `None` if this is not an array shape or the key is not
    /// found.
    pub fn extract_shape_key_type(&self, key: &str) -> Option<PhpType> {
        if let Some(unsealed) = self.as_unsealed_shape() {
            return unsealed.shape.extract_shape_key_type(key);
        }
        match self.kind() {
            TypeKind::ArrayShape(..) => self.shape_entry(key).map(|entry| {
                if entry.optional {
                    PhpType::nullable(entry.value_type.clone())
                } else {
                    entry.value_type.clone()
                }
            }),
            TypeKind::Nullable(inner) => inner.extract_shape_key_type(key),
            TypeKind::Union(members) => {
                // Every alternative contributes its own entry: reading
                // offset 1 of `array{string, null}|array{string, Err}` is
                // `null|Err`, not whichever alternative comes first.
                let found: Vec<PhpType> = members
                    .iter()
                    .filter_map(|m| m.extract_shape_key_type(key))
                    .collect();
                (!found.is_empty()).then(|| PhpType::union(found))
            }
            _ => None,
        }
    }

    /// Return the shape entries if this is an `ArrayShape` or `ObjectShape`.
    ///
    /// Also handles nullable shapes by delegating to the inner type.
    /// Returns `None` for all other variants.
    pub fn shape_entries(&self) -> Option<&[ShapeEntry]> {
        match self.kind() {
            TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => Some(entries),
            TypeKind::Nullable(inner) => inner.shape_entries(),
            TypeKind::Union(members) => {
                // Find the first array/object shape member in the union.
                members.iter().find_map(|m| m.shape_entries())
            }
            _ => None,
        }
    }

    /// The entries a shape is known to hold, whether it is sealed or not:
    /// what [`shape_entries`](Self::shape_entries) answers, and also the
    /// listed entries of an unsealed `array{…, ...<K, V>}`.
    ///
    /// The entries of an unsealed shape are not the whole array, so this
    /// is for a caller that only reads them (offering a key, say), never
    /// for one that builds a shape back out of them.
    pub fn known_shape_entries(&self) -> Option<&[ShapeEntry]> {
        if let Some(unsealed) = self.as_unsealed_shape() {
            return unsealed.shape.shape_entries();
        }
        match self.kind() {
            TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => Some(entries),
            TypeKind::Nullable(inner) => inner.known_shape_entries(),
            TypeKind::Union(members) | TypeKind::Intersection(members) => {
                members.iter().find_map(|m| m.known_shape_entries())
            }
            _ => None,
        }
    }

    /// This type as an array shape, whether it is sealed or unsealed: the
    /// entries it lists, and what the entries beyond them are known to be.
    ///
    /// `None` for anything that is not itself a shape, nullable and union
    /// wrappers included.
    pub(crate) fn shape_parts(&self) -> Option<ShapeParts<'_>> {
        if let Some(unsealed) = self.as_unsealed_shape() {
            let TypeKind::ArrayShape(entries, _) = unsealed.shape.kind() else {
                return None;
            };
            return Some(ShapeParts {
                entries,
                tail: Some((&unsealed.key, &unsealed.value)),
                is_list: unsealed.shape.is_list_shape(),
                non_empty: false,
                ordered: !unsealed.shape.has_unknown_key_order(),
            });
        }
        let TypeKind::ArrayShape(entries, _) = self.kind() else {
            return None;
        };
        Some(ShapeParts {
            entries,
            tail: None,
            is_list: self.is_list_shape(),
            non_empty: self.is_non_empty_shape(),
            ordered: !self.has_unknown_key_order(),
        })
    }

    /// Return `true` if this type is an array shape (`array{…}`).
    ///
    /// Also returns `true` for nullable shapes written as either
    /// `?array{…}` or `array{…}|null`.
    pub fn is_array_shape(&self) -> bool {
        self.nullable_array_shape_parts().is_some()
    }

    /// Whether this is an array shape whose keys may come in any order (see
    /// [`KeyOrder`]), sealed or not.
    pub fn has_unknown_key_order(&self) -> bool {
        if let Some(unsealed) = self.as_unsealed_shape() {
            return unsealed.shape.has_unknown_key_order();
        }
        matches!(self.kind(), TypeKind::ArrayShape(_, KeyOrder::Unknown))
    }

    /// The key order of this array shape, [`KeyOrder::Listed`] for anything
    /// that is not one.
    pub fn key_order(&self) -> KeyOrder {
        if self.has_unknown_key_order() {
            KeyOrder::Unknown
        } else {
            KeyOrder::Listed
        }
    }

    /// Return `true` if this type is a list shape (`list{…}`), which an
    /// `array{…}` written with the same entries is not: only the former
    /// requires the keys to run `0, 1, 2, …` in order.
    pub fn is_list_shape(&self) -> bool {
        matches!(self.raw_kind(), TypeKind::ListShape(_))
    }

    /// The integer key PHP hands a `[]` append to this shape: past the
    /// entries it lists, or past an entry an `unset()` removed (see
    /// [`TypeKind::NextIndexShape`]). `None` for anything that is not a
    /// shape, and when an optional integer key leaves it open.
    pub(crate) fn next_free_index(&self) -> Option<i64> {
        if let TypeKind::NextIndexShape(_, index) = self.raw_kind() {
            return Some(*index);
        }
        match self.kind() {
            TypeKind::ArrayShape(entries, _) => next_append_index(entries),
            _ => None,
        }
    }

    /// Return `true` if this type is a `non-empty-array{…}` whose entries
    /// are all optional (see [`TypeKind::NonEmptyShape`]). A shape that is
    /// non-empty by a required entry is not one.
    pub fn is_non_empty_shape(&self) -> bool {
        matches!(self.raw_kind(), TypeKind::NonEmptyShape(_))
    }

    /// The keys a list renumbered from a shape holds (see
    /// [`TypeKind::KeyedList`]), when this is one.
    pub fn list_key_type(&self) -> Option<&PhpType> {
        match self.raw_kind() {
            TypeKind::KeyedList(_, key) => Some(key),
            _ => None,
        }
    }

    /// Return `true` if this type is an object shape (`object{…}`).
    ///
    /// Also returns `true` for `?object{…}`.
    pub fn is_object_shape(&self) -> bool {
        match self.kind() {
            TypeKind::ObjectShape(_) => true,
            TypeKind::Nullable(inner) => inner.is_object_shape(),
            _ => false,
        }
    }

    /// Join two array shapes into a single shape that covers both
    /// variants.
    ///
    /// This is the union of two shapes expressed as one shape:
    /// `array{a: int}` joined with `array{a: int, b: string}` is
    /// `array{a: int, b?: string}`.
    ///
    /// - A key present on both sides unions the two value types
    ///   (recursively joining nested shapes) and stays required unless
    ///   optional on either side.
    /// - A key present on only one side becomes optional — the other
    ///   variant does not guarantee it.
    ///
    /// This is for an operation whose result has to be one shape, such as
    /// removing an entry that may or may not be the last. A branch join
    /// keeps shapes apart that this would fold (see
    /// [`PhpType::join_shape_alternatives`]).
    ///
    /// Handles nullable shapes written as `?array{…}` or
    /// `array{…}|null` on either side (the join is nullable when either
    /// side is). Returns `None` when either side is not an array shape or
    /// contains positional (unkeyed) entries — those are list-style shapes
    /// where a per-key join is not meaningful.
    pub fn join_shapes(&self, other: &PhpType) -> Option<PhpType> {
        let (left, left_order, left_nullable) = self.nullable_array_shape_parts()?;
        let (right, right_order, right_nullable) = other.nullable_array_shape_parts()?;
        let entries = Self::join_shape_entries(left, right)?;
        let order = joined_key_order(&entries, [(left, left_order), (right, right_order)]);
        let joined = PhpType::array_shape_ordered(entries, order);
        if left_nullable || right_nullable {
            Some(PhpType::nullable(joined))
        } else {
            Some(joined)
        }
    }

    /// Extract the one array shape this type describes, plus whether it
    /// also admits `null`.
    ///
    /// PHPDoc accepts both `?array{…}` and `array{…}|null`, and
    /// [`union`](Self::union) does not fold the second spelling into the
    /// first, so the two arrive here as different type kinds. Branch
    /// merging has to treat them as one type or every write to a nullable
    /// shape leaves a separate alternative behind.
    ///
    /// A union naming more than one shape, or anything besides a shape and
    /// `null`, has no single shape to answer with and returns `None`.
    fn nullable_array_shape_parts(&self) -> Option<(&[ShapeEntry], KeyOrder, bool)> {
        match self.kind() {
            TypeKind::ArrayShape(entries, order) => Some((entries, *order, false)),
            TypeKind::Nullable(inner) => {
                let (entries, order, _) = inner.nullable_array_shape_parts()?;
                Some((entries, order, true))
            }
            TypeKind::Union(members) => {
                let mut shape: Option<(&[ShapeEntry], KeyOrder)> = None;
                let mut nullable = false;
                for member in members {
                    if member.is_null() {
                        nullable = true;
                    } else if let TypeKind::ArrayShape(entries, order) = member.kind() {
                        if shape.replace((entries, *order)).is_some() {
                            return None;
                        }
                    } else {
                        return None;
                    }
                }
                shape.map(|(entries, order)| (entries, order, nullable))
            }
            _ => None,
        }
    }

    /// Join two shape entry lists (see [`join_shapes`]).
    ///
    /// Entries are paired by the key they occupy at runtime, so a
    /// positional entry an append added beside named keys lines up with
    /// the index it sits at. Keys from `a` keep their order; keys only in
    /// `b` follow in `b`'s order. Returns `None` when either side's keys
    /// are not decidable, and when both sides are a bare list of values:
    /// two literals written slot by slot describe unrelated arrays, and
    /// pairing their slots up would invent a row neither one holds.
    ///
    /// When only one side is a bare list, the other side's explicit key at
    /// each shared position is the anchor that makes pairing safe, *if* the
    /// two sides agree on the value that position holds. A position they
    /// disagree on (`array{string}` against `array{0: int}`) is not a
    /// narrower and a wider spelling of the same shape, it is two
    /// differently-tagged alternatives that merely happen to share a
    /// length, so the whole pairing is refused rather than inventing an
    /// `int|string` at a slot neither alternative holds both of.
    ///
    /// [`join_shapes`]: Self::join_shapes
    fn join_shape_entries(a: &[ShapeEntry], b: &[ShapeEntry]) -> Option<Vec<ShapeEntry>> {
        fn is_value_list(entries: &[ShapeEntry]) -> bool {
            entries.iter().any(|entry| entry.key.is_none())
                && !entries.iter().any(|entry| {
                    entry
                        .key
                        .as_deref()
                        .is_some_and(|k| !is_canonical_int_key(k))
                })
        }
        let a_is_list = is_value_list(a);
        let b_is_list = is_value_list(b);
        if a_is_list && b_is_list {
            return None;
        }
        if a_is_list || b_is_list {
            let (list_side, keyed_side) = if a_is_list { (a, b) } else { (b, a) };
            let list_keys = runtime_shape_keys(list_side)?;
            let keyed_keys = runtime_shape_keys(keyed_side)?;
            // At least one position has to actually land on an explicit key
            // in `keyed_side`, or there is no anchor at all: an empty shape
            // (`array{}`) shares no key with anything, so it must not be
            // free to absorb an unrelated positional shape just because
            // nothing contradicts it.
            let mut overlapped = false;
            let anchored = list_side.iter().zip(&list_keys).all(|(entry, key)| {
                match keyed_keys.iter().position(|other| other == key) {
                    Some(index) => {
                        overlapped = true;
                        let other_value = &keyed_side[index].value_type;
                        entry.value_type.is_mixed()
                            || other_value.is_mixed()
                            || entry.value_type.equivalent(other_value)
                    }
                    None => true,
                }
            });
            if !overlapped || !anchored {
                return None;
            }
        }
        Self::merge_shape_entries(a, b)
    }

    /// Pair the entries of two shapes by runtime key, unconditionally: a key
    /// both hold joins their values, and one only one side holds becomes
    /// optional. `None` when either side's keys are not decidable.
    fn merge_shape_entries(a: &[ShapeEntry], b: &[ShapeEntry]) -> Option<Vec<ShapeEntry>> {
        let keys_a = runtime_shape_keys(a)?;
        let keys_b = runtime_shape_keys(b)?;
        // An entry that may be absent no longer sits at the index a
        // positional spelling counts it out at, so it takes its key along.
        let entry =
            |source: &ShapeEntry, key: &String, value_type: PhpType, optional: bool| ShapeEntry {
                key: match &source.key {
                    Some(key) => Some(key.clone()),
                    None if optional => Some(key.clone()),
                    None => None,
                },
                value_type,
                optional,
            };
        let mut joined: Vec<ShapeEntry> = Vec::with_capacity(a.len().max(b.len()));
        let mut joined_keys: Vec<&String> = Vec::with_capacity(joined.capacity());
        for (ea, key) in a.iter().zip(&keys_a) {
            match keys_b.iter().position(|other| other == key) {
                Some(index) => joined.push(entry(
                    ea,
                    key,
                    Self::join_values(&ea.value_type, &b[index].value_type),
                    ea.optional || b[index].optional,
                )),
                None => joined.push(entry(ea, key, ea.value_type.clone(), true)),
            }
            joined_keys.push(key);
        }
        // A key only `b` holds fills the gap it leaves in `a` when its
        // neighbours in `b` sit next to each other in `a`, so a shape one
        // branch narrowed by removing a key joins back to the order it was
        // declared in. Otherwise (the two sides hold different keys at that
        // spot) it follows `a`'s keys. A positional entry after the gap would
        // count its index from the inserted key, so then it is appended too.
        let mut insert_at = 0;
        for (index, (eb, key)) in b.iter().zip(&keys_b).enumerate() {
            if let Some(pos) = joined_keys.iter().position(|k| *k == key) {
                insert_at = pos + 1;
                continue;
            }
            let successor = keys_b[index + 1..].iter().find(|k| keys_a.contains(k));
            let fills_gap = joined_keys.get(insert_at).copied() == successor
                && joined[insert_at..].iter().all(|e| e.key.is_some());
            let at = if fills_gap { insert_at } else { joined.len() };
            joined.insert(at, entry(eb, key, eb.value_type.clone(), true));
            joined_keys.insert(at, key);
            insert_at = at + 1;
        }
        Some(joined)
    }

    /// Union two value types for a joined shape key.
    ///
    /// Equivalent members are kept once and nested shape members are
    /// joined rather than accumulated, so repeated merges cannot grow
    /// the value type without bound. A member whose produced values are
    /// already covered by another (`123` beside `int`) is dropped for the
    /// same reason: one branch writing a literal and another writing the
    /// base type must not leave both spellings behind.
    fn join_values(a: &PhpType, b: &PhpType) -> PhpType {
        use crate::php_type::runtime_join::is_runtime_value_subtype;

        if a.equivalent(b) {
            return a.clone();
        }
        let mut members: Vec<PhpType> = a.union_members().into_iter().cloned().collect();
        'incoming: for m in b.union_members() {
            let mut replaced = None;
            for (index, existing) in members.iter_mut().enumerate() {
                if existing.equivalent(m) {
                    continue 'incoming;
                }
                if is_runtime_value_subtype(m, existing) {
                    continue 'incoming;
                }
                if is_runtime_value_subtype(existing, m) {
                    *existing = m.clone();
                    replaced = Some(index);
                    break;
                }
                if let Some(joined) = existing.join_shapes(m) {
                    *existing = joined;
                    continue 'incoming;
                }
            }
            match replaced {
                // The incoming member may cover more than the one it took
                // the place of: `'b'|'c'` joined with `string` is `string`.
                Some(index) => {
                    let mut position = 0;
                    members.retain(|existing| {
                        let keep = position <= index || !is_runtime_value_subtype(existing, m);
                        position += 1;
                        keep
                    });
                }
                None => members.push(m.clone()),
            }
        }
        if members.len() == 1 {
            members.into_iter().next().unwrap()
        } else {
            PhpType::union(members)
        }
    }

    /// Join the alternatives a branch join leaves an array with: the shapes
    /// as [`PhpType::union_joining_shapes`] joins them, then, once they
    /// spell out too many values between them to be worth keeping apart,
    /// one general array.
    ///
    /// `groups` holds a group for each shape, and two shapes of one group
    /// are not joined with each other: they are the alternatives of a union
    /// one path held, which whatever built it has joined as far as it should
    /// be. A `preg_match()` result is one, whose shapes were kept apart by
    /// what each capture group holds.
    pub(crate) fn join_shape_alternatives(shapes: &mut Vec<PhpType>, groups: &[usize]) {
        debug_assert_eq!(shapes.len(), groups.len());
        join_bounded_shape_union(shapes, Some(groups), ShapeFold::Branches);
    }

    /// Fold the shapes an append past an optional entry leaves into one,
    /// the way PHPStan's `ConstantArrayTypeBuilder` appends: a shape whose
    /// keys are all keys of another folds into it, with the keys it lacks
    /// becoming optional, whatever the two hold. `array{A, C}|array{A, B,
    /// C}` is `array{0: A, 1: B|C, 2?: C}`. The empty array stays apart,
    /// since folding it in would leave no entry required.
    pub(crate) fn fold_key_subset_shapes(members: Vec<PhpType>) -> PhpType {
        let mut members = members;
        let mut i = 0;
        while i < members.len() {
            let mut grew = false;
            let mut j = i + 1;
            while j < members.len() {
                match Self::fold_key_subset_pair(&members[i], &members[j]) {
                    Some(folded) => {
                        members[i] = folded;
                        members.remove(j);
                        grew = true;
                        j = i + 1;
                    }
                    None => j += 1,
                }
            }
            // A shape that took another in may now hold every key of one
            // it was compared with before.
            i = if grew { 0 } else { i + 1 };
        }
        if members.len() == 1 {
            members.into_iter().next().unwrap()
        } else {
            PhpType::union(members)
        }
    }

    /// `a` and `b` as one shape when the keys of one are all keys of the
    /// other (see [`fold_key_subset_shapes`](Self::fold_key_subset_shapes)).
    fn fold_key_subset_pair(a: &PhpType, b: &PhpType) -> Option<PhpType> {
        fn sealed_entries(ty: &PhpType) -> Option<&[ShapeEntry]> {
            if ty.as_unsealed_shape().is_some() {
                return None;
            }
            match ty.kind() {
                TypeKind::ArrayShape(entries, _) if !entries.is_empty() => Some(entries),
                _ => None,
            }
        }
        let entries_a = sealed_entries(a)?;
        let entries_b = sealed_entries(b)?;
        let keys_a = runtime_shape_keys(entries_a)?;
        let keys_b = runtime_shape_keys(entries_b)?;
        let merged = if keys_b.iter().all(|key| keys_a.contains(key)) {
            Self::merge_shape_entries(entries_a, entries_b)?
        } else if keys_a.iter().all(|key| keys_b.contains(key)) {
            Self::merge_shape_entries(entries_b, entries_a)?
        } else {
            return None;
        };
        let order = joined_key_order(
            &merged,
            [(entries_a, a.key_order()), (entries_b, b.key_order())],
        );
        let shape = PhpType::array_shape_ordered(merged, order);
        Some(if a.is_list_shape() && b.is_list_shape() {
            PhpType::as_list_shape(shape)
        } else {
            shape
        })
    }

    /// Look up the value type for a specific property in an object shape.
    ///
    /// Given a parsed `object{name: string, user: User}` and key `"user"`,
    /// returns `Some(&PhpType::named("User"))`.
    ///
    /// Also handles nullable object shapes (`?object{…}`).
    ///
    /// Returns `None` if this is not an object shape or the property
    /// is not found.
    pub fn object_shape_property_type(&self, prop: &str) -> Option<&PhpType> {
        match self.kind() {
            TypeKind::ObjectShape(entries) => entries
                .iter()
                .find(|e| e.key.as_deref() == Some(prop))
                .map(|e| &e.value_type),
            TypeKind::Nullable(inner) => inner.object_shape_property_type(prop),
            _ => None,
        }
    }
}

/// Join the array shapes among `members` the way PHPStan's `TypeCombinator`
/// joins constant arrays (`reduceArrays()`), keeping apart the ones that
/// differ in which keys they hold or in what more than one entry holds.
///
/// Of two shapes where one holds every key of the other, the one holding
/// more takes the other in when it holds at most one more required key and
/// no entry the two share holds values that rule each other out. Shapes
/// holding the same two or more keys may differ in one such entry, since
/// the entries left still say which value goes with which:
/// `array{a: int, b: string}|array{a: string, b: string}` is `array{a:
/// int|string, b: string}`, and `array{'ab'}|array{'ab', 'xy'}` is `array{0:
/// 'ab', 1?: 'xy'}`. Any other two stay apart, which is what keeps a tagged
/// union one through a branch join: `array{type: 'a', x: int}|array{type:
/// 'b', y: string}` says which entries go with which tag, and folding it
/// into `array{type: 'a'|'b', x?: int, y?: string}` would lose that.
/// Shapes holding the same keys that differ in more than one entry stay
/// apart even when their values do not rule each other out, unless one
/// takes in every value of the other: `array{Foo, true}|array{Foo|null,
/// false}` is not `array{Foo|null, bool}`. A branch join folds those as
/// PHPStan does (see [`join_bounded_shape_union`]), which a loop building a
/// shape that holds itself needs in order to settle.
///
/// Both are read below the entries as well. The shapes a shared entry holds
/// rule each other out only when the one in the shape being taken in
/// requires a key the other does not list, or when the values under a key
/// both list rule each other out in turn (see [`values_apart`]): a nested
/// shape holding more keys than the one it is compared with is still a
/// value that one takes in. And where two shapes fold, the shapes a shared
/// entry holds are joined the same way, so `array{b: array{x: 1}}|array{b:
/// array{x: 1, y: 3}}` is `array{b: array{x: 1, y?: 3}}`. Without both,
/// every `if` writing below two keys of an array would double its
/// alternatives.
///
/// Only shapes holding an entry take part. An unsealed shape folds with
/// another whose tail is the same, or at a branch join with any other, the
/// two tails joining. A key one lacks may sit in its tail, so it becomes an
/// optional entry holding the tail's values as well, and one entry of the
/// two may differ even when it is the only one, since the tail is not tied
/// to it. A sealed shape folds into an unsealed one,
/// but never the other way. The empty array and a shape whose keys are not
/// all known stay as they are. The shape that takes another in keeps its
/// place in `members`.
///
/// Once the shapes hold [`LARGE_UNION_KEYS`] different keys between them,
/// only shapes holding the same keys fold, whatever their entries hold, as
/// PHPStan's own reduction does for a union that large.
pub(super) fn reduce_shape_union(members: &mut Vec<PhpType>) {
    reduce_shape_union_in_groups(members, None, ShapeFold::Declared);
}

/// [`reduce_shape_union_in_groups`], then the shapes left folded into one
/// general array once they spell out too many values between them (see
/// [`generalize_oversized_shapes`](super::normalize::generalize_oversized_shapes)):
/// the join of the shapes a branch join or a write leaves an array with.
///
/// Shapes that already outnumber the values the limit allows are not
/// compared pair by pair first.
fn join_bounded_shape_union(members: &mut Vec<PhpType>, groups: Option<&[usize]>, fold: ShapeFold) {
    *members = super::memo::joined_shapes(std::mem::take(members), groups, fold, |mut members| {
        if !super::normalize::shapes_outnumber_join_limit(&members) {
            reduce_shape_union_in_groups(&mut members, groups, fold);
        }
        super::normalize::generalize_oversized_shapes(&mut members);
        members
    });
}

/// [`join_bounded_shape_union`] of the shapes a write leaves; see
/// [`PhpType::union_of_written_shapes`].
pub(super) fn join_written_shape_union(members: &mut Vec<PhpType>, in_loop: bool) {
    let fold = if in_loop {
        ShapeFold::Branches
    } else {
        ShapeFold::Written
    };
    join_bounded_shape_union(members, None, fold);
}

/// How many different keys the shapes of a union hold between them before
/// [`reduce_shape_union`] folds only shapes holding the same keys. PHPStan
/// numbers the keys by the bits of an int, and past the 62nd it runs out.
const LARGE_UNION_KEYS: usize = 63;

/// Where the shapes of a union come from, which decides how much telling
/// them apart is worth.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ShapeFold {
    /// The alternatives one value may take. The fold may not pair values
    /// that neither shape paired.
    Declared,
    /// What a write that runs once leaves of the alternatives an array held.
    Written,
    /// What the paths of a branch join leave, or a write in a loop, folded
    /// as PHPStan does, which a loop needs to settle.
    Branches,
}

/// [`reduce_shape_union`], leaving apart two members that `groups` puts in
/// one group: shapes a union already held, which whatever built that union
/// has joined as far as they should be.
fn reduce_shape_union_in_groups(
    members: &mut Vec<PhpType>,
    groups: Option<&[usize]>,
    fold: ShapeFold,
) {
    if members.len() < 2
        || members
            .iter()
            .filter(|member| reducible_shape_entries(member).is_some())
            .nth(1)
            .is_none()
    {
        return;
    }

    // The shapes taking part: where each sits in `members`, and the runtime
    // key of each of its entries.
    let sources = members.clone();
    let mut shapes: Vec<(usize, Vec<Cow<'_, str>>)> = Vec::new();
    for (at, member) in sources.iter().enumerate() {
        let Some(keys) = reducible_shape_entries(member).and_then(runtime_shape_key_spellings)
        else {
            continue;
        };
        let distinct = keys
            .iter()
            .enumerate()
            .all(|(index, key)| !keys[..index].contains(key));
        if distinct && !keys.iter().any(|key| is_opaque_shape_key(key)) {
            shapes.push((at, keys));
        }
    }
    if shapes.len() < 2 {
        return;
    }

    // Two shapes that share no key never fold, so only the pairs sharing
    // one are compared, each with the number of keys they share. They are
    // visited in the order PHPStan visits them: by the first shape of the
    // pair, in the order it first shares a key, then by the second.
    let mut holders: Vec<Vec<usize>> = Vec::new();
    let mut holders_of: FxMap<&str, usize> = FxMap::default();
    for (index, (_, keys)) in shapes.iter().enumerate() {
        for key in keys {
            let slot = *holders_of.entry(&**key).or_insert_with(|| {
                holders.push(Vec::new());
                holders.len() - 1
            });
            holders[slot].push(index);
        }
    }
    let grouped_together = |first: usize, second: usize| {
        groups.is_some_and(|groups| groups[shapes[first].0] == groups[shapes[second].0])
    };
    let mut pairs: Vec<(usize, Vec<(usize, usize)>)> = Vec::new();
    let mut pairs_of: FxMap<usize, usize> = FxMap::default();
    let mut pair_at: FxMap<(usize, usize), (usize, usize)> = FxMap::default();
    for holding in &holders {
        for (position, &first) in holding.iter().enumerate() {
            for &second in &holding[position + 1..] {
                if grouped_together(first, second) {
                    continue;
                }
                if let Some(&(outer, inner)) = pair_at.get(&(first, second)) {
                    pairs[outer].1[inner].1 += 1;
                    continue;
                }
                let outer = *pairs_of.entry(first).or_insert_with(|| {
                    pairs.push((first, Vec::new()));
                    pairs.len() - 1
                });
                pairs[outer].1.push((second, 1));
                pair_at.insert((first, second), (outer, pairs[outer].1.len() - 1));
            }
        }
    }

    let large = holders.len() >= LARGE_UNION_KEYS;
    // A shape two others fold into promises an entry when every array of
    // the union does, the way PHPStan intersects the shapes it reduced with
    // the accessories all of its arrays share.
    let non_empty = members
        .iter()
        .filter(|member| member.is_array_like())
        .all(PhpType::is_provably_non_empty);
    let mut removed = vec![false; shapes.len()];
    for (first, others) in &pairs {
        let first = *first;
        if removed[first] {
            continue;
        }
        for &(second, shared) in others {
            if removed[second] {
                continue;
            }
            let holds_all_of_first = shared == shapes[first].1.len();
            let holds_all_of_second = shared == shapes[second].1.len();
            if large {
                if holds_all_of_first
                    && holds_all_of_second
                    && let Some(merged) = absorb_shape(
                        members,
                        &shapes[second],
                        &shapes[first],
                        false,
                        fold,
                        non_empty,
                    )
                {
                    members[shapes[second].0] = merged;
                    removed[first] = true;
                    break;
                }
                continue;
            }
            if holds_all_of_first
                && let Some(merged) = absorb_shape(
                    members,
                    &shapes[second],
                    &shapes[first],
                    true,
                    fold,
                    non_empty,
                )
            {
                members[shapes[second].0] = merged;
                removed[first] = true;
                break;
            }
            if holds_all_of_second
                && let Some(merged) = absorb_shape(
                    members,
                    &shapes[first],
                    &shapes[second],
                    true,
                    fold,
                    non_empty,
                )
            {
                members[shapes[first].0] = merged;
                removed[second] = true;
            }
        }
    }

    if !removed.contains(&true) {
        return;
    }
    let mut keep = vec![true; members.len()];
    for ((at, _), gone) in shapes.iter().zip(&removed) {
        if *gone {
            keep[*at] = false;
        }
    }
    crate::util::retain_by_mask(members, &keep);
}

/// The key order of `joined`, the join of the shapes `sides`: the order
/// its entries list, when each side knows its own and lists the keys it
/// holds in that order too, and [`KeyOrder::Unknown`] otherwise.
fn joined_key_order<const N: usize>(
    joined: &[ShapeEntry],
    sides: [(&[ShapeEntry], KeyOrder); N],
) -> KeyOrder {
    let Some(joined_keys) = runtime_shape_key_spellings(joined) else {
        return if sides.iter().all(|(_, order)| *order == KeyOrder::Listed) {
            KeyOrder::Listed
        } else {
            KeyOrder::Unknown
        };
    };
    let joined_index = KeyPositions::new(&joined_keys);
    let follows = |entries: &[ShapeEntry]| {
        runtime_shape_key_spellings(entries)
            .is_some_and(|keys| keys_keep_order(&keys, true, &joined_index))
    };
    if sides
        .iter()
        .all(|(entries, order)| *order == KeyOrder::Listed && follows(entries))
    {
        KeyOrder::Listed
    } else {
        KeyOrder::Unknown
    }
}

/// The entries of a shape [`reduce_shape_union`] may fold: an `array{…}`,
/// `non-empty-array{…}` or `list{…}` holding at least one, sealed or not.
fn reducible_shape_entries(ty: &PhpType) -> Option<&[ShapeEntry]> {
    let shape = match ty.raw_kind() {
        TypeKind::ArrayShape(..) => ty,
        TypeKind::ListShape(inner)
        | TypeKind::NonEmptyShape(inner)
        | TypeKind::NextIndexShape(inner, _) => inner,
        TypeKind::UnsealedShape(unsealed) => return reducible_shape_entries(&unsealed.shape),
        _ => return None,
    };
    match shape.raw_kind() {
        TypeKind::ArrayShape(entries, _) if !entries.is_empty() => Some(entries),
        _ => None,
    }
}

/// `holder` with `held` folded in, when [`reduce_shape_union`] folds them:
/// PHPStan's `isKeysSupersetOf()` and `mergeWith()`. Each side is a member
/// of `members` and the runtime keys of its entries.
///
/// An entry the two share counts as differing when the value `held` holds
/// there takes in none of the values `holder` holds, which for two shapes
/// is not the same as the other way round (see [`values_apart`]).
///
/// `checked` says whether `holder` has to pass `isKeysSupersetOf()`;
/// without it, `held` is folded in whatever its entries hold, which a large
/// union does for two shapes holding the same keys. `non_empty` says the shape
/// they fold into promises an entry even when it requires none.
fn absorb_shape(
    members: &[PhpType],
    (holder_at, holder_keys): &(usize, Vec<Cow<'_, str>>),
    (held_at, held_keys): &(usize, Vec<Cow<'_, str>>),
    checked: bool,
    fold: ShapeFold,
    non_empty: bool,
) -> Option<PhpType> {
    let holder = &members[*holder_at];
    let held = &members[*held_at];
    let holder_entries = reducible_shape_entries(holder)?;
    let held_entries = reducible_shape_entries(held)?;
    if holder_entries.len() < held_entries.len() {
        return None;
    }
    // Two unsealed shapes fold when what they hold past their entries is
    // the same, and at a branch join whatever that is, as two generic arrays
    // do: kept apart, they would multiply with every path that writes
    // another value under an unknown key. After a write they have to list
    // the same keys too, or the keys would no longer tell the alternatives
    // the array held apart. A sealed shape folds into an unsealed one, whose
    // tail may be empty, but holds no tail to take one in. `held_tail` is
    // what the keys `held` does not list may still hold.
    let (tail, held_tail) = match (holder.as_unsealed_shape(), held.as_unsealed_shape()) {
        (None, None) => (None, None),
        (Some(a), Some(b))
            if (a.key == b.key && a.value == b.value)
                || match fold {
                    ShapeFold::Declared => false,
                    ShapeFold::Written => holder_entries.len() == held_entries.len(),
                    ShapeFold::Branches => true,
                } =>
        {
            (Some(a), Some(b))
        }
        (Some(a), None) => (Some(a), None),
        _ => return None,
    };

    // Where in `holder` each of `held`'s entries sits.
    let mut paired: Vec<Option<usize>> = vec![None; holder_entries.len()];
    let holder_index = KeyPositions::new(holder_keys);
    // Shapes holding the same keys may differ in one entry when the others
    // still say which value goes with which. Past the entries an unsealed
    // shape lists, the tail says nothing about them, so one entry is enough.
    let same_keys = holder_entries.len() == held_entries.len();
    let mut differences_allowed =
        usize::from(same_keys && (held_entries.len() >= 2 || held_tail.is_some()));
    // Declared alternatives holding the same keys fold only when they differ
    // in at most one entry, or when `holder` already takes in every value
    // `held` holds. Past that, the fold pairs values neither shape paired:
    // `array{Foo, true}|array{Foo|null, false}` is not `array{Foo|null,
    // bool}`, which holds `[null, true]`.
    let mut differing = 0usize;
    let mut uncovered = false;
    for (index, (entry, key)) in held_entries.iter().zip(held_keys).enumerate() {
        let at = holder_index.find(key, index)?;
        paired[at] = Some(index);
        if !checked {
            continue;
        }
        let holder_value = &holder_entries[at].value_type;
        if values_apart(&entry.value_type, holder_value) {
            differences_allowed = differences_allowed.checked_sub(1)?;
        }
        if fold == ShapeFold::Declared && same_keys && !entry.value_type.equivalent(holder_value) {
            differing += 1;
            uncovered |= !is_runtime_value_subtype(&entry.value_type, holder_value);
            if differing > 1 && uncovered {
                return None;
            }
        }
    }
    let extra_required = holder_entries
        .iter()
        .zip(&paired)
        .filter(|(entry, paired)| paired.is_none() && !entry.optional)
        .count();
    if checked && extra_required > 1 {
        return None;
    }

    // An entry that may be absent no longer sits at the index a positional
    // spelling counts out, and neither does any entry after it, so from
    // there on each spells its key. A value both hold joins the two in the
    // order the shapes came.
    let held_first = held_at < holder_at;
    // The keys come in the holder's order only when both shapes know their
    // order and `held` lists the keys they share in that order too.
    let mut last_paired = None;
    let in_order = paired.iter().flatten().all(|&index| {
        let follows = last_paired.is_none_or(|last| index > last);
        last_paired = Some(index);
        follows
    });
    let order = if in_order && !holder.has_unknown_key_order() && !held.has_unknown_key_order() {
        KeyOrder::Listed
    } else {
        KeyOrder::Unknown
    };
    let mut spell_keys = order == KeyOrder::Unknown;
    let merged = holder_entries
        .iter()
        .zip(holder_keys)
        .zip(&paired)
        .map(|((entry, key), paired)| {
            let (value_type, optional) = match paired {
                Some(index) => {
                    let other = &held_entries[*index];
                    let value_type = if entry.value_type == other.value_type {
                        entry.value_type.clone()
                    } else if held_first {
                        join_shared_values(&other.value_type, &entry.value_type, fold)
                    } else {
                        join_shared_values(&entry.value_type, &other.value_type, fold)
                    };
                    (value_type, entry.optional || other.optional)
                }
                // An unsealed shape lacking the entry may still hold the
                // key, with a value its tail admits.
                None => match held_tail {
                    Some(tail) => (
                        PhpType::join_runtime_value_types(vec![
                            entry.value_type.clone(),
                            tail.value.clone(),
                        ]),
                        true,
                    ),
                    None => (entry.value_type.clone(), true),
                },
            };
            spell_keys |= optional;
            ShapeEntry {
                key: match &entry.key {
                    None if !spell_keys => None,
                    _ => Some(key.to_string()),
                },
                value_type,
                optional,
            }
        })
        .collect();
    let shape = PhpType::array_shape_ordered(merged, order);
    if let Some(tail) = tail {
        let held_is_list =
            held_tail.map_or(held.is_list_shape(), |held| held.shape.is_list_shape());
        let shape = if tail.shape.is_list_shape() && held_is_list {
            PhpType::as_list_shape(shape)
        } else {
            shape
        };
        let (first, second) = match held_tail {
            Some(held_tail) if held_first => (held_tail, tail),
            Some(held_tail) => (tail, held_tail),
            None => (tail, tail),
        };
        let join = |first: &PhpType, second: &PhpType| {
            if first == second {
                first.clone()
            } else {
                PhpType::join_runtime_value_types(vec![first.clone(), second.clone()])
            }
        };
        return Some(PhpType::unsealed_shape(
            shape,
            join(&first.key, &second.key),
            join(&first.value, &second.value),
        ));
    }
    let shape = if holder.is_list_shape() && held.is_list_shape() {
        PhpType::as_list_shape(shape)
    } else {
        shape
    };
    Some(if non_empty {
        PhpType::non_empty_shape(shape)
    } else {
        shape
    })
}

/// The union of the values two shapes that fold hold under a key they
/// share, `first` being that of the shape that came first: what PHPStan's
/// `mergeWith()` builds with `TypeCombinator::union()`. The shapes one value
/// holds join the shapes of the other the way [`reduce_shape_union`] joins
/// them, so a join of two shapes goes on into the shapes their entries
/// hold, and what is left is joined as the values of two paths are
/// ([`PhpType::join_runtime_value_types`]).
///
/// The shapes one value held are not joined with each other: whatever built
/// that value has joined them as far as they should be.
fn join_shared_values(first: &PhpType, second: &PhpType, fold: ShapeFold) -> PhpType {
    if !holds_reducible_shape(first) || !holds_reducible_shape(second) {
        return PhpType::join_runtime_value_types(vec![first.clone(), second.clone()]);
    }
    let mut members = Vec::new();
    push_alternatives(first, &mut members);
    let from_second = members.len();
    push_alternatives(second, &mut members);
    if !super::normalize::shapes_outnumber_join_limit(&members) {
        let groups: Vec<usize> = (0..members.len())
            .map(|at| usize::from(at >= from_second))
            .collect();
        reduce_shape_union_in_groups(&mut members, Some(&groups), fold);
    }
    PhpType::join_runtime_value_types(members)
}

/// Whether `ty` is, or has among the alternatives [`push_alternatives`]
/// spells out, a shape [`reduce_shape_union`] may fold.
fn holds_reducible_shape(ty: &PhpType) -> bool {
    match ty.raw_kind() {
        TypeKind::Union(members) => members.iter().any(holds_reducible_shape),
        TypeKind::Nullable(inner) => holds_reducible_shape(inner),
        _ => reducible_shape_entries(ty).is_some(),
    }
}

/// Add the alternatives of `ty` to `members`: those of a union, and the
/// type and `null` of a nullable one. Anything else is one alternative,
/// markers and all, and a union under a marker stays whole to keep it.
fn push_alternatives(ty: &PhpType, members: &mut Vec<PhpType>) {
    match ty.raw_kind() {
        TypeKind::Union(alternatives) => {
            for alternative in alternatives {
                push_alternatives(alternative, members);
            }
        }
        TypeKind::Nullable(inner) => {
            push_alternatives(inner, members);
            members.push(PhpType::null());
        }
        _ => members.push(ty.clone()),
    }
}

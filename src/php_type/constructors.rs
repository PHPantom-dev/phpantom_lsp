//! Constructors for every [`PhpType`] form, each going through the
//! interner.

use super::*;

/// Define keyword-type constructors that intern once and then hand out
/// clones.
///
/// Keyword types are by far the most-constructed forms, and interning them
/// on every call would pay a hash and a shard lock for an answer that never
/// changes. Holding the handle in a static also keeps these permanently
/// resident, which is where they belong: no analysis run is without `int`.
macro_rules! keyword_types {
    ($($(#[$doc:meta])* $name:ident => $text:literal,)*) => {
        impl PhpType {
            $(
                $(#[$doc])*
                pub fn $name() -> PhpType {
                    static CACHED: std::sync::LazyLock<PhpType> =
                        std::sync::LazyLock::new(|| PhpType::named(atom($text)));
                    CACHED.clone()
                }
            )*
        }
    };
}

keyword_types! {
    /// `int` type.
    int => "int",
    /// `string` type.
    string => "string",
    /// `float` type.
    float => "float",
    /// `bool` type.
    bool => "bool",
    /// `true` type.
    true_ => "true",
    /// `false` type.
    false_ => "false",
    /// `null` type.
    null => "null",
    /// `void` type.
    void => "void",
    /// `mixed` type.
    mixed => "mixed",
    /// `non-empty-mixed` type: any truthy value.
    non_empty_mixed => "non-empty-mixed",
    /// `never` type.
    never => "never",
    /// `array` type (bare, unparameterised).
    array => "array",
    /// `object` type.
    object => "object",
    /// `callable` type.
    callable => "callable",
    /// `\Closure` type (fully-qualified).
    closure => "Closure",
    /// `iterable` type.
    iterable => "iterable",
    /// `self` type.
    self_ => "self",
    /// `static` type.
    static_ => "static",
    /// `$this` type.
    this => "$this",
    /// `parent` type.
    parent_ => "parent",
    /// `numeric` pseudo-type.
    numeric => "numeric",
    /// `non-empty-string` type.
    non_empty_string => "non-empty-string",
    /// `non-falsy-string` type.
    non_falsy_string => "non-falsy-string",
    /// `literal-string` type.
    literal_string => "literal-string",
    /// `numeric-string` type.
    numeric_string => "numeric-string",
    /// `lowercase-string` type.
    lowercase_string => "lowercase-string",
    /// `uppercase-string` type.
    uppercase_string => "uppercase-string",
    /// `callable-string` type.
    callable_string => "callable-string",
    /// Internal `__empty` sentinel used during type narrowing to represent
    /// a fully-filtered-out union member.
    empty_sentinel => "__empty",
}

/// What a union does with the array shapes among its members.
#[derive(Clone, Copy)]
enum ShapePass {
    /// Drop a shape another one wholly covers ([`PhpType::union`]).
    Absorb,
    /// Join them the way PHPStan does ([`PhpType::union_joining_shapes`]).
    Join,
    /// Join them the same way, then fold them into one general array once
    /// they are too many ([`PhpType::union_of_written_shapes`]).
    JoinBounded { in_loop: bool },
    /// Leave them as they are ([`PhpType::union_of_joined_shapes`]).
    Skip,
}

impl PhpType {
    /// `non-empty-literal-string`: `literal-string&non-empty-string`.
    pub fn non_empty_literal_string() -> PhpType {
        PhpType::intersection(vec![PhpType::literal_string(), PhpType::non_empty_string()])
    }

    /// `non-empty-lowercase-string`: `lowercase-string&non-empty-string`.
    pub fn non_empty_lowercase_string() -> PhpType {
        PhpType::intersection(vec![
            PhpType::lowercase_string(),
            PhpType::non_empty_string(),
        ])
    }

    /// `non-empty-uppercase-string`: `non-empty-string&uppercase-string`.
    pub fn non_empty_uppercase_string() -> PhpType {
        PhpType::intersection(vec![
            PhpType::non_empty_string(),
            PhpType::uppercase_string(),
        ])
    }

    /// Named type: a keyword, a class reference, or a template parameter.
    pub fn named(name: Atom) -> PhpType {
        TypeKind::Named(name).into()
    }

    /// `static` resolved against a class context: the runtime class, known
    /// to be at least `bound`.
    pub fn static_type(bound: Atom) -> PhpType {
        TypeKind::StaticType(bound, None).into()
    }

    /// `static` bound over the class type `bound`, which keeps its type
    /// arguments: `Foo<T, U>` gives `static(Foo<T, U>)`.
    ///
    /// A bound that names no single class (a template, a union) has no
    /// late-bound form, so it comes back as it is.
    pub fn static_of(bound: &PhpType) -> PhpType {
        PhpType::late_bound_of(bound, false)
    }

    /// `$this` bound over the class type `bound`, as [`static_of`](Self::static_of).
    pub fn this_of(bound: &PhpType) -> PhpType {
        PhpType::late_bound_of(bound, true)
    }

    fn late_bound_of(bound: &PhpType, is_this: bool) -> PhpType {
        let (name, args) = match bound.raw_kind() {
            TypeKind::Named(name) if !is_scalar_name(name) => (*name, None),
            TypeKind::Generic(g) if !is_scalar_name(&g.name) => (g.name, Some(bound.clone())),
            TypeKind::StaticType(name, args) | TypeKind::ThisType(name, args) => {
                (*name, args.clone())
            }
            _ => return bound.clone(),
        };
        if is_this {
            TypeKind::ThisType(name, args).into()
        } else {
            TypeKind::StaticType(name, args).into()
        }
    }

    /// The template parameter `name`, known to be a `bound`.
    ///
    /// A bound that is itself a bounded template (`@template U of T`)
    /// contributes its own bound, so the marker never wraps another one and
    /// [`kind`](PhpType::kind) stays a bounded number of hops.
    pub fn template_param(name: Atom, bound: PhpType) -> PhpType {
        let bound = match bound.as_template_param() {
            Some((_, inner)) => inner.clone(),
            None => bound,
        };
        TypeKind::TemplateParam(name, bound).into()
    }

    /// The template parameter `name` once a check has narrowed what it is
    /// known to be to `left`: a `T of int|null` found to be `null` is a
    /// `T of null`.  The value is still the one template, and only the
    /// bound it is known by changes.  Nothing left (`never`, or the empty
    /// sentinel the type guards use) is nothing, whichever template it was.
    pub(crate) fn narrowed_template(name: Atom, left: PhpType) -> PhpType {
        if left.is_never() || left.is_empty_sentinel() {
            return left;
        }
        PhpType::template_param(name, left)
    }

    /// `$this` resolved against a class context.
    pub fn this_type(bound: Atom) -> PhpType {
        TypeKind::ThisType(bound, None).into()
    }

    /// Nullable wrapper (`?T`).
    pub fn nullable(inner: PhpType) -> PhpType {
        TypeKind::Nullable(inner).into()
    }

    /// The `T[]` slice syntax.
    pub fn array_of(elem: PhpType) -> PhpType {
        TypeKind::Array(elem).into()
    }

    /// `key-of<T>`.
    pub fn key_of(inner: PhpType) -> PhpType {
        TypeKind::KeyOf(inner).into()
    }

    /// `value-of<T>`.
    pub fn value_of(inner: PhpType) -> PhpType {
        TypeKind::ValueOf(inner).into()
    }

    /// `class-string<T>`, or bare `class-string` when `inner` is `None`.
    ///
    /// The class of an enum case is its enum, so a `T` bound to a case
    /// names the enum here.
    pub fn class_string(inner: Option<PhpType>) -> PhpType {
        TypeKind::ClassString(inner.map(|inner| inner.enum_cases_as_enums())).into()
    }

    /// `Foo::class`: exactly the name of `class`.
    pub fn class_name_literal(class: Atom) -> PhpType {
        TypeKind::ClassNameLiteral(
            PhpType::class_string(Some(PhpType::named(class))),
            PhpType::literal(LiteralValue::string_value(class.as_str())),
        )
        .into()
    }

    /// `Suit::Hearts`: the case `case` of the enum `enum_name`.
    pub fn enum_case(enum_name: Atom, case: Atom) -> PhpType {
        TypeKind::EnumCase(PhpType::named(enum_name), case).into()
    }

    /// The query builder `class` that has built the DQL `state` describes.
    pub(crate) fn dql_builder(
        class: PhpType,
        state: crate::doctrine::query::QueryBuilderState,
    ) -> PhpType {
        TypeKind::DqlBuilder(class, Box::new(state)).into()
    }

    /// The `never` an array with no entries binds a template to (see
    /// [`OpenNever`](TypeKind::OpenNever)), with no bound known yet.
    pub(crate) fn open_never() -> PhpType {
        static CACHED: std::sync::LazyLock<PhpType> =
            std::sync::LazyLock::new(|| PhpType::open_never_within(PhpType::mixed()));
        CACHED.clone()
    }

    /// An [`open_never`](Self::open_never) bound to a template that can only
    /// be a `bound`.
    pub(crate) fn open_never_within(bound: PhpType) -> PhpType {
        TypeKind::OpenNever(PhpType::never(), bound).into()
    }

    /// An instance of `class` itself, as `new` builds it. Anything but a
    /// class type (a `Named` or `Generic` that is not a keyword) is
    /// returned unchanged.
    pub fn exact_class(class: PhpType) -> PhpType {
        let is_class = match class.raw_kind() {
            TypeKind::Named(name) => !is_keyword_type(name),
            TypeKind::Generic(generic) => !is_keyword_type(&generic.name),
            _ => false,
        };
        if is_class {
            TypeKind::ExactClass(class).into()
        } else {
            class
        }
    }

    /// `interface-string<T>`, or bare `interface-string` when `inner` is
    /// `None`.
    pub fn interface_string(inner: Option<PhpType>) -> PhpType {
        TypeKind::InterfaceString(inner.map(|inner| inner.enum_cases_as_enums())).into()
    }

    /// This type with every enum case among its alternatives read as the
    /// whole enum it is one of: `Suit::Hearts|null` is `Suit|null`.
    pub fn enum_cases_as_enums(&self) -> PhpType {
        if let TypeKind::EnumCase(enum_type, _) = self.raw_kind() {
            return enum_type.clone();
        }
        match self.kind() {
            TypeKind::Union(members) if members.iter().any(|m| m.as_enum_case().is_some()) => {
                PhpType::union(members.iter().map(PhpType::enum_cases_as_enums).collect())
            }
            TypeKind::Nullable(inner) if inner.as_enum_case().is_some() => {
                PhpType::nullable(inner.enum_cases_as_enums())
            }
            _ => self.clone(),
        }
    }

    /// Index access (`T[K]`).
    pub fn index_access(target: PhpType, index: PhpType) -> PhpType {
        TypeKind::IndexAccess(target, index).into()
    }

    /// A literal scalar (`42`, `'draft'`).
    pub fn literal(value: impl Into<Box<LiteralValue>>) -> PhpType {
        TypeKind::Literal(value.into()).into()
    }

    pub fn literal_int(raw: impl Into<Box<str>>) -> PhpType {
        PhpType::literal(LiteralValue::int(raw))
    }

    pub fn literal_float(raw: impl Into<Box<str>>) -> PhpType {
        PhpType::literal(LiteralValue::float(raw))
    }

    pub fn literal_string_raw(raw: impl Into<Box<str>>) -> PhpType {
        PhpType::literal(LiteralValue::string_raw(raw))
    }

    pub fn literal_string_value(value: impl AsRef<str>) -> PhpType {
        PhpType::literal(LiteralValue::string_value(value))
    }

    /// Convenience constructor for the "no type information" sentinel.
    ///
    /// Uses an empty `Raw` under the hood.  Prefer this over a bare
    /// `PhpType::raw("")` so the intent ("absence of type") is
    /// distinguishable from "unparseable input" at a glance.
    pub fn untyped() -> PhpType {
        static CACHED: std::sync::LazyLock<PhpType> = std::sync::LazyLock::new(|| PhpType::raw(""));
        CACHED.clone()
    }

    /// Fallback constructor for text we could not parse into a structured
    /// type.  Use [`untyped`](PhpType::untyped) for "no type given".
    pub fn raw(text: impl Into<Box<str>>) -> PhpType {
        TypeKind::Raw(text.into()).into()
    }

    /// Union of the members.
    ///
    /// A single member is returned as itself, and repeated alternatives
    /// are dropped (unwrapping the union if one alternative is left),
    /// because a union that names the same type twice is never anything
    /// but noise in a hover or a diagnostic. No other normalisation
    /// happens here — for `true|false` → `bool`, subtype absorption, and
    /// nested-union flattening see [`simplified`](PhpType::simplified).
    pub fn union(members: Vec<PhpType>) -> PhpType {
        Self::union_with(members, ShapePass::Absorb)
    }

    /// [`union`](PhpType::union), with the array shapes joined the way
    /// PHPStan's `TypeCombinator` joins them: `array{a: int, b: 1}|array{a:
    /// string, b: 1}` is `array{a: int|string, b: 1}`, while a tagged union
    /// stays apart.
    ///
    /// This is the union of the alternatives a docblock spells out, or of
    /// the shapes a write leaves when it lands in each alternative of one; a
    /// branch join goes through [`PhpType::join_shape_alternatives`]. A
    /// union some other rule built is left to [`union`](PhpType::union):
    /// the `preg_match()` shapes are joined by the rules PHPStan joins them
    /// by, and joined again, the `non-empty-string` of a group that took
    /// part in the match would merge with the `''` of a group that did not.
    pub(crate) fn union_joining_shapes(members: Vec<PhpType>) -> PhpType {
        Self::union_with(members, ShapePass::Join)
    }

    /// [`union_joining_shapes`](PhpType::union_joining_shapes) for the
    /// shapes a write leaves, which fold into one general array once they
    /// spell out too many values between them to be worth keeping apart, as
    /// the shapes of a branch join do (see
    /// [`PhpType::join_shape_alternatives`]). A write lands in every
    /// alternative an array holds and may leave several shapes in each, so
    /// a run of writes multiplies them with no branch join in between to
    /// fold them. A union a docblock spells out is left as written, however
    /// large.
    ///
    /// `in_loop` says whether the write runs again and again, landing in the
    /// alternatives it left the pass before. There they fold as those of a
    /// branch join do.
    pub(crate) fn union_of_written_shapes(members: Vec<PhpType>, in_loop: bool) -> PhpType {
        Self::union_with(members, ShapePass::JoinBounded { in_loop })
    }

    /// [`union`](PhpType::union) of array shapes that have just been joined
    /// with [`PhpType::join_shape_alternatives`], left as they are rather
    /// than compared pair by pair again.
    pub(crate) fn union_of_joined_shapes(members: Vec<PhpType>) -> PhpType {
        Self::union_with(members, ShapePass::Skip)
    }

    fn union_with(mut members: Vec<PhpType>, shape_pass: ShapePass) -> PhpType {
        if members.len() == 1 {
            return members.pop().unwrap();
        }
        normalize::share_list_keys(&mut members);
        if normalize::absorb_non_empty_refinements(&mut members) && members.len() == 1 {
            return members.into_iter().next().unwrap();
        }
        normalize::absorb_int_ranges(&mut members);
        match shape_pass {
            ShapePass::Absorb => normalize::absorb_subsumed_shapes(&mut members),
            ShapePass::Join => shapes::reduce_shape_union(&mut members),
            ShapePass::JoinBounded { in_loop } => {
                shapes::join_written_shape_union(&mut members, in_loop)
            }
            ShapePass::Skip => {}
        }
        normalize::absorb_exact_values(&mut members);
        normalize::absorb_into_benevolent(&mut members);
        normalize::join_closure_bindings(&mut members);
        normalize::cap_dql_builder_alternatives(&mut members);
        if members.len() == 1 {
            return members.into_iter().next().unwrap();
        }
        // The pairwise check spares the small unions nearly every caller
        // builds a hash map, but it is quadratic, so a long union (one
        // literal per `switch` case) goes straight to the hashing dedup.
        if members.len() > 16 || normalize::has_duplicate_members(&members) {
            normalize::dedup_types(&mut members);
            if members.len() == 1 {
                return members.into_iter().next().unwrap();
            }
        }
        TypeKind::Union(members.into()).into()
    }

    /// Intersection of two or more members.
    pub fn intersection(members: Vec<PhpType>) -> PhpType {
        TypeKind::Intersection(members.into()).into()
    }

    /// The `hasMethod(name)` accessory.
    pub fn has_method(name: Atom) -> PhpType {
        TypeKind::HasMethod(name).into()
    }

    /// The `hasProperty(name)` accessory.
    pub fn has_property(name: Atom) -> PhpType {
        TypeKind::HasProperty(name).into()
    }

    /// This type with the `hasMethod()` / `hasProperty()` accessory
    /// `accessory` added, when it is a bare `object` or an intersection
    /// that already narrowed one: `object` becomes `object&hasMethod(x)`.
    ///
    /// `None` for anything else, including a type that already carries the
    /// accessory.  A class type has its members looked up on the class
    /// instead, and a union or a `mixed` holds more than objects.
    pub(crate) fn with_member_accessory(&self, accessory: &PhpType) -> Option<PhpType> {
        match self.kind() {
            TypeKind::Named(_) if self.is_object() => {
                Some(PhpType::intersection(vec![self.clone(), accessory.clone()]))
            }
            TypeKind::Intersection(members) if self.is_object() && !members.contains(accessory) => {
                let mut members = members.to_vec();
                members.push(accessory.clone());
                Some(PhpType::intersection(members))
            }
            _ => None,
        }
    }

    /// Array shape (`array{…}`).
    pub fn array_shape(entries: Vec<ShapeEntry>) -> PhpType {
        TypeKind::ArrayShape(entries.into(), KeyOrder::Listed).into()
    }

    /// Array shape whose keys may come in any order (see [`KeyOrder`]),
    /// as a PHPDoc `array{…}` says. A shape with fewer than two entries has
    /// only one order and is built as [`array_shape`](Self::array_shape).
    ///
    /// A positional entry is numbered by where it sits, which such a shape
    /// does not say, so each one spells the key it holds.
    pub fn unordered_array_shape(mut entries: Vec<ShapeEntry>) -> PhpType {
        if entries.len() < 2 {
            return PhpType::array_shape(entries);
        }
        if entries.iter().any(|entry| entry.key.is_none()) {
            let Some(keys) = super::shape_keys::runtime_shape_keys(&entries) else {
                return PhpType::array_shape(entries);
            };
            for (entry, key) in entries.iter_mut().zip(keys) {
                entry.key = Some(key);
            }
        }
        TypeKind::ArrayShape(entries.into(), KeyOrder::Unknown).into()
    }

    /// This type with every array shape in it taking its keys in `order`,
    /// the markers around a shape kept. A list shape keeps its keys in
    /// order whatever is asked, and anything that is not a shape comes back
    /// as it is.
    pub fn with_key_order(&self, order: KeyOrder) -> PhpType {
        match self.raw_kind() {
            TypeKind::ArrayShape(entries, current) if *current != order => {
                PhpType::array_shape_ordered(entries.to_vec(), order)
            }
            TypeKind::NonEmptyShape(inner) => PhpType::non_empty_shape(inner.with_key_order(order)),
            TypeKind::NextIndexShape(inner, next) => {
                PhpType::with_next_index(inner.with_key_order(order), *next)
            }
            TypeKind::UnsealedShape(unsealed) if !unsealed.shape.is_list_shape() => {
                PhpType::unsealed_shape(
                    unsealed.shape.with_key_order(order),
                    unsealed.key.clone(),
                    unsealed.value.clone(),
                )
            }
            TypeKind::Nullable(inner) => PhpType::nullable(inner.with_key_order(order)),
            TypeKind::Union(members) => {
                PhpType::union(members.iter().map(|m| m.with_key_order(order)).collect())
            }
            _ => self.clone(),
        }
    }

    /// Array shape with the given key order (see [`KeyOrder`]).
    pub fn array_shape_ordered(entries: Vec<ShapeEntry>, order: KeyOrder) -> PhpType {
        match order {
            KeyOrder::Listed => PhpType::array_shape(entries),
            KeyOrder::Unknown => PhpType::unordered_array_shape(entries),
        }
    }

    /// List shape (`list{…}`): an array shape that also promises its keys
    /// are `0, 1, 2, …` in order.
    pub fn list_shape(entries: Vec<ShapeEntry>) -> PhpType {
        TypeKind::ListShape(PhpType::array_shape(entries)).into()
    }

    /// `shape` with the promise that it holds at least one entry, which is
    /// what `non-empty-array{…}` spells.
    ///
    /// A shape with a required entry makes the promise already and comes
    /// back as it is, and so does anything that is not a sealed shape. A
    /// list's first entry is the one any entry of it brings along, so a list
    /// shape makes the promise by requiring it. A shape with no entry at all
    /// cannot keep the promise, which leaves no value.
    pub(crate) fn non_empty_shape(shape: PhpType) -> PhpType {
        let (entries, is_list) = match shape.raw_kind() {
            TypeKind::ArrayShape(entries, _) => (entries, false),
            TypeKind::ListShape(inner) => match inner.raw_kind() {
                TypeKind::ArrayShape(entries, _) => (entries, true),
                _ => return shape,
            },
            _ => return shape,
        };
        if entries.is_empty() {
            return PhpType::never();
        }
        if entries.iter().any(|entry| !entry.optional) {
            return shape;
        }
        if is_list {
            let mut entries = entries.to_vec();
            entries[0].optional = false;
            return PhpType::list_shape(entries);
        }
        TypeKind::NonEmptyShape(shape).into()
    }

    /// `shape` with `index` as the integer key its next `[]` append writes
    /// (see [`TypeKind::NextIndexShape`]), when that is past what its
    /// entries alone say. Anything but a sealed `array{…}` comes back as it
    /// is, and so does a shape whose entries say the same or more.
    pub(crate) fn with_next_index(shape: PhpType, index: i64) -> PhpType {
        let TypeKind::ArrayShape(entries, _) = shape.raw_kind() else {
            return shape;
        };
        if super::next_append_index(entries).is_some_and(|listed| listed >= index) {
            return shape;
        }
        TypeKind::NextIndexShape(shape, index).into()
    }

    /// Tag `inner` as a list shape, if it is a shape at all.
    ///
    /// A transform that rebuilds an array shape uses this to carry the
    /// ordering promise across; anything else is returned untagged, which
    /// keeps the marker directly above the shape node the way
    /// [`kind`](PhpType::kind) assumes.
    pub(crate) fn as_list_shape(inner: PhpType) -> PhpType {
        if !matches!(inner.raw_kind(), TypeKind::ArrayShape(..)) {
            return inner;
        }
        TypeKind::ListShape(inner).into()
    }

    /// Tag a `list<V>` / `non-empty-list<V>` as holding only the keys
    /// `0, 1, …, count - 1`. A `count` of zero, or anything that is not a
    /// generic list, is returned untagged.
    pub(crate) fn keyed_list(list: PhpType, count: usize) -> PhpType {
        // Past this many keys the literal union says no more than the
        // list does, and costs an entry per key.
        const MAX_KEYS: usize = 64;
        if count == 0 || count > MAX_KEYS {
            return list;
        }
        let key = PhpType::union(
            (0..count)
                .map(|i| PhpType::literal_int(i.to_string()))
                .collect(),
        );
        PhpType::with_list_key(list, key)
    }

    /// Tag `list` with the key type `key` (see
    /// [`keyed_list`](Self::keyed_list)); a transform rebuilding the tag
    /// carries it across with this.
    pub(crate) fn with_list_key(list: PhpType, key: PhpType) -> PhpType {
        let is_list = matches!(
            list.raw_kind(),
            TypeKind::Generic(g) if g.args.len() == 1
                && matches!(g.name.to_ascii_lowercase().as_str(), "list" | "non-empty-list")
        );
        if !is_list {
            return list;
        }
        TypeKind::KeyedList(list, key).into()
    }

    /// Unsealed shape (`array{…, ...<K, V>}`): the entries of `shape`, plus
    /// any number of others keyed `key` and holding `value`.
    ///
    /// A `list{…}` shape makes an unsealed list, whose further entries
    /// continue the count, so `key` is taken to be `int` there. A shape
    /// with no entries says nothing the tail does not, and is returned as
    /// the plain `array<K, V>` / `list<V>`; so is anything that is not a
    /// shape at all, which a transform rebuilding the parts may produce.
    pub fn unsealed_shape(shape: PhpType, key: PhpType, value: PhpType) -> PhpType {
        let has_entries =
            matches!(shape.kind(), TypeKind::ArrayShape(entries, _) if !entries.is_empty());
        let is_list = shape.is_list_shape();
        let key = if is_list { PhpType::int() } else { key };
        let unsealed = UnsealedShape::new(shape, key, value);
        if !has_entries {
            return unsealed.widened().clone();
        }
        TypeKind::UnsealedShape(Box::new(unsealed)).into()
    }

    /// Object shape (`object{…}`).
    pub fn object_shape(entries: Vec<ShapeEntry>) -> PhpType {
        TypeKind::ObjectShape(entries.into()).into()
    }

    /// Parameterised type (`Collection<int, User>`).
    pub fn generic(name: impl AsRef<str>, args: Vec<PhpType>) -> PhpType {
        PhpType::generic_atom(atom(name.as_ref()), args)
    }

    /// Parameterised type from an already-interned base name.
    pub fn generic_atom(name: Atom, args: Vec<PhpType>) -> PhpType {
        TypeKind::Generic(Box::new(GenericType { name, args })).into()
    }

    /// Callable specification (`callable(int): string`).
    pub fn callable_spec(
        kind: impl AsRef<str>,
        params: Vec<CallableParam>,
        return_type: Option<PhpType>,
    ) -> PhpType {
        PhpType::callable_type(CallableType {
            kind: atom(kind.as_ref()),
            params,
            return_type,
            templates: Vec::new(),
            binding: ClosureBinding::Unknown,
        })
    }

    /// Callable specification from a prepared payload.
    pub fn callable_type(callable: CallableType) -> PhpType {
        TypeKind::Callable(Box::new(callable)).into()
    }

    /// Conditional type (`$x is T ? U : V`) that answers an undecided
    /// condition with both branches, as a docblock conditional does.
    pub fn conditional(
        param: impl AsRef<str>,
        negated: bool,
        condition: PhpType,
        then_type: PhpType,
        else_type: PhpType,
    ) -> PhpType {
        PhpType::conditional_answering_undecided(
            param,
            negated,
            condition,
            then_type,
            else_type,
            UndecidedReading::BothBranches,
        )
    }

    /// Conditional type that answers an undecided condition with
    /// `undecided`.
    ///
    /// See [`UndecidedReading`] for when to reach for a reading other than
    /// the one [`PhpType::conditional`] picks.
    pub fn conditional_answering_undecided(
        param: impl AsRef<str>,
        negated: bool,
        condition: PhpType,
        then_type: PhpType,
        else_type: PhpType,
        undecided: UndecidedReading,
    ) -> PhpType {
        PhpType::conditional_type(ConditionalType {
            param: atom(param.as_ref()),
            negated,
            condition,
            then_type,
            else_type,
            undecided,
        })
    }

    /// Conditional type from a prepared payload.
    pub fn conditional_type(conditional: ConditionalType) -> PhpType {
        TypeKind::Conditional(Box::new(conditional)).into()
    }

    /// Integer range (`int<0, max>`).
    ///
    /// A range open at both ends (`int<min, max>`) holds every integer, so
    /// it is plain `int`.
    pub fn int_range(min: impl AsRef<str>, max: impl AsRef<str>) -> PhpType {
        let (min, max) = (min.as_ref(), max.as_ref());
        if min.eq_ignore_ascii_case("min") && max.eq_ignore_ascii_case("max") {
            return PhpType::int();
        }
        TypeKind::IntRange(atom(min), atom(max)).into()
    }

    /// Returns `true` when this value represents the "no type" sentinel
    /// produced by [`PhpType::untyped()`].
    pub fn is_untyped(&self) -> bool {
        matches!(self.kind(), TypeKind::Raw(s) if s.is_empty())
    }

    /// `list<T>` generic type.
    pub fn list(elem: PhpType) -> PhpType {
        PhpType::generic("list", vec![elem])
    }

    /// `array<K, V>` generic type with explicit key and value types.
    pub fn generic_array(key: PhpType, val: PhpType) -> PhpType {
        PhpType::generic("array", vec![key, val])
    }

    /// `array<V>` generic type with only a value type (implicit integer key).
    pub fn generic_array_val(val: PhpType) -> PhpType {
        PhpType::generic("array", vec![val])
    }
}

/// The generic array an unsealed shape reads as: the keys and values of
/// its entries joined with those of its tail.
pub(super) fn widened_unsealed_shape(unsealed: &UnsealedShape) -> PhpType {
    let UnsealedShape {
        shape, key, value, ..
    } = unsealed;
    let is_list = shape.is_list_shape();
    let entries: &[ShapeEntry] = match shape.kind() {
        TypeKind::ArrayShape(entries, _) => entries,
        _ => &[],
    };
    let non_empty = entries.iter().any(|entry| !entry.optional);
    let widened_value = match shape.iterable_element_type() {
        Some(known) => PhpType::join_runtime_value_types(vec![known, value.clone()]),
        None => value.clone(),
    };
    if is_list {
        let name = if non_empty { "non-empty-list" } else { "list" };
        PhpType::generic(name, vec![widened_value])
    } else {
        // A listed key the tail's key type already holds adds nothing to
        // it: `1` beside `int<0, max>|string` leaves
        // `int<0, max>|string`, where reading it as the `int` it is
        // would widen the tail's keys to `int|string`.
        let held_by_tail = |runtime_key: &str| {
            key.is_mixed()
                || key.is_array_key()
                || super::shape_keys::shape_key_literal(runtime_key)
                    .is_some_and(|literal| literal.is_subtype_of(key))
        };
        let listed_key = match super::shape_keys::runtime_shape_keys(entries) {
            Some(keys) => {
                let unheld: Vec<ShapeEntry> = entries
                    .iter()
                    .zip(&keys)
                    .filter(|(_, runtime_key)| !held_by_tail(runtime_key))
                    .map(|(entry, _)| entry.clone())
                    .collect();
                PhpType::array_shape(unheld).iterable_key_type()
            }
            None => shape.iterable_key_type(),
        };
        let widened_key = match listed_key {
            Some(known) => PhpType::join_runtime_value_types(vec![known, key.clone()]),
            None => key.clone(),
        };
        let name = if non_empty {
            "non-empty-array"
        } else {
            "array"
        };
        PhpType::generic(name, vec![widened_key, widened_value])
    }
}

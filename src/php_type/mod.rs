//! Structured representation of PHP type expressions.
//!
//! This module provides [`PhpType`], an owned enum that represents PHP type
//! expressions as a tree. It is converted from the borrowed
//! `mago_phpdoc_syntax::cst::type::Type<'arena>` AST and can be displayed back
//! into a canonical string form.
//!
//! # Design
//!
//! `mago_phpdoc_syntax::cst::type::Type` is `#[non_exhaustive]` with more than
//! eighty variants and borrows from the parse arena. `PhpType` is simpler:
//! keyword types are collapsed into `Named`, generic-parameterised references
//! become `Generic`, and rarely-used variants fall back to `Raw`.
//!
//! `PhpType::parse()` never fails. If the input cannot be parsed or mapped,
//! it returns `PhpType::raw(input)`.

use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

use mago_allocator::LocalArena;
use mago_database::file::FileId;
use mago_phpdoc_syntax::cst::r#type as cst;
use mago_span::{Position, Span};

use crate::atom::{Atom, atom, bytes_to_str};
use crate::doctrine::query::QueryBuilderState;

mod components;
mod constructors;
mod disjoint;
mod display;
mod intern;
mod keywords;
mod literal;
#[cfg(feature = "laravel")]
pub(crate) use literal::is_php_numeric_string;
mod loop_nesting;
mod memo;
mod normalize;
mod parse;
mod predicates;
mod recursive;
mod runtime_join;
mod shape_keys;
mod shapes;
mod subtracted;
mod subtype;
mod transform;
mod truthiness;

pub(crate) use disjoint::{values_apart, values_disjoint};
#[cfg(any(test, feature = "mem-audit"))]
pub(crate) use intern::interned_len;
pub(crate) use intern::{FxHasher, FxMap, PassThroughHasher};
pub(crate) use keywords::*;
pub use literal::LiteralValue;
pub(crate) use memo::{TypeMemoGuard, with_type_memo};
pub(crate) use normalize::*;
pub(crate) use parse::*;
pub(crate) use recursive::Folding;
pub(crate) use runtime_join::{
    is_foldable_generic_array, is_runtime_value_subtype, join_generic_arrays,
};
pub(crate) use shape_keys::*;
pub(crate) use subtracted::join_mixed_members;
pub(crate) use subtype::*;

// ---------------------------------------------------------------------------
// Data types
// ---------------------------------------------------------------------------

/// A structured PHP type expression: a pointer-sized handle to a shared,
/// interned [`TypeKind`] node.
///
/// # Interning
///
/// Every value is built through the constructors below, which hash-cons the
/// node: two structurally equal types always share one allocation. That is
/// what makes a type occurrence cost 8 bytes rather than 24 plus a private
/// copy of its payload, on a workload where the same handful of forms
/// (`string`, `?Carbon`, `Collection<User>`) recur tens of thousands of
/// times. It also makes [`PartialEq`] a pointer comparison instead of a
/// structural walk, and [`Clone`] a refcount bump instead of a deep copy.
///
/// The tuple field is private for exactly that reason: a `PhpType` that did
/// not come from the interner would silently compare unequal to its own
/// structural twin. Match on [`kind`](PhpType::kind) to inspect the node.
///
/// See `php_type/intern.rs` for why the table is refcounted rather than
/// leaked the way [`Atom`] is.
#[derive(Clone)]
pub struct PhpType(Arc<TypeKind>);

impl PhpType {
    /// The interned node this handle points at, with any
    /// [`Benevolent`](TypeKind::Benevolent),
    /// [`ListShape`](TypeKind::ListShape),
    /// [`NonEmptyShape`](TypeKind::NonEmptyShape) or
    /// [`NextIndexShape`](TypeKind::NextIndexShape) marker seen through.
    ///
    /// Leniency is a note about where a type came from, and list-ness,
    /// non-emptiness and the next free index are extra facts about a shape's
    /// keys; none is a shape of its own, so none may change how the type is
    /// matched on. Use [`raw_kind`](PhpType::raw_kind) to see the marker.
    ///
    /// The markers never wrap each other — the first only ever tags a union
    /// or nullable, the others only ever tag an array shape — so one hop is
    /// always enough to reach the node itself.
    ///
    /// A [`TemplateParam`](TypeKind::TemplateParam) is seen through to its
    /// bound the same way, which may take one more hop, an
    /// [`UnsealedShape`](TypeKind::UnsealedShape) to the generic array it
    /// widens to, and a [`Recursive`](TypeKind::Recursive) type to the
    /// finite one it widens to.
    ///
    /// A late-bound class with type arguments (`static(Foo<T>)`) reads as
    /// the generic class it is bounded over, which is what every value it
    /// holds is an instance of.  One without arguments stays itself.
    #[inline]
    pub fn kind(&self) -> &TypeKind {
        match &*self.0 {
            TypeKind::Benevolent(inner)
            | TypeKind::ListShape(inner)
            | TypeKind::NonEmptyShape(inner)
            | TypeKind::NextIndexShape(inner, _)
            | TypeKind::KeyedList(inner, _) => &inner.0,
            TypeKind::TemplateParam(_, bound) => bound.kind(),
            TypeKind::UnsealedShape(unsealed) => &unsealed.widened().0,
            TypeKind::Recursive(recursive) => recursive.widened.kind(),
            TypeKind::ClassNameLiteral(class_string, _) => &class_string.0,
            TypeKind::EnumCase(enum_type, _) => &enum_type.0,
            TypeKind::DqlBuilder(class, _)
            | TypeKind::ExactClass(class)
            | TypeKind::OpenNever(class, _) => &class.0,
            TypeKind::Subtracted(base, _) => &base.0,
            TypeKind::StaticType(_, Some(class)) | TypeKind::ThisType(_, Some(class)) => &class.0,
            kind => kind,
        }
    }

    /// The class this type is exactly the name of, when it is a
    /// [`ClassNameLiteral`](TypeKind::ClassNameLiteral).
    #[inline]
    pub fn as_class_name_literal(&self) -> Option<&str> {
        let TypeKind::ClassNameLiteral(class_string, _) = &*self.0 else {
            return None;
        };
        match class_string.kind() {
            TypeKind::ClassString(Some(class)) => match class.kind() {
                TypeKind::Named(name) => Some(name.as_str()),
                _ => None,
            },
            _ => None,
        }
    }

    /// The enum and the name of the one case of it this type is, when it is
    /// an [`EnumCase`](TypeKind::EnumCase).
    #[inline]
    pub fn as_enum_case(&self) -> Option<(&str, &str)> {
        let TypeKind::EnumCase(enum_type, case) = &*self.0 else {
            return None;
        };
        match enum_type.kind() {
            TypeKind::Named(name) => Some((name.as_str(), case.as_str())),
            _ => None,
        }
    }

    /// The builder class and the DQL it has built, when this type is a
    /// [`DqlBuilder`](TypeKind::DqlBuilder).
    #[inline]
    pub(crate) fn as_dql_builder(&self) -> Option<(&PhpType, &QueryBuilderState)> {
        let TypeKind::DqlBuilder(class, state) = &*self.0 else {
            return None;
        };
        Some((class, state))
    }

    /// Whether this type is, or has among its alternatives, a
    /// [`DqlBuilder`](TypeKind::DqlBuilder): the check that keeps the
    /// Doctrine builder handling off every other call.
    #[inline]
    pub(crate) fn has_dql_builder(&self) -> bool {
        match &*self.0 {
            TypeKind::DqlBuilder(..) => true,
            TypeKind::Union(members) => members
                .iter()
                .any(|member| matches!(&*member.0, TypeKind::DqlBuilder(..))),
            _ => false,
        }
    }

    /// Whether this type is one exact value of the wider type
    /// [`kind`](PhpType::kind) reads it as: `Foo::class` of
    /// `class-string<Foo>`, `Suit::Hearts` of `Suit`, a query builder that
    /// built known DQL of its class, or an object `new Foo()` built of `Foo`.
    /// An [`OpenNever`](TypeKind::OpenNever) counts as one of `never`.
    ///
    /// Rebuilding such a type through `kind()` keeps only the wider type,
    /// so a transform that cannot carry the marker has to leave it alone.
    #[inline]
    pub(crate) fn is_exact_value_marker(&self) -> bool {
        matches!(
            &*self.0,
            TypeKind::ClassNameLiteral(..)
                | TypeKind::EnumCase(..)
                | TypeKind::DqlBuilder(..)
                | TypeKind::ExactClass(..)
                | TypeKind::OpenNever(..)
        )
    }

    /// Whether this type is a late-bound class with type arguments
    /// (`static(Foo<T>)`), which [`kind`](PhpType::kind) reads as the
    /// generic class.
    #[inline]
    pub(crate) fn is_late_bound_generic(&self) -> bool {
        matches!(
            &*self.0,
            TypeKind::StaticType(_, Some(_)) | TypeKind::ThisType(_, Some(_))
        )
    }

    /// Whether this type is an instance of its class itself and not of a
    /// subclass: an [`ExactClass`](TypeKind::ExactClass).
    #[inline]
    pub fn is_exact_class(&self) -> bool {
        matches!(&*self.0, TypeKind::ExactClass(_))
    }

    /// Whether this type is a `never` that only says nothing was there to
    /// infer from: an [`OpenNever`](TypeKind::OpenNever).
    #[inline]
    pub(crate) fn is_open_never(&self) -> bool {
        matches!(&*self.0, TypeKind::OpenNever(..))
    }

    /// The unsealed shape this type is, when it is a
    /// [`UnsealedShape`](TypeKind::UnsealedShape).
    #[inline]
    pub fn as_unsealed_shape(&self) -> Option<&UnsealedShape> {
        match &*self.0 {
            TypeKind::UnsealedShape(unsealed) => Some(unsealed),
            _ => None,
        }
    }

    /// The type that contains itself this type is, when it is a
    /// [`Recursive`](TypeKind::Recursive).
    #[inline]
    pub fn as_recursive(&self) -> Option<&RecursiveType> {
        match &*self.0 {
            TypeKind::Recursive(recursive) => Some(recursive),
            _ => None,
        }
    }

    /// The template parameter this type is, and the bound it stands for,
    /// when it is a [`TemplateParam`](TypeKind::TemplateParam).
    #[inline]
    pub fn as_template_param(&self) -> Option<(Atom, &PhpType)> {
        match &*self.0 {
            TypeKind::TemplateParam(name, bound) => Some((*name, bound)),
            _ => None,
        }
    }

    /// The interned node this handle points at, marker and all.
    ///
    /// Only the type module itself should need this: the interner, the
    /// `Display` impl, and the transforms that have to carry the marker
    /// across a rewrite.
    #[inline]
    pub(crate) fn raw_kind(&self) -> &TypeKind {
        &self.0
    }

    /// Whether this type carries PHPStan's `__benevolent<>` leniency
    /// marker.
    #[inline]
    pub fn is_benevolent(&self) -> bool {
        matches!(&*self.0, TypeKind::Benevolent(_))
    }

    /// `self`, tagged benevolent when `original` is: what a narrowing that
    /// rebuilt `original`'s union has to return to keep its leniency.
    pub(crate) fn with_benevolence_of(self, original: &PhpType) -> PhpType {
        if original.is_benevolent() {
            PhpType::benevolent(self)
        } else {
            self
        }
    }

    /// Tag `inner` as benevolent.
    ///
    /// A marker only means something on a union — it says "one of these
    /// branches is the failure branch nobody checks" — so anything else is
    /// returned untagged, and an already-tagged type is not tagged twice.
    /// That keeps the marker at the very top of the type, which is what
    /// lets [`kind`](PhpType::kind) see through it in one hop.
    pub fn benevolent(inner: PhpType) -> PhpType {
        if inner.is_benevolent() {
            return inner;
        }
        if !matches!(inner.kind(), TypeKind::Union(_) | TypeKind::Nullable(_)) {
            return inner;
        }
        TypeKind::Benevolent(inner).into()
    }

    /// This type without its leniency marker.
    #[inline]
    pub fn strip_benevolence(&self) -> PhpType {
        match &*self.0 {
            TypeKind::Benevolent(inner) => inner.clone(),
            _ => self.clone(),
        }
    }

    /// Address of the interned node, distinct for every distinct type as
    /// long as a handle to it is alive.
    ///
    /// Only meaningful as a hash of the identity `PartialEq` already
    /// compares; a cache keyed on it must hold the handle too, since
    /// dropping the last one frees the node and lets a later type reuse
    /// the address.
    #[inline]
    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
}

impl Deref for PhpType {
    type Target = TypeKind;

    #[inline]
    fn deref(&self) -> &TypeKind {
        self.kind()
    }
}

/// Pointer equality. Sound because the interner guarantees that structurally
/// equal types share one allocation.
impl PartialEq for PhpType {
    #[inline]
    fn eq(&self, other: &PhpType) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for PhpType {}

impl Hash for PhpType {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(Arc::as_ptr(&self.0) as usize);
    }
}

/// Renders as the node itself, so the handle is invisible in test output and
/// `{:?}` logging.
impl fmt::Debug for PhpType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl From<TypeKind> for PhpType {
    #[inline]
    fn from(kind: TypeKind) -> PhpType {
        intern::intern(kind)
    }
}

/// The shape of a PHP type expression: the payload behind a [`PhpType`]
/// handle.
///
/// # Size
///
/// One node exists per *distinct* type rather than per occurrence, so this is
/// no longer duplicated millions of times. It is still kept to 24 bytes (two
/// pointers plus a discriminant) so that the interner's own table stays
/// small: the rare shapes that would otherwise dominate (`Generic`,
/// `Callable`, `Conditional`, `Literal`) hold a single `Box` to an
/// out-of-line payload struct, and the collection variants hold `Box<[T]>`
/// rather than `Vec<T>`. See the `php_type_size_is_bounded` test.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TypeKind {
    /// A named type: keywords (`int`, `string`, `mixed`, `void`, …),
    /// class references (`Foo\Bar`), or special names (`self`, `static`,
    /// `parent`). Also used for PHPDoc variable references (`$this`).
    ///
    /// Interned as an [`Atom`]: `Named` values are drawn from a bounded set
    /// (class names, keywords, template parameters, `$this`), compared
    /// frequently, and cloned throughout the substitution hot path, so
    /// pointer-sized equality and free cloning pay off here. Literal scalar
    /// values live in [`TypeKind::Literal`], not here, so the interner is
    /// never fed unbounded free text.
    Named(Atom),

    /// Late-static-binding type with a known lower bound.
    ///
    /// Represents `static` or `$this` resolved in the context of a class:
    /// "the runtime class, which is at least `bound`."  Unlike
    /// [`Named`](TypeKind::Named) with the class FQN, this preserves the
    /// polymorphic semantics of `static` — a `StaticType("Base")` is a
    /// subtype of `Base` but is not the same as `Named("Base")` because it
    /// could be any subclass at runtime.
    ///
    /// Produced when `Named("static")` is resolved in a class context.
    /// `self` is NOT represented here — it resolves to
    /// `Named(declaring_class)` since it is invariant.
    ///
    /// The second field is the bound written with its type arguments
    /// (`Foo<T, U>`) when `static<T, U>` gave it some, so the late-bound
    /// class keeps them: `static(Foo<T, U>)`.  It is `None` for a bound
    /// with no arguments, and its base name is always the first field.
    StaticType(Atom, Option<PhpType>),

    /// The `$this` type with a known lower bound.
    ///
    /// More specific than [`StaticType`](TypeKind::StaticType): represents
    /// the exact runtime instance, not just "this class or a subclass."
    /// `ThisType("Foo") <: StaticType("Foo") <: Named("Foo")`.
    ///
    /// Important for fluent interfaces (`@return $this`) where the return
    /// type must preserve the receiver's exact type through method chains.
    /// The second field is the bound's type arguments, as for
    /// [`StaticType`](TypeKind::StaticType).
    ThisType(Atom, Option<PhpType>),

    /// Nullable type: `?T`.
    Nullable(PhpType),

    /// Union type: `T|U|V`. Always contains two or more members.
    Union(Box<[PhpType]>),

    /// Intersection type: `T&U`. Always contains two or more members.
    Intersection(Box<[PhpType]>),

    /// Generic (parameterised) type: `Collection<int, User>`, `array<string>`,
    /// `list<int>`, `non-empty-array<string>`, `iterable<K, V>`, etc.
    Generic(Box<GenericType>),

    /// The `T[]` slice syntax (sugar for `array<int, T>`).
    Array(PhpType),

    /// Array shape: `array{key: string, age?: int}`, and whether its keys
    /// are known to come in the order the entries list them.
    ArrayShape(Box<[ShapeEntry]>, KeyOrder),

    /// Object shape: `object{name: string}`.
    ObjectShape(Box<[ShapeEntry]>),

    /// Callable or Closure type with optional specification.
    /// `callable(int, string): bool`, `Closure(int): void`,
    /// `pure-callable(T): U`, `pure-Closure(T): U`.
    Callable(Box<CallableType>),

    /// Conditional return type: `$x is T ? U : V`.
    Conditional(Box<ConditionalType>),

    /// `class-string<T>` or bare `class-string`.
    ClassString(Option<PhpType>),

    /// `interface-string<T>` or bare `interface-string`.
    InterfaceString(Option<PhpType>),

    /// `key-of<T>`.
    KeyOf(PhpType),

    /// `value-of<T>`.
    ValueOf(PhpType),

    /// `int<min, max>` range type.
    ///
    /// The bounds are the literal source text of the range (`"min"`,
    /// `"max"`, or an integer), interned because they are drawn from a
    /// small set in practice.
    IntRange(Atom, Atom),

    /// Index access type: `T[K]`.
    IndexAccess(PhpType, PhpType),

    /// A literal scalar type with preserved kind and source text.
    Literal(Box<LiteralValue>),

    /// Fallback for anything we cannot parse or do not yet map.
    Raw(Box<str>),

    /// PHPStan's `__benevolent<T>` marker: the inner union, tagged as one
    /// whose failure branch is not worth enforcing.
    ///
    /// Deliberately invisible: [`PhpType::kind`] and the [`Deref`] impl
    /// both see straight through it to the inner node, so every existing
    /// `match ty.kind()` treats a benevolent `string|false` exactly as it
    /// treats a plain one.  Narrowing, subtyping, hover and completion are
    /// therefore unaffected, which is the point — the union is honest, and
    /// only the code that explicitly asks (via [`PhpType::is_benevolent`])
    /// gets to relax it.  [`PhpType::raw_kind`] is the way to see the
    /// marker itself.
    ///
    /// The cost of that invisibility is that a transform which rebuilds a
    /// type by matching on `kind()` drops the marker unless it matches on
    /// `raw_kind()` and carries it across.  The ones on the path from a
    /// stub return type to a diagnostic do (`resolve_names`, `substitute`,
    /// `simplified`, `shorten`, the `self`/`static` replacements, …); a
    /// transform that does not simply loses the leniency, which shows up
    /// as the `|false` diagnostic coming back, never as a wrong type.
    Benevolent(PhpType),

    /// `list{…}` / `non-empty-list{…}`: the inner [`ArrayShape`] with the
    /// extra promise that its keys are `0, 1, 2, …` in that order, which is
    /// what `array_is_list()` answers `true` for.
    ///
    /// Invisible in the same way [`Benevolent`](TypeKind::Benevolent) is:
    /// [`PhpType::kind`] and [`Deref`] see through to the shape, so every
    /// `match ty.kind()` keeps treating it as the `array{…}` it also is, and
    /// only [`PhpType::is_list_shape`] asks about the ordering promise.
    ///
    /// [`ArrayShape`]: TypeKind::ArrayShape
    ListShape(PhpType),

    /// `non-empty-array{…}` whose entries are all optional: the inner
    /// [`ArrayShape`], with the extra promise that at least one of its
    /// entries is there, which none of them makes on its own. A shape with a
    /// required entry is non-empty already and never carries it.
    ///
    /// Invisible in the same way [`ListShape`](TypeKind::ListShape) is:
    /// [`PhpType::kind`] and [`Deref`] see through to the shape, so every
    /// `match ty.kind()` keeps treating it as the `array{…}` it also is. Only
    /// the code that asks, through [`PhpType::is_non_empty_shape`], sees the
    /// promise: emptiness, subtyping, the joins and the display. A transform
    /// that rebuilds the shape through `kind()` drops the promise, which
    /// leaves the shape what it was before the type existed.
    ///
    /// [`ArrayShape`]: TypeKind::ArrayShape
    NonEmptyShape(PhpType),

    /// An `array{…}` whose next `[]` append lands past every key it lists:
    /// the inner [`ArrayShape`], and the integer key PHP hands that append.
    /// PHP keeps an array's next free index when `unset()` removes the entry
    /// that last raised it, so `$a = [1, 2, 3]; unset($a[2]); $a[] = 4;`
    /// writes key `3`.
    ///
    /// Invisible to [`PhpType::kind`], [`Deref`] and the display, which all
    /// see the shape, as PHPStan prints it. Only an append asks, through
    /// [`PhpType::next_free_index`]. A transform that rebuilds the shape
    /// through `kind()` drops the index, which leaves an append landing where
    /// the entries alone say, as it did before the type existed.
    ///
    /// [`ArrayShape`]: TypeKind::ArrayShape
    NextIndexShape(PhpType, i64),

    /// A function or method `@template T of Bound` parameter, seen from
    /// inside the declaration that introduces it: the value is still `T`,
    /// but all that is known about it is that it is a `Bound`.
    ///
    /// Invisible to [`PhpType::kind`] the same way
    /// [`Benevolent`](TypeKind::Benevolent) is: every `match ty.kind()`
    /// sees the bound, so class lookup, member access, subtyping and
    /// narrowing all treat the value as its bound, and the bound travels
    /// with the value into anything derived from it (`array<T>`'s element,
    /// a foreach variable) however late that is looked at.  Only the
    /// display (which spells the template's name) and template
    /// substitution (which replaces it by name, like a `Named`) look at
    /// the marker itself.  A transform that rebuilds the type through
    /// `kind()` drops the name and keeps the bound, which is what it was
    /// before the marker existed.
    TemplateParam(Atom, PhpType),

    /// An unsealed shape: `array{a: A, ...<K, V>}` or `list{A, ...<V>}`.
    /// The entries it lists are known to be there, and any number of
    /// others, keyed `K` and holding `V`, may sit beside them.
    ///
    /// Invisible to [`PhpType::kind`], which sees the generic array the
    /// shape widens to (`non-empty-array<'a'|K, A|V>`, spelled with the
    /// key types rather than the literals). Code that knows nothing about
    /// the tail therefore treats it as the `array<K, V>` it also is, which
    /// is what it was before the type existed and is never wrong. Only the
    /// code that asks, through [`PhpType::as_unsealed_shape`], gets to read
    /// the listed entries one by one: offset reads, key completion and the
    /// display.
    UnsealedShape(Box<UnsealedShape>),

    /// `__recursive<B>`: a type that contains itself, written as PHPStan
    /// writes it. Where the body `B` holds a
    /// [`Recursion`](TypeKind::Recursion), it holds the whole type again,
    /// so `__recursive<array{value: int, next: __recursion|null}>` is a
    /// linked list of any length. A loop that nests a value in itself
    /// (`$node = ['next' => $node]`) leaves one.
    ///
    /// Invisible to [`PhpType::kind`], which sees the body with each
    /// reference widened to the kind of value the body is (`array`, the
    /// class of a generic object), so code that knows nothing about
    /// recursion reads it as a sound, finite approximation and never walks
    /// into it without end. The code that reads what the type holds asks
    /// through [`PhpType::as_recursive`] and unfolds it one level
    /// ([`PhpType::unfold_recursive`]): offset reads, iteration, subtyping
    /// and the display.
    Recursive(Box<RecursiveType>),

    /// `__recursion`, or `__recursion<n>`: inside the body of a
    /// [`Recursive`](TypeKind::Recursive), the whole type it is in. `1`
    /// refers to the innermost one around it, `2` to the one around that,
    /// and so on.
    ///
    /// Only ever met inside a body, which only the code that handles the
    /// recursion walks.
    Recursion(u32),

    /// `Foo::class`: the name of the class `Foo` itself, which the
    /// `class-string<Foo>` it holds also admits the name of any subclass
    /// beside, and the string literal `'Foo'` that name spells.
    ///
    /// Invisible to [`PhpType::kind`], which sees the `class-string<Foo>`,
    /// so the value goes wherever a class-string does. Where a string
    /// literal is asked for, through [`PhpType::as_literal`], it is the
    /// literal, so comparisons, concatenation and string functions read
    /// the exact name; the display spells it the same way. A write through
    /// it asks via [`PhpType::as_class_name_literal`], since knowing the
    /// one name it holds is what lets the write name the entry it lands on.
    ClassNameLiteral(PhpType, PhpType),

    /// `Suit::Hearts`: the one case of the enum `Suit` it names, a subtype
    /// of the enum that no other case is.
    ///
    /// Invisible to [`PhpType::kind`], which sees the enum's `Named` type,
    /// so member lookup, class resolution and everything else that only
    /// asks about the class treats the case as the enum it belongs to. The
    /// display spells the case, and the code that tells cases apart asks
    /// through [`PhpType::as_enum_case`]: subtyping (no case is a subtype of
    /// another), dedup, the narrowing that subtracts cases, and the
    /// `->name`/`->value` reads that know the case's own literals.
    EnumCase(PhpType, Atom),

    /// A Doctrine query builder, with the parts of the DQL its calls have
    /// built so far.
    ///
    /// Invisible to [`PhpType::kind`] and the display, which both see the
    /// builder's class, so the value is the builder wherever only its
    /// class is asked about.  The Doctrine call resolution asks, via
    /// [`PhpType::as_dql_builder`], to replay the builder's next call and
    /// to type the query `getQuery()` gives.  Two builders that built
    /// different DQL are different values, the way two enum cases are, and
    /// the bare class (a builder whose DQL is not known) admits both.
    DqlBuilder(PhpType, Box<QueryBuilderState>),

    /// An object `new Foo()` built: an instance of `Foo` itself, which the
    /// `Foo` it reads as also admits any subclass instance beside.
    ///
    /// Invisible to [`PhpType::kind`] and the display, which both see the
    /// class (a `Named` or `Generic`), so the value is that class wherever
    /// only its class is asked about. Only the code that asks, through
    /// [`PhpType::is_exact_class`], reads the class as final: the name
    /// `get_debug_type()` reports, or whether a property hidden from the
    /// caller could be reached through a subclass.
    ExactClass(PhpType),

    /// The `never` a template is bound to by an array with no entries, as
    /// in `new Collection([])`.
    ///
    /// It is what the object holds so far, not a promise that nothing may
    /// be put in it, so a parameter typed by the template accepts whatever
    /// the template could be (see [`PhpType::substitute_accepting`]) where a
    /// written `Collection<never>` accepts nothing. The second field is that
    /// type: the bound of the class template it was bound to, or `mixed`
    /// when there is none. PHPStan calls it an implicit `never`.
    ///
    /// Invisible to [`PhpType::kind`] and the display, which both see the
    /// `never`.
    OpenNever(PhpType, PhpType),

    /// A `list<V>` or `non-empty-list<V>` (the first field) whose keys are
    /// known to be fewer than any non-negative int: the second field, a
    /// union of int literals. Renumbering a shape (`shuffle()`, `sort()`)
    /// leaves one, since the values keep no position but the count stays.
    ///
    /// Invisible to [`PhpType::kind`] and the display, which both see the
    /// list, as PHPStan prints it. Only the code that reads the keys back
    /// asks, through [`PhpType::list_key_type`]: `array_keys()`, a
    /// key-preserving slice, a `foreach` key.
    KeyedList(PhpType, PhpType),

    /// `mixed~T`: the first field, `mixed`, less the values of the second,
    /// which a failed check ruled out (`if ($x !== null) { … }` leaves
    /// `mixed~null` in the branch that passed).
    ///
    /// Invisible to [`PhpType::kind`], which sees the `mixed`, so the value
    /// goes wherever a `mixed` does and code that knows nothing about the
    /// subtraction treats it as the `mixed` it was before the type existed.
    /// The display spells the subtraction, subtyping asks about it through
    /// [`PhpType::subtracted_part`], and the joins give back what a sibling
    /// holds, so `mixed~null` joined with `null` is `mixed` again.
    Subtracted(PhpType, PhpType),

    /// PHPStan's `hasMethod(name)` accessory: an object known to have a
    /// method called `name`, as `method_exists($x, 'name')` proves.  Only
    /// ever met as a member of an intersection (`object&hasMethod(name)`),
    /// which is what makes it an object; on its own it names no class, so
    /// class lookup finds nothing for it.
    HasMethod(Atom),

    /// PHPStan's `hasProperty(name)` accessory, the property counterpart of
    /// [`HasMethod`](TypeKind::HasMethod) that `property_exists()` proves.
    HasProperty(Atom),
}

/// Payload of [`TypeKind::UnsealedShape`].
#[derive(Debug, Clone)]
pub struct UnsealedShape {
    /// The entries known to be there, as an `array{…}`, or a `list{…}`
    /// when the whole array is a list.
    pub shape: PhpType,
    /// The key type of the entries beyond the listed ones.
    pub key: PhpType,
    /// The value type of the entries beyond the listed ones.
    pub value: PhpType,
    /// What [`PhpType::kind`] answers for the whole shape, worked out from
    /// the other parts the first time it is asked for. An array built one
    /// key at a time makes a shape per write, and joining the values of
    /// every entry for each of them costs far more than the writes do.
    ///
    /// Worked out up front when the parts hold a type that contains itself.
    /// Comparing such types can lead back to this very shape, and answers
    /// by what is assumed at that point, so it can neither wait for a read
    /// nor be told from the parts alone.
    widened: std::sync::OnceLock<PhpType>,
    /// Whether the parts hold a type that contains itself.
    recursive: bool,
}

impl UnsealedShape {
    fn new(shape: PhpType, key: PhpType, value: PhpType) -> Self {
        let recursive = [&shape, &key, &value]
            .into_iter()
            .any(PhpType::contains_recursion);
        let unsealed = UnsealedShape {
            shape,
            key,
            value,
            widened: std::sync::OnceLock::new(),
            recursive,
        };
        if recursive {
            // Not through `get_or_init`, which cannot be entered again.
            let widened = constructors::widened_unsealed_shape(&unsealed);
            let _ = unsealed.widened.set(widened);
        }
        unsealed
    }

    pub(crate) fn widened(&self) -> &PhpType {
        self.widened
            .get_or_init(|| constructors::widened_unsealed_shape(self))
    }

    /// The parts that tell two shapes apart: `widened` only does where it
    /// does not follow from the others.
    fn identity(&self) -> (&PhpType, &PhpType, &PhpType, Option<&PhpType>) {
        let widened = if self.recursive {
            self.widened.get()
        } else {
            None
        };
        (&self.shape, &self.key, &self.value, widened)
    }
}

impl PartialEq for UnsealedShape {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
    }
}

impl Eq for UnsealedShape {}

impl std::hash::Hash for UnsealedShape {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.identity().hash(state);
    }
}

/// Payload of [`TypeKind::Recursive`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RecursiveType {
    /// What the type is, with a [`Recursion`](TypeKind::Recursion) where it
    /// holds itself again.
    pub body: PhpType,
    /// What [`PhpType::kind`] answers for the whole type.
    widened: PhpType,
}

/// Payload of [`TypeKind::Generic`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GenericType {
    /// The base name: a class reference (`Collection`) or a parameterisable
    /// keyword (`array`, `list`, `iterable`, `class-string`).
    pub name: Atom,
    /// The type arguments between `<` and `>`.
    pub args: Vec<PhpType>,
}

/// Payload of [`TypeKind::Callable`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CallableType {
    /// `callable` or `Closure`, as written (so possibly `\Closure`).
    pub kind: Atom,
    /// Parameter types.
    pub params: Vec<CallableParam>,
    /// Optional return type.
    pub return_type: Option<PhpType>,
    /// The callable's own template list (`Closure<T of Foo>(T): T`), bound
    /// afresh by each call.  Inside the parameters and return type each of
    /// them is a [`TemplateParam`](TypeKind::TemplateParam).
    pub templates: Vec<CallableTemplate>,
    /// What the closure has for `$this`, as far as rebinding it is
    /// concerned.  Not part of the written type: a docblock signature is
    /// always [`ClosureBinding::Unknown`].
    pub binding: ClosureBinding,
}

/// What a closure value has for `$this`, which decides whether
/// `bindTo()` can give it another object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ClosureBinding {
    /// Anything the origin of the value does not show.
    #[default]
    Unknown,
    /// A static closure, or the closure of a static method: it takes no
    /// object.
    Static,
    /// The closure of an instance method: it keeps an object.
    Method,
}

impl ClosureBinding {
    /// The binding of a value that is either `self` or `other`.
    pub fn join(self, other: ClosureBinding) -> ClosureBinding {
        if self == other {
            self
        } else {
            ClosureBinding::Unknown
        }
    }
}

/// One entry of a callable's own template list.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CallableTemplate {
    /// The template's name.
    pub name: Atom,
    /// The bound written after `of`, if any.
    pub bound: Option<PhpType>,
}

impl CallableType {
    /// Whether this signature describes a `Closure` (`Closure(int): string`,
    /// `\Closure(): void`, `pure-closure(): void`) rather than a plain
    /// `callable`.
    ///
    /// A closure signature is still an instance of the `Closure` class, so
    /// it has that class's members; a `callable` may be a string or an
    /// array and has none.
    pub fn is_closure(&self) -> bool {
        let kind = self.kind.strip_prefix('\\').unwrap_or(&self.kind);
        kind.eq_ignore_ascii_case("Closure")
    }
}

/// Payload of [`TypeKind::Conditional`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConditionalType {
    /// The subject (typically a variable like `$this`).
    pub param: Atom,
    /// Whether the condition is negated (`is not`).
    pub negated: bool,
    /// The condition type.
    pub condition: PhpType,
    /// The type when the condition is true.
    pub then_type: PhpType,
    /// The type when the condition is false.
    pub else_type: PhpType,
    /// How the conditional answers when its condition cannot be decided.
    pub undecided: UndecidedReading,
}

/// What a [`ConditionalType`] answers when the argument it keys on settles
/// neither branch.
///
/// A conditional someone wrote in a docblock describes two outcomes the call
/// really can have, so an argument that settles neither leaves both on the
/// table: [`UndecidedReading::BothBranches`], the only reading parsed PHPDoc
/// produces. The other readings are for conditionals synthesised to patch a
/// stub, which can be modelling something narrower.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UndecidedReading {
    /// The union of both branches.
    BothBranches,
    /// The else branch alone. `pow()`'s `object` branch exists only for the
    /// operator-overloading extensions (GMP, BCMath), and an argument nobody
    /// gave a type is no reason to believe one of those is in play, so the
    /// ordinary answer stands instead of widening to a union with a branch
    /// the call almost certainly does not take.
    ElseBranch,
    /// The union of both branches, marked benevolent. `preg_replace()`
    /// handed a subject of unknown type may return either shape, but the
    /// caller gets back the shape it passed in, which the engine could not
    /// see either, so the union is not worth enforcing against the next
    /// call the result is handed to. PHPStan answers the same way.
    BenevolentBothBranches,
}

/// Whether an array shape's keys are known to come in the order its entries
/// list them.
///
/// A literal array and the values built from it by appending know the order
/// they were written in. A PHPDoc shape says which keys an array has, not in
/// which order, and neither does a join of shapes that list the same keys in
/// different orders. Functions that read the order (`array_key_first()`,
/// `array_values()`, `implode()`, …) take any order from such a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyOrder {
    /// The keys come in the order the entries list them.
    Listed,
    /// The keys may come in any order.
    Unknown,
}

/// A single field in an array or object shape.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShapeEntry {
    /// The key name or integer index. `None` for positional (unkeyed) entries.
    pub key: Option<String>,
    /// The value type of this field.
    pub value_type: PhpType,
    /// Whether this field is optional (`key?: type`).
    pub optional: bool,
}

/// An array shape read the way two shapes are compared: the entries it
/// lists, and the tail an unsealed one adds beside them.
///
/// [`PhpType::kind`] reads an unsealed shape as the generic array it widens
/// to, which has lost the entries it lists, so a comparison of shapes goes
/// through [`PhpType::shape_parts`] instead.
#[derive(Clone, Copy)]
pub(crate) struct ShapeParts<'a> {
    /// The entries the shape lists.
    pub entries: &'a [ShapeEntry],
    /// The key and value types of the entries beyond the listed ones when
    /// the shape is unsealed, `None` when it is sealed.
    pub tail: Option<(&'a PhpType, &'a PhpType)>,
    /// Whether the shape promises its keys run `0, 1, 2, …` in order, which
    /// is what `list{…}` adds to `array{…}`.
    pub is_list: bool,
    /// Whether the shape promises at least one entry although every entry
    /// it lists is optional, which is what `non-empty-array{…}` adds.
    pub non_empty: bool,
    /// Whether the shape's keys come in the order its entries list them
    /// (see [`KeyOrder`]).
    pub ordered: bool,
}

/// Shape entries paired with their keys, the positional ones numbered the
/// way PHP numbers them (one past the largest integer key so far).
pub(crate) fn entries_with_keys(
    entries: &[ShapeEntry],
) -> impl Iterator<Item = (Cow<'_, str>, &ShapeEntry)> {
    let mut next_index: i64 = 0;
    entries.iter().map(move |entry| {
        let key = match entry.key.as_deref() {
            Some(key) => {
                if let Some(n) = canonical_int_key(key) {
                    next_index = next_index.max(n.saturating_add(1));
                }
                Cow::Borrowed(key)
            }
            None => {
                let key = next_index.to_string();
                next_index = next_index.saturating_add(1);
                Cow::Owned(key)
            }
        };
        (key, entry)
    })
}

impl<'a> ShapeParts<'a> {
    /// The listed entries unpacking the shape into a call passes by
    /// position: the integer-keyed ones, whatever their keys.
    pub(crate) fn positional_entries(&self) -> impl Iterator<Item = &'a ShapeEntry> + use<'a> {
        self.entries.iter().filter(|entry| {
            entry
                .key
                .as_deref()
                .is_none_or(|key| canonical_int_key(key).is_some())
        })
    }

    /// The listed entry unpacking the shape into a call hands the parameter
    /// named `param_name`, `offset` places past where the shape lands: its
    /// `offset`-th positional entry, or else the one keyed by the
    /// parameter's name.
    pub(crate) fn unpacked_entry(&self, offset: usize, param_name: &str) -> Option<&'a ShapeEntry> {
        self.positional_entries().nth(offset).or_else(|| {
            self.entries
                .iter()
                .find(|entry| entry.key.as_deref() == Some(param_name))
        })
    }
}

/// A single parameter in a callable type specification.
///
/// Two parameters that differ only in [`name`](Self::name) are equal: the
/// name decides how a named argument binds, not which values the callable
/// accepts, so `Closure(string $a)` and `Closure(string)` are one type.
#[derive(Debug, Clone)]
pub struct CallableParam {
    /// The parameter's name with its `$`, where the signature spells one
    /// (`Closure(string $name)`), so a named argument can bind to it.
    pub name: Option<Atom>,
    /// The type of this parameter.
    pub type_hint: PhpType,
    /// Whether the parameter is optional (has `=`).
    pub optional: bool,
    /// Whether the parameter is variadic (`...`).
    pub variadic: bool,
    /// Whether the parameter takes its argument by reference (`&`), so a
    /// call can write the variable passed for it.
    pub by_ref: bool,
    /// What a call leaves in a by-reference argument, where the callable is
    /// known to wrap a function or method that says so. Not part of the
    /// signature as it is spelled.
    pub out_type: Option<PhpType>,
}

impl PartialEq for CallableParam {
    fn eq(&self, other: &Self) -> bool {
        self.type_hint == other.type_hint
            && self.optional == other.optional
            && self.variadic == other.variadic
            && self.by_ref == other.by_ref
            && self.out_type == other.out_type
    }
}

impl Eq for CallableParam {}

impl std::hash::Hash for CallableParam {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.type_hint.hash(state);
        self.optional.hash(state);
        self.variadic.hash(state);
        self.by_ref.hash(state);
        self.out_type.hash(state);
    }
}

#[cfg(test)]
mod tests;

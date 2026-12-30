//! The navigable symbol occurrences a [`SymbolMap`] records and their kinds.

use std::collections::HashMap;
use std::sync::Arc;

use crate::atom::Atom;
use crate::php_type::PhpType;

use super::*;

/// A single navigable symbol occurrence in a file.
///
/// Stored in a sorted vec keyed by `start` offset so that a binary
/// search can locate the symbol (or gap) at any byte position in O(log n).
#[derive(Debug, Clone)]
pub(crate) struct SymbolSpan {
    /// Byte offset of the first character of this symbol token.
    pub start: u32,
    /// Byte offset one past the last character of this symbol token.
    pub end: u32,
    /// What kind of navigable symbol this is.
    pub kind: SymbolKind,
}

// Every file holds one span per symbol it names, and many passes read all
// of them, so a kind that grows the span slows those passes down too.  A
// large payload goes behind a pointer.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<SymbolSpan>() == 40);

/// Which flavour of class-self-reference keyword a `SelfStaticParent`
/// span represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelfStaticParentKind {
    /// The `self` keyword.
    Self_,
    /// The `static` keyword (late static binding).
    Static,
    /// The `parent` keyword.
    Parent,
    /// The `$this` pseudo-variable.
    This,
}

pub(crate) fn self_static_parent_kind(name: &str) -> Option<SelfStaticParentKind> {
    match name {
        "self" => Some(SelfStaticParentKind::Self_),
        "static" => Some(SelfStaticParentKind::Static),
        "parent" => Some(SelfStaticParentKind::Parent),
        "$this" => Some(SelfStaticParentKind::This),
        _ => None,
    }
}

/// The syntactic context in which a `ClassReference` appears.
///
/// Used by the invalid-class-kind diagnostic to check whether the
/// referenced class's kind (class, interface, trait, enum) is valid
/// for the position it appears in.  The completion system uses the
/// parallel [`ClassNameContext`](crate::completion::context::class_completion::ClassNameContext)
/// enum for the same purpose at completion time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ClassRefContext {
    /// Context not determined or not relevant for diagnostics.
    #[default]
    Other,
    /// After `new` keyword — only concrete (non-abstract) classes and enums.
    New,
    /// After `extends` in a class declaration.
    ExtendsClass,
    /// After `extends` in an interface declaration.
    ExtendsInterface,
    /// After `implements` in a class or enum declaration.
    Implements,
    /// After `use` inside a class body — trait use statement.
    TraitUse,
    /// RHS of `instanceof` operator.
    Instanceof,
    /// In a `catch (X $e)` type hint.
    Catch,
    /// In a native type-hint position (parameter type, return type,
    /// property type).
    TypeHint,
    /// In a `use` import statement at file level.
    UseImport,
    /// As a PHP attribute (`#[Foo(...)]`).  Like `New`, this invokes the
    /// class constructor, but — unlike `New` — it is valid on any
    /// instantiable class and does not produce "cannot instantiate"
    /// diagnostics.
    Attribute,
    /// As the subject of PHPUnit coverage metadata: a `@covers` / `@uses` /
    /// `@coversDefaultClass` tag, or a `#[CoversClass]` / `#[UsesClass]` /
    /// `#[CoversTrait]` / `#[UsesTrait]` / `#[CoversMethod]` /
    /// `#[UsesMethod]` attribute argument.
    ///
    /// The reference names a code unit rather than using it, so it
    /// constrains nothing about the class' kind and does not autoload.  It
    /// is tagged so the "which tests cover this class" code lens can pick
    /// coverage references out of the reference index without re-parsing.
    CoversTarget,
    /// As the operand of a docblock type operator: `key-of<X>`,
    /// `value-of<X>`, or the base of `X[K]`.
    ///
    /// A bare name there is an *array-typed* thing rather than a class most
    /// of the time — a constant holding an array literal, a `@template`
    /// parameter, or a type alias — so the unknown-class diagnostic checks
    /// for those readings before reporting the name as a missing class. A
    /// backed enum (`value-of<Suit>`) is the one genuine class operand, so
    /// the reference is still recorded and still navigable.
    TypeOperatorOperand,
    /// As a bare name written as a docblock type (`@param Foo|BAR $x`),
    /// without type arguments.
    ///
    /// Usually a class, but a global constant may be written there too and
    /// stands for its value (`@param SORT_ASC|SORT_DESC $direction`).
    DocblockType,
    /// As a class name in Doctrine Query Language text, which DQL always
    /// writes fully qualified.  The name lives in a string, so it is never
    /// shortened to an import.
    #[cfg_attr(
        not(feature = "doctrine"),
        allow(dead_code, reason = "only Doctrine support records one")
    )]
    Dql,
    /// As the target of a `@see` or `{@see …}` docblock tag.
    ///
    /// `@see` legally carries URIs, prose, and naming suggestions in
    /// addition to FQSENs, so an unresolvable target is not an error.
    DocblockSee,
    /// As the name of a Doctrine-style docblock annotation (`@ORM\Entity`,
    /// `@Route("/users")`), at the start of a docblock line or nested in
    /// another annotation's arguments.
    ///
    /// The name resolves through the file's imports like any class name, but
    /// a docblock tag is not obliged to name a class (`@Given`, `@group`),
    /// so one that resolves to nothing is not an error.
    Annotation,
}

/// What reads the string a [`SymbolKind::FunctionCall`] callback span
/// names a function in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallbackOrigin {
    /// PHP itself, which calls the string as a callable: an argument where
    /// a function takes a callable, or an entry a framework calls.  Only a
    /// function name is callable this way.
    Callable,
    /// A function that never calls the string, so the function it names may
    /// not exist: `is_callable()` asks whether it does, and WordPress's
    /// `remove_action()` only compares it with the callbacks it holds, where
    /// unhooking a plugin's callback is how code supports a plugin that may
    /// not be installed.
    Compared,
    /// A Drupal form or render callback key, which also takes the name of
    /// an invokable class or a service.
    Drupal,
}

/// How a [`SymbolKind::MemberAccess`] span names its member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DocblockMemberRef {
    /// A real `->` / `?->` / `::` access written in PHP code.
    No,
    /// The target of a `@see` or `{@see …}` tag.
    ///
    /// `@see` legally carries URIs, prose, and naming suggestions in
    /// addition to FQSENs, so a target that resolves to nothing is not an
    /// error.
    ///
    /// A `()` after the name says the member is a method, and the span is
    /// marked as a method call for it.  A `$` says it is a property, and the
    /// span covers it.  With neither, the target may be a constant, a method
    /// or a property.
    See,
    /// The target of a `@see name()` that names no class, as the member of
    /// the documented class it is when that class has one, and a function
    /// otherwise (see `Backend::docblock_scope_member`).
    SeeOwnMember,
    /// PHPUnit metadata naming a member: coverage (a `@covers` / `@uses`
    /// tag, a `@covers ::name` under a `@coversDefaultClass`, or a
    /// `#[CoversMethod]` / `#[UsesMethod]` attribute) or a test dependency
    /// (`@depends`, `#[Depends]` and its variants).  A data provider is
    /// marked [`Self::PhpUnitDataProvider`] instead.
    ///
    /// Unlike `@see`, the target names a code unit that has to exist —
    /// PHPUnit errors out on metadata that names nothing — so it is still
    /// checked.  A `$` says what it does for [`Self::See`], and a name
    /// without one is marked as a method call, except in `@uses`, which is
    /// phpDocumentor's tag too and so reads as [`Self::See`] does.
    PhpUnit,
    /// The method a PHPUnit data provider names: `@dataProvider`,
    /// `#[DataProvider]`, or `#[DataProviderExternal]`.  Checked like
    /// [`Self::PhpUnit`], and additionally for the modifiers PHPUnit
    /// requires of a provider.
    ///
    /// `attribute` records the attribute form, which only PHPUnit 10 and
    /// later read, and so implies a version that requires the provider to
    /// be static.
    PhpUnitDataProvider { attribute: bool },
    /// Codeception metadata naming a method: a data provider, a test
    /// dependency, or a method a Cest runs around a test or prepares it
    /// with (`#[DataProvider]`, `#[Depends]`, `#[Before]`, `#[After]`,
    /// `#[Prepare]`, the `@before`, `@after` and `@prepare` annotations,
    /// and a `@depends` written `Class:test`).
    ///
    /// Checked like [`Self::PhpUnit`], since Codeception throws for a
    /// method that does not exist.  Codeception reaches the method by
    /// reflection whatever its visibility, and calls a provider whether or
    /// not it is static, so none of PHPUnit's provider rules apply.
    Codeception,
    /// A Symfony form field, naming the property path of the form's data
    /// class it reads and writes.
    ///
    /// The property accessor reaches a path through a getter, an isser, or
    /// a hasser as readily as through a property, so a field with no
    /// property of its name is not an error.
    #[cfg_attr(
        not(feature = "symfony"),
        allow(dead_code, reason = "only Symfony support records one")
    )]
    PropertyPath,
    /// The method a mock expectation names: PHPUnit's
    /// `$mock->method('name')`, Mockery's `$mock->shouldReceive('name')`
    /// and its siblings, and Laravel's `Facade::shouldReceive('name')`.
    ///
    /// The span's subject is the expectation's receiver, but the
    /// extractor cannot tell a mock from any other object with a method
    /// of the same name (`$gate->allows('update')`), so a consumer that
    /// resolves the subject keeps only what [`crate::mock_methods`]
    /// accepts as a mock, and drops the span otherwise.
    MockedMethod,
    /// A field name a Doctrine repository call keys its criteria or order
    /// by, `$users->findBy(['email' => $email])`, with the repository as
    /// the subject, or one a DQL variable names, `u.email`, with the entity
    /// or the repository the variable stands for as the subject.
    ///
    /// The name is the property of the entity that the field maps.  A
    /// consumer that resolves the subject swaps each repository for the
    /// entity it manages and keeps each entity (see
    /// [`crate::doctrine::managed_entity_classes`]), and drops the span
    /// when there is neither.
    EntityField,
    /// A method or property a Yii DI definition names by a key,
    /// `'setLogger()'` or `'$pageSize'`, with the class the definition
    /// builds as the subject (see [`crate::yii::definitions`]).
    ///
    /// The container calls the method or sets the property on the object
    /// it builds, and throws for one the class does not have, so it is
    /// checked.
    #[cfg_attr(
        not(feature = "yii"),
        allow(dead_code, reason = "only Yii support records one")
    )]
    YiiDefinition,
    /// The constructor a Yii DI definition passes arguments to by its
    /// `'__construct()'` key, with the class the definition builds as the
    /// subject.
    ///
    /// A class that declares no constructor, nor inherits one, still takes
    /// the key (PHP passes the arguments to nothing), so a target that
    /// resolves to nothing is not an error.
    #[cfg_attr(
        not(feature = "yii"),
        allow(dead_code, reason = "only Yii support records one")
    )]
    YiiConstructor,
    /// An attribute a Yii Active Record's `get()`, `set()`, or the rest of
    /// its attribute API names, `$post->get('title')`, with the call's
    /// receiver as the subject (see [`crate::yii::active_record`]).
    ///
    /// The attribute is the record's property of that name.  The extractor
    /// cannot tell a record from any other object with a `get()`, so a
    /// consumer that resolves the subject keeps only the records among it,
    /// and drops the span when there are none.  A record that declares no
    /// properties reads its attributes from its table's columns, so on one
    /// of those a name that names nothing is not reported.
    YiiAttribute,

    /// A property a Yii form field or hydration map names by a string,
    /// `Field::text($form, 'title')` or `map: ['title' => 'post_title']`,
    /// with the object it is given as the subject (see
    /// [`crate::yii::forms`]).
    ///
    /// The form model and the hydrator reach the property by reflection,
    /// whatever its visibility, and a field throws for one the model does
    /// not have, so it is checked.  With `form_model`, the call is one the
    /// extractor cannot tell from any other method of the same name, so a
    /// consumer that resolves the subject keeps only the form models among
    /// its classes (see [`crate::yii::forms::form_model_classes`]), and
    /// drops the span otherwise.
    YiiProperty { form_model: bool },

    /// The method a Drupal form callback's `'::method'` names, with `static`
    /// as the subject.
    ///
    /// Drupal calls it on the form being built, which is the class the
    /// string is written in only when that class is a form or a trait, so a
    /// consumer that resolves the subject keeps only those (see
    /// [`crate::drupal::forms::form_callback_classes`]), and drops the span
    /// otherwise.
    FormCallback,
}

impl DocblockMemberRef {
    /// Whether the member is *named* rather than accessed, which is what
    /// earns the relaxed member lookup: the subject is a class name rather
    /// than a runtime expression, and a property hook or an `@method` is a
    /// legitimate target.
    pub(crate) fn is_reference(self) -> bool {
        !matches!(self, Self::No)
    }

    /// Whether a target that resolves to nothing is acceptable rather than
    /// a diagnostic.
    pub(crate) fn tolerates_missing_target(self) -> bool {
        matches!(
            self,
            Self::See | Self::SeeOwnMember | Self::PropertyPath | Self::YiiConstructor
        )
    }
}

/// Text a [`SymbolMap`]'s offsets are known to index into.
///
/// A map records byte offsets into whatever content it was extracted
/// from.  Slicing them against a *different* revision of the same file
/// reads unrelated bytes, and runs off the end as soon as the other
/// revision is shorter — which panics, taking the whole worker thread
/// with it.  The two revisions are easy to mix up: the map for a Blade
/// template describes the virtual PHP it lowers to rather than the
/// template's own bytes, and a map cached per URI outlives the buffer it
/// was built from.
///
/// `MappedSource` is the proof that a map and a string belong together.
/// It can only be obtained from [`SymbolMap::source`], which checks the
/// pairing, so a consumer that holds one cannot be holding the wrong
/// text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MappedSource<'a>(pub(super) &'a str);

impl<'a> MappedSource<'a> {
    /// The source text itself, for the parts of a consumer that need a
    /// plain `&str`.
    pub(crate) fn text(self) -> &'a str {
        self.0
    }
}

/// The subject (LHS) text of a [`SymbolKind::MemberAccess`] span.
///
/// Most subjects are a verbatim slice of the source (a plain variable,
/// `$this`, a bare class name), so `Range` stores just the byte offsets
/// and re-slices the file content on demand instead of paying for an
/// allocation per span. `Owned` is the fallback for subjects synthesised
/// from the AST that diverge from the raw bytes at that span: `(new
/// Foo($x))->bar()` lowers to `"Foo"` (dropping `new` and the constructor
/// arguments), whitespace around `->`/`::` is normalised away, and
/// expressions the lowering can't represent collapse to `""`.
///
/// An `Owned` subject is a slice of a text other spans may share.  The
/// links of a method chain do: each link's subject is the chain written up
/// to that link, a prefix of the next one's, so they slice one rendering
/// instead of each holding a copy of everything before it.  Extraction
/// then gathers a file's synthesised subjects into one text
/// ([`SubjectText::pool`]).  The thin `Arc<Box<str>>` keeps the type at two
/// words, the size of every span in every file.
#[derive(Debug, Clone)]
pub(crate) enum SubjectText {
    /// Byte range `[start, end)` into the file content whose raw slice is
    /// exactly the synthesised subject text.
    Range { start: u32, end: u32 },
    /// The `len` bytes at `start` of a synthesised text, stored because the
    /// subject diverges from (or has no corresponding) raw source span.
    Owned {
        text: Arc<Box<str>>,
        start: u32,
        len: u32,
    },
}

impl SubjectText {
    /// Build from a synthesised `text` and the raw span `[start, end)` of
    /// the expression it was derived from. Reuses the raw bytes when they
    /// match `text` exactly, falling back to an owned allocation otherwise.
    pub(crate) fn new(text: String, start: u32, end: u32, content: &str) -> Self {
        match content.get(start as usize..end as usize) {
            Some(raw) if raw == text => Self::Range { start, end },
            _ => Self::owned(text),
        }
    }

    /// Build from an already-synthesised `text` with no known matching
    /// source span (e.g. a literal `"self"` fallback, or text resolved
    /// from elsewhere in a chain).
    pub(crate) fn owned(text: String) -> Self {
        let len = text.len() as u32;
        Self::prefix(Arc::new(text.into_boxed_str()), len)
    }

    /// The first `len` bytes of `text`.
    pub(crate) fn prefix(text: Arc<Box<str>>, len: u32) -> Self {
        Self::Owned {
            text,
            start: 0,
            len,
        }
    }

    /// The subject text, slicing the source the owning map was extracted
    /// from for the `Range` case.
    ///
    /// Taking a [`MappedSource`] rather than a bare `&str` is what keeps
    /// the offsets and the text in step: see the type's documentation.
    pub(crate) fn as_str<'a>(&'a self, source: MappedSource<'a>) -> &'a str {
        match self {
            Self::Range { start, end } => &source.text()[*start as usize..*end as usize],
            Self::Owned { .. } => self.synthesised().unwrap_or_default(),
        }
    }

    /// The subject text when it is stored rather than read from the source.
    pub(crate) fn synthesised(&self) -> Option<&str> {
        match self {
            Self::Range { .. } => None,
            Self::Owned { text, start, len } => {
                Some(&text[*start as usize..(*start + *len) as usize])
            }
        }
    }

    /// Gather the synthesised subjects of `spans` into one text, each
    /// distinct one stored once, so that a file holds one allocation for
    /// them all rather than one or two per subject.
    pub(crate) fn pool(spans: &mut [SymbolSpan]) {
        fn owned(span: &SymbolSpan) -> Option<(&Arc<Box<str>>, u32)> {
            match &span.kind {
                SymbolKind::MemberAccess {
                    subject_text: SubjectText::Owned { text, start, .. },
                    ..
                } => Some((text, *start)),
                _ => None,
            }
        }

        let mut pool = String::new();
        let mut placed: HashMap<&str, u32> = HashMap::new();
        let mut moves: Vec<(usize, u32)> = Vec::new();
        for (index, span) in spans.iter().enumerate() {
            let Some((text, start)) = owned(span) else {
                continue;
            };
            let at = *placed.entry(&***text).or_insert_with(|| {
                let at = pool.len() as u32;
                pool.push_str(text);
                at
            });
            moves.push((index, at + start));
        }
        if moves.is_empty() {
            return;
        }
        let pool = Arc::new(pool.into_boxed_str());
        for (index, at) in moves {
            if let SymbolKind::MemberAccess {
                subject_text: SubjectText::Owned { text, start, .. },
                ..
            } = &mut spans[index].kind
            {
                *text = Arc::clone(&pool);
                *start = at;
            }
        }
    }

    /// Memory-audit tooling: heap bytes held by this subject text.
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Self::Range { .. } => 0,
            // Split between the spans sharing the text.
            Self::Owned { text, .. } => text.len() / Arc::strong_count(text),
        }
    }
}

/// What a property access does with the property.
///
/// PHP decides by it which magic method answers for a property the scope
/// cannot reach, and whether a `readonly` or `private(set)` property may be
/// used there at all.
///
/// A property one expression uses in two ways (`foreach ($a as &$o->p)`)
/// keeps the greater of the two, so the indirect writes come last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PropertyUse {
    /// The value is read.
    Read,
    /// Read where a missing or unreachable property counts as `null`:
    /// `isset()`, `empty()`, and the left side of `??`.
    Isset,
    /// `??=`, which writes only when the property reads as `null`.
    WriteIfNull,
    /// A compound assignment, `++`, or `--`: read, then written.
    ReadWrite,
    /// A plain assignment, a destructuring element, or a `foreach` target.
    Write,
    /// A key of `clone($obj, ['prop' => …])`, written on the copy.
    CloneWith,
    /// `unset($obj->prop)`.
    Unset,
    /// The property's array is fetched for writing without one of its
    /// elements being written: `$obj->items[0]->name = …`, and a `foreach`
    /// over the property by reference.
    OffsetFetch,
    /// An offset of the property's own value is written or unset:
    /// `$obj->prop[…] = …`, `unset($obj->prop[…])`.
    Offset,
    /// `&$obj->prop`.
    Reference,
}

impl PropertyUse {
    /// Whether the property is, or may be, changed.
    pub(crate) fn is_write(self) -> bool {
        !matches!(self, Self::Read | Self::Isset)
    }

    /// Whether the write goes through the property's value rather than
    /// replacing it.  An object the property holds takes such a write
    /// itself and leaves the property alone.
    pub(crate) fn is_indirect(self) -> bool {
        matches!(self, Self::OffsetFetch | Self::Offset | Self::Reference)
    }

    /// The verb a message about a rejected write uses.
    pub(crate) fn write_verb(self) -> &'static str {
        match self {
            Self::Unset => "unset",
            _ if self.is_indirect() => "indirectly modify",
            _ => "modify",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum SymbolKind {
    /// Class/interface/trait/enum name in a type context:
    /// type hint, `new Foo`, `extends Foo`, `implements Foo`,
    /// `use` statement target, `catch (Foo $e)`, etc.
    ClassReference {
        name: Atom,
        /// `true` when the original PHP source used a leading `\`
        /// (fully-qualified name).  When set, the resolver should use the
        /// name as-is without prepending the file's namespace.
        is_fqn: bool,
        /// The syntactic context this reference appears in.  Used by
        /// the invalid-class-kind diagnostic to validate that the
        /// referenced class's kind matches the position.
        context: ClassRefContext,
    },
    /// Class/interface/trait/enum name at its *declaration* site
    /// (`class Foo`, `interface Bar`, etc.).  Go-to-definition returns
    /// the symbol's own location so editors can fall back to
    /// Find References.  Also useful for document highlights.
    ClassDeclaration { name: Atom },

    /// Member name on the RHS of `->`, `?->`, or `::`.
    /// `subject_text` is the source text of the LHS expression.
    MemberAccess {
        subject_text: SubjectText,
        member_name: Atom,
        is_static: bool,
        is_method_call: bool,
        /// Whether this span was extracted from a docblock tag or a
        /// coverage attribute (e.g. `@see Order::$channel_type`) rather
        /// than real PHP code, and if so which kind.  A named member gets
        /// a relaxed lookup because the subject is a class name rather
        /// than a runtime expression.
        docblock_ref: DocblockMemberRef,
        /// `true` when this span was synthesised from a two-element
        /// `[Class::class, 'method']` / `[$obj, 'method']` array literal
        /// rather than a real `->`/`::` access.  These spans are a
        /// best-effort navigation aid: without type-flow analysis we
        /// cannot tell a callable array from a plain data pair (e.g.
        /// `return [[Foo::class, 'name'], ...]`), so diagnostics skip
        /// them to avoid false "method not found" errors.  Navigation,
        /// hover, and semantic tokens still use them because they only
        /// surface information when the member actually resolves.
        is_array_callable: bool,
        /// `true` when this access used the nullsafe operator (`?->`)
        /// rather than plain `->`.  A nullsafe access short-circuits to
        /// `null` without touching the member when its subject is
        /// `null`, so diagnostics must not flag that one case the way
        /// they flag a plain `->` on a `null`-typed subject.
        is_nullsafe: bool,
        /// What the code does with the property this access names.  Always
        /// [`PropertyUse::Read`] for a method or a constant.
        usage: PropertyUse,
    },

    /// A `$variable` token (usage or definition site).
    Variable {
        /// Name without `$` prefix.
        name: Atom,
    },

    /// A local variable referenced by a bare name rather than by `$name`:
    /// a string literal argument inside `compact('var')`, or the name in a
    /// `"${var}"` string interpolation.
    ///
    /// The span covers just the name so rename and go-to-definition can
    /// treat it as a variable reference while still replacing only the bare
    /// name text.
    CompactVariable {
        /// Variable name without `$` prefix.
        name: Atom,
    },

    /// Standalone function call name (not a method call).
    ///
    /// When `is_definition` is `true`, the span covers the function name
    /// at its *declaration* site (`function foo() {}`).  When `false`, it
    /// covers a call site (`foo()`).  The distinction is needed by the
    /// unknown-function diagnostic (which must skip definitions) and by
    /// find-references / document-highlight (which may want to include
    /// both).
    FunctionCall {
        name: Atom,
        is_definition: bool,
        /// `true` when this span was extracted from an unqualified `@see`
        /// reference (`{@see covers()}`) rather than real PHP code.  Such a
        /// reference names a member of the class the docblock documents
        /// before it names a global function, which is how phpDocumentor
        /// and PHPStorm read it, and `@see` legally carries prose besides
        /// an FQSEN, so a name that resolves to nothing is not an error.
        ///
        /// PHPUnit coverage metadata shares the `@see` emitter but neither
        /// reading applies to it, so `retag_as_covers_target` clears this;
        /// see [`DocblockMemberRef`] for the member equivalent.
        is_docblock_reference: bool,
        /// Set when this span is a function name a string holds where a
        /// callable is expected, which PHP reads as a global name (the
        /// span's `name` carries a leading `\`) rather than a call.
        callback: Option<CallbackOrigin>,
    },

    /// `self`, `static`, `parent`, or `$this` in a navigable context.
    SelfStaticParent(SelfStaticParentKind),

    /// A constant name in a navigable context (`define()` name,
    /// class constant access, standalone constant reference).
    ///
    /// `is_definition` follows the same convention as `FunctionCall`: `true`
    /// at the declaration site (`const FOO = 1;`), `false` everywhere else,
    /// so find-references can exclude the declaration when asked to.
    ///
    /// `name` is normalised without a leading `\`, except for a constant a
    /// `defined()` or `constant()` string names: a string is always fully
    /// qualified, so that name carries the `\` that makes it global, and
    /// the span (which covers the name alone) is not one an import can
    /// shorten or satisfy.
    ConstantReference { name: Atom, is_definition: bool },

    /// A method, property, or constant name at its *declaration* site.
    ///
    /// Go-to-definition returns the symbol's own location so editors
    /// can fall back to Find References.  Also needed for
    /// find-references and rename so that the declaration site
    /// participates in the match.
    MemberDeclaration {
        /// The member name (e.g. `"save"`, `"name"`, `"MAX_SIZE"`).
        /// For properties this is the name WITHOUT the `$` prefix.
        name: Atom,
        /// Whether this is a static member (`static function`, `static $prop`,
        /// or class constant — constants are always accessed statically).
        is_static: bool,
        /// Whether this declares a method (a real one or an `@method` tag)
        /// rather than a property, constant, or enum case.  A method and a
        /// property can share a name, and references must not mix them up.
        is_method: bool,
    },

    /// A named-argument label: the `name` in `new SelectField(name: 1)` or
    /// in `$field->render(name: 1)`.
    ///
    /// A label is a *reference* to a parameter rather than an access: the
    /// parameter it names belongs to the call's callee, which is why the
    /// span records the call site it came from instead of a receiver of its
    /// own.  The span covers the label alone, without its `:`, because that
    /// is the text PHP reads as the parameter's name and so the text a
    /// rename has to replace.
    NamedArgument {
        /// The label as written, without the `$` the parameter's declaration
        /// carries.
        name: Atom,
        /// `args_start` of the [`CallSite`](super::CallSite) this argument
        /// belongs to, which holds the callee the parameter is looked up on.
        ///
        /// Recorded rather than the callee text itself: every call already
        /// pays for its site in the file's call-site arena, and a second
        /// copy of the expression per named argument would be a heap
        /// allocation per label for information the file already stores.
        call_args_start: u32,
    },
    /// A service argument or binding and the constructors or factories it can fill.
    #[cfg_attr(
        not(any(feature = "magento", feature = "symfony")),
        expect(dead_code, reason = "only Magento and Symfony support read one")
    )]
    ServiceArgument {
        name: Atom,
        native_type: Option<Atom>,
        targets: crate::service_arguments::Targets,
    },

    /// A namespace name at its declaration site (`namespace App\Models;`).
    /// Used by the rename handler to support namespace renaming.
    NamespaceDeclaration {
        /// The full namespace name (e.g. `"App\\Models"`).
        name: Atom,
    },

    /// A PHP keyword token (e.g. `as`, `foreach`, `if`, `new`, `use`).
    /// Emitted so that semantic tokens can highlight keywords in Blade
    /// files where Tree-sitter's PHP grammar is not available.
    Keyword,

    /// A cast-type name inside a cast expression (e.g. `string` in
    /// `(string)$x`).  Tree-sitter marks these as `type.builtin`.
    CastType,

    /// A comment token (single-line `//`, one line of a multi-line `/* */`
    /// or docblock `/** */`, or hash `#`).  Emitted from AST trivia so that
    /// Blade files get comment highlighting.  Multi-line block comments are
    /// split into one span per source line at extraction time.
    Comment,

    /// A framework string-key literal (config key, route name, view name, etc.)
    /// inside a framework helper call such as `config()`, `route()`, `view()`,
    /// `Config::get()`, or `Config::set()`.
    ///
    /// The span covers the string content *inside* the quotes so that
    /// go-to-definition and find-references can work without re-parsing
    /// the file at request time.
    StringKey {
        /// The category of the key (e.g. `Config`, `Route`, `View`).
        kind: StringKeyKind,
        /// The key value, e.g. `"app.name"` or `"users.index"`.
        key: String,
        /// Whether the call *defines* the key rather than reading it, as
        /// `Config::set('services.acme.token', …)` does.  A write is a
        /// declaration site: it may name a key that exists nowhere else.
        is_write: bool,
        /// Whether the call tolerates the key naming nothing, as one
        /// candidate of an `@includeFirst(['custom.header', 'partials.header'])`
        /// does: the directive renders whichever exists, so a candidate that
        /// does not is the point rather than a mistake.
        is_optional: bool,
    },

    /// The string-literal name argument inside a Laravel `::macro('name', ...)`
    /// registration.
    ///
    /// The span covers the string content inside the quotes so find-references
    /// and rename can link the registration site with macro call sites.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    LaravelMacroString {
        /// Macro method name, e.g. `"sumPrices"`.
        name: String,
    },

    /// The string-literal parameter name inside a console command's own
    /// `$this->argument('user')` / `$this->option('queue')` call.
    ///
    /// The span covers the string content inside the quotes.  Hover and
    /// diagnostics resolve it against the enclosing command class's parsed
    /// `$signature` (looked up on demand via the span offset).
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    CommandOwnParam {
        /// The parameter name, e.g. `"user"` or `"queue"`.
        name: String,
        /// `true` for `option()`, `false` for `argument()`.
        is_option: bool,
        /// `true` for `hasArgument()` / `hasOption()`, which ask whether the
        /// command declares the name rather than read it.
        probe: bool,
    },
}

impl SymbolKind {
    /// Memory-audit tooling: heap bytes held by this span's strings.
    ///
    /// `Atom` fields are globally interned (stored once in the intern
    /// table, not per-span), so they contribute nothing here.
    #[cfg(feature = "mem-audit")]
    pub(crate) fn audit_heap(&self) -> usize {
        match self {
            Self::ClassReference { .. }
            | Self::ClassDeclaration { .. }
            | Self::Variable { .. }
            | Self::CompactVariable { .. }
            | Self::FunctionCall { .. }
            | Self::ConstantReference { .. }
            | Self::MemberDeclaration { .. }
            | Self::NamedArgument { .. }
            | Self::NamespaceDeclaration { .. } => 0,
            Self::LaravelMacroString { name, .. } | Self::CommandOwnParam { name, .. } => {
                name.capacity()
            }
            Self::ServiceArgument { targets, .. } => {
                (std::mem::size_of::<Vec<crate::service_arguments::Target>>()
                    + std::mem::size_of_val(targets.as_slice()))
                    / Arc::strong_count(targets)
            }
            Self::MemberAccess { subject_text, .. } => subject_text.heap_bytes(),
            Self::StringKey { key, .. } => key.capacity(),
            Self::SelfStaticParent(_) | Self::Keyword | Self::CastType | Self::Comment => 0,
        }
    }
}

// ─── Template parameter definition site structures ──────────────────────────

/// A `@template` parameter definition site discovered during docblock extraction.
///
/// Stored in `SymbolMap::template_defs`, sorted by `name_offset`.
/// When a `ClassReference` cannot be resolved to an actual class, the
/// resolver checks whether it matches a template parameter in scope and
/// jumps to the `@template` tag that declares it.
#[derive(Debug, Clone)]
pub(crate) struct TemplateParamDef {
    /// Byte offset of the template parameter *name* token (e.g. the `T`
    /// in `@template T of Foo`).
    pub name_offset: u32,
    /// Template parameter name (e.g. `"TKey"`, `"TModel"`).
    pub name: String,
    /// Upper bound from the `of` clause (e.g. `PhpType::named("array-key")`
    /// for `@template TKey of array-key`), or `None` when unbounded.
    pub bound: Option<PhpType>,
    /// Variance annotation from the `@template` tag.
    pub variance: crate::types::TemplateVariance,
    /// Start of the scope where this template parameter is visible: the
    /// docblock's own start offset, whether the template is declared at
    /// class level or method/function level.
    pub scope_start: u32,
    /// End of the scope where this template parameter is visible.
    /// For class-level templates this is the class closing-brace offset;
    /// for method-level templates it is the method closing-brace offset;
    /// for function-level templates it is the function closing-brace offset.
    /// For an abstract or interface method (no body), this is the end of
    /// the method's own signature span instead.
    pub scope_end: u32,
}

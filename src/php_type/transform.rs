//! Type transformations: name resolution, self-substitution, generics.

use super::*;

/// Precedes each fact [`PhpType::cache_key_text`] adds to a type's display,
/// which never contains it.
const HIDDEN_KEY_MARKER: char = '\0';

/// Introduces the bound of a [`TemplateParam`](TypeKind::TemplateParam) among
/// those facts.
const TEMPLATE_BOUND_KEY: &str = "template:";

/// What `static` / `$this` in a return type bind to once the call they were
/// read for is known.
#[derive(Debug, Clone, Copy)]
enum LsbBinding<'a> {
    /// Bind them over whatever class the replacement type names.
    Inherit,
    /// Bind them over `class`, the class the forwarding call is made from.
    Over(&'a str),
    /// Bind them to `ty`, the receiver's whole statically known type, when
    /// that is richer than a single class name.
    ///
    /// A receiver typed `IfaceA&IfaceB` has a runtime class that satisfies
    /// both, so a method `IfaceA` declares `@return static` returns
    /// something that is still an `IfaceB` as well.  Binding over just the
    /// declaring interface would drop that half.  `self` is unaffected: it
    /// names the class the annotation was read from whatever the receiver
    /// is.
    OverType(&'a PhpType),
    /// Collapse them: the called class is statically fixed, so late static
    /// binding has nothing left to resolve.
    Fixed,
    /// Collapse them to the receiver's declared class, which the runtime
    /// object is an instance of, as for [`Fixed`](Self::Fixed).  That is
    /// sound for the object `static` names, but not for a `static::NAME`
    /// constant: the object may be a subclass that redeclares it, so the
    /// constant stays bound over the class instead.
    Declared,
    /// Collapse them to `ty`: the call forwards late static binding from a
    /// class nothing can extend, so `static` can only ever be that class.
    Exact(&'a PhpType),
}

impl<'a> LsbBinding<'a> {
    /// The class to bind a `static` / `$this` keyword over, or `None` when the
    /// keyword should collapse to the replacement instead.
    ///
    /// A replacement that is not a plain name (a generic receiver such as
    /// `Builder<Article>`) carries no bound of its own, so `Inherit` collapses
    /// there too and the whole replacement stands in.
    fn bound_over(self, replacement: &PhpType) -> Option<Atom> {
        match self {
            LsbBinding::Inherit => match replacement.kind() {
                TypeKind::Named(name) => Some(*name),
                _ => None,
            },
            LsbBinding::Over(class) => Some(atom(class)),
            LsbBinding::OverType(ty) => match ty.kind() {
                TypeKind::Named(name) => Some(*name),
                _ => None,
            },
            LsbBinding::Fixed | LsbBinding::Declared | LsbBinding::Exact(_) => None,
        }
    }

    /// The whole type `static` / `$this` should become, for a binding that
    /// carries more than a class name to bind over.
    fn whole_type(self) -> Option<&'a PhpType> {
        match self {
            LsbBinding::OverType(ty) if !matches!(ty.kind(), TypeKind::Named(_)) => Some(ty),
            LsbBinding::Exact(ty) => Some(ty),
            _ => None,
        }
    }
}

impl PhpType {
    /// Rebuild this type with `map` applied to each of its immediate
    /// child types, leaving the node's own shape and its non-type data
    /// (shape keys, optionality, parameter flags, a conditional's
    /// parameter and polarity) as they were.
    ///
    /// A leaf has no children and comes back unchanged: a name, a
    /// literal, a raw string, an int range. The nodes that carry a name
    /// beside their children (`Named`, `StaticType`, `ThisType`,
    /// `Generic`, `Callable`) keep it; a walk that rewrites names handles
    /// those arms itself and falls through to here for the rest.
    ///
    /// This is the shared skeleton of every structural rebuild in this
    /// module, so a new `TypeKind` variant only has to be taught to one
    /// walk rather than to seven.
    pub(crate) fn map_children(&self, map: &dyn Fn(&PhpType) -> PhpType) -> PhpType {
        let map_entries = |entries: &[ShapeEntry]| -> Vec<ShapeEntry> {
            entries
                .iter()
                .map(|e| ShapeEntry {
                    key: e.key.clone(),
                    value_type: map(&e.value_type),
                    optional: e.optional,
                })
                .collect()
        };

        match self.raw_kind() {
            TypeKind::Benevolent(inner) => PhpType::benevolent(map(inner)),
            // Resolving the name leaves it the name of one class, and
            // anything else a map makes of it is no longer one.
            TypeKind::ClassNameLiteral(inner, _) => {
                let mapped = map(inner);
                match mapped.kind() {
                    TypeKind::ClassString(Some(class)) => match class.kind() {
                        TypeKind::Named(name) => PhpType::class_name_literal(*name),
                        _ => mapped,
                    },
                    _ => mapped,
                }
            }
            // Resolving the enum's name leaves it the same case; anything
            // else a map makes of the enum is no longer one of its cases.
            TypeKind::EnumCase(enum_type, case) => {
                let mapped = map(enum_type);
                match mapped.raw_kind() {
                    TypeKind::Named(name) => PhpType::enum_case(*name, *case),
                    _ => mapped,
                }
            }
            // Resolving the class's name leaves it the same builder;
            // anything else a map makes of it has lost what it built.
            TypeKind::DqlBuilder(class, state) => {
                let mapped = map(class);
                match mapped.raw_kind() {
                    TypeKind::Named(_) => PhpType::dql_builder(mapped, (**state).clone()),
                    _ => mapped,
                }
            }
            // Resolving the class's name or its type arguments leaves it an
            // instance of that class; anything else is no longer one.
            TypeKind::ExactClass(class) => PhpType::exact_class(map(class)),
            // A leaf: the `never` it holds has nothing in it to map.
            TypeKind::OpenNever(..) => self.clone(),
            TypeKind::Subtracted(base, removed) => PhpType::subtracted(map(base), &map(removed)),
            TypeKind::ListShape(inner) => PhpType::as_list_shape(map(inner)),
            TypeKind::NonEmptyShape(inner) => PhpType::non_empty_shape(map(inner)),
            TypeKind::NextIndexShape(inner, index) => PhpType::with_next_index(map(inner), *index),
            TypeKind::KeyedList(list, key) => PhpType::with_list_key(map(list), map(key)),
            TypeKind::TemplateParam(name, bound) => PhpType::template_param(*name, map(bound)),
            TypeKind::UnsealedShape(unsealed) => PhpType::unsealed_shape(
                map(&unsealed.shape),
                map(&unsealed.key),
                map(&unsealed.value),
            ),
            TypeKind::Nullable(inner) => PhpType::nullable(map(inner)),
            TypeKind::Union(types) => PhpType::union(types.iter().map(&map).collect()),
            TypeKind::Intersection(types) => {
                PhpType::intersection(types.iter().map(&map).collect())
            }
            TypeKind::Generic(g) => {
                PhpType::generic_atom(g.name, g.args.iter().map(&map).collect())
            }
            TypeKind::Array(inner) => PhpType::array_of(map(inner)),
            TypeKind::ArrayShape(entries, order) => {
                PhpType::array_shape_ordered(map_entries(entries), *order)
            }
            TypeKind::ObjectShape(entries) => PhpType::object_shape(map_entries(entries)),
            TypeKind::Callable(c) => PhpType::callable_type(CallableType {
                kind: c.kind,
                params: c
                    .params
                    .iter()
                    .map(|p| CallableParam {
                        name: p.name,
                        type_hint: map(&p.type_hint),
                        optional: p.optional,
                        variadic: p.variadic,
                        by_ref: p.by_ref,
                        out_type: p.out_type.as_ref().map(map),
                    })
                    .collect(),
                return_type: c.return_type.as_ref().map(map),
                templates: c
                    .templates
                    .iter()
                    .map(|t| CallableTemplate {
                        name: t.name,
                        bound: t.bound.as_ref().map(map),
                    })
                    .collect(),
                binding: c.binding,
            }),
            TypeKind::Conditional(c) => PhpType::conditional_type(ConditionalType {
                param: c.param,
                negated: c.negated,
                condition: map(&c.condition),
                then_type: map(&c.then_type),
                else_type: map(&c.else_type),
                undecided: c.undecided,
            }),
            TypeKind::ClassString(inner) => PhpType::class_string(inner.as_ref().map(map)),
            TypeKind::InterfaceString(inner) => PhpType::interface_string(inner.as_ref().map(map)),
            TypeKind::KeyOf(inner) => PhpType::key_of(map(inner)),
            TypeKind::ValueOf(inner) => PhpType::value_of(map(inner)),
            TypeKind::IndexAccess(target, index) => PhpType::index_access(map(target), map(index)),
            // The bound's type arguments are children; its class name is
            // not, as for `Generic`.
            TypeKind::StaticType(_, Some(class)) => PhpType::static_of(&map_late_bound(class, map)),
            TypeKind::ThisType(_, Some(class)) => PhpType::this_of(&map_late_bound(class, map)),
            // The body is the child: the widened type is rebuilt from it.
            TypeKind::Recursive(recursive) => PhpType::recursive(map(&recursive.body)),
            TypeKind::Named(_)
            | TypeKind::StaticType(_, None)
            | TypeKind::ThisType(_, None)
            | TypeKind::IntRange(..)
            | TypeKind::Literal(_)
            | TypeKind::HasMethod(_)
            | TypeKind::HasProperty(_)
            | TypeKind::Recursion(_)
            | TypeKind::Raw(_) => self.clone(),
        }
    }

    /// Whether an [`OpenNever`](TypeKind::OpenNever) appears anywhere in this
    /// type.
    pub(crate) fn contains_open_never(&self) -> bool {
        self.is_open_never() || self.any_child(&mut |child| child.contains_open_never())
    }

    /// This type with every [`OpenNever`](TypeKind::OpenNever) in it read as
    /// the bound of its template, `mixed` when that has none: what a place of
    /// this type accepts, as opposed to what it holds.
    ///
    /// What a callable in it is handed stays `never`, since the callable has
    /// to accept that value rather than supply it.
    pub(crate) fn accepting_open_never(&self) -> PhpType {
        if let TypeKind::OpenNever(_, bound) = self.raw_kind() {
            return bound.clone();
        }
        if !self.contains_open_never() {
            return self.clone();
        }
        if let TypeKind::Callable(callable) = self.raw_kind() {
            let mut accepting = (**callable).clone();
            accepting.return_type = callable
                .return_type
                .as_ref()
                .map(PhpType::accepting_open_never);
            return PhpType::callable_type(accepting);
        }
        self.map_children(&|child| child.accepting_open_never())
    }

    /// [`substitute`](Self::substitute) into the type of a parameter, where
    /// `accepting` holds the same bindings as `subs` with each
    /// [`OpenNever`](TypeKind::OpenNever) read as its bound.
    ///
    /// The two are applied in one walk because a union drops a `never`
    /// substituted into it: `T|null` would be left a plain `null` that no
    /// later step could widen. What a callable is handed comes from `subs`,
    /// as in [`accepting_open_never`](Self::accepting_open_never).
    pub(crate) fn substitute_accepting(
        &self,
        subs: &std::collections::HashMap<String, PhpType>,
        accepting: &std::collections::HashMap<String, PhpType>,
    ) -> PhpType {
        if let TypeKind::Callable(callable) = self.raw_kind() {
            let mut substituted = self.substitute(subs);
            if let Some(ret) = &callable.return_type
                && let TypeKind::Callable(bound) = substituted.raw_kind()
            {
                let mut bound = (**bound).clone();
                bound.return_type = Some(ret.substitute_accepting(subs, accepting));
                substituted = PhpType::callable_type(bound);
            }
            return substituted;
        }
        if self.contains_callable_type() {
            self.map_children(&|child| child.substitute_accepting(subs, accepting))
        } else {
            self.substitute(accepting)
        }
    }

    /// Whether a callable with a signature appears anywhere in this type.
    fn contains_callable_type(&self) -> bool {
        matches!(self.raw_kind(), TypeKind::Callable(_))
            || self.any_child(&mut |child| child.contains_callable_type())
    }

    /// The text a cache may key this type by: its display, plus everything
    /// the display leaves out that tells the type from one it does not
    /// equal.
    ///
    /// A `TModel` known to be a `User` prints as the bare `TModel` that names
    /// no class, and an [`OpenNever`](TypeKind::OpenNever) as the `never` it
    /// reads as, yet a class specialised with one is not the class
    /// specialised with the other.
    pub(crate) fn cache_key_text(&self) -> String {
        let mut text = self.to_string();
        self.push_hidden_key(&mut text);
        text
    }

    /// Append to `text`, this type's display, what
    /// [`cache_key_text`](Self::cache_key_text) adds to it.
    pub(crate) fn push_hidden_key(&self, text: &mut String) {
        self.push_hidden_key_from(text, &mut 0);
    }

    /// `position` counts the types visited, so that the same fact about two
    /// different parts of a type reads differently.
    fn push_hidden_key_from(&self, text: &mut String, position: &mut u32) {
        use std::fmt::Write;

        *position += 1;
        let mut push = |fact: fmt::Arguments<'_>| {
            let _ = write!(text, "{HIDDEN_KEY_MARKER}{position}:{fact}");
        };
        match self.raw_kind() {
            TypeKind::TemplateParam(_, bound) => {
                push(format_args!("{TEMPLATE_BOUND_KEY}{bound}"));
                return bound.push_hidden_key_from(text, position);
            }
            TypeKind::OpenNever(_, bound) => {
                push(format_args!("open-never:{bound}"));
                return bound.push_hidden_key_from(text, position);
            }
            TypeKind::KeyedList(_, keys) => push(format_args!("keys:{keys}")),
            TypeKind::NextIndexShape(_, index) => push(format_args!("next:{index}")),
            TypeKind::DqlBuilder(_, state) => push(format_args!("dql:{state:?}")),
            TypeKind::Benevolent(_) => push(format_args!("benevolent")),
            TypeKind::ExactClass(_) => push(format_args!("exact")),
            TypeKind::ClassNameLiteral(..) => push(format_args!("class-name")),
            TypeKind::EnumCase(..) => push(format_args!("case")),
            TypeKind::ArrayShape(_, KeyOrder::Unknown) => push(format_args!("unordered")),
            TypeKind::Callable(c) if c.binding != ClosureBinding::Unknown => {
                push(format_args!("binding:{:?}", c.binding));
            }
            TypeKind::Conditional(c) if c.undecided != UndecidedReading::BothBranches => {
                push(format_args!("undecided:{:?}", c.undecided));
            }
            _ => {}
        }
        self.any_child(&mut |child| {
            child.push_hidden_key_from(text, position);
            false
        });
    }

    /// The types whose classes a [`cache_key_text`](Self::cache_key_text)
    /// names: the type itself, and the bound of each template in it.
    pub(crate) fn types_in_cache_key(key: &str) -> impl Iterator<Item = &str> {
        let mut parts = key.split(HIDDEN_KEY_MARKER);
        let displayed = parts.next();
        displayed.into_iter().chain(parts.filter_map(|part| {
            let (_, fact) = part.split_once(':')?;
            fact.strip_prefix(TEMPLATE_BOUND_KEY)
        }))
    }

    /// The class or keyword names this type is made of, with no type
    /// arguments: the part of a native hint PHP enforces. A native `self`
    /// is bound to its class with that class's templates as arguments,
    /// which only a docblock can promise.
    pub(crate) fn without_type_args(&self) -> Cow<'_, PhpType> {
        fn has_args(ty: &PhpType) -> bool {
            match ty.kind() {
                TypeKind::Generic(_) => true,
                TypeKind::Nullable(_) | TypeKind::Union(_) | TypeKind::Intersection(_) => {
                    ty.any_child(&mut |child| has_args(child))
                }
                _ => false,
            }
        }
        if !has_args(self) {
            return Cow::Borrowed(self);
        }
        Cow::Owned(match self.kind() {
            TypeKind::Generic(generic) => PhpType::named(generic.name),
            _ => self.map_children(&|child| child.without_type_args().into_owned()),
        })
    }

    /// Whether `test` holds for one of this type's immediate child types,
    /// the ones [`map_children`](Self::map_children) maps.
    pub(crate) fn any_child(&self, test: &mut dyn FnMut(&PhpType) -> bool) -> bool {
        let entries = |entries: &[ShapeEntry], test: &mut dyn FnMut(&PhpType) -> bool| {
            entries.iter().any(|entry| test(&entry.value_type))
        };
        match self.raw_kind() {
            TypeKind::Benevolent(inner)
            | TypeKind::ClassNameLiteral(inner, _)
            | TypeKind::EnumCase(inner, _)
            | TypeKind::DqlBuilder(inner, _)
            | TypeKind::ExactClass(inner)
            | TypeKind::OpenNever(inner, _)
            | TypeKind::ListShape(inner)
            | TypeKind::NonEmptyShape(inner)
            | TypeKind::NextIndexShape(inner, _)
            | TypeKind::TemplateParam(_, inner)
            | TypeKind::Nullable(inner)
            | TypeKind::Array(inner)
            | TypeKind::KeyOf(inner)
            | TypeKind::ValueOf(inner) => test(inner),
            TypeKind::Subtracted(first, second)
            | TypeKind::KeyedList(first, second)
            | TypeKind::IndexAccess(first, second) => test(first) || test(second),
            TypeKind::UnsealedShape(unsealed) => {
                test(&unsealed.shape) || test(&unsealed.key) || test(&unsealed.value)
            }
            TypeKind::Union(types) | TypeKind::Intersection(types) => types.iter().any(test),
            TypeKind::Generic(g) => g.args.iter().any(test),
            TypeKind::ArrayShape(list, _) | TypeKind::ObjectShape(list) => entries(list, test),
            TypeKind::Callable(c) => {
                c.params.iter().any(|p| test(&p.type_hint))
                    || c.return_type.as_ref().is_some_and(&mut *test)
                    || c.templates
                        .iter()
                        .any(|t| t.bound.as_ref().is_some_and(&mut *test))
            }
            TypeKind::Conditional(c) => {
                test(&c.condition) || test(&c.then_type) || test(&c.else_type)
            }
            TypeKind::ClassString(inner) | TypeKind::InterfaceString(inner) => {
                inner.as_ref().is_some_and(test)
            }
            TypeKind::StaticType(_, Some(class)) | TypeKind::ThisType(_, Some(class)) => {
                test(class)
            }
            TypeKind::Recursive(recursive) => test(&recursive.body),
            TypeKind::Named(_)
            | TypeKind::StaticType(_, None)
            | TypeKind::ThisType(_, None)
            | TypeKind::IntRange(..)
            | TypeKind::Literal(_)
            | TypeKind::HasMethod(_)
            | TypeKind::HasProperty(_)
            | TypeKind::Recursion(_)
            | TypeKind::Raw(_) => false,
        }
    }

    /// This type with what each closure in it has for `$this` forgotten,
    /// for text written where a type is declared or parsed again.
    ///
    /// A static closure displays as `static-Closure(…)`, the way PHPStan
    /// shows it, but PHPDoc has no such type, so a docblock a code action
    /// writes must not carry it.
    pub fn without_closure_binding(&self) -> PhpType {
        if !self.has_closure_binding() {
            return self.clone();
        }
        let mapped = self.map_children(&PhpType::without_closure_binding);
        match mapped.raw_kind() {
            TypeKind::Callable(c) if c.binding != ClosureBinding::Unknown => {
                PhpType::callable_type(CallableType {
                    binding: ClosureBinding::Unknown,
                    ..(**c).clone()
                })
            }
            _ => mapped,
        }
    }

    /// Whether a closure anywhere in this type knows what it has for
    /// `$this`.
    fn has_closure_binding(&self) -> bool {
        match self.raw_kind() {
            TypeKind::Callable(c) => {
                c.binding != ClosureBinding::Unknown
                    || c.params.iter().any(|p| p.type_hint.has_closure_binding())
                    || c.return_type
                        .as_ref()
                        .is_some_and(PhpType::has_closure_binding)
            }
            TypeKind::Benevolent(inner)
            | TypeKind::Nullable(inner)
            | TypeKind::Array(inner)
            | TypeKind::Subtracted(inner, _)
            | TypeKind::ListShape(inner)
            | TypeKind::NonEmptyShape(inner)
            | TypeKind::NextIndexShape(inner, _) => inner.has_closure_binding(),
            TypeKind::KeyedList(list, _) => list.has_closure_binding(),
            TypeKind::UnsealedShape(unsealed) => {
                unsealed.shape.has_closure_binding() || unsealed.value.has_closure_binding()
            }
            TypeKind::Union(members) | TypeKind::Intersection(members) => {
                members.iter().any(PhpType::has_closure_binding)
            }
            TypeKind::Generic(g) => g.args.iter().any(PhpType::has_closure_binding),
            TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => entries
                .iter()
                .any(|entry| entry.value_type.has_closure_binding()),
            _ => false,
        }
    }

    /// The late-bound form of the same kind as this `static(…)` / `$this(…)`
    /// over `class`.
    fn rebind_late_bound(&self, class: &PhpType) -> PhpType {
        match self.raw_kind() {
            TypeKind::ThisType(..) => PhpType::this_of(class),
            _ => PhpType::static_of(class),
        }
    }

    /// Rename the `$parameter` subjects of every conditional in this type
    /// through `rename`, which answers `None` for a name it keeps.
    ///
    /// An override inherits its ancestor's docblock but may call the
    /// parameters something else, and a conditional names its subject by
    /// the ancestor's spelling.
    pub fn rename_conditional_params(&self, rename: &dyn Fn(&str) -> Option<Atom>) -> PhpType {
        if !self.contains_conditional() {
            return self.clone();
        }
        let renamed = self.map_children(&|child| child.rename_conditional_params(rename));
        match renamed.raw_kind() {
            TypeKind::Conditional(c) => match rename(&c.param) {
                Some(param) => PhpType::conditional_type(ConditionalType {
                    param,
                    ..(**c).clone()
                }),
                None => renamed,
            },
            _ => renamed,
        }
    }

    /// Produce a new `PhpType` with all class names resolved through
    /// the provided callback.
    ///
    /// The callback receives each class-like name (from `Named`,
    /// `Generic`, `ClassString`, etc.) and returns the resolved
    /// fully-qualified name. Names that are keywords/scalars are
    /// never passed to the callback.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let ty = PhpType::parse("Collection<int, User>|null");
    /// let resolved = ty.resolve_names(&|name| {
    ///     use_map.get(name).cloned()
    ///         .unwrap_or_else(|| format!("App\\{}", name))
    /// });
    /// // → Generic("App\\Collection", [Named("int"), Named("App\\User")]) | Named("null")
    /// ```
    pub fn resolve_names(&self, resolver: &dyn Fn(&str) -> String) -> PhpType {
        // A keyword/scalar name is never a class, so it never reaches the
        // caller's resolver.
        let resolve = |name: &Atom| -> Atom {
            if is_keyword_type(name) {
                *name
            } else {
                atom(&resolver(name))
            }
        };
        // A `Foo::BAR` reference (`key-of<Foo::BAR>`, `Foo::BAR_*`) names its
        // class the way the docblock was written, so only the class half is
        // resolved.
        let resolve_constant = |s: &str| -> Option<String> {
            let (class, constant) = class_member_reference(s)?;
            Some(format!("{}::{constant}", resolve(&atom(class))))
        };
        match self.raw_kind() {
            TypeKind::Named(s) => match resolve_constant(s) {
                Some(reference) => PhpType::named(atom(&reference)),
                None => PhpType::named(resolve(s)),
            },
            TypeKind::Raw(s) => match resolve_constant(s) {
                Some(reference) => PhpType::raw(reference),
                None => self.clone(),
            },
            TypeKind::Generic(g) => PhpType::generic_atom(
                resolve(&g.name),
                g.args.iter().map(|a| a.resolve_names(resolver)).collect(),
            ),
            TypeKind::Callable(c) => PhpType::callable_type(CallableType {
                kind: resolve(&c.kind),
                params: c
                    .params
                    .iter()
                    .map(|p| CallableParam {
                        name: p.name,
                        type_hint: p.type_hint.resolve_names(resolver),
                        optional: p.optional,
                        variadic: p.variadic,
                        by_ref: p.by_ref,
                        out_type: p.out_type.as_ref().map(|out| out.resolve_names(resolver)),
                    })
                    .collect(),
                return_type: c.return_type.as_ref().map(|rt| rt.resolve_names(resolver)),
                templates: c
                    .templates
                    .iter()
                    .map(|t| CallableTemplate {
                        name: t.name,
                        bound: t.bound.as_ref().map(|b| b.resolve_names(resolver)),
                    })
                    .collect(),
                binding: c.binding,
            }),
            // `static` and `self` name a class outright rather than
            // maybe-a-keyword, so both go to the resolver unconditionally.
            TypeKind::StaticType(s, args) | TypeKind::ThisType(s, args) => {
                let class = match args {
                    Some(class) => late_bound_args_with(class, atom(&resolver(s)), &|a| {
                        a.resolve_names(resolver)
                    }),
                    None => PhpType::named(atom(&resolver(s))),
                };
                self.rebind_late_bound(&class)
            }
            // A class-constant key names its class the way the docblock was
            // written, and has to be resolved like any other name to be
            // compared with a key spelled somewhere else.
            TypeKind::ArrayShape(entries, order)
                if entries
                    .iter()
                    .any(|e| e.key.as_deref().and_then(class_constant_key).is_some()) =>
            {
                PhpType::array_shape_ordered(
                    entries
                        .iter()
                        .map(|e| ShapeEntry {
                            key: e.key.as_deref().map(|key| match class_constant_key(key) {
                                Some((class, constant)) => {
                                    format!("{}::{constant}", resolve(&atom(class)))
                                }
                                None => key.to_string(),
                            }),
                            value_type: e.value_type.resolve_names(resolver),
                            optional: e.optional,
                        })
                        .collect(),
                    *order,
                )
            }
            _ => self.map_children(&|t| t.resolve_names(resolver)),
        }
    }

    /// Return the short (unqualified) name from a potentially
    /// namespace-qualified type name. Returns only the part after the
    /// last `\`. Non-class types pass through unchanged.
    pub(crate) fn short_name_of(name: &str) -> &str {
        crate::util::short_name(name.trim())
    }

    /// Produce a new `PhpType` with all namespace-qualified names
    /// shortened to their unqualified form.
    ///
    /// For example, `App\Models\User|null` becomes `User|null`, and
    /// `array<int, App\Models\User>` becomes `array<int, User>`.
    ///
    /// Two different classes that share a short name stay apart: each keeps
    /// its fully-qualified name (with a leading `\`), so
    /// `class-string<App\C>|class-string<Other\C>` does not print as one
    /// class. Callable kinds (`Closure`, `callable`) are not class names in
    /// that sense and are always shortened.
    pub fn shorten(&self) -> PhpType {
        // (short name, full name) of the first class seen per short name,
        // and the short names that turned out to name more than one class.
        let mut seen: Vec<(&str, &str)> = Vec::new();
        let mut ambiguous: Vec<&str> = Vec::new();
        self.for_each_class_name(&mut |name| {
            let full = crate::util::strip_fqn_prefix(name);
            let short = Self::short_name_of(full);
            match seen.iter().find(|(s, _)| s.eq_ignore_ascii_case(short)) {
                Some((_, first)) => {
                    if !first.eq_ignore_ascii_case(full)
                        && !ambiguous.iter().any(|a| a.eq_ignore_ascii_case(short))
                    {
                        ambiguous.push(short);
                    }
                }
                None => seen.push((short, full)),
            }
        });
        self.shorten_except(&ambiguous)
    }

    /// [`shorten`](Self::shorten) with the short names in `ambiguous`
    /// left fully qualified.
    fn shorten_except(&self, ambiguous: &[&str]) -> PhpType {
        let short = |name: &str| -> Atom {
            let full = crate::util::strip_fqn_prefix(name);
            let s = Self::short_name_of(full);
            if ambiguous.iter().any(|a| a.eq_ignore_ascii_case(s)) && !is_keyword_type(full) {
                atom(&format!("\\{full}"))
            } else {
                atom(s)
            }
        };
        match self.raw_kind() {
            TypeKind::Named(s) => PhpType::named(short(s)),
            TypeKind::Generic(g) => PhpType::generic_atom(
                short(&g.name),
                g.args.iter().map(|a| a.shorten_except(ambiguous)).collect(),
            ),
            TypeKind::Callable(c) => PhpType::callable_type(CallableType {
                kind: atom(Self::short_name_of(&c.kind)),
                params: c
                    .params
                    .iter()
                    .map(|p| CallableParam {
                        name: p.name,
                        type_hint: p.type_hint.shorten_except(ambiguous),
                        optional: p.optional,
                        variadic: p.variadic,
                        by_ref: p.by_ref,
                        out_type: p.out_type.as_ref().map(|out| out.shorten_except(ambiguous)),
                    })
                    .collect(),
                return_type: c
                    .return_type
                    .as_ref()
                    .map(|rt| rt.shorten_except(ambiguous)),
                templates: c
                    .templates
                    .iter()
                    .map(|t| CallableTemplate {
                        name: t.name,
                        bound: t.bound.as_ref().map(|b| b.shorten_except(ambiguous)),
                    })
                    .collect(),
                binding: c.binding,
            }),
            TypeKind::StaticType(s, args) | TypeKind::ThisType(s, args) => {
                let class = match args {
                    Some(class) => {
                        late_bound_args_with(class, short(s), &|a| a.shorten_except(ambiguous))
                    }
                    None => PhpType::named(short(s)),
                };
                self.rebind_late_bound(&class)
            }
            // `Foo::class` is the string the name spells, so it is shown in
            // full, as any other string literal is.
            TypeKind::ClassNameLiteral(..) => self.clone(),
            _ => self.map_children(&|t| t.shorten_except(ambiguous)),
        }
    }

    /// Produce a new `PhpType` with `self`, `static`, and `$this`
    /// replaced by the given class name.
    ///
    /// Walks the entire type tree and replaces any `Named("self")`,
    /// `Named("static")`, or `Named("$this")` with
    /// `Named(class_name)`.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let ty = PhpType::parse("self|null");
    /// let replaced = ty.replace_self("App\\User");
    /// assert_eq!(replaced.to_string(), "App\\User | null");
    /// ```
    pub fn replace_self(&self, class_name: &str) -> PhpType {
        self.replace_self_with_type(&PhpType::named(atom(class_name)))
    }

    /// Resolve relative class-reference keywords to concrete class names,
    /// walking the entire type tree (including array elements and generic
    /// arguments).
    ///
    /// `self`, `static`, and `$this` become `class_name`; `parent` becomes
    /// `parent_class` when it is `Some`.  Unlike [`resolve_names`], which
    /// treats these keywords as non-class types and leaves them untouched,
    /// this resolves them so a declared type can be compared against a
    /// resolved value type.
    ///
    /// [`resolve_names`]: PhpType::resolve_names
    pub fn resolve_self_refs(&self, class_name: &str, parent_class: Option<&str>) -> PhpType {
        self.resolve_self_refs_bounded(class_name, parent_class)
    }

    /// Like [`resolve_self_refs`] but produces bounded static types:
    /// `static` → [`StaticType(bound)`](TypeKind::StaticType),
    /// `$this` → [`ThisType(bound)`](TypeKind::ThisType),
    /// `self` → [`Named(class_name)`](TypeKind::Named),
    /// `parent` → [`Named(parent_class)`](TypeKind::Named).
    ///
    /// Use this when the caller needs to preserve the late-static-binding
    /// distinction rather than flattening everything to a concrete class.
    pub fn resolve_self_refs_bounded(
        &self,
        class_name: &str,
        parent_class: Option<&str>,
    ) -> PhpType {
        match self.raw_kind() {
            TypeKind::Named(s) if is_self_ref_name(s) || s.eq_ignore_ascii_case("parent") => {
                if s.eq_ignore_ascii_case("static") {
                    PhpType::static_type(atom(class_name))
                } else if s.eq_ignore_ascii_case("$this") {
                    PhpType::this_type(atom(class_name))
                } else if s.eq_ignore_ascii_case("parent") {
                    match parent_class {
                        Some(p) => PhpType::named(atom(p)),
                        None => self.clone(),
                    }
                } else {
                    PhpType::named(atom(class_name))
                }
            }
            TypeKind::Generic(g) => {
                let resolved_name = if is_self_ref_name(&g.name) {
                    atom(class_name)
                } else if g.name.eq_ignore_ascii_case("parent") {
                    parent_class.map(atom).unwrap_or(g.name)
                } else {
                    g.name
                };
                PhpType::generic_atom(
                    resolved_name,
                    g.args
                        .iter()
                        .map(|a| a.resolve_self_refs_bounded(class_name, parent_class))
                        .collect(),
                )
            }
            _ => self.map_children(&|t| t.resolve_self_refs_bounded(class_name, parent_class)),
        }
    }

    /// Replace only the `self` keyword (not `static` or `$this`) with a
    /// concrete class name.  Used during inheritance merging so that
    /// inherited methods carry the declaring class's identity for `self`
    /// while preserving `static` for late-static-binding resolution.
    pub fn replace_bare_self(&self, class_name: &str) -> PhpType {
        self.replace_bare_self_with(&PhpType::named(atom(class_name)))
    }

    /// Replace only the `self` keyword with `replacement`, the type the
    /// declaring class stands for (`Builder<TModel>` for a generic one).
    ///
    /// A `self<…>` written with its own arguments keeps them and takes only
    /// the class name from `replacement`. A `self::NAME` constant reference,
    /// as a type or as a shape key, reads the declaring class's constant
    /// too, so it is qualified with that class.
    pub fn replace_bare_self_with(&self, replacement: &PhpType) -> PhpType {
        let qualify = |constant: &str| qualify_self_constant(replacement, constant);
        match self.raw_kind() {
            TypeKind::Named(s) if s.eq_ignore_ascii_case("self") => replacement.clone(),
            TypeKind::Named(s) if let Some(constant) = self_constant_name(s) => qualify(constant)
                .map(|reference| PhpType::named(atom(&reference)))
                .unwrap_or_else(|| self.clone()),
            TypeKind::Raw(s) if let Some(constant) = self_constant_name(s) => qualify(constant)
                .map(PhpType::raw)
                .unwrap_or_else(|| self.clone()),
            TypeKind::ArrayShape(entries, order)
                if entries.iter().any(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| self_constant_name(key).is_some())
                }) =>
            {
                PhpType::array_shape_ordered(
                    entries
                        .iter()
                        .map(|e| ShapeEntry {
                            key: e.key.as_deref().map(|key| {
                                self_constant_name(key)
                                    .and_then(qualify)
                                    .unwrap_or_else(|| key.to_string())
                            }),
                            value_type: e.value_type.replace_bare_self_with(replacement),
                            optional: e.optional,
                        })
                        .collect(),
                    *order,
                )
            }
            TypeKind::Generic(g) if g.name.eq_ignore_ascii_case("self") => {
                let name = match replacement.raw_kind() {
                    TypeKind::Generic(r) => r.name,
                    _ => match replacement.base_name() {
                        Some(name) => atom(name),
                        None => return self.clone(),
                    },
                };
                PhpType::generic_atom(
                    name,
                    g.args
                        .iter()
                        .map(|a| a.replace_bare_self_with(replacement))
                        .collect(),
                )
            }
            _ => self.map_children(&|t| t.replace_bare_self_with(replacement)),
        }
    }

    /// Replace only the `parent` keyword with a concrete class name.
    ///
    /// `parent` binds to the parent of the class that *declares* the method,
    /// so an inherited method must carry that class rather than the keyword:
    /// resolving `parent` against the class the call is made on names the
    /// wrong class as soon as another subclass is in between.
    pub fn replace_bare_parent(&self, class_name: &str) -> PhpType {
        self.replace_bare_keyword("parent", class_name)
    }

    fn replace_bare_keyword(&self, keyword: &str, class_name: &str) -> PhpType {
        match self.raw_kind() {
            TypeKind::Named(s) if s.eq_ignore_ascii_case(keyword) => {
                PhpType::named(atom(class_name))
            }
            TypeKind::Generic(g) if g.name.eq_ignore_ascii_case(keyword) => PhpType::generic_atom(
                atom(class_name),
                g.args
                    .iter()
                    .map(|a| a.replace_bare_keyword(keyword, class_name))
                    .collect(),
            ),
            _ => self.map_children(&|t| t.replace_bare_keyword(keyword, class_name)),
        }
    }

    /// Returns `true` when this type contains the bare `self` keyword
    /// (not `static` or `$this`), or a `self::NAME` constant reference.
    pub fn contains_bare_self(&self) -> bool {
        self.contains_bare_keyword("self") || self.contains_self_constant()
    }

    /// Returns `true` when this type contains the bare `parent` keyword.
    pub fn contains_bare_parent(&self) -> bool {
        self.contains_bare_keyword("parent")
    }

    fn contains_bare_keyword(&self, keyword: &str) -> bool {
        self.contains_name_matching(&|name| name.eq_ignore_ascii_case(keyword))
    }

    /// Check whether this type tree contains any `self`, `static`, or
    /// `$this` references that [`replace_self`] / [`replace_self_with_type`]
    /// would replace.
    pub fn contains_self_ref(&self) -> bool {
        self.contains_name_matching(&is_self_ref_name)
            || self.contains_keyword_constant(&|name| {
                self_constant_name(name).or_else(|| static_constant_name(name))
            })
    }

    /// Whether a `self::NAME` constant reference appears anywhere in this
    /// type tree.  The PHPDoc parser keeps a member reference as raw text,
    /// so it is not a name [`contains_name_matching`](Self::contains_name_matching)
    /// would see.
    fn contains_self_constant(&self) -> bool {
        self.contains_keyword_constant(&self_constant_name)
    }

    /// Whether a constant reference `constant_of` recognises appears
    /// anywhere in this type tree, as a type or as a shape key.
    fn contains_keyword_constant(&self, constant_of: &dyn Fn(&str) -> Option<&str>) -> bool {
        let recurse = |t: &PhpType| t.contains_keyword_constant(constant_of);
        match self.raw_kind() {
            TypeKind::Named(s) => constant_of(s).is_some(),
            TypeKind::Raw(s) => constant_of(s).is_some(),
            TypeKind::Benevolent(inner)
            | TypeKind::ListShape(inner)
            | TypeKind::NonEmptyShape(inner)
            | TypeKind::NextIndexShape(inner, _)
            | TypeKind::KeyedList(inner, _)
            | TypeKind::TemplateParam(_, inner)
            | TypeKind::ClassNameLiteral(inner, _)
            | TypeKind::EnumCase(inner, _)
            | TypeKind::DqlBuilder(inner, _)
            | TypeKind::ExactClass(inner)
            | TypeKind::OpenNever(inner, _)
            | TypeKind::Subtracted(inner, _)
            | TypeKind::Nullable(inner)
            | TypeKind::Array(inner)
            | TypeKind::KeyOf(inner)
            | TypeKind::ValueOf(inner)
            | TypeKind::ClassString(Some(inner))
            | TypeKind::InterfaceString(Some(inner)) => recurse(inner),
            TypeKind::UnsealedShape(unsealed) => recurse(unsealed.widened()),
            TypeKind::Union(types) | TypeKind::Intersection(types) => types.iter().any(recurse),
            TypeKind::Generic(g) => g.args.iter().any(recurse),
            TypeKind::IndexAccess(target, index) => recurse(target) || recurse(index),
            TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => {
                entries.iter().any(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| constant_of(key).is_some())
                        || recurse(&e.value_type)
                })
            }
            _ => false,
        }
    }

    /// Check whether this type tree names any of `names`.
    ///
    /// Used to tell a type that still carries a `@template` parameter from
    /// one that is already concrete, so the substitution machinery only runs
    /// when it has something to do.
    pub fn references_any_name(&self, names: &[crate::atom::Atom]) -> bool {
        if names.is_empty() {
            return false;
        }
        self.contains_name_matching(&|name| names.iter().any(|n| n.as_str() == name))
    }

    /// Check whether this type tree contains any relative class-reference
    /// keyword: `self`, `static`, `$this`, or `parent`.
    ///
    /// This is the gate for [`resolve_self_refs_bounded`], which resolves
    /// all four. [`contains_self_ref`] omits `parent`, so using it as the
    /// gate leaves a `parent` type hint unresolved.
    ///
    /// [`resolve_self_refs_bounded`]: PhpType::resolve_self_refs_bounded
    /// [`contains_self_ref`]: PhpType::contains_self_ref
    pub fn contains_relative_class_ref(&self) -> bool {
        self.contains_name_matching(&|name| {
            is_self_ref_name(name) || name.eq_ignore_ascii_case("parent")
        })
    }

    /// Replace every [`TypeKind::Conditional`] in this type tree with the
    /// union of its branches.
    ///
    /// A conditional whose condition has not been decided still describes a
    /// value that satisfies one of its two branches, so `then|else` is the
    /// tightest type that holds however the condition resolves — and, when
    /// both branches are the same type, simply that type.  The raw
    /// conditional is a type *expression*, not a set of values, so anything
    /// that compares a concrete type against it (argument compatibility,
    /// for instance) must collapse it first or nothing will ever match.
    ///
    /// Prefer evaluating the condition against the call's arguments when
    /// they are available; this is the fallback for when they are not.
    pub fn conditionals_as_branch_unions(&self) -> PhpType {
        if !self.contains_conditional() {
            return self.clone();
        }
        let recurse = |inner: &PhpType| inner.conditionals_as_branch_unions();
        match self.raw_kind() {
            TypeKind::Conditional(c) => {
                let mut members: Vec<PhpType> = Vec::new();
                for branch in [&c.then_type, &c.else_type] {
                    for member in recurse(branch).union_members() {
                        if !members.contains(member) {
                            members.push(member.clone());
                        }
                    }
                }
                PhpType::union(members)
            }
            _ => self.map_children(&recurse),
        }
    }

    /// Replace every type operator that never got evaluated with the widest
    /// type its result can have: `key-of<T>` with `array-key`, `value-of<T>`
    /// and `T[K]` with `mixed`.
    ///
    /// `key-of<array{a: int}>` is evaluated the moment it is parsed; what
    /// survives is the form whose operand we could not read (a class constant,
    /// a template that was never substituted).  That leftover is a type
    /// *expression*, not a set of values, so anything comparing a concrete type
    /// against it — argument compatibility above all — has to widen it first or
    /// every value, valid or not, comes back as a mismatch.  The bounds are the
    /// ones PHPStan falls back to: an array key is an `int|string` whichever
    /// key it turns out to be, and a value can be anything.
    pub fn unevaluated_operators_as_bounds(&self) -> PhpType {
        if !self.contains_unevaluated_operator() {
            return self.clone();
        }
        let recurse = |inner: &PhpType| inner.unevaluated_operators_as_bounds();
        match self.raw_kind() {
            TypeKind::KeyOf(_) => PhpType::named(atom("array-key")),
            TypeKind::ValueOf(_) | TypeKind::IndexAccess(..) => PhpType::mixed(),
            TypeKind::Generic(_) if self.is_int_mask() => PhpType::int(),
            TypeKind::Raw(_) | TypeKind::Named(_) if self.is_class_member_reference() => {
                PhpType::mixed()
            }
            _ => self.map_children(&recurse),
        }
    }

    /// Walk the type tree looking for a named type whose name satisfies
    /// `pred`.
    pub(crate) fn contains_name_matching(&self, pred: &dyn Fn(&str) -> bool) -> bool {
        self.contains_name_where(&|name, _| pred(name))
    }

    /// Whether `static` or `$this`, bare or with type arguments, appears
    /// anywhere in this type tree.
    pub(crate) fn contains_late_bound(&self) -> bool {
        self.contains_name_matching(&is_late_bound_name)
    }

    /// Whether a late-bound class written with type arguments (`static<T>`,
    /// `$this<T>`) appears anywhere in this type tree.
    pub(crate) fn contains_late_bound_generic(&self) -> bool {
        self.contains_name_where(&|name, generic| generic && is_late_bound_name(name))
    }

    /// Rebuild this type with `map` applied to each late-bound class written
    /// with type arguments (`static<T>`, `$this<T>`), handed its name and
    /// its arguments, innermost first.
    pub(crate) fn map_late_bound_generics(
        &self,
        map: &dyn Fn(crate::atom::Atom, Vec<PhpType>) -> PhpType,
    ) -> PhpType {
        if !self.contains_late_bound_generic() {
            return self.clone();
        }
        match self.raw_kind() {
            TypeKind::Generic(g) if is_late_bound_name(&g.name) => map(
                g.name,
                g.args
                    .iter()
                    .map(|arg| arg.map_late_bound_generics(map))
                    .collect(),
            ),
            _ => self.map_children(&|t| t.map_late_bound_generics(map)),
        }
    }

    /// Walk the type tree looking for a name that satisfies `pred`, which is
    /// told whether the name is that of a generic type.
    fn contains_name_where(&self, pred: &dyn Fn(&str, bool) -> bool) -> bool {
        let recurse = |t: &PhpType| t.contains_name_where(pred);
        match self.raw_kind() {
            TypeKind::Benevolent(inner)
            | TypeKind::ListShape(inner)
            | TypeKind::NonEmptyShape(inner)
            | TypeKind::NextIndexShape(inner, _)
            | TypeKind::KeyedList(inner, _)
            | TypeKind::ClassNameLiteral(inner, _)
            | TypeKind::EnumCase(inner, _)
            | TypeKind::DqlBuilder(inner, _)
            | TypeKind::ExactClass(inner)
            | TypeKind::OpenNever(inner, _)
            | TypeKind::Subtracted(inner, _) => recurse(inner),
            TypeKind::Named(s) => pred(s, false),
            // The widened form names every type the parts do.
            TypeKind::UnsealedShape(unsealed) => recurse(unsealed.widened()),
            TypeKind::Recursive(recursive) => recurse(&recursive.body),
            TypeKind::TemplateParam(name, bound) => pred(name, false) || recurse(bound),
            TypeKind::Nullable(inner) => recurse(inner),
            TypeKind::Union(types) | TypeKind::Intersection(types) => types.iter().any(recurse),
            TypeKind::Generic(g) => pred(&g.name, true) || g.args.iter().any(recurse),
            TypeKind::Array(inner) => recurse(inner),
            TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => {
                entries.iter().any(|e| recurse(&e.value_type))
            }
            TypeKind::Callable(c) => {
                c.params.iter().any(|p| recurse(&p.type_hint))
                    || c.return_type.as_ref().is_some_and(recurse)
            }
            TypeKind::Conditional(c) => {
                recurse(&c.condition) || recurse(&c.then_type) || recurse(&c.else_type)
            }
            TypeKind::ClassString(inner) | TypeKind::InterfaceString(inner) => {
                inner.as_ref().is_some_and(recurse)
            }
            TypeKind::KeyOf(inner) | TypeKind::ValueOf(inner) => recurse(inner),
            TypeKind::IndexAccess(base, index) => recurse(base) || recurse(index),
            TypeKind::StaticType(_, Some(class)) | TypeKind::ThisType(_, Some(class)) => {
                late_bound_args(class).iter().any(recurse)
            }
            TypeKind::StaticType(_, None) | TypeKind::ThisType(_, None) => false,
            TypeKind::Literal(_)
            | TypeKind::Raw(_)
            | TypeKind::IntRange(_, _)
            | TypeKind::Recursion(_) => false,
            TypeKind::HasMethod(_) | TypeKind::HasProperty(_) => false,
        }
    }

    /// Replace `self` / `static` / `$this` throughout this type tree
    /// with the given [`PhpType`].
    ///
    /// This is the structured counterpart of [`replace_self`]: instead of
    /// replacing with a bare class name (`PhpType::named(name)`), it
    /// substitutes a full type expression.  This preserves generic
    /// parameters when the receiver is a generic type like
    /// `Builder<Article>`.
    ///
    /// When `replacement` is `TypeKind::Generic("Builder", [Named("Article")])`
    /// and the return type is `Named("static")`, the result is the full
    /// generic type.  When the return type is `Generic("static", [args])`,
    /// the replacement's base name is used and the return type's own args
    /// are kept (they override the receiver's args).
    pub fn replace_self_with_type(&self, replacement: &PhpType) -> PhpType {
        self.replace_self_inner(replacement, LsbBinding::Inherit)
    }

    /// Like [`replace_self_with_type`](Self::replace_self_with_type), but for
    /// a call whose target class is statically fixed, so `static` / `$this`
    /// collapse to `replacement` instead of staying bounded over it.  See
    /// [`replace_self_bound`](Self::replace_self_bound) for when that holds.
    pub fn replace_self_fixed(&self, replacement: &PhpType) -> PhpType {
        self.replace_self_inner(replacement, LsbBinding::Fixed)
    }

    /// Replace `self` / `static` / `$this` throughout this type tree, with
    /// explicit control over what the late-static-binding keywords bind to.
    ///
    /// `self` always becomes `self_class`, the class whose declaration the
    /// annotation was read from, because `self` is invariant.  `static` and
    /// `$this` become a bounded type over `lsb_class`, the class the call is
    /// made *from*, which is not always the same class: `parent::create()` in
    /// `B extends A` reads the annotation off `A` but still resolves `static`
    /// to `B`.
    ///
    /// Pass `None` for `lsb_class` when the called class is statically fixed —
    /// an explicit `A::create()` on a `static` method, or `new A`.  PHP
    /// resolves `static` to exactly `A` there however `A` is subclassed, so a
    /// bounded [`StaticType`](TypeKind::StaticType) would claim an openness
    /// the call does not have.
    pub fn replace_self_bound(&self, self_class: &str, lsb_class: Option<&str>) -> PhpType {
        let lsb = match lsb_class {
            Some(class) => LsbBinding::Over(class),
            None => LsbBinding::Fixed,
        };
        self.replace_self_inner(&PhpType::named(atom(self_class)), lsb)
    }

    /// Like [`replace_self_bound`](Self::replace_self_bound), but with the
    /// class `self` names as a full type, so `self` keeps the arguments a
    /// `parent::` call reads from the child's `@extends`.
    pub fn replace_self_forwarded(&self, self_type: &PhpType, lsb_class: &str) -> PhpType {
        self.replace_self_inner(self_type, LsbBinding::Over(lsb_class))
    }

    /// Like [`replace_self_bound`](Self::replace_self_bound) with no
    /// `lsb_class`, for a call on a receiver typed `self_class`: `static`
    /// collapses to that class, but a `static::NAME` constant is read as one
    /// a subclass of it may redeclare.
    pub fn replace_self_declared(&self, self_class: &str) -> PhpType {
        self.replace_self_inner(&PhpType::named(atom(self_class)), LsbBinding::Declared)
    }

    /// Like [`replace_self_bound`](Self::replace_self_bound), but for a call
    /// forwarded from `called_class`, a class nothing can extend (a `final`
    /// class or an enum), so `static` / `$this` are exactly that class.
    pub fn replace_self_exact(&self, self_class: &str, called_class: &PhpType) -> PhpType {
        self.replace_self_inner(
            &PhpType::named(atom(self_class)),
            LsbBinding::Exact(called_class),
        )
    }

    /// Like [`replace_self_bound`](Self::replace_self_bound), but binds
    /// `static` / `$this` to a whole type rather than a single class name.
    ///
    /// For a receiver typed `IfaceA&IfaceB`, late static binding lands on a
    /// runtime class that satisfies both halves, so a `@return static`
    /// declared on `IfaceA` still describes an `IfaceB`.  `self` keeps
    /// naming `self_class`, the class the annotation was read from.
    pub fn replace_self_over_type(&self, self_class: &str, lsb_type: &PhpType) -> PhpType {
        self.replace_self_inner(
            &PhpType::named(atom(self_class)),
            LsbBinding::OverType(lsb_type),
        )
    }

    fn replace_self_inner(&self, replacement: &PhpType, lsb: LsbBinding<'_>) -> PhpType {
        match self.raw_kind() {
            TypeKind::Named(s) if self.is_self_ref() => {
                if !s.eq_ignore_ascii_case("self")
                    && let Some(whole) = lsb.whole_type()
                {
                    return whole.clone();
                }
                // `self` on a late-bound receiver is the class it is bound
                // over; `static` and `$this` are the receiver itself.
                if s.eq_ignore_ascii_case("self")
                    && let LsbBinding::Inherit = lsb
                    && let Some(class) = replacement.late_bound_class()
                {
                    return class;
                }
                let Some(bound) = lsb.bound_over(replacement) else {
                    return replacement.clone();
                };
                if s.eq_ignore_ascii_case("static") {
                    PhpType::static_type(bound)
                } else if s.eq_ignore_ascii_case("$this") {
                    PhpType::this_type(bound)
                } else {
                    replacement.clone()
                }
            }

            TypeKind::Generic(g) if is_self_ref_name(&g.name) => {
                // Only the name part of a generic is replaced, so the
                // replacement contributes its base class name alone.
                let replacement_name = match replacement.kind() {
                    TypeKind::Named(n) | TypeKind::StaticType(n, _) | TypeKind::ThisType(n, _) => {
                        n.as_str()
                    }
                    TypeKind::Generic(g) => g.name.as_str(),
                    _ => "",
                };
                let args: Vec<PhpType> = g
                    .args
                    .iter()
                    .map(|a| a.replace_self_inner(replacement, lsb))
                    .collect();
                // `static<…>` / `$this<…>` stay late bound over the class
                // with the arguments written: `static(Foo<T, U>)`.
                let late_bound_receiver = match (lsb, replacement.raw_kind()) {
                    (
                        LsbBinding::Inherit,
                        TypeKind::StaticType(name, _) | TypeKind::ThisType(name, _),
                    ) => Some(*name),
                    _ => None,
                };
                if !g.name.eq_ignore_ascii_case("self")
                    && lsb.whole_type().is_none()
                    && let Some(bound) = lsb.bound_over(replacement).or(late_bound_receiver)
                {
                    let class = PhpType::generic_atom(bound, args);
                    return if g.name.eq_ignore_ascii_case("$this") {
                        PhpType::this_of(&class)
                    } else {
                        PhpType::static_of(&class)
                    };
                }
                PhpType::generic_atom(atom(replacement_name), args)
            }

            // `static::FOO` reads the constant on the class late static
            // binding lands on: exactly that class when the call pins it,
            // and otherwise the bound class or any subclass of it, which
            // `static(Foo)::FOO` spells until the constant can be read.
            TypeKind::Named(s)
                if let Some(constant) = static_constant_name(s)
                    && let Some(reference) = bind_static_constant(replacement, lsb, constant) =>
            {
                PhpType::named(atom(&reference))
            }
            TypeKind::Raw(s)
                if let Some(constant) = static_constant_name(s)
                    && let Some(reference) = bind_static_constant(replacement, lsb, constant) =>
            {
                PhpType::raw(reference)
            }

            // `self::FOO` names a constant of the class the annotation was
            // read from, so it stays readable once the type leaves that
            // class (`key-of<self::TABLE>` returned to a caller elsewhere).
            TypeKind::Named(s) if let Some(constant) = self_constant_name(s) => {
                qualify_self_constant(replacement, constant)
                    .map(|reference| PhpType::named(atom(&reference)))
                    .unwrap_or_else(|| self.clone())
            }
            TypeKind::Raw(s) if let Some(constant) = self_constant_name(s) => {
                qualify_self_constant(replacement, constant)
                    .map(PhpType::raw)
                    .unwrap_or_else(|| self.clone())
            }
            // A shape key written `self::KEY` reads the same constant.
            TypeKind::ArrayShape(entries, order)
                if entries.iter().any(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| self_constant_name(key).is_some())
                }) =>
            {
                PhpType::array_shape_ordered(
                    entries
                        .iter()
                        .map(|e| ShapeEntry {
                            key: e.key.as_deref().map(|key| {
                                self_constant_name(key)
                                    .and_then(|constant| {
                                        qualify_self_constant(replacement, constant)
                                    })
                                    .unwrap_or_else(|| key.to_string())
                            }),
                            value_type: e.value_type.replace_self_inner(replacement, lsb),
                            optional: e.optional,
                        })
                        .collect(),
                    *order,
                )
            }

            // A bound already applied by an earlier hop still answers to a
            // fixed call target: `A::create()` pins whatever `create()` left
            // open.
            TypeKind::StaticType(..) | TypeKind::ThisType(..)
                if matches!(lsb, LsbBinding::Fixed | LsbBinding::Declared)
                    && let Some(class) = self.late_bound_class() =>
            {
                class.replace_self_inner(replacement, lsb)
            }
            TypeKind::StaticType(..) | TypeKind::ThisType(..)
                if let LsbBinding::Exact(called) = lsb =>
            {
                called.clone()
            }

            _ => self.map_children(&|t| t.replace_self_inner(replacement, lsb)),
        }
    }

    /// Substitute template parameter names throughout this type tree.
    ///
    /// Walks the entire type tree and replaces any `Named(s)` node whose
    /// name appears as a key in `subs` with the corresponding `PhpType`.
    /// All other nodes are recursively rebuilt with their children
    /// substituted.
    ///
    /// A `Raw` node — text no type syntax covers, such as the `Foo::BAR`
    /// spelling of a class constant — is looked up the same way. It is only
    /// opaque because nothing has told us what it means; when `subs` does,
    /// that reading wins.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use std::collections::HashMap;
    /// let ty = PhpType::parse("Collection<TKey, TValue>");
    /// let subs: HashMap<String, PhpType> =
    ///     [("TKey".into(), PhpType::parse("int")), ("TValue".into(), PhpType::parse("User"))]
    ///         .into_iter().collect();
    /// let result = ty.substitute(&subs);
    /// assert_eq!(result.to_string(), "Collection<int, User>");
    /// ```
    pub fn substitute(&self, subs: &std::collections::HashMap<String, PhpType>) -> PhpType {
        if subs.is_empty() {
            return self.clone();
        }
        match self.raw_kind() {
            TypeKind::Named(s) => match subs.get(s.as_str()) {
                Some(replacement) => replacement.clone(),
                None => self.clone(),
            },

            // A template seen from inside its declaration is still that
            // template, so it answers to its name.
            TypeKind::TemplateParam(name, bound) => match subs.get(name.as_str()) {
                Some(replacement) => replacement.clone(),
                None => PhpType::template_param(*name, bound.substitute(subs)),
            },

            // A `Raw` node is text no type syntax covers, so it is only
            // opaque because nothing has said what it means; when `subs`
            // does, that reading wins.
            TypeKind::Raw(s) => match subs.get(s.as_ref()) {
                Some(replacement) => replacement.clone(),
                None => self.clone(),
            },

            TypeKind::Nullable(inner) => {
                let resolved = inner.substitute(subs);
                // A substitution that produced something already nullable
                // must not be wrapped a second time.
                match &resolved.kind() {
                    TypeKind::Nullable(_) => resolved,
                    TypeKind::Union(members) => {
                        if members.iter().any(
                            |m| matches!(m.kind(), TypeKind::Named(n) if n.eq_ignore_ascii_case("null")),
                        ) {
                            resolved
                        } else {
                            PhpType::nullable(resolved)
                        }
                    }
                    _ => PhpType::nullable(resolved),
                }
            }

            // Substitution can put a union inside a union (and an
            // intersection inside an intersection); both flatten back out.
            //
            // A bound template can also land beside a type it refines or
            // is refined by (`T|non-empty-string` with `T` bound to
            // `non-falsy-string`), where the union is the wider of the two
            // and the intersection the narrower.
            TypeKind::Union(types) => {
                let mut flat = Vec::with_capacity(types.len());
                let mut substituted = false;
                for (original, t) in types.iter().map(|t| (t, t.substitute(subs))) {
                    substituted |= t != *original;
                    match t.kind() {
                        TypeKind::Union(inner) => flat.extend(inner.iter().cloned()),
                        _ => flat.push(t),
                    }
                }
                if substituted {
                    // `never` adds no value to a union, and a template bound
                    // to it (a variadic parameter passed nothing) drops out.
                    if flat.len() > 1 && flat.iter().any(PhpType::is_never) {
                        flat.retain(|t| !t.is_never());
                        if flat.is_empty() {
                            return PhpType::never();
                        }
                    }
                    absorb_union_value_subtypes(&mut flat);
                }
                PhpType::union(flat)
            }

            TypeKind::Intersection(types) => {
                let mut flat = Vec::with_capacity(types.len());
                let mut substituted = false;
                for (original, t) in types.iter().map(|t| (t, t.substitute(subs))) {
                    substituted |= t != *original;
                    match t.kind() {
                        TypeKind::Intersection(inner) => flat.extend(inner.iter().cloned()),
                        _ => flat.push(t),
                    }
                }
                if substituted {
                    // An object shape whose properties all dropped out
                    // says only "an object", which its partners already do.
                    let empty_shape = |t: &PhpType| matches!(t.kind(), TypeKind::ObjectShape(entries) if entries.is_empty());
                    if flat.iter().any(empty_shape) && !flat.iter().all(empty_shape) {
                        flat.retain(|t| !empty_shape(t));
                    }
                    absorb_intersection_supertypes(&mut flat);
                }
                match flat.len() {
                    1 => flat.into_iter().next().expect("checked length"),
                    _ => PhpType::intersection(flat),
                }
            }

            // Substituting a flag may be what makes the mask evaluable.
            TypeKind::Generic(g) if self.is_int_mask() => {
                evaluate_int_mask(g.name, g.args.iter().map(|a| a.substitute(subs)).collect())
            }
            TypeKind::Generic(g) => {
                let args =
                    || -> Vec<PhpType> { g.args.iter().map(|a| a.substitute(subs)).collect() };
                // The base name might itself be a template parameter.
                let Some(replacement) = subs.get(g.name.as_str()) else {
                    return PhpType::generic_atom(g.name, args());
                };
                match replacement.kind() {
                    TypeKind::Named(n) => PhpType::generic_atom(*n, args()),
                    // Keep the replacement's base name but the source
                    // type's own (substituted) args: the replacement's
                    // args describe a different parameterisation.
                    TypeKind::Generic(base) => PhpType::generic_atom(base.name, args()),
                    // For a non-class replacement (a union, an
                    // intersection) the generic wrapper is meaningless.
                    _ => replacement.clone(),
                }
            }

            // Substituting the operand may be what finally makes a type
            // operator evaluable, so each is re-evaluated here.
            TypeKind::KeyOf(inner) => evaluate_key_of(&inner.substitute(subs)),
            TypeKind::ValueOf(inner) => evaluate_value_of(&inner.substitute(subs)),
            TypeKind::IndexAccess(base, index) => {
                evaluate_index_access(&base.substitute(subs), &index.substitute(subs))
            }

            // A property name can be a template (`object{TAccessor: T}`),
            // standing for the string literal it is bound to, or for the
            // template it is handed on to (a subclass's `@extends`). Bound
            // to anything wider, the object has no property the shape can
            // name, so the entry drops out.
            TypeKind::ObjectShape(entries)
                if entries
                    .iter()
                    .any(|e| e.key.as_deref().is_some_and(|k| subs.contains_key(k))) =>
            {
                let entries = entries
                    .iter()
                    .filter_map(|entry| {
                        let key = match entry.key.as_deref().and_then(|k| subs.get(k)) {
                            Some(bound) => Some(match bound.raw_kind() {
                                TypeKind::TemplateParam(name, _) => name.to_string(),
                                TypeKind::Named(name)
                                    if !name.contains('\\') && !is_keyword_type(name) =>
                                {
                                    name.to_string()
                                }
                                _ => bound.as_literal()?.string_content()?.into_owned(),
                            }),
                            None => entry.key.clone(),
                        };
                        Some(ShapeEntry {
                            key,
                            value_type: entry.value_type.substitute(subs),
                            optional: entry.optional,
                        })
                    })
                    .collect();
                PhpType::object_shape(entries)
            }

            // A callable's own templates shadow the same names outside it,
            // and are renamed where a value substituted in names one, so
            // the value is not captured by them.
            TypeKind::Callable(c) if !c.templates.is_empty() => {
                let outer = if c
                    .templates
                    .iter()
                    .any(|t| subs.contains_key(t.name.as_str()))
                {
                    let mut outer = subs.clone();
                    for t in &c.templates {
                        outer.remove(t.name.as_str());
                    }
                    std::borrow::Cow::Owned(outer)
                } else {
                    std::borrow::Cow::Borrowed(subs)
                };
                match self.rename_captured_templates(c, &outer) {
                    Some(renamed) => renamed.map_children(&|t| t.substitute(&outer)),
                    None => self.map_children(&|t| t.substitute(&outer)),
                }
            }

            _ => self.map_children(&|t| t.substitute(subs)),
        }
    }

    /// This callable (`callable`) with each of its own templates that a value
    /// in `subs` names renamed to a name nothing else uses: `T` becomes `T2`
    /// in `Closure<T>(T): array{A, T}` when `A` is to be replaced by an
    /// outer `T`, so the two stay apart. `None` when no value names one.
    fn rename_captured_templates(
        &self,
        callable: &CallableType,
        subs: &std::collections::HashMap<String, PhpType>,
    ) -> Option<PhpType> {
        let values: Vec<&PhpType> = subs
            .iter()
            .filter(|(key, _)| self.contains_name_matching(&|name| name == key.as_str()))
            .map(|(_, value)| value)
            .collect();
        if values.is_empty() {
            return None;
        }
        let named_by_value = |name: &str| {
            values
                .iter()
                .any(|v| v.contains_name_matching(&|n| n == name))
        };
        let mut renames: std::collections::HashMap<String, PhpType> =
            std::collections::HashMap::new();
        let mut templates = callable.templates.clone();
        for template in &mut templates {
            if !named_by_value(&template.name) {
                continue;
            }
            let fresh = (2..)
                .map(|i| format!("{}{i}", template.name))
                .find(|candidate| {
                    !named_by_value(candidate)
                        && !self.contains_name_matching(&|n| n == candidate.as_str())
                        && !callable
                            .templates
                            .iter()
                            .any(|t| t.name == candidate.as_str())
                })?;
            let fresh = crate::atom::atom(&fresh);
            renames.insert(
                template.name.to_string(),
                PhpType::template_param(
                    fresh,
                    template.bound.clone().unwrap_or_else(PhpType::mixed),
                ),
            );
            template.name = fresh;
        }
        if renames.is_empty() {
            return None;
        }
        Some(PhpType::callable_type(CallableType {
            kind: callable.kind,
            params: callable
                .params
                .iter()
                .map(|p| CallableParam {
                    type_hint: p.type_hint.substitute(&renames),
                    out_type: p.out_type.as_ref().map(|out| out.substitute(&renames)),
                    ..p.clone()
                })
                .collect(),
            return_type: callable
                .return_type
                .as_ref()
                .map(|r| r.substitute(&renames)),
            templates,
            binding: callable.binding,
        }))
    }

    /// Extract all class-like names from this type, recursively.
    ///
    /// Walks the entire type tree and collects the base names of all
    /// class-like types (including those nested inside generics,
    /// callables, shapes, etc.). Scalar types, keywords, `null`,
    /// and literals are skipped.
    ///
    /// For `Collection<int, User>|null`, returns `["Collection", "User"]`.
    /// For `?User`, returns `["User"]`.
    /// For `int|string`, returns `[]`.
    pub fn extract_class_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        self.collect_class_names(&mut names);
        names
    }

    /// Extract only top-level class names from this type.
    ///
    /// Unlike [`extract_class_names`], this does **not** recurse into
    /// generic type arguments, callable parameters, shape entries, or
    /// other nested positions. It returns only the outermost class
    /// names that are directly part of the type expression.
    ///
    /// For `Collection<int, User>|null`, returns `["Collection"]`.
    /// For `User|Admin`, returns `["User", "Admin"]`.
    /// For `?User`, returns `["User"]`.
    /// For `User[]`, returns `["User"]`.
    /// For `int|string`, returns `[]`.
    ///
    /// Go-to-type-definition uses this rather than [`extract_class_names`]
    /// because it should jump to the container class, not its type
    /// arguments.
    pub fn top_level_class_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        self.collect_top_level_class_names(&mut names);
        names
    }

    /// Recursive helper for [`extract_class_names`].
    fn collect_class_names(&self, names: &mut Vec<String>) {
        self.for_each_class_name(&mut |s| {
            if !names.iter().any(|n| n == s) {
                names.push(s.to_string());
            }
        });
    }

    /// Call `f` with every class-like name in this type, recursively, in
    /// the order they appear (repeats included). Keywords and empty names
    /// are skipped.
    fn for_each_class_name<'a>(&'a self, f: &mut impl FnMut(&'a str)) {
        match self.raw_kind() {
            TypeKind::Benevolent(inner)
            | TypeKind::ListShape(inner)
            | TypeKind::NonEmptyShape(inner)
            | TypeKind::NextIndexShape(inner, _)
            | TypeKind::KeyedList(inner, _)
            | TypeKind::TemplateParam(_, inner)
            | TypeKind::ClassNameLiteral(inner, _)
            | TypeKind::EnumCase(inner, _)
            | TypeKind::DqlBuilder(inner, _)
            | TypeKind::ExactClass(inner)
            | TypeKind::OpenNever(inner, _) => inner.for_each_class_name(f),
            TypeKind::Subtracted(base, removed) => {
                base.for_each_class_name(f);
                removed.for_each_class_name(f);
            }
            TypeKind::UnsealedShape(unsealed) => {
                unsealed.shape.for_each_class_name(f);
                unsealed.key.for_each_class_name(f);
                unsealed.value.for_each_class_name(f);
            }
            TypeKind::Named(s) => {
                if !is_keyword_type(s) && !s.is_empty() {
                    f(s.as_str());
                }
            }

            TypeKind::Nullable(inner) => inner.for_each_class_name(f),

            TypeKind::Union(types) | TypeKind::Intersection(types) => {
                for t in types {
                    t.for_each_class_name(f);
                }
            }

            TypeKind::Generic(g) => {
                if !is_keyword_type(&g.name) && !g.name.is_empty() {
                    f(g.name.as_str());
                }
                for a in &g.args {
                    a.for_each_class_name(f);
                }
            }

            TypeKind::Array(inner) => inner.for_each_class_name(f),

            TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => {
                for e in entries {
                    e.value_type.for_each_class_name(f);
                }
            }

            TypeKind::Callable(c) => {
                for p in &c.params {
                    p.type_hint.for_each_class_name(f);
                }
                if let Some(ret) = &c.return_type {
                    ret.for_each_class_name(f);
                }
            }

            TypeKind::ClassString(inner) => {
                if let Some(t) = inner {
                    t.for_each_class_name(f);
                }
            }

            TypeKind::InterfaceString(inner) => {
                if let Some(t) = inner {
                    t.for_each_class_name(f);
                }
            }

            TypeKind::KeyOf(inner) | TypeKind::ValueOf(inner) => {
                inner.for_each_class_name(f);
            }

            TypeKind::IndexAccess(base, index) => {
                base.for_each_class_name(f);
                index.for_each_class_name(f);
            }

            TypeKind::Conditional(c) => {
                c.condition.for_each_class_name(f);
                c.then_type.for_each_class_name(f);
                c.else_type.for_each_class_name(f);
            }

            TypeKind::StaticType(s, args) | TypeKind::ThisType(s, args) => {
                if !s.is_empty() {
                    f(s.as_str());
                }
                if let Some(class) = args {
                    for arg in late_bound_args(class) {
                        arg.for_each_class_name(f);
                    }
                }
            }

            TypeKind::Recursive(recursive) => recursive.body.for_each_class_name(f),

            TypeKind::Literal(_) | TypeKind::Raw(_) | TypeKind::IntRange(_, _) => {}
            TypeKind::HasMethod(_) | TypeKind::HasProperty(_) | TypeKind::Recursion(_) => {}
        }
    }

    /// Recursive helper for [`top_level_class_names`].
    ///
    /// Only descends through union, intersection, and nullable
    /// wrappers. Does not recurse into generic args, callable
    /// params/return, shapes, class-string inner types, etc.
    fn collect_top_level_class_names(&self, names: &mut Vec<String>) {
        match self.kind() {
            TypeKind::Named(s)
                if !is_keyword_type(s)
                    && !s.is_empty()
                    && !names.iter().any(|n| n == s.as_str()) =>
            {
                names.push(s.to_string());
            }

            TypeKind::Nullable(inner) => inner.collect_top_level_class_names(names),

            TypeKind::Union(types) | TypeKind::Intersection(types) => {
                for t in types {
                    t.collect_top_level_class_names(names);
                }
            }

            // For generics, only the base name is top-level.
            // `Collection<int, User>` → `["Collection"]`.
            TypeKind::Generic(g)
                if !is_keyword_type(&g.name)
                    && !g.name.is_empty()
                    && !names.iter().any(|n| n == g.name.as_str()) =>
            {
                names.push(g.name.to_string());
            }

            TypeKind::StaticType(s, _) | TypeKind::ThisType(s, _)
                if !s.is_empty() && !names.iter().any(|n| n == s.as_str()) =>
            {
                names.push(s.to_string());
            }

            // `User[]` — the inner type is the top-level class.
            TypeKind::Array(inner) => inner.collect_top_level_class_names(names),

            // Shapes, callables, class-string, key-of, value-of,
            // conditionals, literals, int-ranges — no navigable
            // top-level class name.
            _ => {}
        }
    }
}

/// The constant half of a `self::NAME` reference, or `None` for any other
/// name.
fn self_constant_name(name: &str) -> Option<&str> {
    let prefix = name.get(..6)?;
    prefix
        .eq_ignore_ascii_case("self::")
        .then(|| &name[6..])
        .filter(|constant| !constant.is_empty())
}

/// The constant half of a `static::NAME` reference, or `None` for any other
/// name.
fn static_constant_name(name: &str) -> Option<&str> {
    let prefix = name.get(..8)?;
    prefix
        .eq_ignore_ascii_case("static::")
        .then(|| &name[8..])
        .filter(|constant| !constant.is_empty())
}

/// The reference a `static::NAME` constant becomes once late static binding
/// is resolved by `lsb`: `Foo::NAME` when it lands on exactly `Foo`, and
/// `static(Foo)::NAME` when it lands on `Foo` or a subclass.  `None` when
/// it lands on something that is not one class (an intersection receiver).
fn bind_static_constant(
    replacement: &PhpType,
    lsb: LsbBinding<'_>,
    constant: &str,
) -> Option<String> {
    if let Some(whole) = lsb.whole_type() {
        return match whole.kind() {
            TypeKind::Named(class) if matches!(lsb, LsbBinding::Exact(_)) => {
                Some(format!("{class}::{constant}"))
            }
            _ => None,
        };
    }
    if let LsbBinding::Fixed = lsb {
        return qualify_self_constant(replacement, constant);
    }
    let text = match lsb.bound_over(replacement) {
        Some(bound) => super::late_static_member_text(&bound, constant),
        None => super::late_static_member_text(replacement.base_name()?, constant),
    };
    Some(text)
}

/// `Class::NAME` for the class a `self` replacement names, or `None` when
/// the replacement is not a class.
fn qualify_self_constant(replacement: &PhpType, constant: &str) -> Option<String> {
    let class = match replacement.kind() {
        TypeKind::Named(n) | TypeKind::StaticType(n, _) | TypeKind::ThisType(n, _) => *n,
        TypeKind::Generic(g) => g.name,
        _ => return None,
    };
    Some(format!("{class}::{constant}"))
}

/// The type arguments of the class type a late-bound `static(C<…>)` is
/// bounded over.
fn late_bound_args(class: &PhpType) -> &[PhpType] {
    match class.raw_kind() {
        TypeKind::Generic(g) => &g.args,
        _ => &[],
    }
}

/// The class type `name<…>` with `map` applied to each of `class`'s type
/// arguments.
fn late_bound_args_with(class: &PhpType, name: Atom, map: &dyn Fn(&PhpType) -> PhpType) -> PhpType {
    PhpType::generic_atom(name, late_bound_args(class).iter().map(map).collect())
}

/// `class` with `map` applied to its type arguments, keeping its name.
fn map_late_bound(class: &PhpType, map: &dyn Fn(&PhpType) -> PhpType) -> PhpType {
    match class.raw_kind() {
        TypeKind::Generic(g) => late_bound_args_with(class, g.name, map),
        _ => class.clone(),
    }
}

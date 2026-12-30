//! Iterable element/key type extraction from a class's generic
//! annotations (`@extends Collection<int, User>`,
//! `@implements IteratorAggregate<int, User>`), plus
//! [`resolve_expression_type`], a thin wrapper over the unified RHS
//! pipeline.
//!
//! Consumed by the forward walker's foreach/destructuring handling,
//! array-access resolution, and raw type inference.

use std::collections::HashMap;
use std::sync::Arc;

use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::inheritance::ancestry::ClassLoader;

use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ResolvedType};
use crate::util::short_name;

use crate::type_engine::resolver::VarResolutionCtx;

/// Resolve an expression's structured type via the unified pipeline.
///
/// Wraps `resolve_rhs_expression` + `types_joined` into a single
/// `Option<PhpType>`.  Returns `None` when the unified pipeline
/// produces no results or an empty type string.
pub(crate) fn resolve_expression_type<'b>(
    expr: &'b mago_syntax::cst::Expression<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let resolved = super::rhs_resolution::resolve_rhs_expression(expr, ctx);
    if resolved.is_empty() {
        return None;
    }
    Some(ResolvedType::types_joined(&resolved))
}

/// The context pieces deriving an iterable's element and key types needs.
///
/// The derivation is asked for from contexts of different shapes — the
/// forward walker binding a `foreach`, and Blade's `@each` call-site
/// inference asking what one entry of a collection is — so it reads the
/// four pieces both carry rather than either whole context.
pub(crate) struct IterableCtx<'a> {
    pub current_class: &'a ClassInfo,
    pub all_classes: &'a [Arc<ClassInfo>],
    pub class_loader: &'a ResolvedClassLoader<'a>,
    pub resolved_class_cache: Option<&'a crate::virtual_members::ResolvedClassCache>,
}

impl<'a> IterableCtx<'a> {
    pub(crate) fn from_var_ctx(ctx: &'a VarResolutionCtx<'_>) -> Self {
        Self {
            current_class: ctx.current_class,
            all_classes: ctx.file.all_classes,
            class_loader: ctx.file.class_loader,
            resolved_class_cache: ctx.resolved_class_cache,
        }
    }

    /// The pieces a call resolution context carries, with `no_class`
    /// standing in when the call is written outside any class.
    pub(crate) fn from_resolution_ctx(
        ctx: &'a crate::type_engine::resolver::ResolutionCtx<'_>,
        no_class: &'a ClassInfo,
    ) -> Self {
        Self {
            current_class: ctx.current_class.unwrap_or(no_class),
            all_classes: ctx.file.all_classes,
            class_loader: ctx.file.class_loader,
            resolved_class_cache: ctx.resolved_class_cache,
        }
    }
}

/// The type `foreach ($expr as $value)` binds, given the iterable's own
/// resolved type.
///
/// A union yields what any of its members does: `It|ArrayIterator<int,
/// string>` yields the `SplFileInfo` the class declares as well as the
/// `string`.  A member that yields nothing (a non-iterable alternative)
/// adds nothing.  Otherwise this tries the type's own generic parameters
/// (or, for a tuple-style shape, the union of its positional values), then
/// the generics of the class it names.
pub(crate) fn iteration_value_type(iter_type: &PhpType, ctx: &IterableCtx<'_>) -> Option<PhpType> {
    if let TypeKind::Union(members) = iter_type.kind() {
        let mut values: Vec<PhpType> = Vec::new();
        for value in members
            .iter()
            .filter_map(|member| iteration_value_type(member, ctx))
        {
            if !values.contains(&value) {
                values.push(value);
            }
        }
        return match values.len() {
            0 => None,
            1 => values.pop(),
            _ => Some(PhpType::join_runtime_value_types(values)),
        };
    }
    if let Some(vt) = generic_traversal_value_type(iter_type, ctx.class_loader) {
        return Some(vt);
    }
    if let Some(vt) = iter_type.iterable_element_type() {
        return Some(vt);
    }
    if let Some(et) = resolve_iterable_element_via_class(iter_type, ctx)
        && !is_unsubstituted_template_param(&et)
    {
        return Some(et);
    }
    if let TypeKind::Intersection(members) = iter_type.kind() {
        return intersection_iteration_value_type(members, ctx);
    }
    None
}

/// What iterating an intersection yields.
///
/// Every member describes the same value, so the one that spells out its
/// elements (`Collection&iterable<User>`) answers for all of them; a
/// member's class only fills in when none does.
pub(crate) fn intersection_iteration_value_type(
    members: &[PhpType],
    ctx: &IterableCtx<'_>,
) -> Option<PhpType> {
    members
        .iter()
        .find_map(PhpType::iterable_element_type)
        .or_else(|| {
            members.iter().find_map(|member| {
                resolve_iterable_element_via_class(member, ctx)
                    .filter(|et| !is_unsubstituted_template_param(et))
            })
        })
}

/// The type `foreach ($expr as $key => $value)` binds `$key` to, given
/// the iterable's own resolved type.
///
/// `None` only when nothing about the value resolves to an iterable at
/// all; a type that resolves but names no key type answers with the whole
/// key domain PHP allows, and the caller falls back to the same.
pub(crate) fn iteration_key_type(iter_type: &PhpType, ctx: &IterableCtx<'_>) -> Option<PhpType> {
    if let Some((Some(kt), _)) = declared_traversal_of_generic(iter_type, ctx.class_loader) {
        return Some(kt);
    }
    // As for the value, the member that spells its keys out answers.
    if let TypeKind::Intersection(members) = iter_type.kind() {
        return members
            .iter()
            .filter(|member| member.iterable_element_type().is_some())
            .chain(members.iter())
            .find_map(|member| iteration_key_type(member, ctx));
    }
    if let Some(kt) = key_domain(iter_type) {
        // Benevolent when part of the domain is ours rather than the
        // array's: holding a `substr($key, …)` to the `int` branch of a
        // union we invented is a false positive.  `is_type_compatible`
        // implements that half; the union still narrows like any other.
        return Some(if iter_type.has_open_key_domain() {
            PhpType::benevolent(kt)
        } else {
            kt
        });
    }
    let key_type = resolve_iterable_key_via_class(iter_type, ctx)?;
    (!is_unsubstituted_template_param(&key_type)).then_some(key_type)
}

/// `ty` with every object member replaced by the `iterable<K, V>` its
/// class's `Iterator`/`IteratorAggregate` ancestry says it iterates as, or
/// `None` when no member needs it.
///
/// A generic class's own arguments follow its template list, not the
/// `<TKey, TValue>` convention a positional reading assumes: `Coll<string>`
/// declared `@implements IteratorAggregate<int, T>` iterates as
/// `iterable<int, string>`, and a class with no arguments at all names
/// neither.  Arrays, `iterable` and the traversal interfaces themselves
/// already follow the convention and are left alone.
pub(crate) fn iteration_view(ty: &PhpType, ctx: &IterableCtx<'_>) -> Option<PhpType> {
    let view = |member: &PhpType| -> Option<PhpType> {
        let name = match member.kind() {
            TypeKind::Named(name) => name.as_str(),
            TypeKind::Generic(generic) => generic.name.as_str(),
            _ => return None,
        };
        if crate::php_type::is_array_like_name(name)
            || crate::php_type::is_builtin_non_class_type(name)
            || matches!(
                short_name(name),
                "Traversable" | "Iterator" | "IteratorAggregate" | "Generator"
            )
        {
            return None;
        }
        let value = iteration_value_type(member, ctx)?;
        let key = iteration_key_type(member, ctx).unwrap_or_else(PhpType::mixed);
        Some(PhpType::generic("iterable", vec![key, value]))
    };
    match ty.kind() {
        TypeKind::Union(members) => {
            let views: Vec<Option<PhpType>> = members.iter().map(view).collect();
            views.iter().any(Option::is_some).then(|| {
                PhpType::union(
                    views
                        .into_iter()
                        .zip(members.iter())
                        .map(|(view, member)| view.unwrap_or_else(|| member.clone()))
                        .collect(),
                )
            })
        }
        TypeKind::Nullable(inner) => view(inner).map(PhpType::nullable),
        _ => view(ty),
    }
}

/// The key domain of an iterable, widening the shapes that name only a
/// value type to every key PHP allows.
///
/// [`PhpType::iterable_key_type`] answers `int` for `array<T>`, `T[]` and
/// bare `array`, which is the useful guess when reading one element out of
/// a sequential array but wrong for a `foreach`: an array whose docblock
/// says nothing about its keys can hand out string keys just as well, and
/// binding only the `int` half reports every one of them as a mismatch.
/// A `list<T>` is not open — it promises `int` keys — and a spelled-out
/// key type is reported verbatim.
fn key_domain(ty: &PhpType) -> Option<PhpType> {
    match ty.kind() {
        TypeKind::Nullable(inner) => key_domain(inner),
        // Member-wise, so a union that mixes an open member with a
        // spelled-out one keeps what the latter said.
        TypeKind::Union(members) => {
            let keys: Vec<PhpType> = members.iter().filter_map(key_domain).collect();
            match keys.len() {
                0 => None,
                1 => keys.into_iter().next(),
                _ => Some(PhpType::join_runtime_value_types(keys)),
            }
        }
        // A shape spells out every key it has, so iterating it hands out
        // exactly those (`'psr-4'|'classmap'`), which is what lets a
        // comparison on the key pick out the entry being visited.  A
        // class-constant key other than `Foo::class` is only known by its
        // spelling, not its value.
        TypeKind::ArrayShape(entries, _)
            if !entries.is_empty()
                && !entries.iter().any(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(crate::php_type::is_opaque_shape_key)
                }) =>
        {
            Some(crate::php_type::evaluate_key_of(ty))
        }
        _ if ty.has_open_key_domain() => {
            Some(PhpType::union(vec![PhpType::int(), PhpType::string()]))
        }
        _ => ty.iterable_key_type(),
    }
}

/// The `(key, value)` a generic class type iterates as, read from what the
/// class and its ancestors declare.
///
/// A generic's own arguments follow the class's template list, not the
/// `<TKey, TValue>` iteration convention: `SplObjectStorage<Order, int>`
/// iterates as `Iterator<int, Order>`, while its `ArrayAccess` side is the
/// one keyed by `Order`.  So when the class says how it traverses
/// (`@implements Iterator<…>`, `IteratorAggregate<…>` or `Traversable<…>`,
/// or the `@return` of its `current()` or `getIterator()`), that answers
/// with the generic's arguments substituted in, and a class that inherits
/// its traversal answers with its parent's, under the arguments its
/// `@extends` gives that parent.  Only a class none of this says anything
/// about leaves the positional reading to the caller.  A single-argument
/// binding names the value alone.
fn declared_traversal_of_generic(
    iter_type: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<(Option<PhpType>, PhpType)> {
    let generic = match iter_type.kind() {
        TypeKind::Generic(generic) => generic,
        TypeKind::Nullable(inner) => return declared_traversal_of_generic(inner, class_loader),
        _ => return None,
    };
    let name = generic.name.as_str();
    if crate::php_type::is_array_like_name(name) || crate::php_type::is_builtin_non_class_type(name)
    {
        return None;
    }
    let class = class_loader(Fqn::new(name))?;
    if class.template_params.len() != generic.args.len() {
        return None;
    }
    let subs: HashMap<String, PhpType> = class
        .template_params
        .iter()
        .map(|param| param.to_string())
        .zip(generic.args.iter().cloned())
        .collect();
    declared_traversal_of_class(&class, &subs, iter_type, class_loader)
}

/// How an object of `iterated`, which is `class` or a subclass of it,
/// iterates going by what `class` and its ancestors declare.  `subs` says
/// what `class`'s own templates are bound to.
fn declared_traversal_of_class(
    class: &ClassInfo,
    subs: &HashMap<String, PhpType>,
    iterated: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<(Option<PhpType>, PhpType)> {
    let mut level: Option<(Arc<ClassInfo>, HashMap<String, PhpType>)> = None;
    for _ in 0..crate::types::MAX_INHERITANCE_DEPTH {
        let (class, subs) = match &level {
            Some((class, subs)) => (class.as_ref(), subs),
            None => (class, subs),
        };
        if let Some(traversal) = own_traversal(class, subs, iterated, class_loader) {
            return Some(traversal);
        }
        let parent_name = class.parent_class.as_ref()?;
        let parent = crate::class_lookup::load_ancestor(&class.fqn(), parent_name, class_loader)?;
        let mut parent_subs = crate::inheritance::build_substitution_map(class, &parent, subs);
        // A generic parent extended without arguments iterates as whatever
        // its templates are bounded by, which says nothing.
        if parent_subs.is_empty() && !parent.template_params.is_empty() {
            return None;
        }
        crate::inheritance::fill_template_bounds(&parent, &mut parent_subs);
        level = Some((parent, parent_subs));
    }
    None
}

/// [`declared_traversal_of_class`] for what `class` itself declares.
fn own_traversal(
    class: &ClassInfo,
    subs: &HashMap<String, PhpType>,
    iterated: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<(Option<PhpType>, PhpType)> {
    let binding = class
        .implements_generics
        .iter()
        .chain(class.extends_generics.iter())
        .find(|(bound, _)| is_traversal_name(short_name(bound)));
    if let Some((_, args)) = binding {
        return match args.as_slice() {
            [value] => Some((None, value.substitute(subs))),
            [key, value, ..] => Some((Some(key.substitute(subs)), value.substitute(subs))),
            [] => None,
        };
    }
    // An interface that is itself a traversal (`SeekableIterator<int, T>`)
    // hands its arguments on to the one it extends.
    for (name, args) in &class.implements_generics {
        let Some(iface) = class_loader(Fqn::new(name)) else {
            continue;
        };
        if iface.template_params.is_empty() || !is_transitive_iterable(&iface, class_loader) {
            continue;
        }
        let args: Vec<PhpType> = args.iter().map(|arg| arg.substitute(subs)).collect();
        let traversal = PhpType::generic_atom(iface.fqn(), args);
        if let Some(found) = declared_traversal_of_generic(&traversal, class_loader) {
            return Some(found);
        }
    }
    // A type that says nothing (a native `mixed`, left without a `@return`)
    // leaves the answer to the ancestors.
    let returned = |method: &str| {
        let ty = class.get_method_ci(method)?.return_type.as_ref()?;
        (!ty.is_mixed()).then(|| ty.substitute(subs).replace_self_with_type(iterated))
    };
    if let Some(value) = returned("current")
        && class_directly_implements(class, class_loader, "Iterator")
    {
        // `key()` is `null` only past the end, which a loop never reaches.
        let key = returned("key").map(|key| key.non_null_type().unwrap_or(key));
        return Some((key, value));
    }
    let iterator = returned("getIterator")?;
    if !class_directly_implements(class, class_loader, "IteratorAggregate") {
        return None;
    }
    if let TypeKind::Generic(generic) = iterator.kind()
        && is_traversal_name(short_name(&generic.name))
    {
        let args = generic.args.as_slice();
        return Some((
            iterable_key_arg(args).cloned(),
            iterable_value_arg(args)?.clone(),
        ));
    }
    // An aggregate that hands back itself says nothing.
    (iterator != *iterated)
        .then(|| declared_traversal_of_generic(&iterator, class_loader))
        .flatten()
}

/// The value a generic class type iterates as, when the class declares
/// its traversal binding.  See [`declared_traversal_of_generic`].
pub(crate) fn generic_traversal_value_type(
    iter_type: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    declared_traversal_of_generic(iter_type, class_loader).map(|(_, value)| value)
}

/// Resolve the element type of an iterable via class inheritance.
///
/// When the iterable type is a bare class name (e.g. `OrderProductCollection`),
/// this resolves it to `ClassInfo`, merges the full inheritance chain, and
/// extracts the element type from `@extends` / `@implements` generics using
/// [`extract_iterable_element_type_from_class`].
pub(crate) fn resolve_iterable_element_via_class(
    iter_type: &PhpType,
    ctx: &IterableCtx<'_>,
) -> Option<PhpType> {
    resolve_iterable_slot_via_class(iter_type, ctx, extract_iterable_element_type_from_class)
}

/// Resolve the iterable **key** type from a class's `implements_generics`
/// / `extends_generics`.  Mirrors [`resolve_iterable_element_via_class`].
pub(crate) fn resolve_iterable_key_via_class(
    iter_type: &PhpType,
    ctx: &IterableCtx<'_>,
) -> Option<PhpType> {
    resolve_iterable_slot_via_class(iter_type, ctx, extract_iterable_key_type_from_class)
}

/// The type `extract` reads off the fully merged class an iterable type
/// names, with an unsubstituted template parameter replaced by its bound.
fn resolve_iterable_slot_via_class(
    iter_type: &PhpType,
    ctx: &IterableCtx<'_>,
    extract: fn(&ClassInfo, ClassLoader<'_>) -> Option<PhpType>,
) -> Option<PhpType> {
    // Accept bare class names, whether or not wrapped in `Nullable` (e.g.
    // `?SimpleXMLElement`, the return type of `SimpleXMLElement::children()`).
    // `base_name` unwraps `Nullable`/`Generic` to the underlying class name.
    // Bare generic types like `Collection<int, User>` are handled by the
    // caller's own generic extraction, so this only needs the name for the
    // `class_loader` fallback below; `type_hint_to_classes_typed` handles
    // the full (possibly nullable) type itself.
    let class_name = iter_type.base_name()?;

    let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
        iter_type,
        &ctx.current_class.fqn(),
        ctx.all_classes,
        ctx.class_loader,
    );
    let merged = |cls: &ClassInfo| {
        crate::virtual_members::resolve_class_fully_maybe_cached(
            cls,
            ctx.class_loader,
            ctx.resolved_class_cache,
        )
    };

    if classes.is_empty() {
        // Try direct class loader as fallback (handles FQN names).
        let cls = (ctx.class_loader)(Fqn::new(class_name))?;
        return extract(&merged(&cls), ctx.class_loader);
    }

    classes.iter().find_map(|cls| {
        let merged = merged(cls);
        let ty = extract(&merged, ctx.class_loader)?;
        // When the extracted type is an unsubstituted template parameter
        // (e.g. `TModel`), resolve it through the class's template bounds
        // (e.g. `@template TModel of BlogAuthor` → `BlogAuthor`).
        Some(template_bound(&ty, &merged).unwrap_or(ty))
    })
}

/// The bound a class declares for `ty`, when `ty` is one of the class's
/// own template parameters (`@template TModel of BlogAuthor` → `BlogAuthor`).
fn template_bound(ty: &PhpType, class: &ClassInfo) -> Option<PhpType> {
    let name = ty.base_name()?;
    if !class
        .template_params
        .iter()
        .any(|p| p.as_ref() as &str == name)
    {
        return None;
    }
    class
        .template_param_bounds
        .get(&crate::atom::atom(name))
        .cloned()
}

/// Check whether a `PhpType` looks like an unsubstituted template
/// parameter (e.g. `TValue`, `TKey`, `TModel`).  These are bare named
/// types whose name starts with `T` followed by an uppercase letter
/// and are not known PHP built-in types.
pub(crate) fn is_unsubstituted_template_param(ty: &PhpType) -> bool {
    let name = match ty.kind() {
        TypeKind::Named(n) => n.as_str(),
        _ => return false,
    };
    let bytes = name.as_bytes();
    bytes.len() >= 2 && bytes[0] == b'T' && bytes[1].is_ascii_uppercase()
}

/// Known interface/class names whose generic parameters describe
/// iteration types in PHP's `foreach`.
const ITERABLE_IFACE_NAMES: &[&str] = &[
    "Iterator",
    "IteratorAggregate",
    "Traversable",
    "ArrayAccess",
    "Enumerable",
];

/// Extract the iterable **value** (element) type from a class's generic
/// annotations.
///
/// When a collection class like `UserCollection` has
/// `@extends Collection<int, User>` or
/// `@implements IteratorAggregate<int, User>`, this
/// function returns `Some("User")`.
///
/// Reads the generic annotations first (see [`declared_iterable_arg`]),
/// then falls back to the `current()` / `offsetGet()` return types.
///
/// Returns `None` when no generic iterable annotation is found or
/// when the element type is a scalar (scalars have no completable
/// members).
pub(crate) fn extract_iterable_element_type_from_class(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if let Some(value) = overriding_iterator_slot(class, class_loader, IterSlot::Value) {
        return Some(value);
    }
    if let Some(value) = declared_iterable_arg(class, class_loader, iterable_value_arg) {
        return Some(value);
    }

    if let Some(value) = aggregate_iteration_slot(class, class_loader, IterSlot::Value) {
        return Some(value);
    }

    // 3. Fall back to the `current()` return type when the class
    //    implements `Iterator` directly (not `IteratorAggregate`) without
    //    a generic annotation. `SimpleXMLElement` is the prototypical
    //    example: it implements `Iterator` with `current(): static`, so
    //    iterating it yields instances of the iterated class itself.
    // 4. Otherwise fall back to the `offsetGet()` return type (see
    //    [`declared_method_return`]).
    declared_method_return(class, class_loader, "Iterator", "current")
        .or_else(|| declared_method_return(class, class_loader, "ArrayAccess", "offsetGet"))
}

/// The value an offset read (`$obj[$key]`) of an instance of `class`
/// yields.
///
/// The same as [`extract_iterable_element_type_from_class`], except that
/// without a generic annotation the `offsetGet()` return type wins over
/// `current()`: the read invokes `offsetGet`, which need not agree with
/// what iteration yields. `SimpleXMLElement` iterates as `static` but
/// reads an attribute or child that may be missing as `static|null`.
pub(crate) fn extract_offset_value_type_from_class(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if let Some(value) = declared_iterable_arg(class, class_loader, iterable_value_arg) {
        return Some(value);
    }
    if let Some(value) = aggregate_iteration_slot(class, class_loader, IterSlot::Value) {
        return Some(value);
    }
    declared_method_return(class, class_loader, "ArrayAccess", "offsetGet")
        .or_else(|| declared_method_return(class, class_loader, "Iterator", "current"))
}

/// The declared return type of `method` when `class` implements `iface`
/// without a usable generic annotation (e.g. an unbound `@template`
/// self-reference, or no docblock generics at all), with `static` read on
/// an instance of `class` itself and a template of `class`'s own
/// (`Generator::current()` returns `TYield`) read as its bound.
fn declared_method_return(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    iface: &str,
    method: &str,
) -> Option<PhpType> {
    if !class_directly_implements(class, class_loader, iface) {
        return None;
    }
    let return_type = class.get_method(method)?.return_type.as_ref()?;
    Some(resolve_own_template_arg(return_type, class).replace_self_declared(&class.fqn()))
}

/// Select the generic argument that describes the iterated **value** type.
///
/// Iterable generics follow the `<TKey, TValue>` convention, so the value
/// is the *second* argument whenever two or more are present. This matters
/// for the SPL wrapper iterators
/// (`IteratorIterator`/`FilterIterator`/`AppendIterator`), which add a
/// third `TIterator` argument: `@extends FilterIterator<int, SplFileInfo,
/// \Iterator<int, SplFileInfo>>` has its value type (`SplFileInfo`) in the
/// middle, not last. With a single argument (e.g. `IteratorAggregate<User>`)
/// that lone argument is the value. Returns `None` for an empty list.
fn iterable_value_arg(args: &[PhpType]) -> Option<&PhpType> {
    if args.len() >= 2 {
        Some(&args[1])
    } else {
        args.last()
    }
}

/// Select the generic argument that describes the iterated **key** type:
/// the first of a `<TKey, TValue>` pair. A lone argument names the value,
/// so there is no key to read.
fn iterable_key_arg(args: &[PhpType]) -> Option<&PhpType> {
    if args.len() >= 2 { args.first() } else { None }
}

/// The iterable argument `pick` selects from a class's generic
/// annotations, with the class's own template parameters resolved to
/// their bounds.
///
/// Checks, in order of priority:
/// 1. `implements_generics` for known iterable interfaces,
/// 2. `implements_generics` for interfaces that transitively extend one
///    (e.g. `TypedCollection` extends `IteratorAggregate`),
/// 3. `extends_generics` for any parent with generic type args, common
///    for collection subclasses like `@extends Collection<int, User>`.
fn declared_iterable_arg(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    pick: fn(&[PhpType]) -> Option<&PhpType>,
) -> Option<PhpType> {
    let usable = |args: &[PhpType]| {
        let arg = resolve_own_template_arg(pick(args)?, class).replace_self_declared(&class.fqn());
        (!is_unbounded_template_placeholder(&arg)).then_some(arg)
    };
    let is_known = |name: &str| ITERABLE_IFACE_NAMES.contains(&short_name(name));

    let generics = &class.implements_generics;
    generics
        .iter()
        .filter(|(name, _)| is_known(name))
        .find_map(|(_, args)| usable(args))
        .or_else(|| {
            generics
                .iter()
                .filter(|(name, args)| !is_known(name) && pick(args).is_some())
                .filter(|(name, _)| {
                    class_loader(Fqn::new(name))
                        .is_some_and(|iface| is_transitive_iterable(&iface, class_loader))
                })
                .find_map(|(_, args)| usable(args))
        })
        .or_else(|| {
            class
                .extends_generics
                .iter()
                .find_map(|(_, args)| usable(args))
        })
}

/// Resolve a generic argument that references the class's own `@template`
/// parameter (e.g. `T` in `@implements ArrayAccess<int, T>` declared on a
/// class with `@template T of SomeBound`) to its upper bound.
///
/// `implements_generics` / `extends_generics` store a class's generic
/// annotations exactly as written; when an annotation references the same
/// class's own template parameter (rather than a concrete type or a
/// parent's template parameter, which are substituted elsewhere), nothing
/// else resolves it. Without this, the raw template name (e.g. `"T"`)
/// would leak through as if it were a real, unrelated class name.
fn resolve_own_template_arg(value: &PhpType, class: &ClassInfo) -> PhpType {
    if class.template_params.is_empty() {
        return value.clone();
    }
    let subs: HashMap<String, PhpType> = class
        .template_params
        .iter()
        .map(|param| {
            let bound = class
                .template_param_bounds
                .get(param)
                .cloned()
                .unwrap_or_else(PhpType::mixed);
            (param.to_string(), bound)
        })
        .collect();
    let bound = value.substitute(&subs);
    // `TYield|null` of an unbounded template is any value at all.
    if bound.contains_mixed() {
        PhpType::mixed()
    } else {
        bound
    }
}

/// Check whether a generic argument is an unbounded template parameter
/// that was substituted with `mixed` as a fallback (no explicit
/// `@implements`/`@extends` generic annotation was given).
///
/// Interfaces like `Iterator<TKey, TValue>` propagate their template
/// params through `@template-extends Traversable<TKey, TValue>` even when
/// the implementing class never annotates concrete types; in that case
/// the merge falls back to substituting each param with `mixed` (see
/// `resolve_class_fully_inner` in `virtual_members/resolve.rs`). Treating
/// that placeholder as a "found" element type would shadow the callers'
/// more precise `current()`/`key()` fallbacks.
fn is_unbounded_template_placeholder(ty: &PhpType) -> bool {
    matches!(ty.kind(), TypeKind::Named(name) if name.eq_ignore_ascii_case("mixed"))
}

/// Check whether `class`, or an ancestor reached by walking the `extends`
/// chain, implements `<iface_name>` — either directly or through an
/// interface that transitively extends it.
///
/// The transitive check matters for SPL classes like `DirectoryIterator`,
/// which declare `implements SeekableIterator` (and `SeekableIterator`
/// extends `Iterator`) rather than naming `Iterator` outright. Without it,
/// the callers' `current()`/`key()` fallbacks never fire for such classes.
fn class_directly_implements(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    iface_name: &str,
) -> bool {
    let implements_here = |class: &ClassInfo| {
        class.interfaces.iter().any(|i| {
            short_name(i).eq_ignore_ascii_case(iface_name)
                || interface_extends_named(i, class_loader, iface_name)
        })
    };

    if implements_here(class) {
        return true;
    }

    let mut visited = std::collections::HashSet::new();
    visited.insert(class.name.to_string());
    let mut parent_name = class.parent_class.as_ref().map(|a| a.to_string());
    while let Some(name) = parent_name {
        if !visited.insert(name.clone()) {
            break;
        }
        let Some(parent) = class_loader(Fqn::new(&name)) else {
            break;
        };
        if implements_here(&parent) {
            return true;
        }
        parent_name = parent.parent_class.as_ref().map(|a| a.to_string());
    }
    false
}

/// Check whether the interface named `iface_name` transitively extends the
/// interface `target` by walking its interface-extends chain.
fn interface_extends_named(
    iface_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
    target: &str,
) -> bool {
    let mut visited = std::collections::HashSet::new();
    interface_extends_named_inner(iface_name, class_loader, target, &mut visited)
}

fn interface_extends_named_inner(
    iface_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
    target: &str,
    visited: &mut std::collections::HashSet<String>,
) -> bool {
    if !visited.insert(iface_name.to_string()) {
        return false;
    }
    let Some(iface) = class_loader(Fqn::new(iface_name)) else {
        return false;
    };
    // Interfaces record the interfaces they extend in `interfaces`, and
    // (for interface-extends-interface with generics) also in
    // `extends_generics`. Interface `parent_class` covers a rare additional
    // extends form. Check every parent name for a match or recurse.
    let parents = iface
        .interfaces
        .iter()
        .map(|i| i.to_string())
        .chain(iface.extends_generics.iter().map(|(n, _)| n.to_string()))
        .chain(iface.parent_class.iter().map(|p| p.to_string()));
    for parent in parents {
        if short_name(&parent).eq_ignore_ascii_case(target) {
            return true;
        }
        if interface_extends_named_inner(&parent, class_loader, target, visited) {
            return true;
        }
    }
    false
}

/// Extract the iterable **key** type from a class's generic annotations.
///
/// Mirrors `extract_iterable_element_type_from_class` but returns the
/// first generic parameter (key) instead of the value argument.  Only
/// returns a key type when the iterable interface has 2+ generic
/// parameters (so `list<User>` returns `None` → fallback to `int`).
pub(in crate::type_engine) fn extract_iterable_key_type_from_class(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if let Some(key) = overriding_iterator_slot(class, class_loader, IterSlot::Key) {
        return Some(key);
    }
    if let Some(key) = declared_iterable_arg(class, class_loader, iterable_key_arg) {
        return Some(key);
    }

    if let Some(key) = aggregate_iteration_slot(class, class_loader, IterSlot::Key) {
        return Some(key);
    }

    // A single-argument traversal binding (`IteratorAggregate<User>`)
    // names the value alone, which leaves the key `mixed` unless the
    // class's own `key()` says more.
    let value_only_traversal = class
        .implements_generics
        .iter()
        .any(|(name, args)| args.len() == 1 && is_traversal_name(short_name(name)));

    // 3. Fall back to the `key()` return type when the class implements
    //    `Iterator` directly without a generic annotation. Mirrors the
    //    `current()` fallback in `extract_iterable_element_type_from_class`.
    if class_directly_implements(class, class_loader, "Iterator")
        && let Some(method) = class.get_method("key")
        && let Some(return_type) = &method.return_type
        && !(value_only_traversal
            && (is_unsubstituted_template_param(return_type)
                || is_unbounded_template_placeholder(return_type)))
    {
        return Some(resolve_own_template_arg(return_type, class).replace_self(&class.fqn()));
    }

    // A Traversable's keys are whatever its iterator yields, not limited
    // to the `int|string` an array allows.
    (value_only_traversal || class_directly_implements(class, class_loader, "Traversable"))
        .then(PhpType::mixed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IterSlot {
    Key,
    Value,
}

/// The key or value an aggregate iterates as when the class overrides an
/// inherited `getIterator()` without binding any generics of its own:
/// `foreach` calls the override, so the generics the parent bound describe
/// an iterator that is no longer used.  An override whose type says
/// nothing (a bare `Generator`) iterates as `mixed`.
///
/// `CarbonPeriod extends DatePeriod` is the shape: `DatePeriod` iterates
/// `DateTimeInterface`, the override yields Carbon instances.
fn overriding_iterator_slot(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    slot: IterSlot,
) -> Option<PhpType> {
    class.parent_class.as_ref()?;
    let own = class_loader(Fqn::new(&class.fqn()))?;
    let declares_override = own
        .methods
        .iter()
        .any(|m| m.name.eq_ignore_ascii_case("getIterator"));
    if !declares_override
        || !own.implements_generics.is_empty()
        || !own.extends_generics.is_empty()
        || !class_directly_implements(class, class_loader, "IteratorAggregate")
    {
        return None;
    }
    // A generic iterator named without its arguments (`Generator`) says
    // nothing about what it yields.
    let bare_generic = own
        .methods
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case("getIterator"))
        .and_then(|m| m.return_type.as_ref())
        .filter(|ty| matches!(ty.unwrap_nullable().kind(), TypeKind::Named(_)))
        .and_then(|ty| ty.unwrap_nullable().base_name().map(str::to_string))
        .and_then(|name| class_loader(Fqn::new(&name)))
        .is_some_and(|iterator| !iterator.template_params.is_empty());
    if bare_generic {
        return Some(PhpType::mixed());
    }
    Some(aggregate_iteration_slot(class, class_loader, slot).unwrap_or_else(PhpType::mixed))
}

/// The key or value an `IteratorAggregate` iterates as, read from the
/// declared return type of its `getIterator()`, for a class that does not
/// bind the interface's generics itself.
///
/// `foreach` over an aggregate iterates whatever `getIterator()` hands
/// back, so the answer is that type's own iteration type, followed through
/// as many aggregates as it takes to reach an `Iterator`.  An aggregate
/// whose iterator leads back to itself says nothing, and neither does a
/// `mixed` placeholder left by the unbound stub generics; both answer
/// `None` so the caller's own fallbacks still get their turn.
fn aggregate_iteration_slot(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    slot: IterSlot,
) -> Option<PhpType> {
    let mut visited = std::collections::HashSet::new();
    aggregate_iteration_slot_inner(class, class_loader, slot, &mut visited)
        .filter(|ty| !is_unbounded_template_placeholder(ty))
}

fn aggregate_iteration_slot_inner(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    slot: IterSlot,
    visited: &mut std::collections::HashSet<String>,
) -> Option<PhpType> {
    if !visited.insert(class.fqn().to_string())
        || !class_directly_implements(class, class_loader, "IteratorAggregate")
    {
        return None;
    }
    let iterator = class
        .get_method("getIterator")?
        .return_type
        .as_ref()?
        .replace_self_declared(&class.fqn());
    let iterator = match iterator.kind() {
        TypeKind::Nullable(inner) => (*inner).clone(),
        _ => iterator,
    };

    if let Some((key, value)) = declared_traversal_of_generic(&iterator, class_loader) {
        return match slot {
            IterSlot::Key => key,
            IterSlot::Value => Some(value),
        };
    }
    if let TypeKind::Generic(generic) = iterator.kind() {
        // `iterable<V>`, `Traversable<K, V>`, `Generator<K, V, …>` and the
        // like follow the `<TKey, TValue>` convention.
        let args = generic.args.as_slice();
        return match slot {
            IterSlot::Key => iterable_key_arg(args).cloned(),
            IterSlot::Value => iterable_value_arg(args).cloned(),
        };
    }

    let name = iterator.base_name()?;
    let inner = class_loader(Fqn::new(name))?;
    if visited.contains(&inner.fqn().to_string()) {
        return None;
    }
    let inner = crate::virtual_members::resolve_class_fully_maybe_cached(
        &inner,
        class_loader,
        crate::virtual_members::active_resolved_class_cache(),
    );
    if class_directly_implements(&inner, class_loader, "IteratorAggregate") {
        let pick = match slot {
            IterSlot::Key => iterable_key_arg,
            IterSlot::Value => iterable_value_arg,
        };
        return declared_iterable_arg(&inner, class_loader, pick)
            .or_else(|| aggregate_iteration_slot_inner(&inner, class_loader, slot, visited));
    }
    match slot {
        IterSlot::Key => extract_iterable_key_type_from_class(&inner, class_loader),
        IterSlot::Value => extract_iterable_element_type_from_class(&inner, class_loader),
    }
}

/// Whether `short` names one of the interfaces whose generic arguments
/// describe how `foreach` traverses the object.
fn is_traversal_name(short: &str) -> bool {
    matches!(short, "Iterator" | "IteratorAggregate" | "Traversable")
}

/// Check whether an interface transitively extends a known iterable
/// interface (e.g. `TypedCollection extends IteratorAggregate`).
fn is_transitive_iterable(iface: &ClassInfo, class_loader: &ResolvedClassLoader<'_>) -> bool {
    let mut visited = std::collections::HashSet::new();
    is_transitive_iterable_inner(iface, class_loader, &mut visited)
}

fn is_transitive_iterable_inner(
    iface: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    visited: &mut std::collections::HashSet<String>,
) -> bool {
    // Recurse through a parent name, guarding against cyclic hierarchies.
    let recurse = |name: &str, visited: &mut std::collections::HashSet<String>| -> bool {
        if !visited.insert(name.to_string()) {
            return false;
        }
        class_loader(Fqn::new(name))
            .is_some_and(|parent| is_transitive_iterable_inner(&parent, class_loader, visited))
    };

    // Check direct interfaces, then recurse into any that are not
    // themselves a known iterable so a two-hop ancestor is still found.
    for parent in &iface.interfaces {
        if ITERABLE_IFACE_NAMES.contains(&short_name(parent)) {
            return true;
        }
        if recurse(parent, visited) {
            return true;
        }
    }
    // Check extends_generics for the interface-extends-interface pattern.
    for (name, _) in &iface.extends_generics {
        if ITERABLE_IFACE_NAMES.contains(&short_name(name)) {
            return true;
        }
        if recurse(name, visited) {
            return true;
        }
    }
    // Check parent class (interfaces use `parent_class` for extends).
    if let Some(ref parent_name) = iface.parent_class {
        if ITERABLE_IFACE_NAMES.contains(&short_name(parent_name)) {
            return true;
        }
        if recurse(parent_name, visited) {
            return true;
        }
    }
    false
}

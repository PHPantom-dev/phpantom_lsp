//! Type-hint resolution to concrete `ClassInfo` values.
//!
//! This module contains the logic for mapping parsed [`PhpType`] values
//! (as they appear in return types, property annotations, and PHPDoc
//! tags) to resolved `ClassInfo` values that the completion, hover, and
//! definition engines can work with.
//!
//! Split from [`crate::type_engine::resolver`] for navigability.  The entry
//! point is [`type_hint_to_classes_typed`], which maps a parsed [`PhpType`]
//! to all matching `ClassInfo` values (handles unions, intersections,
//! generics, `self`/`static`/`$this`, nullable types, object shapes, and
//! type alias expansion).
//!
//! Type aliases themselves are expanded by [`super::aliases`].

use std::collections::HashMap;
use std::sync::Arc;

use super::aliases::resolve_type_alias_typed;
use crate::atom::atom;
use crate::class_lookup::{ResolvedClassLoader, find_or_load_resolved};
use crate::laravel;
use crate::php_type::{PhpType, TypeKind, is_builtin_non_class_type, is_keyword_type};
use crate::type_engine::variable::resolution::class_template_markers;
use crate::types::*;
use crate::util::short_name;
use crate::virtual_members;

/// Look up the class the resolved `name` names and return its declaration
/// as written, with no generic substitution applied.
///
/// `name` is exactly the FQN it spells: a bare `Node` is the global class,
/// never a same-named class of the namespace the lookup happens in.
///
/// Callers that want the *type* `name` denotes (with unsupplied
/// `@template` parameters erased to their bounds) want
/// [`type_hint_to_classes_typed`] instead.  This entry point is for the
/// few callers that bind those parameters themselves and therefore need
/// the parameter names still standing in the member signatures.
pub(crate) fn lookup_class_declaration(
    name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Arc<ClassInfo>> {
    find_or_load_resolved(name, all_classes, class_loader)
}

/// Map a parsed [`PhpType`] to all matching `ClassInfo` values.
///
/// Handles:
///   - Nullable types: `?Foo` → strips `?`, resolves `Foo`
///   - Union types: `A|B|C` → resolves each part independently
///   - Intersection types: `A&B` → resolves each part independently
///   - Generic types: `Collection<int, User>` → resolves `Collection`,
///     then applies generic substitution (`TKey→int`, `TValue→User`)
///   - `self` / `static` / `$this` → owning class
///   - Scalar/built-in types (`int`, `string`, `bool`, `float`, `array`,
///     `void`, `null`, `mixed`, `never`, `object`, `callable`, `iterable`,
///     `false`, `true`) → skipped (not class types)
///
/// Each resolvable class-like part is returned as a separate entry.
///
/// Callers that start with a raw type string should parse it with
/// `PhpType::parse()` first.
pub(crate) fn type_hint_to_classes_typed(
    ty: &PhpType,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<Arc<ClassInfo>> {
    type_hint_to_classes_typed_depth(ty, owning_class_name, all_classes, class_loader, 0, false)
}

/// [`type_hint_to_classes_typed`] for a method's *return* type hint.
///
/// A returned collection is one Eloquent actually produced, so — unlike a
/// parameter, property, or `@var` hint resolved through the plain
/// entry point above — it is safe to swap the declared
/// `Illuminate\Database\Eloquent\Collection<…, TModel>` for the model's
/// custom collection class (see
/// [`laravel::try_swap_custom_collection`]). Resolving a value the
/// caller merely declared as the base collection to the narrower
/// subclass would be an over-claim: the caller may have built a plain
/// collection itself.
pub(crate) fn type_hint_to_classes_typed_returned(
    ty: &PhpType,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<Arc<ClassInfo>> {
    type_hint_to_classes_typed_depth(ty, owning_class_name, all_classes, class_loader, 0, true)
}

/// Type `hint` as the classes it names, or as a bare type string when it
/// names none.
///
/// The fallback is what keeps a non-class type alive: `list<Rule>`,
/// `int`, and a class name nothing can load all reach it, and dropping
/// them would leave the subject untyped rather than typed by something
/// that simply is not a loadable class.
pub(crate) fn resolved_types_for_hint(
    hint: crate::php_type::PhpType,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<crate::types::ResolvedType> {
    let hint = if laravel::has_model_type_operator(&hint) && !owning_class_name.is_empty() {
        laravel::expand_model_type(
            &hint.resolve_self_refs_bounded(owning_class_name, None),
            class_loader,
        )
    } else {
        laravel::expand_model_type(&hint, class_loader)
    };
    let classes = type_hint_to_classes_typed(&hint, owning_class_name, all_classes, class_loader);
    if classes.is_empty() {
        vec![crate::types::ResolvedType::from_type_string(hint)]
    } else {
        crate::types::ResolvedType::from_classes_with_hint(classes, hint)
    }
}

/// `ty` with each template of `markers` it names by its bare name known by
/// its bound.  One that already carries a bound keeps it: a check may have
/// narrowed it, or it may be a method's own template of the same name.
fn bind_bare_templates(ty: &PhpType, markers: &HashMap<String, PhpType>) -> PhpType {
    match ty.raw_kind() {
        TypeKind::TemplateParam(..) => ty.clone(),
        TypeKind::Named(name) => markers.get(name.as_str()).unwrap_or(ty).clone(),
        _ => ty.map_children(&|child| bind_bare_templates(child, markers)),
    }
}

/// Inner implementation with a recursion depth guard to prevent
/// infinite loops from circular type aliases.
///
/// `produced` is true only when `ty` is a method's return type hint (see
/// [`type_hint_to_classes_typed_returned`]); it is threaded unchanged
/// through every recursive call so a union/generic-arg member nested
/// inside a return type is still treated as returned.
fn type_hint_to_classes_typed_depth(
    ty: &PhpType,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    depth: u8,
    produced: bool,
) -> Vec<Arc<ClassInfo>> {
    if depth > MAX_ALIAS_DEPTH {
        return vec![];
    }

    match ty.kind() {
        // ── Leniency / shape / keyed-list / template / unsealed / exact-value markers
        // Unreachable via `kind()`, which sees through every marker,
        // but the arms keep this match exhaustive over the type language.
        // A reference to a recursive type only stands inside its body.
        TypeKind::UnsealedShape(_) | TypeKind::Recursive(_) | TypeKind::Recursion(_) => vec![],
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
        | TypeKind::Subtracted(inner, _) => type_hint_to_classes_typed_depth(
            inner,
            owning_class_name,
            all_classes,
            class_loader,
            depth,
            produced,
        ),
        // ── Nullable → unwrap inner ────────────────────────────────
        TypeKind::Nullable(inner) => type_hint_to_classes_typed_depth(
            inner,
            owning_class_name,
            all_classes,
            class_loader,
            depth,
            produced,
        ),

        // ── Union type ─────────────────────────────────────────────
        TypeKind::Union(members) => {
            let mut results: Vec<Arc<ClassInfo>> = Vec::new();
            let mut generic_members = Vec::new();
            for member in members {
                let resolved = type_hint_to_classes_typed_depth(
                    member,
                    owning_class_name,
                    all_classes,
                    class_loader,
                    depth,
                    produced,
                );
                if matches!(member.kind(), TypeKind::Generic(_)) {
                    // Different arguments can instantiate the same class with
                    // different members. FQN-only deduplication loses a branch.
                    if !generic_members.contains(&member) {
                        generic_members.push(member);
                        results.extend(resolved);
                    }
                } else {
                    ClassInfo::extend_unique_arc(&mut results, resolved);
                }
            }
            results
        }

        // ── Intersection type ──────────────────────────────────────
        TypeKind::Intersection(members) => {
            let mut results: Vec<Arc<ClassInfo>> = Vec::new();
            for member in members {
                let resolved = type_hint_to_classes_typed_depth(
                    member,
                    owning_class_name,
                    all_classes,
                    class_loader,
                    depth,
                    produced,
                );
                ClassInfo::extend_unique_arc(&mut results, resolved);
            }
            results
        }

        // ── Object shape ───────────────────────────────────────────
        TypeKind::ObjectShape(entries) => {
            // The synthetic class stands in for no class of its own, so a
            // `self` in a property type names the owning class, exactly as a
            // bare `self` would (see `resolve_named_type`).
            let self_fqn = if !owning_class_name.is_empty()
                && entries.iter().any(|e| e.value_type.contains_bare_self())
            {
                find_or_load_resolved(owning_class_name, all_classes, class_loader).map(|c| c.fqn())
            } else {
                None
            };
            let properties = SharedVec::from_vec(
                entries
                    .iter()
                    .map(|e| {
                        let type_hint = match &self_fqn {
                            Some(fqn) => e.value_type.replace_bare_self(fqn),
                            None => e.value_type.clone(),
                        };
                        Arc::new(PropertyInfo {
                            name: atom(&e.key.clone().unwrap_or_default()),
                            name_offset: 0,
                            type_hint: Some(type_hint),
                            type_is_inferred: false,
                            native_type_hint: None,
                            accepted_type: None,
                            description: None,
                            is_static: false,
                            visibility: Visibility::Public,
                            set_visibility: None,
                            deprecation_message: None,
                            deprecated_replacement: None,
                            see_refs: Vec::new(),
                            is_readonly: false,
                            doc_readonly: DocReadonly::No,
                            is_virtual: true,
                            is_write_only: false,
                            has_hooks: false,
                            get_assertions: Box::default(),
                            source: None,
                        })
                    })
                    .collect(),
            );

            vec![Arc::new(ClassInfo {
                name: atom("__object_shape"),
                properties,
                ..ClassInfo::default()
            })]
        }

        TypeKind::StaticType(s, _) | TypeKind::ThisType(s, _) => resolve_named_type(
            s,
            &[],
            owning_class_name,
            all_classes,
            class_loader,
            depth,
            produced,
        ),

        // ── Named type (class name, keyword, or alias) ─────────────
        TypeKind::Named(name) => resolve_named_type(
            name,
            &[],
            owning_class_name,
            all_classes,
            class_loader,
            depth,
            produced,
        ),

        // ── Generic type ───────────────────────────────────────────
        TypeKind::Generic(g) => {
            if matches!(
                g.name.as_str(),
                "builder-of" | "collection-of" | "factory-of" | "relation-of"
            ) {
                let bound = if owning_class_name.is_empty() {
                    ty.clone()
                } else {
                    ty.resolve_self_refs_bounded(owning_class_name, None)
                };
                let expanded = laravel::expand_model_type(&bound, class_loader);
                if &expanded != ty {
                    return type_hint_to_classes_typed_depth(
                        &expanded,
                        owning_class_name,
                        all_classes,
                        class_loader,
                        depth + 1,
                        produced,
                    );
                }
            }
            resolve_named_type(
                &g.name,
                &g.args,
                owning_class_name,
                all_classes,
                class_loader,
                depth,
                produced,
            )
        }

        // ── Closure signature (`Closure(int): string`) ─────────────
        // An instance of the `Closure` class whatever its signature.
        TypeKind::Callable(c) if c.is_closure() => resolve_named_type(
            "Closure",
            &[],
            owning_class_name,
            all_classes,
            class_loader,
            depth,
            produced,
        ),

        // ── Array slice (T[]) ──────────────────────────────────────
        // Not a class type itself; skip.
        TypeKind::Array(_)
        | TypeKind::ArrayShape(..)
        | TypeKind::Callable(_)
        | TypeKind::ClassString(_)
        | TypeKind::InterfaceString(_)
        | TypeKind::KeyOf(_)
        | TypeKind::ValueOf(_)
        | TypeKind::IntRange(..)
        | TypeKind::IndexAccess(..)
        | TypeKind::Literal(_)
        | TypeKind::Conditional { .. }
        | TypeKind::HasMethod(_)
        | TypeKind::HasProperty(_)
        | TypeKind::Raw(_) => vec![],
    }
}

/// `classes`, followed by what a trait or interface among them requires of
/// the classes using or implementing it.
///
/// A type naming a trait (`self` in the trait's own body, or the trait's
/// name that `self` was replaced with) describes an instance of a class
/// using it, so it is the trait and its `@phpstan-require-*` classes at
/// once.  The same holds for an interface carrying
/// `@phpstan-require-extends`.  [`ResolvedType::from_classes_with_hint`]
/// reads the result back as that intersection.
pub(crate) fn with_trait_requirements(
    mut classes: Vec<Arc<ClassInfo>>,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<Arc<ClassInfo>> {
    if let [only] = classes.as_slice()
        && matches!(only.kind, ClassLikeKind::Trait | ClassLikeKind::Interface)
    {
        let required = crate::type_engine::trait_context::trait_required_classes(
            only,
            all_classes,
            class_loader,
        );
        for cls in required {
            ClassInfo::push_unique_arc(&mut classes, cls);
        }
    }
    classes
}

/// Resolve a named type (with optional generic args) to `ClassInfo`.
///
/// Handles `self`/`static`/`$this`/`parent`, type alias expansion,
/// template parameter bound fallback, and class lookup with generic
/// substitution.
fn resolve_named_type(
    name: &str,
    generic_args: &[PhpType],
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    depth: u8,
    produced: bool,
) -> Vec<Arc<ClassInfo>> {
    // ── Fast reject: built-in scalar/pseudo types can never resolve
    //    to a class and are never type aliases. ──────────────────────
    if is_builtin_non_class_type(name) {
        return vec![];
    }

    // ── Type alias resolution ──────────────────────────────────────
    // A generic alias takes the arguments (`Pair<int, string>`).  Copying
    // them is left to the rare name that is one.
    let alias_use = if generic_args.is_empty()
        || !super::aliases::names_type_alias(name, owning_class_name, all_classes)
    {
        PhpType::named(atom(name))
    } else {
        PhpType::generic_atom(atom(name), generic_args.to_vec())
    };
    if let Some(alias_type) =
        resolve_type_alias_typed(&alias_use, owning_class_name, all_classes, class_loader)
    {
        return type_hint_to_classes_typed_depth(
            &alias_type,
            owning_class_name,
            all_classes,
            class_loader,
            depth + 1,
            produced,
        );
    }

    // ── self / static / $this ──────────────────────────────────────
    // These names come from pre-parsed PhpType values; PHP treats them
    // case-insensitively (e.g. `Self::`, `STATIC::` are valid).
    if matches!(
        name.to_ascii_lowercase().as_str(),
        "self" | "static" | "$this"
    ) {
        if !generic_args.is_empty() {
            // `self<RuleError>` → rewrite to `OwningClass<RuleError>`.
            let rewritten = PhpType::generic(owning_class_name, generic_args.to_vec());
            return type_hint_to_classes_typed_depth(
                &rewritten,
                owning_class_name,
                all_classes,
                class_loader,
                depth,
                produced,
            );
        }
        return find_or_load_resolved(owning_class_name, all_classes, class_loader)
            .map(|cls| with_trait_requirements(vec![cls], all_classes, class_loader))
            .unwrap_or_default();
    }

    // ── parent ─────────────────────────────────────────────────────
    // Case-insensitive to match PHP behaviour (`Parent::`, `PARENT::` are valid).
    if name.eq_ignore_ascii_case("parent") {
        let parent_name = find_or_load_resolved(owning_class_name, all_classes, class_loader)
            .and_then(|c| c.parent_class);
        if let Some(parent) = parent_name {
            return find_or_load_resolved(&parent, all_classes, class_loader)
                .into_iter()
                .collect();
        }
        return vec![];
    }

    // ── Resolve static/self/$this inside generic arguments ────────
    let resolved_generic_args: Vec<PhpType>;
    let generic_args: &[PhpType] = if generic_args.iter().any(|a| a.is_self_ref()) {
        resolved_generic_args = generic_args
            .iter()
            .map(|arg| {
                if arg.is_self_ref() {
                    PhpType::named(atom(owning_class_name))
                } else {
                    arg.clone()
                }
            })
            .collect();
        &resolved_generic_args
    } else {
        generic_args
    };

    let owner_cell: std::cell::OnceCell<Option<Arc<ClassInfo>>> = std::cell::OnceCell::new();
    let owner = || {
        owner_cell
            .get_or_init(|| find_or_load_resolved(owning_class_name, all_classes, class_loader))
            .as_deref()
    };

    // ── Template parameter of the owning class ─────────────────────
    // A template in scope shadows a class of the same name (`@template T`
    // beside a global `trait T`), so it is consulted before the lookup.
    // Its bound stands in for it; an unbounded one names no class.
    if generic_args.is_empty()
        && !name.contains('\\')
        && !owning_class_name.is_empty()
        && let Some(owner) = owner()
        && owner.template_params.iter().any(|p| p.as_str() == name)
    {
        return match owner.template_param_bounds.get(&atom(name)) {
            Some(bound) => type_hint_to_classes_typed_depth(
                bound,
                owning_class_name,
                all_classes,
                class_loader,
                depth + 1,
                produced,
            ),
            None => vec![],
        };
    }

    // The same inside the arguments: a `Box<T>` read on the owner holds
    // whatever the owner's `T` is known to be.
    let bounded_args: Vec<PhpType>;
    let may_name_template = |name: &str| !name.contains('\\') && !is_keyword_type(name);
    let generic_args: &[PhpType] = if !owning_class_name.is_empty()
        && generic_args
            .iter()
            .any(|arg| arg.contains_name_matching(&may_name_template))
        && let Some(owner) = owner()
        && !owner.template_params.is_empty()
        && let markers = class_template_markers(owner)
        && !markers.is_empty()
    {
        bounded_args = generic_args
            .iter()
            .map(|arg| bind_bare_templates(arg, &markers))
            .collect();
        &bounded_args
    } else {
        generic_args
    };

    match lookup_class_declaration(name, all_classes, class_loader) {
        Some(cls) => {
            // ── Eloquent custom collection swapping ────────────────
            // Only for a returned type hint — see
            // `type_hint_to_classes_typed_returned`.
            let cls = if produced {
                laravel::try_swap_custom_collection(
                    cls,
                    name,
                    generic_args,
                    all_classes,
                    class_loader,
                )
            } else {
                cls
            };

            // A type hint that names a generic class without arguments
            // (`@var ItemCollection $items`, a bare parameter or return
            // type) still has to answer member lookups.  Erase every
            // unsupplied template parameter to its declared default, then
            // to the bound its `@template` declares (`@template TModel of
            // Item` → `Item`), or `mixed` when it declares neither. This
            // keeps a member typed `TModel` concrete instead of leaking the
            // parameter's own name, matching the treatment that
            // `new ItemCollection()` already gets.
            //
            // A hint naming the enclosing class is left alone: inside its
            // own body a class's `@template` parameters are in scope, and
            // a member typed `TModel` means the caller's binding, not the
            // bound.  `self`/`static` already return the class unerased
            // above, and a name that resolves back to the same class is
            // the same reference spelled out.
            let erased_args: Vec<PhpType>;
            let generic_args: &[PhpType] = if generic_args.is_empty()
                && !cls.template_params.is_empty()
                && !cls.fqn().eq_ignore_ascii_case(owning_class_name)
            {
                erased_args = crate::inheritance::default_type_args(&cls);
                &erased_args
            } else {
                generic_args
            };

            // Apply generic substitution if the type hint carried generic
            // arguments and the class has template parameters of its own
            // to substitute, or inherits them from a generic parent it
            // never bound (a custom Eloquent builder specialised to its
            // model).
            let generic = !generic_args.is_empty()
                && (!cls.template_params.is_empty()
                    || crate::inheritance::is_extends_only_generic_rebindable(
                        &cls,
                        generic_args.len(),
                        class_loader,
                    ));
            // A Drupal field item list or item is asked about once.
            let drupal = (!generic && !generic_args.is_empty())
                .then(|| {
                    crate::drupal::field_items::field_type_hint(&cls, generic_args, class_loader)
                })
                .flatten();
            if generic || drupal.is_some() {
                let generic_arg_strings: Vec<String> =
                    generic_args.iter().map(|a| a.to_string()).collect();
                vec![virtual_members::resolve_class_for_field_type_hint(
                    &cls,
                    class_loader,
                    &generic_arg_strings,
                    generic_args,
                    |current| {
                        let asked = drupal.filter(|_| std::ptr::eq(current, Arc::as_ptr(&cls)));
                        asked.or_else(|| {
                            crate::drupal::field_items::field_type_hint(
                                current,
                                generic_args,
                                class_loader,
                            )
                        })
                    },
                )]
            } else {
                with_trait_requirements(vec![cls], all_classes, class_loader)
            }
        }
        None => {
            // ── Template parameter bound fallback ──────────────────
            // For a template name that got namespace-qualified on the way.
            let short = short_name(name);
            if let Some(owner) = owner()
                && owner.template_params.iter().any(|p| p.as_str() == short)
                && let Some(bound) = owner.template_param_bounds.get(&atom(short))
            {
                return type_hint_to_classes_typed_depth(
                    bound,
                    owning_class_name,
                    all_classes,
                    class_loader,
                    depth + 1,
                    produced,
                );
            }

            // ── stdClass fallback ──────────────────────────────────
            if short == "stdClass" {
                return vec![Arc::new(ClassInfo {
                    name: atom("stdClass"),
                    ..ClassInfo::default()
                })];
            }

            vec![]
        }
    }
}

//! Trait resolution: merging trait members into classes.
//!
//! This module handles `use Trait` statements, trait composition, alias/precedence
//! declarations, and generic trait substitution. It also includes Laravel-specific
//! convention-based factory trait detection.

use std::collections::HashMap;
use std::sync::Arc;

use crate::atom::{Atom, atom};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::laravel::{
    declared_model_factory, extends_eloquent_model, inherit_model_trait_metadata,
    inherit_model_trait_methods, is_has_factory_trait, model_to_factory_fqn,
};
use crate::php_type::PhpType;
use crate::types::{ClassInfo, MAX_TRAIT_DEPTH, MethodInfo};
use crate::virtual_members::{
    TransformFingerprint, intern_transformed_method, intern_transformed_property,
};

use super::generics::{
    apply_substitution_to_method, apply_substitution_to_property, bind_template_args,
    fill_template_bounds, late_bound_rebase_key, method_has_bare_self,
    method_has_late_bound_generic, method_references_params, property_references_params,
    rebase_late_bound_returns, replace_bare_self_in_method,
};
use super::{MergeDedup, TraitContext, enrich_method_arc_from_ancestor, late_bound_rebind};

/// Merge all traits used by a class into its method/property/constant lists.
///
/// Walks the class's `used_traits`, recursively resolves trait composition,
/// applies alias/precedence declarations, and handles generic trait substitution
/// via `@use Trait<Type>` annotations.
///
/// **Precedence:** `insteadof` declarations exclude trait methods; `as` declarations
/// create aliases or change visibility. When a child class overrides a trait method,
/// the child's version is never merged (dedup check prevents it).
///
/// **Generics:** If the trait has `@template` parameters and the class declares
/// `@use Trait<Type>`, a substitution map is built and applied to all trait
/// members. Convention-based fallbacks (e.g., Laravel's `HasFactory` → derived
/// factory FQN) are attempted when no explicit `@use` generics are present.
pub(crate) fn merge_traits_into(
    merged: &mut ClassInfo,
    trait_names: &[Atom],
    ctx: &TraitContext<'_>,
    class_loader: &ResolvedClassLoader<'_>,
    depth: u32,
    dedup: &mut MergeDedup,
    self_type: &PhpType,
) {
    if depth > MAX_TRAIT_DEPTH {
        return;
    }

    for trait_name in trait_names {
        let trait_info = if let Some(t) = class_loader(Fqn::new(trait_name)) {
            t
        } else {
            continue;
        };

        inherit_model_trait_metadata(merged, &trait_info, depth, class_loader);

        // Build a substitution map for this trait if the using class
        // declared `@use TraitName<Type1, Type2>` and the trait has
        // `@template` parameters.
        let mut trait_subs = build_trait_substitution_map(&trait_info, ctx.use_generics);

        // ── HasFactory: the called class's own factory ───────────
        // `HasFactory::factory()` asks `static::newFactory()`, then the
        // naming convention for `static::class`
        // (e.g. `App\Models\User` → `Database\Factories\UserFactory`).
        // A `@use HasFactory<X>` written on an ancestor documents the
        // ancestor only, so a subclass that inherits the trait gets its
        // own factory and keeps the ancestor's binding only when it has
        // none.  An explicit binding on the class itself is kept.
        if (trait_subs.is_empty() || ctx.ancestor.is_some())
            && !trait_info.template_params.is_empty()
            && is_has_factory_trait(trait_name)
            && extends_eloquent_model(merged, class_loader)
        {
            let factory_fqn = declared_model_factory(merged, class_loader)
                .unwrap_or_else(|| model_to_factory_fqn(&merged.fqn()));
            if class_loader(Fqn::new(&factory_fqn)).is_some() {
                for param in &trait_info.template_params {
                    trait_subs.insert(param.to_string(), PhpType::named(atom(&factory_fqn)));
                }
            }
        }

        // ── Template bound fallback ─────────────────────────────
        // When a class uses a generic trait without `@use` generics
        // and no convention-based provider filled the map, fall back
        // to the template parameter bounds (e.g. `@template T of object`
        // → `object`) so inherited methods don't leak raw template names.
        fill_template_bounds(&trait_info, &mut trait_subs);

        // Recursively merge traits used by this trait (trait composition).
        // The sub-trait's own `@use` generics (from the trait's docblock)
        // apply, not the outer class's, but they may name this trait's
        // template parameters (`@use CollectionTrait<TValue>`), so bind
        // those to what the outer `@use` supplied first.
        if !trait_info.used_traits.is_empty() {
            let substituted_use_generics: Vec<(Atom, Vec<PhpType>)> = if trait_subs.is_empty() {
                trait_info.use_generics.clone()
            } else {
                trait_info
                    .use_generics
                    .iter()
                    .map(|(name, args)| {
                        (
                            *name,
                            args.iter().map(|arg| arg.substitute(&trait_subs)).collect(),
                        )
                    })
                    .collect()
            };
            merge_traits_into(
                merged,
                &trait_info.used_traits,
                &TraitContext {
                    use_generics: &substituted_use_generics,
                    precedences: &trait_info.trait_precedences,
                    aliases: &trait_info.trait_aliases,
                    ancestor: ctx.ancestor,
                },
                class_loader,
                depth + 1,
                dedup,
                self_type,
            );
        }

        // Walk the `parent_class` (extends) chain so that interface
        // inheritance is resolved.  For example, `BackedEnum extends
        // UnitEnum` — loading `BackedEnum` alone would miss `UnitEnum`'s
        // members (`cases()`, `$name`) unless we follow the chain here.
        // The same depth counter is shared to prevent infinite loops.
        let mut current = trait_info.clone();
        let mut parent_depth = depth;
        while let Some(ref parent_name) = current.parent_class {
            parent_depth += 1;
            if parent_depth > MAX_TRAIT_DEPTH {
                break;
            }
            let parent = if let Some(p) =
                crate::class_lookup::load_ancestor(&current.fqn(), parent_name, class_loader)
            {
                p
            } else {
                break;
            };

            // Also follow the parent's own used_traits.
            if !parent.used_traits.is_empty() {
                merge_traits_into(
                    merged,
                    &parent.used_traits,
                    &TraitContext {
                        use_generics: &parent.use_generics,
                        precedences: &parent.trait_precedences,
                        aliases: &parent.trait_aliases,
                        ancestor: ctx.ancestor,
                    },
                    class_loader,
                    parent_depth + 1,
                    dedup,
                    self_type,
                );
            }

            dedup.merge_visible_members(&parent, merged);

            current = parent;
        }

        // Template parameter names substituted for this trait, used to
        // decide per member whether substitution would change anything.
        // Empty when the trait is non-generic, in which case members
        // below keep their shared `Arc` / skip the substitution walk.
        let sub_keys: Vec<String> = if trait_subs.is_empty() {
            Vec::new()
        } else {
            trait_subs.keys().cloned().collect()
        };
        let fp_sub = TransformFingerprint::new(Some(&trait_subs), None, 0);
        // A `static<…>` a trait method returns is written for the trait's
        // templates and names the class using the trait, so it is
        // re-based onto that class's templates as an inherited one is.
        let rebase = std::cell::OnceCell::new();
        let rebase = |using: &ClassInfo| {
            rebase.get_or_init(|| {
                let rebind = late_bound_rebind(using, &trait_info, class_loader);
                let key = late_bound_rebase_key(using, rebind.as_ref());
                (rebind, key)
            })
        };
        let method_fingerprint = |method: &MethodInfo, using: &ClassInfo| {
            if method_has_late_bound_generic(method) {
                fp_sub.with_context(&rebase(using).1)
            } else {
                fp_sub
            }
        };
        let substitute = |method: &mut MethodInfo, using: &ClassInfo| {
            apply_substitution_to_method(method, &trait_subs);
            if method_has_late_bound_generic(method) {
                rebase_late_bound_returns(
                    method,
                    &trait_info.template_params,
                    rebase(using).0.as_ref(),
                    &trait_subs,
                    using,
                );
            }
        };

        // Merge trait methods — skip if already present.
        // Apply generic substitution if a `@use` mapping exists.
        // Also skip methods excluded by `insteadof` declarations.
        for method in &trait_info.methods {
            // Check if this method from this trait is excluded by an
            // `insteadof` declaration.  For example, if the class has
            // `TraitA::method insteadof TraitB`, then when merging
            // TraitB's methods, `method` should be skipped.
            let excluded = ctx.precedences.iter().any(|p| {
                p.method_name.eq_ignore_ascii_case(&method.name)
                    && p.insteadof
                        .iter()
                        .any(|excluded_trait| excluded_trait == trait_name)
            });
            if excluded {
                continue;
            }

            let needs_sub = method_references_params(method, &sub_keys);
            let key = crate::atom::ascii_lowercase_atom(&method.name);
            if !dedup.methods.insert(key) && !dedup.take_abstract_trait_method(&key, method, merged)
            {
                if let Some(ancestor) = ctx.ancestor
                    && ancestor.get_method(&method.name).is_none()
                {
                    let substituted = needs_sub.then(|| {
                        intern_transformed_method(
                            method,
                            method_fingerprint(method, merged),
                            || {
                                let mut m = (**method).clone();
                                substitute(&mut m, merged);
                                m
                            },
                        )
                    });
                    if let Some(existing) = merged
                        .methods
                        .make_mut()
                        .iter_mut()
                        .find(|m| m.name.eq_ignore_ascii_case(&method.name))
                    {
                        enrich_method_arc_from_ancestor(
                            existing,
                            substituted.as_ref().unwrap_or(method),
                            class_loader,
                        );
                    }
                }
                continue;
            }

            if method.is_abstract {
                dedup.abstract_trait_methods.insert(key);
            }

            // Visibility-only `as` change (no alias name) that applies
            // to this method.  For example, `TraitA::method as protected`
            // changes the visibility of `method` without creating an
            // alias.  The last matching declaration wins.
            let vis_change = ctx
                .aliases
                .iter()
                .filter(|alias| {
                    alias.method_name.eq_ignore_ascii_case(&method.name)
                        && alias.alias.is_none()
                        && alias.trait_name.as_ref().is_none_or(|t| t == trait_name)
                })
                .filter_map(|alias| alias.visibility)
                .next_back();

            // Replace bare `self` with the using class (and its template
            // parameters) so that `self` resolves to the class that
            // imports the trait.
            let needs_bare_self = method_has_bare_self(method);
            if vis_change.is_none() && !needs_sub && !needs_bare_self {
                // Nothing to rewrite: keep the shared `Arc` instead of
                // deep-cloning the trait method into the using class.
                merged.methods.push(Arc::clone(method));
                continue;
            }

            let using: &ClassInfo = merged;
            let build = || {
                let mut method = (**method).clone();
                if let Some(vis) = vis_change {
                    method.visibility = vis;
                }
                if needs_sub {
                    substitute(&mut method, using);
                }
                if needs_bare_self {
                    replace_bare_self_in_method(&mut method, self_type);
                }
                method
            };
            // Substitution-only transforms are identical for every class
            // using the trait with the same generics, so they are shared
            // through the interning store.  Bare-`self` replacement
            // targets the *using* class and visibility aliases are
            // per-class declarations — those copies are genuinely
            // distinct, so they are built directly.
            let transformed = if vis_change.is_none() && !needs_bare_self {
                intern_transformed_method(method, method_fingerprint(method, using), build)
            } else {
                Arc::new(build())
            };
            merged.methods.push(transformed);
        }

        // Merge trait properties — apply substitution, sharing the `Arc`
        // (or the interned transformed copy) as the method loop does.
        for property in &trait_info.properties {
            if !dedup.properties.insert(property.name) {
                continue;
            }
            if !property_references_params(property, &sub_keys) {
                merged.properties.push(Arc::clone(property));
                continue;
            }
            let transformed = intern_transformed_property(property, fp_sub, || {
                let mut p = (**property).clone();
                apply_substitution_to_property(&mut p, &trait_subs);
                p
            });
            merged.properties.push(transformed);
        }

        // Merge trait constants — never transformed, plain `Arc::clone`.
        for constant in &trait_info.constants {
            if !dedup.constants.insert(constant.name) {
                continue;
            }
            merged.constants.push(Arc::clone(constant));
        }

        // Apply `as` alias declarations that create new method names.
        // For example, `TraitB::method as traitBMethod` creates a copy
        // of `method` accessible as `traitBMethod`.
        for alias in ctx.aliases {
            // Only process aliases that have a new name.
            let alias_name = match &alias.alias {
                Some(name) => name,
                None => continue,
            };

            // Check trait name matches (if specified).
            let name_matches = alias.trait_name.as_ref().is_none_or(|t| t == trait_name);
            if !name_matches {
                continue;
            }

            // Find the source method in this trait.
            let source_method = trait_info
                .methods
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(&alias.method_name));
            let source_method = match source_method {
                Some(m) => m,
                None => continue,
            };

            // Skip if an alias with this name already exists.
            let alias_atom = atom(alias_name);
            if !dedup
                .methods
                .insert(crate::atom::ascii_lowercase_atom(alias_name))
            {
                continue;
            }

            let mut aliased = (**source_method).clone();
            aliased.name = alias_atom;
            if let Some(vis) = alias.visibility {
                aliased.visibility = vis;
            }
            if !trait_subs.is_empty() {
                substitute(&mut aliased, merged);
            }
            merged.methods.push(Arc::new(aliased));
        }
    }

    if depth == 0 && !trait_names.is_empty() {
        inherit_model_trait_methods(merged, &dedup.methods, class_loader);
    }
}

/// Build a substitution map for a trait based on `@use` generics and the
/// trait's `@template` parameters.
///
/// If the using class declares `@use HasFactory<UserFactory>` and the
/// trait `HasFactory` has `@template TFactory`, the returned map is
/// `{TFactory => UserFactory}`.
pub(crate) fn build_trait_substitution_map(
    trait_info: &ClassInfo,
    use_generics: &[(Atom, Vec<PhpType>)],
) -> HashMap<String, PhpType> {
    bind_template_args(trait_info, use_generics, &HashMap::new()).unwrap_or_default()
}

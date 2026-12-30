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
use crate::types::{ClassInfo, MAX_TRAIT_DEPTH, MethodInfo, Visibility};
use crate::virtual_members::{
    TransformFingerprint, intern_transformed_method, intern_transformed_property,
};

use super::generics::{
    apply_substitution_to_method, apply_substitution_to_property, bind_template_args,
    fill_template_bounds, late_bound_rebase_key, method_has_bare_self,
    method_has_late_bound_generic, method_references_params, property_references_params,
    rebase_late_bound_returns, replace_bare_self_in_method,
};
use super::{
    MergeDedup, OuterTrait, TraitContext, enrich_method_arc_from_ancestor, late_bound_rebind,
};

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

    let adapted = has_adaptations(ctx);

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
                        outer: None,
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
        let mut renamed: Vec<(&Arc<MethodInfo>, AdaptedMethod)> = Vec::new();
        for method in &trait_info.methods {
            // The visibility `as` gives the method under its own name, or
            // nothing to merge when `insteadof` excludes it.
            let mut vis_change = None;
            if adapted {
                let mut kept = false;
                for name in adapted_methods(method.name, *trait_name, ctx) {
                    if name.renamed {
                        renamed.push((method, name));
                    } else {
                        kept = true;
                        vis_change = name.visibility;
                    }
                }
                if !kept {
                    continue;
                }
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

        // Merge the copies `as` declarations make under a new name.
        // For example, `TraitB::method as traitBMethod` creates a copy
        // of `method` accessible as `traitBMethod`.
        for (method, adaptation) in renamed {
            if !dedup
                .methods
                .insert(crate::atom::ascii_lowercase_atom(&adaptation.name))
            {
                continue;
            }

            let mut aliased = (**method).clone();
            aliased.name = adaptation.name;
            if let Some(vis) = adaptation.visibility {
                aliased.visibility = vis;
            }
            if !trait_subs.is_empty() {
                substitute(&mut aliased, merged);
            }
            merged.methods.push(Arc::new(aliased));
        }

        // Recursively merge traits used by this trait (trait composition),
        // after its own members, which override theirs.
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
                    outer: Some(OuterTrait {
                        name: *trait_name,
                        info: &trait_info,
                        context: ctx,
                    }),
                },
                class_loader,
                depth + 1,
                dedup,
                self_type,
            );
        }
    }

    if depth == 0 && !trait_names.is_empty() {
        inherit_model_trait_methods(merged, &dedup.methods, class_loader);
    }
}

/// A name a trait method ends up under in the class.
struct AdaptedMethod {
    name: Atom,
    /// The visibility an `as` declaration gives it, when one does.
    visibility: Option<Visibility>,
    /// Whether an `as` declaration made this copy under a name of its own.
    renamed: bool,
}

/// Whether any `use` clause between the class and the traits of `ctx` has an
/// `insteadof` or `as` declaration.
fn has_adaptations(ctx: &TraitContext<'_>) -> bool {
    std::iter::successors(Some(ctx), |c| c.outer.map(|outer| outer.context))
        .any(|c| !c.precedences.is_empty() || !c.aliases.is_empty())
}

/// Every name the method `method_name` of the trait `trait_name` has in the
/// class once each `use` clause on the way there has applied its `insteadof`
/// and `as` declarations.
///
/// PHP completes a trait with the methods of the traits it uses before
/// anything uses that trait, so a clause adapts those methods, under the
/// names they have by then, as if the trait declared them.
fn adapted_methods(
    method_name: Atom,
    trait_name: Atom,
    ctx: &TraitContext<'_>,
) -> Vec<AdaptedMethod> {
    let mut names = vec![AdaptedMethod {
        name: method_name,
        visibility: None,
        renamed: false,
    }];
    let mut trait_name = trait_name;
    let mut ctx = ctx;
    loop {
        if !ctx.precedences.is_empty() || !ctx.aliases.is_empty() {
            names = adapt_names(&names, trait_name, ctx);
        }
        let Some(outer) = ctx.outer else {
            return names;
        };
        // The outer trait's own method hides one it gets from a trait.
        names.retain(|n| {
            !outer
                .info
                .methods
                .iter()
                .any(|m| !m.is_abstract && !m.is_virtual && m.name.eq_ignore_ascii_case(&n.name))
        });
        trait_name = outer.name;
        ctx = outer.context;
    }
}

/// Apply the declarations of one `use` clause to the methods the trait
/// `trait_name` brings in under `names`.
fn adapt_names(
    names: &[AdaptedMethod],
    trait_name: Atom,
    ctx: &TraitContext<'_>,
) -> Vec<AdaptedMethod> {
    let mut adapted = Vec::with_capacity(names.len());
    for method in names {
        let mut visibility = method.visibility;
        for alias in ctx.aliases {
            if !alias.method_name.eq_ignore_ascii_case(&method.name)
                || alias.trait_name.is_some_and(|t| t != trait_name)
            {
                continue;
            }
            match &alias.alias {
                Some(name) => adapted.push(AdaptedMethod {
                    name: atom(name),
                    visibility: alias.visibility.or(method.visibility),
                    renamed: true,
                }),
                // The last matching declaration wins.
                None => visibility = alias.visibility.or(visibility),
            }
        }
        // `TraitA::method insteadof TraitB` leaves out TraitB's `method`,
        // but not the copies `as` makes of it.
        let excluded = ctx.precedences.iter().any(|p| {
            p.method_name.eq_ignore_ascii_case(&method.name) && p.insteadof.contains(&trait_name)
        });
        if !excluded {
            adapted.push(AdaptedMethod {
                name: method.name,
                visibility,
                renamed: method.renamed,
            });
        }
    }
    adapted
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

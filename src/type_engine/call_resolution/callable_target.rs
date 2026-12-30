//! Callable target resolution: resolving a call expression string to a
//! `ResolvedCallableTarget` with label, parameters, and return type, used
//! by signature help and named-argument completion.

use std::sync::Arc;

use crate::Backend;
use crate::atom::atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader, find_class_at_offset, resolve_class_keyword};
use crate::inheritance::CallingScope;
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::subject_expr::SubjectExpr;
use crate::type_engine::variable::closure_resolution::{property_read_type_at, with_calling_scope};
use crate::types::*;

use crate::text_position::position_to_offset;
use crate::type_engine::conditional_resolution::TemplateContext;
use crate::type_engine::resolver::{CtxLoaders, FileCtx, ResolutionCtx};

use tower_lsp_server::gen_lsp_types::Position;

use super::OutParamCallee;
use super::called_method::{CalledMethod, virtual_method_for_call};
use super::constant_operands::evaluate_constant_operands;
use super::target_cache::CALLABLE_TARGET_CACHE;

impl Backend {
    /// Bind a method's declaration to one call site: substitute the
    /// method-level `@template` params the arguments decide, then collapse
    /// any conditional left inside the return type against those same
    /// arguments, so signature help and every downstream consumer see a
    /// settled type rather than a raw conditional.
    ///
    /// Returns the bound method together with the template params that
    /// bound to the receiver itself, which the caller records so a later
    /// hop knows they are already spoken for.
    fn bind_method_to_call_site(
        declared: &MethodInfo,
        owner: &ClassInfo,
        called: CalledMethod<'_>,
        args_text: Option<&str>,
        rctx: &ResolutionCtx<'_>,
    ) -> (MethodInfo, crate::atom::AtomMap<Option<PhpType>>) {
        let mut bound = declared.clone();
        let mut self_bound_params = crate::atom::AtomMap::default();

        // A parameter naming the base Eloquent collection of a concrete
        // model is handed that model's own collection, the same rewrite
        // every return type gets.
        let rewrite = |param: &ParameterInfo| {
            param.type_hint.as_ref().and_then(|hint| {
                crate::laravel::replace_eloquent_collections_in_param_type(
                    hint,
                    rctx.file.class_loader,
                )
            })
        };
        if let Some((first, first_hint)) = bound
            .parameters
            .iter()
            .enumerate()
            .find_map(|(i, p)| rewrite(p).map(|hint| (i, hint)))
        {
            let params = bound.parameters.make_mut();
            params[first].type_hint = Some(first_hint);
            for param in params.iter_mut().skip(first + 1) {
                if let Some(hint) = rewrite(param) {
                    param.type_hint = Some(hint);
                }
            }
        }

        let Some(at) = args_text else {
            return (bound, self_bound_params);
        };

        let split_args = crate::text_scan::split_top_level_commas(at);
        let method_subs = Self::build_method_template_subs(owner, called, &split_args, rctx);
        if !method_subs.is_empty() {
            crate::inheritance::apply_substitution_to_method(&mut bound, &method_subs);
            self_bound_params = super::template_subs::self_bound_template_params(
                declared.template_bindings(),
                &declared.parameters,
                &split_args,
                &|tpl| {
                    declared
                        .template_param_bounds()
                        .get(tpl)
                        .or_else(|| owner.template_param_bounds.get(tpl))
                        .cloned()
                },
                &method_subs,
                rctx.file.class_loader,
            );
        }

        if let Some(ret) = bound
            .return_type
            .as_ref()
            .filter(|r| r.contains_conditional())
        {
            let arg_ty_resolver = |t: &str| Self::resolve_arg_text_to_type(t, rctx);
            let default_ty_resolver = |t: &str, namespace: Option<&str>| {
                Self::resolve_arg_text_to_type(t, &rctx.written_in(namespace))
            };
            let tpl = TemplateContext {
                defaults: Some(&method_subs),
                params: bound.template_params(),
                bindings: bound.template_bindings(),
                arg_type_resolver: Some(&arg_ty_resolver),
                default_type_resolver: Some(&default_ty_resolver),
                this_type: None,
                subs: None,
            };
            let evaluated =
                crate::type_engine::type_ops::conditional::evaluate_nested_conditionals_text(
                    ret,
                    &bound.parameters,
                    at,
                    None,
                    crate::type_engine::type_ops::conditional::ConditionalClassContext {
                        calling: rctx.current_class.map(|c| c.fqn().as_str()),
                        declaring: Some(owner.fqn().as_str()),
                        written_class: Some(&|name: &str| rctx.written_names().resolve_class(name)),
                        namespace: bound.default_namespace(),
                    },
                    rctx.file.class_loader,
                    &tpl,
                );
            bound.return_type = Some(evaluated);
        }

        (bound, self_bound_params)
    }

    /// Resolve an instance method base expression + method name to a
    /// [`ResolvedCallableTarget`].
    ///
    /// Resolves `base` to owner classes, merges each via
    /// `resolve_class_fully_with_generics`, and returns the first match
    /// for `method_name`.  `base_text` is the text `base` was parsed from,
    /// when the caller holds it: resolving the text finds a receiver that
    /// is itself a link of a long chain without walking the chain again.
    fn resolve_instance_method_callable(
        base: &SubjectExpr,
        base_text: Option<&str>,
        method_name: &str,
        rctx: &ResolutionCtx<'_>,
        args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        let resolved_types: Vec<ResolvedType> = if base.is_self_like() {
            rctx.current_class
                .map(|c| ResolvedType::from_class(c.clone()))
                .into_iter()
                .collect()
        } else if let Some(base_text) = base_text {
            crate::type_engine::resolver::resolve_target_classes(
                base_text,
                crate::AccessKind::Arrow,
                rctx,
            )
        } else {
            crate::type_engine::resolver::resolve_target_classes_expr(
                base,
                crate::AccessKind::Arrow,
                rctx,
            )
        };

        let mut target = resolved_types
            .iter()
            .find_map(|rt| Self::method_target_on_receiver(rt, method_name, rctx, args_text))
            .or_else(|| {
                // A method a Magento interface lacks is the one of the class
                // `di.xml` prefers for it.
                let backend = rctx.file.backend?;
                resolved_types.iter().find_map(|rt| {
                    let preferred = backend.magento_preferred_method_owner(
                        rt.class_info.as_ref()?,
                        method_name,
                        rctx.file.class_loader,
                        rctx.resolved_class_cache,
                    )?;
                    Self::method_target_on_receiver(
                        &ResolvedType::from_arc(preferred),
                        method_name,
                        rctx,
                        args_text,
                    )
                })
            })?;

        // The call returns nothing only if every receiver that answers it,
        // through the method itself or `__call`, returns nothing.
        if target.native_void && resolved_types.len() > 1 {
            target.native_void = resolved_types.iter().all(|rt| {
                Self::method_target_on_receiver(rt, method_name, rctx, None)
                    .or_else(|| Self::method_target_on_receiver(rt, "__call", rctx, None))
                    .is_none_or(|t| t.native_void)
            });
        }
        Some(target)
    }

    /// The method `method_name` on one resolved receiver type as a
    /// [`ResolvedCallableTarget`], with the receiver's generic arguments
    /// substituted into the method's parameter and return types.
    ///
    /// `None` when the receiver is not a class or has no such method.
    pub(crate) fn method_target_on_receiver(
        rt: &ResolvedType,
        method_name: &str,
        rctx: &ResolutionCtx<'_>,
        args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        let private_owner =
            crate::type_engine::variable::closure_resolution::private_member_owner_at(
                rt.class_info.as_ref()?,
                crate::inheritance::AccessedMember::method(method_name, false),
                rctx,
            );
        let rt = private_owner.as_ref().unwrap_or(rt);
        let owner = Arc::clone(rt.class_info.as_ref()?);

        // Extract generic type arguments from the resolved type
        // string (e.g. `Collection<User>` → `[User]`) so we can
        // substitute class-level template parameters in the
        // method's parameter and return types.
        let generic_args: Vec<PhpType> = match &rt.type_string.kind() {
            TypeKind::Generic(g) => g.args.clone(),
            _ => {
                // When the resolved type has no generic annotation
                // but the class declares template parameters (e.g.
                // `$errors = new Collection()` without `<string>`),
                // fill in declared defaults, then upper bounds or
                // `mixed`. This prevents raw template names like
                // `TValue` from leaking into method parameter and
                // return types.
                if !owner.template_params.is_empty() {
                    crate::inheritance::default_type_args(&owner)
                } else {
                    vec![]
                }
            }
        };

        // ── Callable target cache check ─────────────────────────
        // When args_text is None (argument_count diagnostics),
        // the callable target depends only on the resolved class
        // and method name, not on the specific chain expression.
        // Cache by "FQN::method_lower" so that `$q->where(...)`,
        // `$query->where(...)`, and `Product::query()->where(...)`
        // all share the result.
        //
        // When args_text is Some (type_error diagnostics with
        // method-level template substitution), the result depends
        // on the call-site arguments and cannot be cached this way.
        let method_lower = method_name.to_ascii_lowercase();
        let generic_arg_strings: Vec<String> = generic_args.iter().map(|a| a.to_string()).collect();
        let callable_cache_key = if args_text.is_none() {
            let fqn = owner.fqn();
            let key_str = if generic_arg_strings.is_empty() {
                format!("{}::{}", fqn, method_lower)
            } else {
                let args: Vec<String> = generic_args.iter().map(PhpType::cache_key_text).collect();
                format!("{}<{}>::{}", fqn, args.join(","), method_lower)
            };
            Some(key_str)
        } else {
            None
        };

        if let Some(ref key) = callable_cache_key {
            let cached = CALLABLE_TARGET_CACHE.with(|cell| {
                let borrow = cell.borrow();
                borrow.as_ref().and_then(|map| map.get(key).cloned())
            });
            match cached {
                Some(Some(target)) => return Some(target),
                Some(None) => return None,
                None => {}
            }
        }

        // Always use a fully-resolved class so that inherited
        // docblock types (return types, parameter types,
        // descriptions) are visible in signature help.  The
        // candidate from `resolve_target_classes` may not have
        // gone through `resolve_class_fully` (e.g. bare `new X`
        // instantiation without generics).
        //
        // Use the fused resolve+substitute helper so that the
        // result of `apply_generic_args` is cached under
        // `(FQN, generic_args)`.  For Eloquent Builder<Model>
        // chains where the same generic class appears at dozens
        // of call sites, this avoids re-cloning and
        // re-substituting hundreds of virtual members each time.
        let effective = crate::virtual_members::resolve_class_fully_with_generics(
            &owner,
            rctx.file.class_loader,
            rctx.resolved_class_cache,
            &generic_arg_strings,
            &generic_args,
        );

        if let Some(m) = effective.get_method_ci(&method_lower) {
            // Whether this call site can see the method is not part of the
            // cache key, so a target whose answer depends on it is not
            // cached.
            let site_dependent = reachability_depends_on_call_site(m, &effective);
            if site_dependent
                && let Some(target) =
                    unreachable_method_target(m, &effective, method_name, false, args_text, rctx)
            {
                return Some(target);
            }

            let target =
                Self::method_target_at_call(m, &effective, method_name.into(), args_text, rctx);

            // Store positive result in the callable target cache.
            if !site_dependent && let Some(ref key) = callable_cache_key {
                CALLABLE_TARGET_CACHE.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    if let Some(ref mut map) = *borrow {
                        map.insert(key.clone(), Some(target.clone()));
                    }
                });
            }

            return Some(target);
        }

        // Fall back to the candidate directly — it may contain
        // model-specific members (e.g. Eloquent scope methods
        // injected onto Builder<Model>) that the FQN-keyed
        // cache does not have.
        if let Some(m) = owner.get_method_ci(method_name) {
            let site_dependent = reachability_depends_on_call_site(m, &owner);
            if site_dependent
                && let Some(target) =
                    unreachable_method_target(m, &owner, method_name, false, args_text, rctx)
            {
                return Some(target);
            }

            let target = ResolvedCallableTarget {
                parameters: m.parameters.clone(),
                return_type: m.return_type.clone(),
                reads_func_args: m.reads_func_args,
                binds_named_args: !m.is_virtual,
                no_discard: m.is_no_discard,
                native_void: m.native_return_type.as_ref().is_some_and(PhpType::is_void),
                owner_class: Some(owner.fqn()),
                ..Default::default()
            };

            // Store the owner-candidate fallback in the callable target cache.
            if !site_dependent && let Some(ref key) = callable_cache_key {
                CALLABLE_TARGET_CACHE.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    if let Some(ref mut map) = *borrow {
                        map.insert(key.clone(), Some(target.clone()));
                    }
                });
            }

            return Some(target);
        }

        // Store negative result (method not found) in the cache.
        if let Some(ref key) = callable_cache_key {
            CALLABLE_TARGET_CACHE.with(|cell| {
                let mut borrow = cell.borrow_mut();
                if let Some(ref mut map) = *borrow {
                    map.insert(key.clone(), None);
                }
            });
        }
        None
    }

    /// Resolve a static class reference + method name to a
    /// [`ResolvedCallableTarget`].
    ///
    /// Resolves the class via [`crate::type_engine::resolver::resolve_static_owner_classes`],
    /// merges via `resolve_class_fully`, and looks up `method_name`.  A
    /// `self::` call inside a closure bound to several classes targets the
    /// first of them that declares the method.
    pub(crate) fn resolve_static_method_callable(
        class: &str,
        method_name: &str,
        rctx: &ResolutionCtx<'_>,
        args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        crate::type_engine::resolver::resolve_static_owner_classes(class, rctx)
            .iter()
            .find_map(|owner| {
                Self::static_method_target_on_owner(owner, class, method_name, rctx, args_text)
            })
    }

    /// The method `method_name` on one class a static reference names, as
    /// a [`ResolvedCallableTarget`].
    fn static_method_target_on_owner(
        owner: &ClassInfo,
        class: &str,
        method_name: &str,
        rctx: &ResolutionCtx<'_>,
        args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        if let Some(private_owner) =
            crate::type_engine::variable::closure_resolution::private_member_owner_at(
                owner,
                crate::inheritance::AccessedMember::method(method_name, true),
                rctx,
            )
            .and_then(|private| private.class_info)
        {
            return Self::method_target_of_class(
                &private_owner,
                method_name,
                true,
                rctx,
                args_text,
            );
        }
        // When the class has template params, try to substitute them with
        // concrete types. For `parent::` calls, use the child's @extends
        // generics to get the concrete type arguments. Otherwise fall back
        // to declared defaults, upper bounds, or `mixed`.
        let merged = if !owner.template_params.is_empty() {
            let type_args = if class.eq_ignore_ascii_case("parent") {
                rctx.current_class
                    .and_then(|child| crate::inheritance::extends_type_args(child, owner))
            } else {
                None
            };
            let args = type_args.unwrap_or_else(|| crate::inheritance::default_type_args(owner));
            crate::virtual_members::resolve_class_fully_with_type_args(
                owner,
                rctx.file.class_loader,
                rctx.resolved_class_cache,
                &args,
            )
        } else {
            crate::virtual_members::resolve_class_fully_maybe_cached(
                owner,
                rctx.file.class_loader,
                rctx.resolved_class_cache,
            )
        };

        Self::method_target_of_class(&merged, method_name, true, rctx, args_text)
    }

    /// The method `method_name` on `merged`, a class with everything it
    /// inherits merged in, as a [`ResolvedCallableTarget`].
    fn method_target_of_class(
        merged: &Arc<ClassInfo>,
        method_name: &str,
        is_static: bool,
        rctx: &ResolutionCtx<'_>,
        args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        let m = merged.get_method_ci(method_name)?;

        if reachability_depends_on_call_site(m, merged)
            && let Some(target) =
                unreachable_method_target(m, merged, method_name, is_static, args_text, rctx)
        {
            return Some(target);
        }

        Some(Self::method_target_at_call(
            m,
            merged,
            method_name.into(),
            args_text,
            rctx,
        ))
    }

    /// The [`ResolvedCallableTarget`] of a call that runs `method`, which
    /// is `called` on `class`, a class with everything it inherits merged in.
    fn method_target_at_call(
        method: &MethodInfo,
        class: &ClassInfo,
        called: CalledMethod<'_>,
        args_text: Option<&str>,
        rctx: &ResolutionCtx<'_>,
    ) -> ResolvedCallableTarget {
        let (bound, self_bound_params) =
            Self::bind_method_to_call_site(method, class, called, args_text, rctx);
        ResolvedCallableTarget {
            parameters: bound.parameters.clone(),
            return_type: bound.return_type.clone(),
            reads_func_args: bound.reads_func_args,
            binds_named_args: !method.is_virtual,
            no_discard: bound.is_no_discard,
            native_void: bound
                .native_return_type
                .as_ref()
                .is_some_and(PhpType::is_void),
            owner_class: Some(class.fqn()),
            self_bound_params,
            ..Default::default()
        }
    }

    /// Build a [`ResolvedCallableTarget`] from a resolved [`FunctionInfo`].
    fn function_to_callable(func: &FunctionInfo) -> ResolvedCallableTarget {
        ResolvedCallableTarget {
            parameters: func.parameters.clone(),
            return_type: func.return_type.clone(),
            reads_func_args: func.reads_func_args,
            binds_named_args: !func.from_unbundled_extension,
            no_discard: func.is_no_discard,
            native_void: func
                .native_return_type
                .as_ref()
                .is_some_and(PhpType::is_void),
            global_function: func.namespace.is_none().then_some(func.name),
            overloads: func.overloads.clone(),
            ..Default::default()
        }
    }

    /// Like [`Self::function_to_callable`] but resolves function-level
    /// `@template` parameters from call-site argument text before
    /// building the callable target.  Without this, functions like
    /// `throw_unless($cond)` would report `expects TValue` instead of
    /// the concrete type.
    fn function_to_callable_with_subs(
        func: &FunctionInfo,
        args_text: Option<&str>,
        rctx: &ResolutionCtx<'_>,
    ) -> ResolvedCallableTarget {
        if let Some(at) = args_text
            && !func.template_params.is_empty()
        {
            let split_args: Vec<String> = crate::text_scan::split_top_level_commas(at)
                .into_iter()
                .map(|s| s.to_string())
                .collect();
            let subs = crate::type_engine::variable::rhs_resolution::build_function_template_subs(
                func,
                &split_args,
                None,
                rctx,
            );
            if !subs.is_empty() {
                let parameters: Vec<_> = func
                    .parameters
                    .iter()
                    .map(|p| {
                        let mut param = p.clone();
                        if let Some(ref mut hint) = param.type_hint {
                            *hint = hint.substitute(&subs);
                        }
                        param
                    })
                    .collect();
                return ResolvedCallableTarget {
                    parameters: parameters.into(),
                    return_type: func.return_type.clone(),
                    reads_func_args: func.reads_func_args,
                    binds_named_args: !func.from_unbundled_extension,
                    no_discard: func.is_no_discard,
                    native_void: func
                        .native_return_type
                        .as_ref()
                        .is_some_and(PhpType::is_void),
                    global_function: func.namespace.is_none().then_some(func.name),
                    self_bound_params: super::template_subs::self_bound_template_params(
                        &func.template_bindings,
                        &func.parameters,
                        &split_args.iter().map(String::as_str).collect::<Vec<_>>(),
                        &|tpl| func.template_param_bounds.get(tpl).cloned(),
                        &subs,
                        rctx.file.class_loader,
                    ),
                    ..Default::default()
                };
            }
        }
        Self::function_to_callable(func)
    }

    /// Resolve class name keywords (`self`, `static`, `parent`) to actual
    /// class names in the context of the current class.
    fn resolve_class_name_keyword(class_name: &str, current_class: Option<&ClassInfo>) -> String {
        resolve_class_keyword(class_name, current_class).unwrap_or_else(|| class_name.to_string())
    }

    /// Build a [`ResolvedCallableTarget`] for a constructor call.
    ///
    /// Loads and merges the class, then extracts `__construct` parameters.
    /// When `args_text` is provided, class-level `@template` parameters are
    /// resolved from the call-site argument types and substituted into the
    /// constructor's parameter types.
    ///
    /// For example, given `/** @template T */ class Box { /** @param T $value */ … }`,
    /// calling `new Box(new Gift())` resolves `T` → `Gift` and substitutes it
    /// into the constructor parameters so that type-error diagnostics see
    /// `Gift` instead of the raw `T`.
    ///
    /// `late_bound` is set for `new static`, which may build a subclass.
    fn resolve_constructor_callable(
        class_name: &str,
        late_bound: bool,
        class_loader: &ResolvedClassLoader<'_>,
        cache: &crate::virtual_members::ResolvedClassCache,
        args_text: Option<&str>,
        rctx: &ResolutionCtx<'_>,
    ) -> Option<ResolvedCallableTarget> {
        let ci = class_loader(Fqn::new(class_name))?;
        let merged = crate::virtual_members::resolve_class_fully_cached(&ci, class_loader, cache);
        let ctor = match merged.get_method("__construct") {
            Some(c) => c.clone(),
            // A class with no constructor (and none inherited) accepts any
            // positional arguments without error: PHP silently ignores
            // them. Mark the target so the argument-count diagnostic skips
            // it, while signature help still shows the empty `()`
            // signature. A named argument still throws, but only report it
            // when the class built is the one loaded, and every parent and
            // trait of it loaded, since a missing one may be what declares
            // the constructor. `new self` in a trait builds the class using
            // it, and `new static` may build a subclass with a constructor.
            None => {
                let exact =
                    ci.kind == ClassLikeKind::Class && (!late_bound || ci.is_final_for_types());
                return Some(ResolvedCallableTarget {
                    parameters: crate::types::SharedVec::new(),
                    return_type: None,
                    accepts_any_args: true,
                    binds_named_args: exact
                        && crate::inheritance::ancestors_load(&ci, class_loader),
                    owner_class: Some(ci.fqn()),
                    ..Default::default()
                });
            }
        };

        // Apply class-level template substitutions from the call-site
        // argument types when the constructor has template bindings.
        if let Some(at) = args_text
            && !ctor.template_bindings().is_empty()
        {
            let split_args = crate::text_scan::split_top_level_commas(at);
            let subs =
                Self::build_method_template_subs(&merged, "__construct".into(), &split_args, rctx);
            if !subs.is_empty() {
                // A bound naming sibling templates
                // (`T of RecursiveIterator<TKey, TValue>`) is checked for
                // its class alone: those are read off the same argument,
                // and left as raw names they would be looked up as classes.
                let siblings: std::collections::HashMap<String, PhpType> = ctor
                    .template_params()
                    .iter()
                    .chain(merged.template_params.iter())
                    .map(|t| (t.to_string(), PhpType::mixed()))
                    .collect();
                let self_bound_params = super::template_subs::self_bound_template_params(
                    ctor.template_bindings(),
                    &ctor.parameters,
                    &split_args,
                    &|tpl| {
                        ctor.template_param_bounds()
                            .get(tpl)
                            .or_else(|| merged.template_param_bounds.get(tpl))
                            .map(|bound| bound.substitute(&siblings))
                    },
                    &subs,
                    rctx.file.class_loader,
                );
                let mut result_ctor = ctor;
                crate::inheritance::apply_substitution_to_method(&mut result_ctor, &subs);
                return Some(ResolvedCallableTarget {
                    parameters: result_ctor.parameters.clone(),
                    return_type: result_ctor.return_type.clone(),
                    reads_func_args: result_ctor.reads_func_args,
                    binds_named_args: true,
                    owner_class: Some(ci.fqn()),
                    self_bound_params,
                    ..Default::default()
                });
            }
        }

        Some(ResolvedCallableTarget {
            parameters: ctor.parameters.clone(),
            return_type: ctor.return_type.clone(),
            reads_func_args: ctor.reads_func_args,
            binds_named_args: true,
            owner_class: Some(ci.fqn()),
            ..Default::default()
        })
    }

    // ── Main callable target resolution ─────────────────────────────────

    /// Resolve a call expression string to the callable's owner class and
    /// method (or standalone function), returning a
    /// [`ResolvedCallableTarget`] with the label, parameters, and return
    /// type.
    ///
    /// This is the single shared implementation used by both signature
    /// help (`resolve_callable`) and named-argument completion
    /// (`resolve_named_arg_params`).  Each caller projects the fields it
    /// needs from the result.
    ///
    /// The `expr` parameter uses the same format as the symbol map's
    /// `CallSite::call_expression`:
    ///   - `"functionName"` for standalone function calls
    ///   - `"$subject->method"` for instance/null-safe method calls
    ///   - `"ClassName::method"` for static method calls
    ///   - `"new ClassName"` for constructor calls
    pub(crate) fn resolve_callable_target(
        &self,
        expr: &str,
        content: &str,
        position: Position,
        file_ctx: &FileContext,
    ) -> Option<ResolvedCallableTarget> {
        let cursor_offset = position_to_offset(content, position);
        self.resolve_callable_target_at_offset(expr, content, cursor_offset, file_ctx)
    }

    /// Byte-offset variant of
    /// [`resolve_callable_target`](Self::resolve_callable_target).
    ///
    /// Callers that already hold a byte offset (diagnostics walking
    /// [`CallSite`](crate::types::CallSite) entries, inlay hints) must use
    /// this rather than converting to a [`Position`] first: both
    /// conversions scan the file from the start to count UTF-16 columns,
    /// so an offset → `Position` → offset round trip is O(file length)
    /// per call site and turns a per-file pass into O(n²).
    pub(crate) fn resolve_callable_target_at_offset(
        &self,
        expr: &str,
        content: &str,
        cursor_offset: u32,
        file_ctx: &FileContext,
    ) -> Option<ResolvedCallableTarget> {
        self.resolve_callable_target_with_args_at_offset(
            expr,
            content,
            cursor_offset,
            file_ctx,
            None,
        )
    }

    /// Like
    /// [`resolve_callable_target_at_offset`](Self::resolve_callable_target_at_offset)
    /// but accepts optional raw argument text for method-level template
    /// substitution.
    ///
    /// When `call_args_text` is `Some("$user, 42")`, method-level
    /// `@template` parameters are resolved from the call-site argument
    /// types and substituted into the parameter types before returning.
    pub(crate) fn resolve_callable_target_with_args_at_offset(
        &self,
        expr: &str,
        content: &str,
        cursor_offset: u32,
        file_ctx: &FileContext,
        call_args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        self.resolve_callable_target_inner(
            expr,
            content,
            cursor_offset,
            file_ctx,
            call_args_text,
            &mut Vec::new(),
        )
    }

    /// The body of
    /// [`resolve_callable_target_with_args_at_offset`](Self::resolve_callable_target_with_args_at_offset),
    /// carrying the variables whose first-class callable assignment is
    /// already being followed further up the recursion.
    ///
    /// A variable used as a callable resolves to whatever its first-class
    /// callable assignment names, and that name can lead back to a variable
    /// already on the way in: `$fn = $fn(...)` names itself, and
    /// `$a = $b(...); $b = $a(...)` closes the same loop across two names.
    /// Re-entry on a name already being followed yields no target, which
    /// ends the walk at the point the cycle closes and leaves every chain
    /// that does terminate resolving as before.
    fn resolve_callable_target_inner(
        &self,
        expr: &str,
        content: &str,
        cursor_offset: u32,
        file_ctx: &FileContext,
        call_args_text: Option<&str>,
        visited_vars: &mut Vec<String>,
    ) -> Option<ResolvedCallableTarget> {
        // A file may declare several `namespace` blocks, so the namespace
        // and imports every name here resolves against are those of the
        // block covering this call site.
        let namespace = file_ctx.namespace_at(cursor_offset);
        let use_map = file_ctx.use_map_at(cursor_offset);
        let function_imports = &file_ctx.symbol_imports_at(cursor_offset).functions;
        let class_loader = self.class_loader_with(&file_ctx.classes, use_map, namespace);
        let resolved_class_loader = self.resolved_class_loader_with(&file_ctx.classes);
        let function_loader_cl =
            self.function_loader_in(file_ctx, use_map, function_imports, namespace);
        let current_class = find_class_at_offset(&file_ctx.classes, cursor_offset);
        let laravel_macro_this_resolver = self.laravel_macro_this_resolver(&resolved_class_loader);

        let rctx = self.resolution_ctx_at(
            FileCtx::new(
                content,
                &file_ctx.classes,
                &resolved_class_loader,
                &class_loader,
            )
            .with_imports(Some(use_map)),
            current_class,
            cursor_offset,
            CtxLoaders::new(&function_loader_cl, &laravel_macro_this_resolver),
        );

        // ── Invoked value: `($this->handler)(…)` ──────────────────
        // The call runs whatever the expression evaluates to, so it is
        // checked against that value's signature, never against a method
        // that happens to share the property's name.
        if let Some(value) = invoked_value_text(expr) {
            // An operator's value (`($handler ?? $default)(…)`) is only read as
            // one in its parentheses.
            let value = match SubjectExpr::parse(expr) {
                operator @ SubjectExpr::Operator(_) => operator,
                _ => SubjectExpr::parse(value),
            };
            let mut target = Self::resolve_invoked_value_callable(&value, &rctx, call_args_text)?;
            evaluate_constant_operands_in_target(&mut target, &rctx);
            return Some(target);
        }

        // ── Callable called where it is written: `'strlen'(…)`,
        //    `[$object, 'method'](…)` ─────────────────────────────
        let written_callable = match expr.as_bytes().first() {
            Some(b'\'' | b'"') => super::literal_arg_type(expr),
            Some(b'[')
                if crate::text_scan::find_matching_forward(expr, 0, b'[', b']')
                    == Some(expr.len() - 1) =>
            {
                Self::resolve_arg_text_to_type(expr, &rctx)
            }
            _ => None,
        };
        if let Some(callable) = written_callable {
            let mut target = Self::named_callee_target(&[callable], &rctx, call_args_text)?;
            evaluate_constant_operands_in_target(&mut target, &rctx);
            return Some(target);
        }

        // A call site's text spells every link of the chain before it, so
        // a call of a long chain is parsed sharing the parse of the chain
        // inside it, when the pass holds the text.
        let (parsed, receiver_text) = match crate::type_engine::resolver::parse_held_subject(expr) {
            Some(held) => (held.expr, held.receiver_text),
            None => (std::rc::Rc::new(SubjectExpr::parse(expr)), None),
        };

        // Unwrap `CallExpr` wrapper so downstream arms match the inner
        // callee directly.  Capture `args_text` from the parsed
        // expression; prefer the caller-supplied `call_args_text` when
        // available (it comes from the source content and is more
        // accurate for method-level template substitution).
        let (effective, args_text_from_parse) = match parsed.as_ref() {
            SubjectExpr::CallExpr { callee, args_text } => {
                (callee.as_ref(), Some(args_text.as_str()))
            }
            other => (other, None),
        };

        let effective_args_text = call_args_text.or(args_text_from_parse);

        let result = match effective {
            // ── Constructor: `new ClassName` or `new ClassName()` ────
            // `new $class` builds the class the variable names, the same
            // one `$class::` reaches.
            SubjectExpr::NewExpr { class_name }
                if crate::type_engine::subject_expr::names_class_at_runtime(class_name) =>
            {
                let named = crate::type_engine::resolver::resolve_target_classes_expr(
                    effective,
                    crate::AccessKind::Arrow,
                    &rctx,
                );
                match named.as_slice() {
                    [only] => only.class_info.as_ref().and_then(|class| {
                        Self::resolve_constructor_callable(
                            &class.fqn(),
                            false,
                            &resolved_class_loader,
                            &self.resolved_class_cache,
                            effective_args_text,
                            &rctx,
                        )
                    }),
                    _ => None,
                }
            }
            SubjectExpr::NewExpr { class_name } => {
                let resolved_class_name =
                    Self::resolve_class_name_keyword(class_name, rctx.current_class);
                // For a plain (non-keyword) name, resolve it as a
                // source-level reference so a same-namespace class wins
                // over a global stub of the same short name.
                let resolved_class_name = if resolved_class_name == *class_name {
                    rctx.written_names().resolve_class(class_name)
                } else {
                    resolved_class_name
                };
                Self::resolve_constructor_callable(
                    &resolved_class_name,
                    class_name.eq_ignore_ascii_case("static"),
                    &resolved_class_loader,
                    &self.resolved_class_cache,
                    effective_args_text,
                    &rctx,
                )
            }

            // ── Instance method call: `$subject->method(…)` ─────────
            SubjectExpr::MethodCall { base, method } => Self::resolve_instance_method_callable(
                base,
                receiver_text,
                method,
                &rctx,
                effective_args_text,
            ),

            // ── Static method call: `Class::method(…)` ──────────────
            SubjectExpr::StaticMethodCall { class, method } => {
                Self::resolve_static_method_callable(class, method, &rctx, effective_args_text)
            }

            // ── Standalone function call: `functionName(…)` ─────────
            SubjectExpr::FunctionCall(name) => {
                let func = function_loader_cl(name, 0)?;
                Some(Self::function_to_callable_with_subs(
                    &func,
                    effective_args_text,
                    &rctx,
                ))
            }

            // ── Variable used as a callable target: `$fn(…)` ────────
            // Check for a partial application assignment and recurse.  One
            // with bound arguments (`$fn = $r->make(1, ?)`) passes them on
            // with the call's own and takes only the parameters its
            // placeholders leave open.  Any other variable is invoked as the
            // value it holds: a typed closure, or an object's `__invoke()`.
            SubjectExpr::Variable(var_name) if !visited_vars.iter().any(|v| v == var_name) => {
                match Self::extract_callable_target_from_variable(var_name, content, cursor_offset)
                {
                    None => {
                        Self::resolve_invoked_value_callable(effective, &rctx, effective_args_text)
                    }
                    Some(assigned) => {
                        let wrapped_args = assigned.bound.as_deref().map(|bound| {
                            crate::call_args::bind_partial_text_arguments(
                                bound,
                                effective_args_text.unwrap_or(""),
                            )
                        });
                        visited_vars.push(var_name.clone());
                        let resolved = self.resolve_callable_target_inner(
                            &assigned.target,
                            content,
                            cursor_offset,
                            file_ctx,
                            wrapped_args.as_deref().or(call_args_text),
                            visited_vars,
                        );
                        visited_vars.pop();
                        match (resolved, assigned.bound.as_deref()) {
                            (Some(mut target), Some(bound)) => {
                                target.parameters = crate::call_args::partial_application_params(
                                    &target.parameters,
                                    bound,
                                )
                                .into();
                                target.overloads.clear();
                                target.global_function = None;
                                target.binds_named_args = false;
                                Some(target)
                            }
                            (resolved, _) => resolved,
                        }
                    }
                }
            }

            // ── Bare class name used as a function name ─────────────
            // Named-arg and signature-help contexts pass bare function
            // names like `"foo"` which `SubjectExpr::parse` produces
            // as `ClassName` (since it can't distinguish class names
            // from function names without context).
            SubjectExpr::ClassName(name) => {
                let func = function_loader_cl(name, 0)?;
                Some(Self::function_to_callable_with_subs(
                    &func,
                    effective_args_text,
                    &rctx,
                ))
            }

            // ── Value invoked by the inner call: `($this->make)(…)(…)` ──
            SubjectExpr::PropertyChain { .. } | SubjectExpr::StaticAccess { .. }
                if args_text_from_parse.is_some() =>
            {
                Self::resolve_invoked_value_callable(effective, &rctx, effective_args_text)
            }

            // ── PropertyChain used as a callable target ──────────────
            // Named-arg and signature-help contexts pass expressions
            // like `"$this->method"` (without trailing `()`), which
            // `SubjectExpr::parse` produces as `PropertyChain`.  Treat
            // the trailing property as a method name.
            SubjectExpr::PropertyChain { base, property } => {
                Self::resolve_instance_method_callable(
                    base,
                    receiver_text,
                    property,
                    &rctx,
                    effective_args_text,
                )
            }

            // ── StaticAccess used as a callable target ──────────────
            // Same situation: `"ClassName::method"` without `()` parses
            // as `StaticAccess` rather than `StaticMethodCall`.
            SubjectExpr::StaticAccess { class, member } => {
                Self::resolve_static_method_callable(class, member, &rctx, effective_args_text)
            }

            // ── Array element used as a callable: `$handlers[0](…)` ──
            SubjectExpr::ArrayAccess { .. } => {
                Self::resolve_invoked_value_callable(effective, &rctx, effective_args_text)
            }

            // ── Anything else doesn't resolve to a callable ─────────
            _ => None,
        };

        // A signature that names a constant through a type operator
        // (`@param key-of<ID_TABLE>`) only has the operator finished on the
        // template path, which a plain function never takes.  Finish it here
        // so every target carries the set of values it describes, whatever
        // resolved it.
        let result = result.map(|mut target| {
            evaluate_constant_operands_in_target(&mut target, &rctx);
            target
        });

        // ── Call-result invocation ──────────────────────────────────
        // When the original expression was a `CallExpr`, the resolved
        // target describes the inner callee (e.g. `makeCallable`), but
        // the actual call is on the callee's *return value*:
        //
        //   makeCallable('1', '2')('test')
        //   ^^^^^^^^^^^^^^^^^^^^^^^^       ← inner callee resolved above
        //                          ^^^^^^^ ← outer call on the return value
        //
        // If the return type is a typed callable (`callable(string): T`)
        // use its parameter signature.  For bare `callable` without a
        // parameter spec, flag `accepts_any_args` so that argument-count
        // diagnostics are suppressed and inlay hints don't show the
        // wrong parameter names.  A return value that is not known to be
        // callable has no target: the inner callee's parameters are never
        // the ones the outer call fills.
        if matches!(parsed.as_ref(), SubjectExpr::CallExpr { .. }) {
            // An object returned by the call (`app(Action::class)(…)`) is
            // invoked through its `__invoke()` method.
            return callable_type_as_target(result?.return_type.as_ref()?).or_else(|| {
                Self::resolve_instance_method_callable(
                    &parsed,
                    None,
                    "__invoke",
                    &rctx,
                    call_args_text,
                )
            });
        }

        result
    }
}

impl Backend {
    /// Resolve what invoking `value` accepts: a typed callable
    /// (`Closure(A, B): void`) contributes its parameters, a bare
    /// `callable` or `Closure` accepts anything, a callable string or array
    /// calls the function or method it names, and an object is invoked
    /// through its `__invoke()` method.
    fn resolve_invoked_value_callable(
        value: &SubjectExpr,
        rctx: &ResolutionCtx<'_>,
        args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        let resolved = crate::type_engine::resolver::resolve_target_classes_expr(
            value,
            crate::AccessKind::Arrow,
            rctx,
        );
        let mut untyped = None;
        let types = invoked_value_types(value, &resolved, rctx);
        for ty in &types {
            if let Some(target) = callable_type_as_target(ty) {
                if !target.accepts_any_args {
                    return Some(target);
                }
                untyped.get_or_insert(target);
            }
        }
        untyped
            .or_else(|| Self::named_callee_target(&types, rctx, args_text))
            .or_else(|| {
                Self::resolve_instance_method_callable(value, None, "__invoke", rctx, args_text)
            })
    }

    /// What calling a callable string or array of one of `types` accepts:
    /// the parameters of the function or method it names.
    ///
    /// When the value may name several, or be something else, no one
    /// signature decides how many arguments the call takes, so it accepts
    /// any number, and the other signatures are its overloads.
    fn named_callee_target(
        types: &[PhpType],
        rctx: &ResolutionCtx<'_>,
        args_text: Option<&str>,
    ) -> Option<ResolvedCallableTarget> {
        let (callees, all_named) = with_calling_scope(rctx, |scope| {
            super::named_callees(
                types,
                &rctx.file,
                scope,
                rctx.function_loader,
                rctx.resolved_class_cache,
            )
        });
        let mut targets: Vec<ResolvedCallableTarget> = callees
            .iter()
            .filter_map(|callee| match callee {
                OutParamCallee::Function(function) => Some(Self::function_to_callable_with_subs(
                    function, args_text, rctx,
                )),
                OutParamCallee::Method(class, name) => {
                    let is_static = class.get_method(name)?.is_static;
                    Self::method_target_of_class(class, name, is_static, rctx, args_text)
                }
            })
            .collect();
        if targets.is_empty() {
            return None;
        }
        // The call may write an argument when any of the callees does.
        let first = targets
            .iter()
            .position(|target| target.parameters.iter().any(|param| param.is_reference))
            .unwrap_or(0);
        let mut target = targets.swap_remove(first);
        if !all_named || !targets.is_empty() {
            target.accepts_any_args = true;
            target.binds_named_args = false;
            target.no_discard &= all_named && targets.iter().all(|other| other.no_discard);
            target.native_void &= all_named && targets.iter().all(|other| other.native_void);
            for other in targets {
                target.overloads.push(other.parameters.to_vec());
                target.overloads.extend(other.overloads);
            }
        }
        Some(target)
    }
}

/// Whether a call to `method` on `class` reaches the method or a magic
/// call handler depending on whether the call site can see it.
///
/// A virtual member (`@method`, a mixin, a macro, a Laravel scope) is
/// always reached through `__call` / `__callStatic` and never depends on
/// the call site; neither does a public method.
fn reachability_depends_on_call_site(method: &MethodInfo, class: &ClassInfo) -> bool {
    method.visibility != Visibility::Public
        && !method.is_virtual
        && (class.get_method_ci("__call").is_some()
            || class.get_method_ci("__callStatic").is_some())
}

/// The scope a call is written in, which decides the methods it can see.
#[derive(Clone, Copy)]
pub(crate) struct CallScope<'a> {
    /// Where the call is written.
    pub ctx: &'a ResolutionCtx<'a>,
    /// Whether the receiver is written `$this`, `self` or `static`, which
    /// name the class the code is bound to.  It stands in for a binding
    /// [`with_calling_scope`] cannot see, such as a Laravel macro's.
    pub receiver_binds_scope: bool,
}

/// What answers a call to a method the call site cannot see.
struct MagicCall<'c> {
    /// The `__call` / `__callStatic` PHP runs.
    handler: &'c MethodInfo,
    /// The virtual method (a `@method` tag) that describes what the handler
    /// does for this name.
    described: Option<&'c MethodInfo>,
}

/// The `__call` / `__callStatic` of `class` that PHP runs for a call to
/// `method` made where the method cannot be seen.
///
/// `None` when the call reaches the method, or when no handler takes the
/// call (PHP rejects it, which the visibility diagnostic reports).
/// `class` has everything it inherits merged in, and `method` is its
/// method named `method_name`.
fn magic_call_handler<'c>(
    method: &MethodInfo,
    class: &'c Arc<ClassInfo>,
    method_name: &str,
    is_static: bool,
    scope: CallScope<'_>,
) -> Option<MagicCall<'c>> {
    if !reachability_depends_on_call_site(method, class) {
        return None;
    }
    let class_loader = scope.ctx.file.class_loader;
    with_calling_scope(scope.ctx, |calling| {
        let handler = if is_static {
            // A `::` call PHP cannot route to the method goes to `__call` when
            // made from an instance of the class (`parent::hidden()`), which is
            // only possible from inside its hierarchy, else to `__callStatic`.
            let in_hierarchy = calling.classes().iter().any(|current| {
                current.fqn() == class.fqn()
                    || crate::class_lookup::is_subtype_of(
                        current,
                        class.fqn().as_str(),
                        class_loader,
                    )
            });
            in_hierarchy
                .then(|| class.get_method_ci("__call"))
                .flatten()
                .or_else(|| class.get_method_ci("__callStatic"))
        } else {
            class.get_method_ci("__call")
        }?;
        let reached_from = |from: &CallingScope<'_>| {
            crate::diagnostics::member_visibility::call_site_reaches_method(
                class,
                method_name,
                method.visibility,
                is_static,
                from,
                class_loader,
            )
        };
        let reaches = reached_from(calling)
            || (scope.receiver_binds_scope
                && reached_from(&CallingScope::unbound(Some(class.as_ref()))));
        (!reaches).then(|| MagicCall {
            handler,
            described: virtual_method_for_call(class, method_name, is_static),
        })
    })
}

/// The virtual method (a `@method` tag) that describes a call to
/// `method_name` made where the declared method of that name on `class`
/// cannot be seen.  `None` when the call reaches the declaration, or when
/// nothing but the magic handler describes it.
pub(crate) fn described_magic_call<'c>(
    class: &'c Arc<ClassInfo>,
    method_name: &str,
    is_static: bool,
    scope: CallScope<'_>,
) -> Option<&'c MethodInfo> {
    let method = class.get_method_ci(method_name)?;
    magic_call_handler(method, class, method_name, is_static, scope)?.described
}

/// The method whose declared type a call to `method` has when PHP runs a
/// magic call handler instead: the `@method` tag that describes the call,
/// else the handler.
///
/// `None` as well when there is no such tag and the handler declares
/// nothing, or `mixed`, which leaves the method's own type as the best
/// answer: such a handler commonly passes the call on to the method it
/// hides, as Eloquent's does for `$model->increment()`.
pub(crate) fn typed_magic_call_handler<'c>(
    method: &MethodInfo,
    class: &'c Arc<ClassInfo>,
    method_name: &str,
    is_static: bool,
    scope: CallScope<'_>,
) -> Option<&'c MethodInfo> {
    let MagicCall { handler, described } =
        magic_call_handler(method, class, method_name, is_static, scope)?;
    let declares = |method: &MethodInfo, informative: fn(&PhpType) -> bool| {
        method.conditional_return().is_some()
            || method.return_type.as_ref().is_some_and(informative)
    };
    described
        .filter(|tag| declares(tag, |_| true))
        .or_else(|| declares(handler, |ret| !ret.is_mixed()).then_some(handler))
}

/// The target a call to `method` really runs when the call site cannot
/// see it and `class` routes it to `__call` / `__callStatic`: the `@method`
/// tag that describes the call, else the handler, which takes any arguments
/// under any names.
///
/// `None` when the call site can see the method, or when no handler
/// takes the call (PHP rejects it, which the visibility diagnostic
/// reports), so the call is checked against the method's own signature.
fn unreachable_method_target(
    method: &MethodInfo,
    class: &Arc<ClassInfo>,
    method_name: &str,
    is_static: bool,
    args_text: Option<&str>,
    rctx: &ResolutionCtx<'_>,
) -> Option<ResolvedCallableTarget> {
    let MagicCall { handler, described } = magic_call_handler(
        method,
        class,
        method_name,
        is_static,
        CallScope {
            ctx: rctx,
            receiver_binds_scope: false,
        },
    )?;
    if let Some(tag) = described {
        let mut target =
            Backend::method_target_at_call(tag, class, CalledMethod::of(tag), args_text, rctx);
        if target.return_type.is_none() {
            target.return_type = handler.return_type.clone();
        }
        return Some(target);
    }
    Some(ResolvedCallableTarget {
        parameters: vec![ParameterInfo {
            name: atom("$arguments"),
            is_required: false,
            type_hint: Some(PhpType::mixed()),
            native_type_hint: None,
            description: None,
            default_value: None,
            is_variadic: true,
            is_reference: false,
            closure_this_type: None,
            param_out_type: None,
            callable_invocation: None,
            expected_values: None,
            is_docblock_only: false,
        }]
        .into(),
        return_type: handler.return_type.clone(),
        native_void: handler
            .native_return_type
            .as_ref()
            .is_some_and(PhpType::is_void),
        accepts_any_args: true,
        binds_named_args: false,
        owner_class: Some(class.fqn()),
        ..Default::default()
    })
}

/// The types a value invoked as a callable can hold, from its resolved
/// subject types.
///
/// Subject resolution keeps only class-typed results, so a property whose
/// type is a bare `callable(…): T` comes back empty; its declared hint is
/// read from the owning class instead.  An array literal resolves to the
/// classes of its elements, which are not what is being invoked, so it is
/// typed as the array it is.
pub(crate) fn invoked_value_types(
    value: &SubjectExpr,
    resolved: &[ResolvedType],
    ctx: &ResolutionCtx<'_>,
) -> Vec<PhpType> {
    if value.is_array_literal() {
        return Backend::resolve_arg_text_to_type(&value.to_subject_text(), ctx)
            .into_iter()
            .collect();
    }
    let mut types: Vec<PhpType> = resolved.iter().map(|rt| rt.type_string.clone()).collect();
    if types.is_empty()
        && let SubjectExpr::PropertyChain { base, property } = value
    {
        let owners = ResolvedType::into_arced_classes(
            crate::type_engine::resolver::resolve_target_classes_expr(
                base,
                crate::AccessKind::Arrow,
                ctx,
            ),
        );
        types.extend(
            owners
                .iter()
                .filter_map(|owner| property_read_type_at(owner, property, ctx)),
        );
    }
    types
}

/// The expression a call expression invokes the value of, when it is one
/// parenthesised group (`($this->handler)`) rather than a function or
/// method name.
fn invoked_value_text(expr: &str) -> Option<&str> {
    let inner = expr.strip_prefix('(')?.strip_suffix(')')?;
    (crate::text_scan::find_matching_forward(expr, 0, b'(', b')')? == expr.len() - 1)
        .then_some(inner)
}

/// Evaluate the type operators a target's parameter and return types read
/// through a constant, in place.
///
/// The parameter list is a [`SharedVec`](crate::types::SharedVec) shared with
/// the callable-target cache, so it is only rebuilt when a hint actually has
/// an operator left to finish.
fn evaluate_constant_operands_in_target(
    target: &mut ResolvedCallableTarget,
    ctx: &ResolutionCtx<'_>,
) {
    if let Some(evaluated) = target
        .return_type
        .as_ref()
        .and_then(|ret| evaluate_constant_operands(ret, ctx))
    {
        target.return_type = Some(evaluated);
    }

    if !target.parameters.iter().any(|p| {
        p.type_hint
            .as_ref()
            .is_some_and(PhpType::needs_constant_evaluation)
    }) {
        return;
    }

    // Most names that might be a constant are a class or a template, which
    // evaluate to themselves, so the list is only rebuilt once one changes.
    let evaluated: Vec<Option<PhpType>> = target
        .parameters
        .iter()
        .map(|p| {
            p.type_hint
                .as_ref()
                .and_then(|hint| evaluate_constant_operands(hint, ctx))
        })
        .collect();
    if evaluated.iter().all(Option::is_none) {
        return;
    }

    let parameters: Vec<ParameterInfo> = target
        .parameters
        .iter()
        .zip(evaluated)
        .map(|(p, evaluated)| {
            let mut param = p.clone();
            if let Some(evaluated) = evaluated {
                param.type_hint = Some(evaluated);
            }
            param
        })
        .collect();
    target.parameters = parameters.into();
}

/// Convert a callable `PhpType` to a `ResolvedCallableTarget`.
///
/// Used when a function/method returns a callable type and that return
/// value is immediately invoked: `makeCallable('1', '2')('test')`.
///
/// - `TypeKind::Callable { params, return_type, .. }` (typed callable like
///   `callable(string): string`) -> params are converted to `ParameterInfo`.
/// - `PhpType::named("callable")` or `PhpType::named("Closure")` (bare
///   callable without parameter specification) -> returns a target with
///   `accepts_any_args: true` so diagnostics are suppressed.
/// - Other types -> returns `None` (not a callable).
fn callable_type_as_target(return_type: &PhpType) -> Option<ResolvedCallableTarget> {
    match return_type.kind() {
        TypeKind::Callable(c) => {
            let (params, return_type) = (&c.params, &c.return_type);
            let parameters: Vec<ParameterInfo> = params
                .iter()
                .enumerate()
                .map(|(i, p)| ParameterInfo {
                    name: p.name.unwrap_or_else(|| atom(&format!("$param{}", i + 1))),
                    is_required: !p.optional && !p.variadic,
                    type_hint: Some(p.type_hint.clone()),
                    native_type_hint: None,
                    description: None,
                    default_value: None,
                    is_variadic: p.variadic,
                    is_reference: p.by_ref,
                    closure_this_type: None,
                    param_out_type: None,
                    callable_invocation: None,
                    expected_values: None,
                    is_docblock_only: false,
                })
                .collect();
            Some(ResolvedCallableTarget {
                parameters: parameters.into(),
                return_type: return_type.clone(),
                accepts_any_args: false,
                // A named argument binds only where the type names every
                // parameter; otherwise the names above are made up.
                binds_named_args: !params.is_empty() && params.iter().all(|p| p.name.is_some()),
                ..Default::default()
            })
        }
        TypeKind::Named(name)
            if name.eq_ignore_ascii_case("callable") || name.eq_ignore_ascii_case("Closure") =>
        {
            Some(ResolvedCallableTarget {
                parameters: crate::types::SharedVec::new(),
                return_type: None,
                accepts_any_args: true,
                ..Default::default()
            })
        }
        TypeKind::Union(members) => {
            for member in members {
                if let Some(target) = callable_type_as_target(member) {
                    return Some(target);
                }
            }
            None
        }
        TypeKind::Nullable(inner) => callable_type_as_target(inner),
        _ => None,
    }
}

//! The callee-shape arms of [`Backend::resolve_call_return_types_on_receiver`].
//!
//! Each function here is one arm of that method's `match callee`, which
//! dispatches to them and does nothing else.

use super::literals::resolve_hint_keywords;
use super::*;
use crate::class_lookup::{Fqn, is_self_or_static};
use crate::inheritance::AccessedMember;
use crate::laravel::laravel_helper_call_class;
use crate::laravel::{ProjectionMethod, collection_property_return};
use crate::type_engine::call_resolution::{
    CallScope, HandedArg, erase_unbound_class_templates, facade_concrete_owner,
    is_reflected_property_call, is_reflected_property_class, resolve_reflected_property_at_call,
    resolve_reflected_property_at_new, typed_magic_call_handler,
};
use crate::type_engine::resolver::open_static_class;
use crate::type_engine::variable::closure_resolution::private_member_owner_at;

impl Backend {
    /// `base->method(…)`: the instance method call arm of
    /// [`Backend::resolve_call_return_types_on_receiver`].
    pub(super) fn return_types_of_method_call(
        base: &SubjectExpr,
        method_name: &str,
        text_args: &str,
        receiver: Option<Vec<ResolvedType>>,
        ctx: &ResolutionCtx<'_>,
        mut return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Vec<Arc<ClassInfo>> {
        let written = |name: &str| ctx.written_names().resolve_class(name);
        // Resolve the base expression preserving generic type
        // arguments (e.g. `Collection<Product>`) so class-level
        // template parameters can be substituted in the method's
        // return type.
        let lhs_resolved: Vec<ResolvedType> = receiver.unwrap_or_else(|| {
            crate::type_engine::resolver::resolve_target_classes_expr(base, AccessKind::Arrow, ctx)
        });

        // A property read through the Reflection API: the name
        // handed to `getProperty()` decides the type, so the
        // stub's `ReflectionProperty` / `mixed` return types are
        // as specific as an annotation can be.
        if is_reflected_property_call(method_name)
            && let Some(ty) = resolve_reflected_property_at_call(
                method_name,
                &split_top_level_commas(text_args).to_vec(),
                &lhs_resolved,
                ctx,
            )
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // `->__invoke()` / `->call()` on a closure signature returns what
        // the signature says, which the `Closure` class cannot know.
        if crate::type_engine::call_resolution::is_closure_invoke_call(method_name)
            && let Some(ty) =
                crate::type_engine::call_resolution::closure_invoke_return(&lhs_resolved)
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // A service or a parameter looked up in the container by its name.
        if (method_name.eq_ignore_ascii_case("get")
            || method_name.eq_ignore_ascii_case("getParameter"))
            && let Some(backend) = ctx.file.backend
            && let Some(key) = split_top_level_commas(text_args)
                .first()
                .and_then(|first| crate::text_scan::unquote_php_string(first.trim()))
            && let Some(lookup) = lhs_resolved
                .iter()
                .filter_map(|resolved| resolved.class_info.as_deref())
                .find_map(|owner| {
                    backend.container_lookup(owner, method_name, key, ctx.file.class_loader)
                })
        {
            match lookup {
                crate::symfony::ContainerLookup::Classes(classes) => return classes,
                crate::symfony::ContainerLookup::Type(ty)
                | crate::symfony::ContainerLookup::Service(ty) => {
                    let classes =
                        crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                            &ty,
                            "",
                            ctx.file.all_classes,
                            ctx.file.class_loader,
                        );
                    if let Some(ref mut hint_out) = return_type_hint_out {
                        **hint_out = Some(ty);
                    }
                    return classes;
                }
            }
        }

        // `$app->make('cache')`: what Laravel's container has bound to the key.
        if let Some(class) = container_make_class(
            lhs_resolved
                .iter()
                .filter_map(|resolved| resolved.class_info.as_deref()),
            method_name,
            text_args,
            ctx,
        ) {
            return vec![class];
        }

        // `$block->getData('view_model')` in a Magento template.
        if let Some(ty) =
            crate::magento::block_data_type(base, method_name, text_args, &lhs_resolved, ctx)
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // `$layout->getBlock('page.title')` and `$block->getChildBlock('form')`
        // in a Magento project.
        if let Some(ty) =
            crate::magento::block_lookup_type(method_name, text_args, &lhs_resolved, ctx)
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // `$this->_getExtensionAttributes()` on a Magento extensible model.
        if let Some(ty) =
            crate::magento::extension_attributes_call_type(method_name, &lhs_resolved, ctx)
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // Drupal: a load or an entity query on an entity storage tagged with
        // its entity class, the count and IDs of a tagged query, and
        // `getStorage('node')` on an entity type manager (see
        // `crate::drupal::types`).
        let in_drupal = ctx
            .file
            .backend
            .filter(|backend| backend.is_drupal_project());
        if in_drupal.is_some()
            && let Some(ty) =
                crate::drupal::types::load_type(method_name, &lhs_resolved, ctx.file.class_loader)
                    .or_else(|| {
                        crate::drupal::types::query_call_type(
                            method_name,
                            &lhs_resolved,
                            ctx.file.class_loader,
                        )
                    })
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }
        // A configuration object read by its name carries the name.
        if let Some(backend) = in_drupal
            && (method_name.eq_ignore_ascii_case("config")
                || method_name.eq_ignore_ascii_case("get")
                || method_name.eq_ignore_ascii_case("getEditable"))
            && let Some(name) = first_literal_text_arg(text_args, "name")
            && let Some(ty) = lhs_resolved
                .iter()
                .filter_map(|resolved| resolved.class_info.as_deref())
                .find_map(|owner| {
                    crate::drupal::types::config_object_type(
                        backend,
                        owner,
                        method_name,
                        name,
                        ctx.file.class_loader,
                        ctx.resolved_class_cache,
                    )
                })
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }
        // A fieldable entity's `get('title')` reads the field `->title` does.
        if let Some(backend) = in_drupal
            && method_name.eq_ignore_ascii_case("get")
            && let Some(name) = first_literal_text_arg(text_args, "field_name")
            && let Some(ty) = lhs_resolved
                .iter()
                .filter_map(|resolved| resolved.class_info.as_deref())
                .find_map(|owner| {
                    crate::drupal::types::field_list_type(
                        backend,
                        owner,
                        method_name,
                        name,
                        ctx.file.class_loader,
                        ctx.resolved_class_cache,
                    )
                })
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }
        if method_name.eq_ignore_ascii_case("getStorage")
            && let Some(backend) = in_drupal
            && let Some(id) = first_literal_text_arg(text_args, "entity_type_id")
        {
            for owner in lhs_resolved.iter().filter_map(|r| r.class_info.as_deref()) {
                if let Some(storages) = crate::drupal::types::storage_type(
                    backend,
                    owner,
                    method_name,
                    id,
                    ctx.file.uri,
                    ctx.file.class_loader,
                ) {
                    // A chain carries one hint: with two declarations of the
                    // ID it is the union of their tagged storages, and a
                    // load on it gives either entity.
                    let (classes, types): (Vec<_>, Vec<_>) = storages.into_iter().unzip();
                    if let Some(ref mut hint_out) = return_type_hint_out {
                        **hint_out = Some(crate::php_type::PhpType::union(types));
                    }
                    return classes;
                }
            }
        }

        // Drupal: `createInstance('id')` on a plugin manager gives the
        // plugin's class.
        if method_name.eq_ignore_ascii_case("createInstance")
            && let Some(backend) = in_drupal
            && let Some(id) = first_literal_text_arg(text_args, "plugin_id")
            && let Some(classes) = lhs_resolved
                .iter()
                .filter_map(|r| r.class_info.as_deref())
                .find_map(|owner| {
                    crate::drupal::plugins::instance_classes(
                        backend,
                        owner,
                        method_name,
                        id,
                        ctx.file.class_loader,
                    )
                })
        {
            return classes;
        }

        // Doctrine: a query typed by its DQL, and its results.
        if let Some(ty) = crate::doctrine::query_at_call(method_name, text_args, &lhs_resolved, ctx)
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // Doctrine: the repository the entity's mapping names.
        if method_name.eq_ignore_ascii_case("getRepository") {
            let args = split_top_level_commas(text_args);
            if let Some(ty) = lhs_resolved
                .iter()
                .filter_map(|r| r.class_info.as_deref())
                .find_map(|owner| {
                    crate::doctrine::repository_at_call(owner, method_name, &args, ctx)
                })
            {
                let classes =
                    crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                        &ty,
                        "",
                        ctx.file.all_classes,
                        ctx.file.class_loader,
                    );
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(ty);
                }
                return classes;
            }
        }

        // Guard-aware auth user model: a `user()` call on a
        // `Guard`/`Request` subtype resolves to the model
        // configured for the guard named at the call site
        // (`auth('admin')`, `Auth::guard('admin')`,
        // `$request->user('admin')`), falling back to the
        // default-guard model otherwise.
        if method_name == "user"
            && let Some(classes) = resolve_auth_user_at_call(base, text_args, &lhs_resolved, ctx)
        {
            return classes;
        }

        // Laravel factory count state: `create()`/`make()` build
        // a single model, or a collection of them when the chain
        // set a count (`factory(3)`, `count(3)`, `times(3)`).
        if let Some((classes, hint)) =
            crate::laravel::resolve_factory_count_return(base, method_name, &lhs_resolved, ctx)
        {
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(hint);
            }
            return classes;
        }

        // Laravel request input: `header('X', '')`, `query()`,
        // `file('photo')` and the rest all declare one union
        // covering every way of calling them, and the call's own
        // arguments say which of those ways this is.
        if let Some(ty) =
            resolve_request_accessor_at_call(method_name, text_args, &lhs_resolved, ctx)
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // Laravel validated input: `validated()`, `validate([…])`
        // and `safe()->only([…])` return the array shape the
        // validation rules in scope describe.  An array shape has
        // no class, so it travels as the type hint alone.
        if let Some(shape) =
            resolve_validated_shape_at_call(base, method_name, text_args, &lhs_resolved, ctx)
        {
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(shape);
            }
            return Vec::new();
        }

        // Capture the raw return type hint while we iterate
        // the owner classes below.  We grab it from the first
        // owner that has a matching method — before the return
        // type gets flattened into ClassInfo.
        let mut hint_captured = false;
        let mut results = Vec::new();
        let projection = ProjectionMethod::from_name(method_name);
        let split_args = std::cell::LazyCell::new(|| split_top_level_commas(text_args));

        for rt in &lhs_resolved {
            let owner = match &rt.class_info {
                Some(ci) => Arc::clone(ci),
                None => continue,
            };

            if let Some(method) = projection
                && let Some(hint) = collection_property_return(
                    &owner,
                    Some(&rt.type_string),
                    method,
                    &split_args,
                    ctx,
                )
            {
                ClassInfo::extend_unique_arc(
                    &mut results,
                    crate::type_engine::type_resolution::type_hint_to_classes_typed(
                        &hint,
                        "",
                        ctx.file.all_classes,
                        ctx.file.class_loader,
                    ),
                );
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(match hint_out.take() {
                        Some(previous) if hint_captured => PhpType::union(vec![previous, hint]),
                        _ => hint,
                    });
                    hint_captured = true;
                }
                continue;
            }

            // Code of a parent class calls its own private method on a
            // subclass.  `static` still names the receiver.
            let private_owner =
                private_member_owner_at(&owner, AccessedMember::method(method_name, false), ctx);
            let receiver = rt;
            let called_class = Arc::clone(&owner);
            let (rt, owner) = match &private_owner {
                Some(private) => match &private.class_info {
                    Some(declaring) => (private, Arc::clone(declaring)),
                    None => (rt, owner),
                },
                None => (rt, owner),
            };

            let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
                &owner,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            );
            let called = method_run_by_call(&merged, method_name, false, base, ctx);

            // Extract class-level generic type arguments from the
            // resolved type string (e.g. `Collection<Product>` →
            // `[Product]`) so we can substitute class-level
            // template parameters (e.g. `TItem → Product`).
            // Skip self-like args ($this, self, static) because
            // they refer to the caller's class context which is
            // not available here.
            let class_level_subs: HashMap<String, PhpType> = match &rt.type_string.kind() {
                TypeKind::Generic(g)
                    if !g.args.is_empty()
                        && !owner.template_params.is_empty()
                        && !g.args.iter().any(|a| a.is_self_like()) =>
                {
                    owner
                        .template_params
                        .iter()
                        .zip(g.args.iter())
                        .map(|(name, ty)| (name.to_string(), ty.clone()))
                        .collect()
                }
                _ => HashMap::new(),
            };

            let arg_refs = split_args.as_slice();
            let method_subs = Self::build_method_template_subs(
                &owner,
                called.or_handler(&merged, false),
                arg_refs,
                ctx,
            );

            // Merge class-level generic substitutions with
            // method-level template substitutions.  Class-level
            // subs map e.g. `TItem → Product`; method-level subs
            // map method @template params from call-site args.
            // Method-level subs take precedence (inserted last).
            let mut template_subs = class_level_subs;
            template_subs.extend(method_subs);

            let var_resolver = build_var_resolver(ctx);

            // Capture the return type hint from the first owner
            // that has the method.  Apply template substitutions
            // so that generic return types like `T` are resolved
            // to their concrete types (e.g. `Product`).  Without
            // this, callers that use the hint for downstream
            // template binding would see unsubstituted params.
            if !hint_captured
                && let Some(ref mut hint_out) = return_type_hint_out
                && let Some(m) = called.on(&merged)
            {
                // Try the conditional return type first, exactly
                // as `resolve_method_return_types_with_args`
                // does for the classes below — a conditional
                // return type (e.g. `mock()`'s `(TInstance
                // is class-string<T> ? T&MockInterface :
                // MockInterface)`) often carries no plain
                // `return_type` at all, so reading only
                // `return_type` here would leave the hint
                // empty even though the classes resolve fine,
                // silently dropping the winning branch's shape
                // (e.g. an intersection) from the hint.
                let substituted = method_call_return_hint(
                    m,
                    &merged,
                    &called.handed_args(m, text_args),
                    &template_subs,
                    &var_resolver,
                    &written,
                    ctx,
                );
                if let Some(mut substituted) = substituted {
                    if private_owner.is_some() {
                        substituted = substituted.replace_bare_self_with(&rt.type_string);
                    }
                    // Resolve self/static/parent keywords to
                    // concrete class names so that downstream
                    // consumers see real FQNs, not keywords.
                    // Prefer the receiver's full generic type
                    // (e.g. Builder<User>) so fluent chains like
                    // where()->lockForUpdate()->firstOrFail()
                    // keep TModel.
                    **hint_out = Some(resolve_hint_keywords(
                        substituted,
                        &owner,
                        ctx.file.class_loader,
                        |s| match &receiver.type_string.kind() {
                            TypeKind::Generic(_) => s.replace_self_with_type(&receiver.type_string),
                            // `static` on an intersection receiver is
                            // the whole intersection.
                            TypeKind::Intersection(_) => {
                                s.replace_self_over_type(&called_class.fqn(), &receiver.type_string)
                            }
                            // A receiver typed by a template is whichever
                            // class the template stands for.
                            _ if receiver.type_string.as_template_param().is_some() => {
                                s.replace_self_exact(&called_class.fqn(), &receiver.type_string)
                            }
                            _ => match open_static_class(
                                base,
                                &receiver.type_string,
                                &called_class,
                                ctx,
                            ) {
                                Some(open) => {
                                    s.replace_self_bound(&called_class.fqn(), Some(&open))
                                }
                                // `new Foo` is exactly its class; any
                                // other receiver may be a subclass that
                                // redeclares a `static::NAME` constant.
                                None if base.built_class().is_some() => {
                                    s.replace_self_bound(&called_class.fqn(), None)
                                }
                                None => s.replace_self_declared(&called_class.fqn()),
                            },
                        },
                    ));
                }
                hint_captured = true;
            }
            let arg_ty_resolver = |t: &str| Self::resolve_arg_text_to_type(t, ctx);
            let default_ty_resolver = |t: &str, namespace: Option<&str>| {
                Self::resolve_arg_text_to_type(t, &ctx.written_in(namespace))
            };
            let mr_ctx = MethodReturnCtx::for_call(
                ctx,
                &template_subs,
                &var_resolver,
                &arg_ty_resolver,
                &default_ty_resolver,
                &written,
                false,
            );
            if let Some((date_class, date_return_type)) =
                Self::configured_laravel_date_return(&owner, called.name(), ctx.file.class_loader)
            {
                ClassInfo::push_unique_arc(&mut results, date_class);
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(date_return_type);
                }
            } else if private_owner.is_some() && returns_late_static_bound(&owner, method_name) {
                ClassInfo::push_unique_arc(&mut results, called_class);
            } else {
                // Dedup by class name: a union receiver whose members
                // all declare the same return type (e.g. a fluent
                // chain through `Expectation|HigherOrderExpectation`)
                // would otherwise double the result set at every
                // link, growing 2^n over the chain.
                ClassInfo::extend_unique_arc(
                    &mut results,
                    Self::resolve_method_return_types_with_args(&owner, called, text_args, &mr_ctx),
                );
                // A late-bound return on an intersection receiver is every
                // member of it, where the classes above only name the one
                // that declares the method.
                if let Some(late_bound) = late_bound_intersection(&owner, called, rt, ctx) {
                    ClassInfo::extend_unique_arc(
                        &mut results,
                        crate::type_engine::type_resolution::type_hint_to_classes_typed(
                            &late_bound,
                            "",
                            ctx.file.all_classes,
                            ctx.file.class_loader,
                        ),
                    );
                }
            }
        }
        results
    }

    /// `Class::method(…)`: the static method call arm.
    pub(super) fn return_types_of_static_method_call(
        class: &str,
        method_name: &str,
        text_args: &str,
        ctx: &ResolutionCtx<'_>,
        mut return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Vec<Arc<ClassInfo>> {
        let written = |name: &str| ctx.written_names().resolve_class(name);
        // Whether the call forwards late static binding, so that `static`
        // stays open: through a class keyword, or a variable or property
        // holding `static::class` or a `static` itself.
        let mut forwards_static = is_self_or_static(class);
        let all_owners: Vec<Arc<ClassInfo>> = if class.starts_with('$') || class.contains("::") {
            // A value holding a class-string (`$cls::make()`,
            // `self::$cls::make()`).
            // May resolve to multiple classes for union class-strings.
            let held = crate::type_engine::resolver::resolve_target_classes(
                class,
                AccessKind::DoubleColon,
                ctx,
            );
            forwards_static = held.iter().any(|rt| rt.type_string.holds_late_bound());
            ResolvedType::into_arced_classes(held)
        } else {
            // `self::`/`static::` inside a closure bound to a union names
            // every alternative.
            crate::type_engine::resolver::resolve_static_owner_classes(class, ctx)
        };
        // `App::make('cache')`: what Laravel's container has bound to the key.
        if let Some(class) = container_make_class(
            all_owners.iter().map(AsRef::as_ref),
            method_name,
            text_args,
            ctx,
        ) {
            return vec![class];
        }

        // When there are multiple possible classes, resolve the method
        // return type through each and union the results.
        let class_expr = SubjectExpr::parse(class);
        if all_owners.len() > 1 {
            let mut union_results: Vec<Arc<ClassInfo>> = Vec::new();
            for owner in &all_owners {
                let private_owner = private_static_owner(owner, method_name, ctx);
                if private_owner.is_some()
                    && returns_late_static_bound(
                        private_owner.as_ref().unwrap_or(owner),
                        method_name,
                    )
                {
                    ClassInfo::push_unique_arc(&mut union_results, Arc::clone(owner));
                    continue;
                }
                let owner = private_owner.as_ref().unwrap_or(owner);
                let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
                    owner,
                    ctx.file.class_loader,
                    ctx.resolved_class_cache,
                );
                let called = method_run_by_call(&merged, method_name, true, &class_expr, ctx);
                let split_args = split_top_level_commas(text_args);
                let arg_refs = split_args.to_vec();
                let template_subs = Self::build_method_template_subs(
                    owner,
                    called.or_handler(&merged, true),
                    &arg_refs,
                    ctx,
                );
                let var_resolver = build_var_resolver(ctx);
                let arg_ty_resolver = |t: &str| Self::resolve_arg_text_to_type(t, ctx);
                let default_ty_resolver = |t: &str, namespace: Option<&str>| {
                    Self::resolve_arg_text_to_type(t, &ctx.written_in(namespace))
                };
                let mr_ctx = MethodReturnCtx::for_call(
                    ctx,
                    &template_subs,
                    &var_resolver,
                    &arg_ty_resolver,
                    &default_ty_resolver,
                    &written,
                    true,
                );
                ClassInfo::extend_unique_arc(
                    &mut union_results,
                    Self::resolve_method_return_types_with_args(owner, called, text_args, &mr_ctx),
                );
            }
            if !union_results.is_empty() {
                return union_results;
            }
        }
        let owner_class = all_owners.into_iter().next();

        // `ArrayHelper::getValueByPath($user, 'profile')` is typed by the
        // value the path reaches (see `crate::yii::array_helper`).
        if let Some(ref owner) = owner_class
            && let Some(method) = crate::yii::array_helper::path_method(&owner.fqn(), method_name)
            && let Some(ty) = crate::yii::array_helper::call_return_type(
                method,
                &split_top_level_commas(text_args),
                &|text| Self::resolve_arg_text_to_type(text, ctx),
                ctx,
            )
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        // `\Drupal::service('id')` is typed by the class the ID is built
        // from (see `crate::drupal::types`).
        if method_name.eq_ignore_ascii_case("service")
            && let Some(ref owner) = owner_class
            && let Some(backend) = ctx.file.backend
            && backend.is_drupal_project()
            && let Some(id) = first_literal_text_arg(text_args, "id")
            && let Some(classes) = crate::drupal::types::service_classes(
                backend,
                &owner.fqn(),
                method_name,
                id,
                ctx.file.class_loader,
            )
        {
            return classes;
        }
        // `\Drupal::config('acme.settings')` carries the name it reads.
        if method_name.eq_ignore_ascii_case("config")
            && let Some(ref owner) = owner_class
            && let Some(backend) = ctx.file.backend
            && backend.is_drupal_project()
            && let Some(name) = first_literal_text_arg(text_args, "name")
            && let Some(ty) = crate::drupal::types::config_object_type(
                backend,
                owner,
                method_name,
                name,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            )
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }
        // `\Drupal::entityQuery('node')` is a query tagged with the entity
        // type's classes (see `crate::drupal::types`).
        if method_name.eq_ignore_ascii_case("entityQuery")
            && let Some(ref owner) = owner_class
            && let Some(backend) = ctx.file.backend
            && backend.is_drupal_project()
            && let Some(id) = first_literal_text_arg(text_args, "entity_type")
            && let Some(ty) = crate::drupal::types::entity_query_type(
                backend,
                &owner.fqn(),
                method_name,
                id,
                ctx.file.uri,
            )
        {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return classes;
        }

        if let Some(ref owner) = owner_class {
            // A static call through a Laravel facade is typed by the
            // container class the facade forwards to, so that
            // `App::make(Foo::class)->…` sees the same
            // argument-dependent return the assignment path does.
            let concrete_owner = facade_concrete_owner(
                owner,
                method_name,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
                ctx.file.backend,
            );
            let owner = concrete_owner.as_ref().unwrap_or(owner);

            // `Child::make()` written in a parent class calls the parent's
            // own private method, with `static` standing for `Child`.
            let private_owner = private_static_owner(owner, method_name, ctx);
            if let Some(private) = &private_owner
                && returns_late_static_bound(private, method_name)
            {
                if let Some(ref mut hint_out) = return_type_hint_out {
                    let open = forwards_static
                        && !owner.is_final_for_types()
                        && owner.kind != ClassLikeKind::Enum;
                    let called = owner.fqn();
                    **hint_out = private
                        .get_method_ci(method_name)
                        .and_then(|method| method.return_type.as_ref())
                        .map(|ret| {
                            ret.replace_self_bound(&called, open.then_some(called.as_str()))
                        });
                }
                return vec![Arc::clone(owner)];
            }
            let owner = private_owner.as_ref().unwrap_or(owner);

            // Fully resolve the owner so post-resolution patches
            // (e.g. Laravel facade return-type corrections) and
            // inherited / interface-merged members are visible.
            // The static path otherwise reads the raw parsed class,
            // whose own real methods shadow the patched versions
            // that only exist on the merged class.  The call is
            // cached, so it doesn't duplicate work.
            //
            // `parent::get()` (or `Foo::get()` written out) from inside a
            // class that `@extends Foo<Dog>` reads the parent's `T` as the
            // `Dog` the child bound it to.
            let host = ctx
                .current_class
                .and_then(|class| ctx.file.trait_host(class));
            let caller = host.as_deref().or(ctx.current_class);
            let extends_args = caller
                .filter(|_| !owner.template_params.is_empty())
                .and_then(|caller| crate::inheritance::extends_type_args(caller, owner));
            let merged = crate::virtual_members::resolve_class_fully_with_type_args(
                owner,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
                extends_args.as_deref().unwrap_or_default(),
            );
            let called = method_run_by_call(&merged, method_name, true, &class_expr, ctx);

            let split_args = split_top_level_commas(text_args);
            let arg_refs = split_args.to_vec();
            let mut template_subs = Self::build_method_template_subs(
                &merged,
                called.or_handler(&merged, true),
                &arg_refs,
                ctx,
            );
            // A class a value names was already given its arguments.
            let named_directly =
                !class.starts_with('$') && !class.contains("::") && !is_self_or_static(class);
            if named_directly && extends_args.is_none() {
                erase_unbound_class_templates(&merged, caller, &mut template_subs);
            }

            // `parent::` forwards late static binding, so a `static`
            // return names the calling class rather than the parent that
            // declares it.  (`self::`/`static::` already name the caller.)
            let target = called.on(&merged);
            let lsb_caller = ctx
                .current_class
                .filter(|caller| !caller.name.is_empty() && class.eq_ignore_ascii_case("parent"));
            if let Some(caller) = lsb_caller
                && target
                    .and_then(|m| m.return_type.as_ref())
                    .is_some_and(PhpType::is_late_static_bound)
            {
                if let Some(ref mut hint_out) = return_type_hint_out
                    && let Some(m) = target
                    && let Some(substituted) = method_call_return_hint(
                        m,
                        &merged,
                        &called.handed_args(m, text_args),
                        &template_subs,
                        &build_var_resolver(ctx),
                        &written,
                        ctx,
                    )
                {
                    **hint_out = Some(resolve_hint_keywords(
                        substituted,
                        &merged,
                        ctx.file.class_loader,
                        |s| s.replace_self_bound(&merged.fqn(), Some(&caller.fqn())),
                    ));
                }
                let caller = (ctx.file.class_loader)(Fqn::new(&caller.fqn()))
                    .unwrap_or_else(|| Arc::new(caller.clone()));
                return vec![caller];
            }

            if let Some(ref mut hint_out) = return_type_hint_out
                && let Some(m) = called.on(&merged)
                && let Some(substituted) = method_call_return_hint(
                    m,
                    &merged,
                    &called.handed_args(m, text_args),
                    &template_subs,
                    &build_var_resolver(ctx),
                    &written,
                    ctx,
                )
            {
                // Resolve self/static/parent keywords to concrete
                // class names (mirrors instance path). Only the
                // `static`/`self` name is replaced, so
                // `static<array-key, string>` keeps its bound
                // arguments instead of collapsing to a bare class
                // name. A call on a class written by name is made on
                // exactly that class, so `static` is no longer late-bound,
                // and neither is it on a class nothing can extend.
                let fixed = !forwards_static
                    || merged.is_final_for_types()
                    || merged.kind == ClassLikeKind::Enum;
                **hint_out = Some(resolve_hint_keywords(
                    substituted,
                    &merged,
                    ctx.file.class_loader,
                    |s| {
                        if fixed {
                            s.replace_self_bound(&merged.fqn(), None)
                        } else {
                            s.replace_self(&merged.fqn())
                        }
                    },
                ));
            }

            let var_resolver = build_var_resolver(ctx);
            let arg_ty_resolver = |t: &str| Self::resolve_arg_text_to_type(t, ctx);
            let default_ty_resolver = |t: &str, namespace: Option<&str>| {
                Self::resolve_arg_text_to_type(t, &ctx.written_in(namespace))
            };
            let mr_ctx = MethodReturnCtx::for_call(
                ctx,
                &template_subs,
                &var_resolver,
                &arg_ty_resolver,
                &default_ty_resolver,
                &written,
                true,
            );
            if let Some((date_class, date_return_type)) =
                Self::configured_laravel_date_return(&merged, called.name(), ctx.file.class_loader)
            {
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(date_return_type);
                }
                return vec![date_class];
            }
            return Self::resolve_method_return_types_with_args(
                &merged, called, text_args, &mr_ctx,
            );
        }
        vec![]
    }

    /// `app(…)` / `myHelper(…)`: the standalone function call arm.
    pub(super) fn return_types_of_function_call(
        func_name: &str,
        text_args: &str,
        ctx: &ResolutionCtx<'_>,
        mut return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Vec<Arc<ClassInfo>> {
        let written = |name: &str| ctx.written_names().resolve_class(name);
        if let Some(cls) = laravel_helper_call_class(func_name, text_args, ctx) {
            return vec![cls];
        }
        if let Some(classes) = Self::return_types_of_call_user_func(
            func_name,
            text_args,
            ctx,
            return_type_hint_out.as_deref_mut(),
        ) {
            return classes;
        }

        // ── Array-producing / element-extracting functions ───
        // The stubs declare these as returning a bare `array` or
        // `mixed`, so the element-type rules in
        // `variable::array_func_rules` supply the real type.
        // The same rules run on the AST path when the call is an
        // assignment right-hand side; here they cover every
        // inline use (`array_map(…)[0]`, `f(array_filter(…))`).
        if !text_args.is_empty() {
            let owner_fqn = ctx.current_class.map(ClassInfo::fqn);
            let owner_name = owner_fqn.as_deref().unwrap_or("");
            let fn_args = TextArrayFuncArgs::new(text_args, ctx);

            // String builtins: the stub declares the widest string
            // the function can return, but a call whose arguments
            // are all literals has one answer, and other arguments
            // can still decide a refinement of `string`.  It names
            // no class, so it travels purely as the hint.
            if crate::type_engine::variable::string_func_rules::is_builtin_string_function(
                func_name,
                ctx.function_loader,
                ctx.cursor_offset,
            ) && let Some(folded) =
                crate::type_engine::variable::string_func_rules::string_func_return_type(
                    func_name, &fn_args,
                )
            {
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(folded);
                }
                return Vec::new();
            }

            // Element-extracting functions (`array_pop`, `current`,
            // …): the call's type *is* the element type.
            if let Some(element_type) = array_func_element_type(func_name, &fn_args) {
                let classes: Vec<Arc<ClassInfo>> =
                    crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                        &element_type,
                        owner_name,
                        ctx.file.all_classes,
                        ctx.file.class_loader,
                    );
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(element_type);
                }
                return classes;
            }

            // Array-producing functions (`array_filter`,
            // `array_map`, `iterator_to_array`, …): the container
            // type is what a caller indexing into the call
            // (`array_map(…)[0]`) needs, so it travels as the
            // hint.  The classes stay the element's, since an
            // array has none of its own.
            //
            // Both rules answer for the whole call, so they return
            // even with no classes to report: an element that names
            // no class (a scalar, an `array{…}` shape) still leaves
            // the hint carrying the real type.  Falling through
            // would overwrite it with the stub's bare `array` /
            // `mixed`, which is what these rules exist to replace.
            if let Some(raw_type) = array_func_raw_type(func_name, &fn_args) {
                let classes: Vec<Arc<ClassInfo>> = raw_type
                    .extract_value_type(true)
                    .map(|element_type| {
                        crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                            element_type,
                            owner_name,
                            ctx.file.all_classes,
                            ctx.file.class_loader,
                        )
                    })
                    .unwrap_or_default();
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(raw_type);
                }
                return classes;
            }
        }

        if let Some(fl) = ctx.function_loader
            && let Some(func_info) = fl(func_name, 0)
        {
            let call_site_name =
                crate::type_engine::type_ops::call_site_returns::call_site_name(&func_info);
            if func_info.conditional_return.is_some() || call_site_name.is_some() {
                let var_resolver = build_var_resolver(ctx);
                // `is <Type>` conditions on an argument that isn't a
                // literal (`preg_replace($p, $r, $subject)`) are
                // decided by the argument's resolved type, so the
                // branch a call takes matches what it was handed.
                let arg_ty_resolver = |t: &str| Self::resolve_arg_text_to_type(t, ctx);
                let default_ty_resolver = |t: &str, namespace: Option<&str>| {
                    Self::resolve_arg_text_to_type(t, &ctx.written_in(namespace))
                };
                // A function whose arguments decide its result
                // (`json_encode(…, JSON_THROW_ON_ERROR)` never returning
                // `false`, `filter_var()` returning what its filter
                // produces, `wp_parse_args()` merging two shapes) is
                // decided at the call site, more closely than its
                // conditional can say.
                let call_site = call_site_name.and_then(|name| {
                    // The file's own classes first: an anonymous class is
                    // only found there.
                    let class_loader = |fqn: crate::class_lookup::Fqn<'_>| {
                        crate::class_lookup::find_or_load_resolved(
                            fqn.as_str(),
                            ctx.file.all_classes,
                            ctx.file.class_loader,
                        )
                    };
                    crate::type_engine::type_ops::call_site_returns::call_site_return_type(
                        name,
                        &func_info.parameters,
                        text_args,
                        func_info.return_type.as_ref(),
                        Some(&arg_ty_resolver),
                        None,
                        Some(&class_loader),
                    )
                });
                let resolved_type = call_site.or_else(|| func_info
                    .conditional_return
                    .as_ref()
                    .and_then(|cond| {
                        if text_args.is_empty() {
                            return resolve_conditional_without_args(cond, &func_info.parameters);
                        }
                        // A condition over a template is judged by what the
                        // arguments bound it to.
                        let subs = (!func_info.template_bindings.is_empty()).then(|| {
                            let arg_texts: Vec<String> = split_top_level_commas(text_args)
                                .into_iter()
                                .map(str::to_string)
                                .collect();
                            crate::type_engine::conditional_resolution::template_subs_within_bounds(
                                crate::type_engine::variable::rhs_resolution::build_function_template_subs(
                                    &func_info, &arg_texts, None, ctx,
                                ),
                                &func_info.template_param_bounds,
                                ctx.file.class_loader,
                            )
                        });
                        let tpl = TemplateContext {
                            defaults: None,
                            params: &func_info.template_params,
                            bindings: &func_info.template_bindings,
                            arg_type_resolver: Some(&arg_ty_resolver),
                            default_type_resolver: Some(&default_ty_resolver),
                            this_type: None,
                            subs: subs.as_ref(),
                        };
                        resolve_conditional_with_text_args_and_defaults(
                            cond,
                            &func_info.parameters,
                            text_args,
                            Some(&var_resolver),
                            crate::type_engine::conditional_resolution::ConditionalClassContext {
                                calling: ctx.current_class.map(|c| c.fqn().as_str()),
                                declaring: None,
                                written_class: Some(&written),
                                namespace: func_info.namespace.as_deref(),
                            },
                            ctx.file.class_loader,
                            &tpl,
                        )
                    }));
                if let Some(parsed_ty) = resolved_type {
                    // The winning branch can name a function-level
                    // `@template` (`tap()` returns `TValue`), which
                    // only the call-site arguments fill in.
                    let parsed_ty =
                        crate::type_engine::variable::rhs_resolution::substitute_function_templates(
                            &func_info,
                            parsed_ty,
                            &split_top_level_commas(text_args)
                                .into_iter()
                                .map(str::to_string)
                                .collect::<Vec<String>>(),
                            None,
                            ctx,
                        );
                    let classes: Vec<Arc<ClassInfo>> =
                        crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                            &parsed_ty,
                            "",
                            ctx.file.all_classes,
                            ctx.file.class_loader,
                        );
                    // The collapsed conditional is the call's real
                    // type; report it even when it names no class
                    // (`string`, `list<string>`, an array shape), or
                    // callers that need the type string rather than a
                    // `ClassInfo` fall back to the declared
                    // `array`/`mixed` below.
                    //
                    // A branch that collapsed to bare `mixed` decided
                    // nothing, though.  The function-level `@template`
                    // substitution below still binds the parameter's
                    // default, which is what makes an argument-less
                    // `app()` its `Application::class` default rather
                    // than `mixed`, so leave the answer to it.
                    if !classes.is_empty() || !parsed_ty.is_mixed() {
                        if let Some(ref mut hint_out) = return_type_hint_out {
                            **hint_out = Some(parsed_ty);
                        }
                        return classes;
                    }
                }
            }
            // ── Function-level @template substitution ────────
            // When the function has template params and bindings,
            // infer concrete types from the arguments and apply
            // substitution to the return type before resolving.
            // Delegates to `build_function_template_subs` which
            // handles Direct, ArrayElement, and GenericWrapper
            // binding modes (e.g. `@param array<TKey, TValue>`).
            if !func_info.template_params.is_empty() && func_info.return_type.is_some() {
                let split_args: Vec<String> = if text_args.is_empty() {
                    vec![]
                } else {
                    split_top_level_commas(text_args)
                        .into_iter()
                        .map(|s| s.to_string())
                        .collect()
                };
                let subs =
                    crate::type_engine::variable::rhs_resolution::build_function_template_subs(
                        &func_info,
                        &split_args,
                        None,
                        ctx,
                    );

                if !subs.is_empty()
                    && let Some(ref ret) = func_info.return_type
                {
                    let substituted = crate::type_engine::call_resolution::substitute_call_return(
                        ret,
                        &subs,
                        &func_info.template_params,
                        &func_info.template_param_bounds,
                    );
                    let classes: Vec<Arc<ClassInfo>> =
                        crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                            &substituted,
                            "",
                            ctx.file.all_classes,
                            ctx.file.class_loader,
                        );
                    // Report the substituted type, not the raw
                    // `@return T[]` the fallback below would
                    // write: an unbound template param is
                    // useless to a caller reading the hint.
                    let bound = substituted != *ret;
                    if bound && let Some(ref mut hint_out) = return_type_hint_out {
                        **hint_out = Some(substituted);
                    }
                    if !classes.is_empty() {
                        return classes;
                    }
                    // A bound return that names no class of its own
                    // (`array_values(array<int, Product>)` is
                    // `list<Product>`; `array_keys(…)` is
                    // `list<int>`) still answers for the whole call.
                    // Falling through would overwrite the hint just
                    // set with the declared `list<TValue>`, handing
                    // the caller an unbound template parameter in
                    // place of the type it resolved.
                    if bound {
                        return classes;
                    }
                }
            }

            // No return type to go on: read it off the body, as for a
            // method without one.
            if func_info.return_type.is_none()
                && let Some(backend) = ctx.file.backend
                && let Some(inferred) =
                    crate::type_engine::call_resolution::try_infer_function_body_return_type(
                        backend, &func_info,
                    )
            {
                let classes =
                    crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                        &inferred,
                        "",
                        ctx.file.all_classes,
                        ctx.file.class_loader,
                    );
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(inferred);
                }
                return classes;
            }

            if let Some(ref ret) = func_info.return_type {
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(ret.clone());
                }
                return crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                    ret,
                    "",
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                );
            }
        }

        vec![]
    }

    /// `$fn(…)`: the variable invocation arm.
    pub(super) fn return_types_of_variable_invocation(
        var_name: &str,
        text_args: &str,
        ctx: &ResolutionCtx<'_>,
        return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Vec<Arc<ClassInfo>> {
        // Closures, arrow functions, and first-class callables are all
        // inferred as a `TypeKind::Callable` (see
        // `infer_closure_literal_type`), so `$fn`'s embedded return
        // type covers `$fn = function(): T {}`, `$fn = fn(): T => …`,
        // and `$fn = strlen(...)` / `$fn = $obj->method(...)` alike.
        let resolved_var_types =
            crate::type_engine::resolver::resolve_target_classes(var_name, AccessKind::Arrow, ctx);

        // That type was read with no arguments, so a template the call's
        // arguments bind is only bound by making the call the partial
        // application wraps.
        if resolved_var_types
            .iter()
            .any(|rt| rt.type_string.is_closure())
            && let Some(call) = Self::invoked_partial_application_call(
                var_name,
                ctx.file.content,
                ctx.cursor_offset,
                text_args,
            )
            && let SubjectExpr::CallExpr { callee, args_text } = &SubjectExpr::parse(&call)
        {
            return Self::resolve_call_return_types_on_receiver(
                callee,
                args_text,
                None,
                ctx,
                return_type_hint_out,
            );
        }
        Self::return_types_of_invoked_value(
            resolved_var_types,
            text_args,
            ctx,
            return_type_hint_out,
        )
    }

    /// `call_user_func($callback, …)` / `call_user_func_array($callback,
    /// …)`: whatever calling `$callback` returns.  `None` for any other
    /// function, or when the callback's type is unknown.
    fn return_types_of_call_user_func(
        func_name: &str,
        text_args: &str,
        ctx: &ResolutionCtx<'_>,
        return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        let name = func_name.strip_prefix('\\').unwrap_or(func_name);
        if !name.eq_ignore_ascii_case("call_user_func")
            && !name.eq_ignore_ascii_case("call_user_func_array")
        {
            return None;
        }
        let args = split_top_level_commas(text_args);
        let callback = crate::call_args::first_param_text_arg(&args, "callback")?;
        // `call_user_func_array($f, $args)` is the call `$f(...$args)`.
        let from_array = name.eq_ignore_ascii_case("call_user_func_array");
        let handed: Vec<String> = args
            .iter()
            .filter(|arg| !std::ptr::eq(crate::call_args::text_arg_value(arg), callback))
            .map(|arg| {
                if from_array {
                    format!("...{}", crate::call_args::text_arg_value(arg))
                } else {
                    arg.to_string()
                }
            })
            .collect();
        Self::return_types_of_invoked_first_arg(
            text_args,
            &handed.join(", "),
            ctx,
            return_type_hint_out,
        )
    }

    /// What calling the callable `text_args` bind to the callee's first
    /// parameter, `$callback`, returns when handed the arguments
    /// `call_args`.  `None` when its type is unknown.
    fn return_types_of_invoked_first_arg(
        text_args: &str,
        call_args: &str,
        ctx: &ResolutionCtx<'_>,
        return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        let callback =
            crate::call_args::first_param_text_arg(&split_top_level_commas(text_args), "callback")?;
        if callback.starts_with("...") {
            return None;
        }
        let ty = Self::resolve_arg_text_to_type(callback, ctx)?;
        let owner_fqn = ctx.current_class.map(ClassInfo::fqn);
        let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
            &ty,
            owner_fqn.as_deref().unwrap_or(""),
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        let callback_types = if classes.is_empty() {
            vec![ResolvedType::from_type_string(ty)]
        } else {
            classes
                .into_iter()
                .map(|class| ResolvedType::from_both_arc(ty.clone(), class))
                .collect()
        };
        let mut hint = None;
        let classes =
            Self::return_types_of_invoked_value(callback_types, call_args, ctx, Some(&mut hint));
        let hint = hint?;
        if let Some(hint_out) = return_type_hint_out {
            *hint_out = Some(hint);
        }
        Some(classes)
    }

    /// What calling a value of one of `resolved_var_types` with `text_args`
    /// returns: read from the callable type it carries, the function or
    /// method an array or string callable names, or its class's
    /// `__invoke()`.
    fn return_types_of_invoked_value(
        resolved_var_types: Vec<ResolvedType>,
        text_args: &str,
        ctx: &ResolutionCtx<'_>,
        mut return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Vec<Arc<ClassInfo>> {
        for rt in &resolved_var_types {
            if let Some(ret_type) = rt.type_string.callable_return_type() {
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(ret_type.clone());
                }
                return crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                    ret_type,
                    "",
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                );
            }
        }

        if let Some(ret_type) = Self::named_callable_return(
            resolved_var_types.iter().map(|rt| &rt.type_string),
            Some(&|| HandedArg::from_text(text_args, ctx)),
            ctx,
        ) {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ret_type,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ret_type);
            }
            return classes;
        }

        // An object with an __invoke() method returns __invoke()'s
        // return type.  Set the raw hint even when the return type is
        // scalar (e.g. `__invoke(): int`), so a caller reading
        // `return_type_hint_out` still sees it —
        // `type_hint_to_classes_typed_returned` only has classes to
        // hand back.
        let var_classes = ResolvedType::into_arced_classes(resolved_var_types);
        for owner in &var_classes {
            if let Some(invoke) = owner.get_method("__invoke")
                && let Some(ref ret) = invoke.return_type
            {
                if let Some(ref mut hint_out) = return_type_hint_out {
                    **hint_out = Some(ret.clone());
                }
                return crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                    ret,
                    "",
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                );
            }
        }

        vec![]
    }

    /// `new ClassName(…)`: the constructor call arm.  The return type is
    /// always the class itself; when the class has `@template` params and
    /// the constructor binds them, concrete types are inferred from
    /// `text_args` so that chained calls like `(new C("foo"))->get()`
    /// propagate generics correctly.
    pub(super) fn return_types_of_constructor_call(
        class_name: &str,
        text_args: &str,
        ctx: &ResolutionCtx<'_>,
        mut return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Vec<Arc<ClassInfo>> {
        // `new $class(…)` builds whatever class the value names.
        if crate::type_engine::subject_expr::names_class_at_runtime(class_name) {
            let built = crate::type_engine::resolver::resolve_target_classes_expr(
                &SubjectExpr::NewExpr {
                    class_name: class_name.to_string(),
                },
                crate::AccessKind::Arrow,
                ctx,
            );
            return ResolvedType::into_arced_classes(built);
        }

        // `new X` is a source-level reference: an unqualified name
        // resolves against the current namespace before the global
        // scope, so a same-namespace class wins over a global stub
        // of the same short name.
        let fqn = ctx.written_names().resolve_class(class_name);
        let cls_arc = crate::class_lookup::find_class_by_fqn(ctx.file.all_classes, &fqn)
            .map(Arc::clone)
            .or_else(|| (ctx.file.class_loader)(Fqn::new(&fqn)));
        let cls_arc = match cls_arc {
            Some(c) => c,
            None => return vec![],
        };

        // `new ReflectionProperty(C::class, 'name')` is the value
        // `ReflectionClass::getProperty('name')` builds, written
        // the other way, so it carries the same class and name.
        if is_reflected_property_class(cls_arc.fqn().as_str())
            && let Some(ty) =
                resolve_reflected_property_at_new(&cls_arc, &split_top_level_commas(text_args), ctx)
        {
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ty);
            }
            return vec![cls_arc];
        }

        if cls_arc.template_params.is_empty() {
            // `new static` builds whichever class the code runs in.
            if class_name.eq_ignore_ascii_case("static")
                && let Some(ref mut hint_out) = return_type_hint_out
            {
                **hint_out = Some(PhpType::static_type(cls_arc.fqn()));
            }
            return vec![cls_arc];
        }

        // An omitted argument still binds through its parameter's default,
        // so `new E` and `new E()` go through here too.
        let arg_texts = split_top_level_commas(text_args);
        let (generic_type, substituted) =
            crate::type_engine::call_resolution::instantiate_class(&cls_arc, &arg_texts, ctx);
        if let Some(ref mut hint_out) = return_type_hint_out {
            **hint_out = Some(generic_type);
        }
        vec![substituted]
    }

    /// Any other callee form: a nested `CallExpr` used as a callee, a
    /// `PropertyChain` for `($this->prop)()`, or a `ClassName` that
    /// `SubjectExpr::parse` could not distinguish from a function name.
    pub(super) fn return_types_of_other_callee(
        callee: &SubjectExpr,
        text_args: &str,
        ctx: &ResolutionCtx<'_>,
        mut return_type_hint_out: Option<&mut Option<PhpType>>,
    ) -> Vec<Arc<ClassInfo>> {
        // The stub can only say `fromCallable()` makes a `Closure`; calling
        // that closure calls the callable it was handed.
        if let SubjectExpr::CallExpr {
            callee: from_callable,
            args_text,
        } = callee
            && let SubjectExpr::StaticMethodCall { class, method } = from_callable.as_ref()
            && method.eq_ignore_ascii_case("fromCallable")
            && crate::type_engine::resolver::resolve_static_owner_classes(class, ctx)
                .first()
                .is_some_and(|owner| owner.fqn() == "Closure")
            && let Some(classes) = Self::return_types_of_invoked_first_arg(
                args_text,
                text_args,
                ctx,
                return_type_hint_out.as_deref_mut(),
            )
        {
            return classes;
        }

        let callee_resolved = crate::type_engine::resolver::resolve_target_classes_expr(
            callee,
            AccessKind::Arrow,
            ctx,
        );

        // A callable-typed callee carries its return type in the
        // type string rather than on a class, which is how a
        // property annotated `@var callable(): Scope` arrives
        // here.  Read it the same way the `$fn(…)` path does.
        let callable_types =
            crate::type_engine::call_resolution::invoked_value_types(callee, &callee_resolved, ctx);
        for ty in &callable_types {
            if let Some(ret_type) = ty.callable_return_type() {
                let classes: Vec<Arc<ClassInfo>> =
                    crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                        ret_type,
                        "",
                        ctx.file.all_classes,
                        ctx.file.class_loader,
                    );
                if !classes.is_empty() {
                    if let Some(ref mut hint_out) = return_type_hint_out {
                        **hint_out = Some(ret_type.clone());
                    }
                    return classes;
                }
            }
        }

        if let Some(ret_type) = Self::named_callable_return(
            &callable_types,
            Some(&|| HandedArg::from_text(text_args, ctx)),
            ctx,
        ) {
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                &ret_type,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if let Some(ref mut hint_out) = return_type_hint_out {
                **hint_out = Some(ret_type);
            }
            return classes;
        }
        // What was resolved are the classes of the array's elements, and
        // calling the array calls none of them.
        if callee.is_array_literal() {
            return vec![];
        }

        let callee_classes = ResolvedType::into_arced_classes(callee_resolved);

        // When the callee resolves to an object with __invoke(),
        // the call returns __invoke()'s return type, not the
        // object itself.  This handles `($this->formatter)()`.
        for owner in &callee_classes {
            if let Some(invoke) = owner.get_method("__invoke")
                && let Some(ref ret) = invoke.return_type
            {
                let classes: Vec<Arc<ClassInfo>> =
                    crate::type_engine::type_resolution::type_hint_to_classes_typed_returned(
                        ret,
                        "",
                        ctx.file.all_classes,
                        ctx.file.class_loader,
                    );
                if !classes.is_empty() {
                    return classes;
                }
            }
        }

        callee_classes
    }
}

/// The method a call to `method_name` on `merged` runs: what answers in its
/// place when the call site cannot see it (see [`typed_magic_call_handler`]),
/// else the one of that name.  `receiver` is what the call is written on.
pub(crate) fn method_run_by_call<'n>(
    merged: &'n Arc<ClassInfo>,
    method_name: &'n str,
    is_static: bool,
    receiver: &SubjectExpr,
    ctx: &ResolutionCtx<'_>,
) -> CalledMethod<'n> {
    merged
        .get_method_ci(method_name)
        .and_then(|method| {
            typed_magic_call_handler(
                method,
                merged,
                method_name,
                is_static,
                CallScope {
                    ctx,
                    receiver_binds_scope: receiver.is_self_like(),
                },
            )
        })
        .map_or(CalledMethod::Named(method_name), |answer| {
            CalledMethod::answered_by(answer, method_name)
        })
}

/// The class a call with a literal first argument gets from Laravel's
/// container, for the first of `owners` that is one.
fn container_make_class<'o>(
    mut owners: impl Iterator<Item = &'o ClassInfo>,
    method_name: &str,
    text_args: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<Arc<ClassInfo>> {
    let backend = ctx.file.backend?;
    if !text_args.trim_start().starts_with(['\'', '"']) {
        return None;
    }
    let args = split_top_level_commas(text_args);
    let key = crate::text_scan::unquote_php_string(args.first()?.trim())?;
    owners.find_map(|owner| {
        backend.container_make_class(owner, method_name, key, ctx.file.class_loader)
    })
}

/// The class declaring the private method a `Class::method()` call written in
/// a parent of `owner` reaches (see [`private_member_owner_at`]).
fn private_static_owner(
    owner: &ClassInfo,
    method_name: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<Arc<ClassInfo>> {
    private_member_owner_at(owner, AccessedMember::method(method_name, true), ctx)?.class_info
}

/// The return type a call to `m`, declared on `owner`, hands on as its hint:
/// the conditional `@return` decided by the call's arguments, else the
/// declared return type, with the call's template bindings substituted and
/// any conditional nested inside it collapsed.
///
/// The hint becomes the receiver of the next link in a chain, or the type of
/// an argument binding the enclosing call's templates, so a conditional left
/// raw here would be read as an uninhabited type expression or widened to
/// the method's native return type.
fn method_call_return_hint(
    m: &MethodInfo,
    owner: &ClassInfo,
    text_args: &str,
    template_subs: &HashMap<String, PhpType>,
    var_resolver: &dyn Fn(&str) -> Vec<String>,
    written: &dyn Fn(&str) -> String,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let arg_ty_resolver = |t: &str| Backend::resolve_arg_text_to_type(t, ctx);
    let default_ty_resolver = |t: &str, namespace: Option<&str>| {
        Backend::resolve_arg_text_to_type(t, &ctx.written_in(namespace))
    };
    let mr_ctx = MethodReturnCtx::for_call(
        ctx,
        template_subs,
        var_resolver,
        &arg_ty_resolver,
        &default_ty_resolver,
        written,
        false,
    );
    let substituted = resolve_conditional_return_hint(m, text_args, template_subs, &mr_ctx, owner)
        .or_else(|| {
            m.return_type.as_ref().map(|ret| {
                if template_subs.is_empty() {
                    ret.clone()
                } else {
                    crate::type_engine::call_resolution::substitute_call_return(
                        ret,
                        template_subs,
                        m.template_params(),
                        m.template_param_bounds(),
                    )
                }
            })
        })?;
    // Collapse any conditional nested inside the return type (e.g.
    // `Collection<($k is array|string ? array-key : TGroupKey), …>`)
    // against this call's arguments.
    if !substituted.contains_conditional() {
        return Some(substituted);
    }
    let tpl = TemplateContext {
        defaults: Some(template_subs),
        params: m.template_params(),
        bindings: m.template_bindings(),
        arg_type_resolver: Some(&arg_ty_resolver),
        default_type_resolver: Some(&default_ty_resolver),
        this_type: None,
        subs: None,
    };
    Some(
        crate::type_engine::conditional_resolution::evaluate_nested_conditionals_text(
            &substituted,
            &m.parameters,
            text_args,
            Some(var_resolver),
            crate::type_engine::conditional_resolution::ConditionalClassContext {
                calling: ctx.current_class.map(|c| c.fqn().as_str()),
                declaring: Some(owner.fqn().as_str()),
                written_class: Some(written),
                namespace: m.default_namespace(),
            },
            ctx.file.class_loader,
            &tpl,
        ),
    )
}

/// The value of the argument that binds a call's first parameter, named
/// `name`, when it is a plain string literal.
pub(crate) fn first_literal_text_arg<'t>(text_args: &'t str, name: &str) -> Option<&'t str> {
    let args = split_top_level_commas(text_args);
    let first = crate::call_args::first_param_text_arg(&args, name)?;
    crate::text_scan::unquote_php_string(first.trim())
}

/// The intersection a `static` or `$this` return of `method_name` names
/// when the receiver `rt` is one, or `None` for any other receiver or
/// return type.
fn late_bound_intersection(
    owner: &ClassInfo,
    called: CalledMethod<'_>,
    rt: &ResolvedType,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    if !matches!(rt.type_string.kind(), TypeKind::Intersection(_)) {
        return None;
    }
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        owner,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let ret = called.on(&merged)?.return_type.as_ref()?;
    if !ret.is_self_like() {
        return None;
    }
    let late_bound = ret.replace_self_over_type(&owner.fqn(), &rt.type_string);
    matches!(late_bound.kind(), TypeKind::Intersection(_)).then_some(late_bound)
}

#[cfg(test)]
mod tests {
    use crate::Backend;
    use crate::php_type::PhpType;

    #[test]
    fn text_call_resolution_keeps_a_builtin_path_literal() {
        let backend = Backend::new_test();
        let directory = tempfile::tempdir().unwrap();
        let uri = crate::util::path_to_uri(&directory.path().join("path.php"));
        let file = backend.file_context(&uri);
        let loaders = backend.file_loaders(&file);
        let ctx = loaders.resolution_ctx_at("<?php", 0);
        let mut hint = None;
        let classes = Backend::return_types_of_function_call(
            "\\dirname",
            "'views/page.php'",
            &ctx,
            Some(&mut hint),
        );
        assert!(classes.is_empty());
        assert_eq!(hint, Some(PhpType::literal_string_value("views")));
        Backend::return_types_of_function_call("dirname", "__FILE__", &ctx, Some(&mut hint));
        assert_eq!(
            hint,
            Some(PhpType::literal_string_value(
                directory.path().to_string_lossy()
            ))
        );
    }

    #[test]
    fn text_call_resolution_does_not_fold_an_interpolated_string() {
        let backend = Backend::new_test();
        let directory = tempfile::tempdir().unwrap();
        let uri = crate::util::path_to_uri(&directory.path().join("path.php"));
        let file = backend.file_context(&uri);
        let loaders = backend.file_loaders(&file);
        let ctx = loaders.resolution_ctx_at("<?php", 0);
        let mut hint = None;
        Backend::return_types_of_function_call("strtoupper", "\"a $name\"", &ctx, Some(&mut hint));
        assert!(hint.as_ref().is_none_or(|ty| ty.as_literal().is_none()));
        Backend::return_types_of_function_call("strtoupper", "\"a\"", &ctx, Some(&mut hint));
        assert_eq!(hint, Some(PhpType::literal_string_value("A")));
        Backend::return_types_of_function_call(
            "strtoupper",
            "\"a $name\" . 'b'",
            &ctx,
            Some(&mut hint),
        );
        assert!(
            hint.as_ref().is_none_or(|ty| ty.as_literal().is_none()),
            "{hint:?}"
        );
    }
}

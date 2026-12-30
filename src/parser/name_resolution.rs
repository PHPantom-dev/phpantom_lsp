//! Qualifying the class names a parsed declaration spells, against its
//! file's imports and namespace while those are still in scope.
//!
//! `extends`, `implements`, trait `use`, mixins, member and function
//! types, `@property`/`@method` tags, template bounds and constant
//! initializers all come out as resolved names, so a consumer in another
//! file never needs the declaring file's use-map.

use std::collections::HashMap;
use std::sync::Arc;

use crate::Backend;
use crate::atom::{Atom, atom};
use crate::names::{lookup_import, resolve_to_fqn};
use crate::php_type::PhpType;
use crate::type_engine::type_ops::docblock_narrowing;
use crate::types::{
    ClassInfo, DocProperty, DocTypeSlot, DocblockMembers, FunctionInfo, MethodInfo, NamespaceSpan,
    ParameterInfo, SeeRef, TypeAliasDef, UnverifiedDocType,
};

/// The imports and namespace a declaration's names are qualified against.
#[derive(Clone, Copy)]
struct NameScope<'a> {
    use_map: &'a HashMap<String, String>,
    /// The `use const` table: a constant may stand in a docblock type
    /// (`$flag is PREG_SPLIT_NO_EMPTY`, `key-of<TABLE>`).
    constant_imports: &'a HashMap<String, String>,
    namespace: &'a Option<String>,
}

impl<'a> NameScope<'a> {
    /// A resolver for the names a type spells in this scope, leaving
    /// `skip_names` (template parameters and type alias names) as written.
    fn type_resolver<'s>(self, skip_names: &'s [String]) -> impl Fn(&str) -> String + 's
    where
        'a: 's,
    {
        Backend::build_type_resolver(
            self.use_map,
            self.constant_imports,
            self.namespace,
            skip_names,
        )
    }

    /// A resolver for the names a native hint spells in this scope.
    ///
    /// PHP knows nothing of templates and type aliases, so a hint spelled
    /// like one of `docblock_names` still names a class. A global class
    /// keeps a leading `\` there, which is what tells it from the template
    /// or alias once both are just a name in a type.
    fn native_resolver<'s>(self, docblock_names: &'s [String]) -> impl Fn(&str) -> String + 's
    where
        'a: 's,
    {
        let resolve = self.type_resolver(&[]);
        move |name: &str| {
            let resolved = resolve(name);
            if docblock_names.contains(&resolved) {
                format!("\\{resolved}")
            } else {
                resolved
            }
        }
    }
}

/// Qualify each of `types` against `resolver` in place, answering whether
/// any of them changed.
///
/// A type none of whose names changes keeps its allocation rather than
/// being replaced by an equal copy.
fn qualify_in_place<'t>(
    types: impl IntoIterator<Item = &'t mut PhpType>,
    resolver: &dyn Fn(&str) -> String,
) -> bool {
    let mut changed = false;
    for ty in types {
        let resolved = ty.resolve_names(resolver);
        if resolved != *ty {
            *ty = resolved;
            changed = true;
        }
    }
    changed
}

/// The native hint to record for a slot whose docblock settled on
/// `settled` in place of `native` (`None` when the slot has none), both
/// qualified, when loading the declaration has to check what the slot
/// holds ([`docblock_narrowing::needs_class_hierarchy`]).
///
/// The hint accepts `null` when the slot `defaults_to_null`.  A slot with
/// no hint is checked against `mixed`.
fn native_to_verify(
    settled: &PhpType,
    native: Option<&PhpType>,
    defaults_to_null: bool,
    not_a_class: &dyn Fn(&str) -> bool,
) -> Option<PhpType> {
    if !docblock_narrowing::needs_class_hierarchy(settled, native, not_a_class) {
        return None;
    }
    Some(match native {
        Some(native) if defaults_to_null => native.clone().or_null(),
        Some(native) => native.clone(),
        None => PhpType::mixed(),
    })
}

/// Qualify the class each `@see` reference names, so a hover in another
/// file can link to it.  `self_fqn` and `parent_fqn` are the classes
/// `self` (and `static`) and `parent` name, when the declaration sits in a
/// class.
fn qualify_see_refs(
    refs: &mut [SeeRef],
    scope: NameScope<'_>,
    self_fqn: Option<&str>,
    parent_fqn: Option<&str>,
) {
    for see in refs {
        see.class = match see.written_class() {
            None => None,
            Some(name)
                if name.eq_ignore_ascii_case("self") || name.eq_ignore_ascii_case("static") =>
            {
                self_fqn.map(atom)
            }
            Some(name) if name.eq_ignore_ascii_case("parent") => parent_fqn.map(atom),
            Some(name) => Some(atom(&resolve_to_fqn(name, scope.use_map, scope.namespace))),
        };
    }
}

/// `value`, initializer text written in a block whose namespace is
/// `namespace` and whose imports are `use_map` and `constant_imports`, with
/// the classes and the constants with one meaning that it names spelled
/// fully qualified, or `None` when nothing in it needs that.
pub(super) fn qualify_initializer(
    value: &str,
    use_map: &HashMap<String, String>,
    constant_imports: &HashMap<String, String>,
    namespace: &Option<String>,
) -> Option<String> {
    let resolve = |name: &str| resolve_to_fqn(name, use_map, namespace);
    let mut qualified = super::initializers::qualify_new_and_closure_class_names(
        value,
        namespace.as_deref(),
        &resolve,
    );
    if let Some(constants) = super::initializers::qualify_constant_names(
        qualified.as_deref().unwrap_or(value),
        namespace,
        use_map,
        constant_imports,
    ) {
        qualified = Some(constants);
    }
    if let Some(classes) = super::initializers::qualify_class_names(
        qualified.as_deref().unwrap_or(value),
        namespace.as_deref(),
        &resolve,
    ) {
        qualified = Some(classes);
    }
    qualified
}

/// Qualify the names a parameter's default and the classes its types
/// spell, those of a native hint with `native_resolver`.
///
/// `qualify_native` says whether the native hint is qualified too: a
/// method's is, while a function's is kept as written (see "Source Names
/// and Resolved Names" in `docs/ARCHITECTURE.md`).
fn qualify_param(
    param: &mut ParameterInfo,
    resolver: &dyn Fn(&str) -> String,
    native_resolver: &dyn Fn(&str) -> String,
    scope: NameScope<'_>,
) {
    crate::parser::qualify_param_default(param, scope.use_map, scope.namespace);
    if let Some(qualified) = param.default_value.as_deref().and_then(|value| {
        super::initializers::qualify_constant_names(
            value,
            scope.namespace,
            scope.use_map,
            scope.constant_imports,
        )
    }) {
        param.default_value = Some(qualified);
    }
    if param.native_type_hint == param.type_hint {
        qualify_in_place(&mut param.type_hint, native_resolver);
        param.native_type_hint = param.type_hint.clone();
    } else {
        qualify_in_place(&mut param.type_hint, resolver);
        qualify_in_place(&mut param.native_type_hint, native_resolver);
    }
    // `@param-closure-this` names a class the same way the rest of the
    // docblock does, so it is resolved against the declaring file's
    // imports here.  The call site, which is where the closure's `$this`
    // is read, has no access to this file's use-map.
    qualify_in_place(
        param
            .closure_this_type
            .iter_mut()
            .chain(&mut param.param_out_type),
        resolver,
    );
}

impl Backend {
    /// Qualify the class names in each standalone function's types against
    /// the `namespace` block that declared it, the way
    /// [`resolve_parent_class_names`](Self::resolve_parent_class_names)
    /// qualifies a method's, so cross-file consumers can resolve them
    /// without the declaring file's use-map.
    ///
    /// `blocks` and the file-wide `use_map`, `constant_imports` and
    /// `namespace` are read as in
    /// [`resolve_parent_class_names_by_block`](Self::resolve_parent_class_names_by_block).
    pub(super) fn qualify_function_names(
        functions: &mut [FunctionInfo],
        blocks: &[NamespaceSpan],
        use_map: &HashMap<String, String>,
        constant_imports: &HashMap<String, String>,
        namespace: &Option<String>,
    ) {
        let multi_block = blocks.len() > 1;
        for func in functions {
            let skip_names: Vec<String> =
                func.template_params.iter().map(|a| a.to_string()).collect();
            // Use the function's own namespace (not the file-level one)
            // so that multi-namespace files resolve return types
            // against the correct namespace block.  A function in a
            // file's global `namespace { }` block has none, and must
            // not borrow the namespace of another block.
            let func_ns = if multi_block {
                func.namespace.clone()
            } else {
                func.namespace.clone().or_else(|| namespace.clone())
            };
            let (func_use_map, func_constant_imports) = match blocks
                .iter()
                .filter(|_| multi_block)
                .find(|span| func.name_offset >= span.start && func.name_offset <= span.end)
            {
                Some(span) => (&span.use_map, &span.symbol_imports.constants),
                None => (use_map, constant_imports),
            };
            let scope = NameScope {
                use_map: func_use_map,
                constant_imports: func_constant_imports,
                namespace: &func_ns,
            };
            let resolver = scope.type_resolver(&skip_names);
            let native_resolver = scope.native_resolver(&skip_names);
            // The types the docblock settled with a class the native
            // hint does not name, for loading the function to check.
            let not_a_class = |name: &str| skip_names.iter().any(|t| t == name);
            let mut unverified: Vec<UnverifiedDocType> = Vec::new();

            // Asked before qualifying, which sets every class name
            // apart from the hint as written.
            let return_from_docblock = func.return_type != func.native_return_type;
            if return_from_docblock {
                qualify_in_place(&mut func.return_type, &resolver);
            } else {
                qualify_in_place(&mut func.return_type, &native_resolver);
            }
            qualify_in_place(&mut func.native_return_type, &native_resolver);
            if return_from_docblock
                && let Some(settled) = &func.return_type
                && docblock_narrowing::needs_class_hierarchy(
                    settled,
                    func.native_return_type.as_ref(),
                    &not_a_class,
                )
            {
                unverified.push(UnverifiedDocType {
                    member: func.name,
                    slot: DocTypeSlot::Return,
                    native: func
                        .native_return_type
                        .clone()
                        .unwrap_or_else(PhpType::mixed),
                });
            }
            let func_name = func.name;
            for (position, param) in func.parameters.make_mut().iter_mut().enumerate() {
                let from_docblock = param.type_hint != param.native_type_hint;
                qualify_param(param, &resolver, &native_resolver, scope);
                if from_docblock
                    && let Some(settled) = &param.type_hint
                    && let Some(native) = native_to_verify(
                        settled,
                        param.native_type_hint.as_ref(),
                        param.defaults_to_null(),
                        &not_a_class,
                    )
                {
                    unverified.push(UnverifiedDocType {
                        member: func_name,
                        slot: DocTypeSlot::Param(position as u32),
                        native,
                    });
                }
            }
            // The conditional return type and `@throws` name classes, and
            // `@template T of Bound` bounds, their defaults and
            // `@phpstan-assert` types are matched against fully qualified
            // types.
            qualify_in_place(
                func.conditional_return
                    .iter_mut()
                    .chain(&mut func.throws)
                    .chain(func.template_param_bounds.values_mut())
                    .chain(func.template_param_defaults.iter_mut().map(|(_, d)| d))
                    .chain(
                        func.type_assertions
                            .iter_mut()
                            .map(|a| &mut a.asserted_type),
                    ),
                &resolver,
            );
            func.unverified_doc_types = unverified.into_boxed_slice();
            qualify_see_refs(&mut func.see_refs, scope, None, None);
        }
    }

    /// [`resolve_parent_class_names`](Self::resolve_parent_class_names)
    /// for every class of a file, each against the `namespace` block that
    /// declared it.
    ///
    /// `classes` pairs each class with its namespace and the index of its
    /// block in `blocks` (`None` outside any block).  PHP scopes both the
    /// namespace and the `use` imports to a block, so in a file with several
    /// blocks each block's classes are resolved with that block's own
    /// imports.  A file with at most one block resolves everything against
    /// the file-wide `use_map` and `namespace` in one pass.
    pub(crate) fn resolve_parent_class_names_by_block(
        classes: &mut [(ClassInfo, Option<String>, Option<usize>)],
        blocks: &[NamespaceSpan],
        use_map: &HashMap<String, String>,
        constant_imports: &HashMap<String, String>,
        namespace: &Option<String>,
    ) {
        let multi_block = blocks.len() > 1;
        let mut groups: Vec<Option<usize>> = Vec::new();
        for (_, _, block) in classes.iter() {
            let key = if multi_block { *block } else { None };
            if !groups.contains(&key) {
                groups.push(key);
            }
        }
        for group in groups {
            let indices: Vec<usize> = (0..classes.len())
                .filter(|&i| !multi_block || classes[i].2 == group)
                .collect();
            let mut members: Vec<ClassInfo> = indices
                .iter()
                .map(|&i| std::mem::take(&mut classes[i].0))
                .collect();
            match group.and_then(|b| blocks.get(b)) {
                Some(block) => Self::resolve_parent_class_names(
                    &mut members,
                    &block.use_map,
                    &block.symbol_imports.constants,
                    &block.namespace,
                ),
                None if multi_block => {
                    Self::resolve_parent_class_names(&mut members, use_map, constant_imports, &None)
                }
                None => Self::resolve_parent_class_names(
                    &mut members,
                    use_map,
                    constant_imports,
                    namespace,
                ),
            }
            for (cls, &i) in members.into_iter().zip(&indices) {
                classes[i].0 = cls;
            }
        }
    }

    /// Resolve `parent_class` short names in a list of `ClassInfo` to
    /// fully-qualified names using the file's `use_map` and `namespace`.
    ///
    /// Rules (matching PHP name resolution):
    ///   1. Already fully-qualified (`\Foo\Bar`) → strip leading `\`
    ///   2. Qualified (`Foo\Bar`) → if first segment is in use_map, expand it;
    ///      otherwise prepend current namespace
    ///   3. Unqualified (`Bar`) → check use_map; otherwise prepend namespace
    ///   4. No namespace and not in use_map → keep as-is
    ///
    /// `constant_imports` is the file's `use const` table: a constant may
    /// stand in a docblock type (`$flag is PREG_SPLIT_NO_EMPTY`,
    /// `key-of<TABLE>`), so the type resolver reads it after the class
    /// imports.
    pub fn resolve_parent_class_names(
        classes: &mut [ClassInfo],
        use_map: &HashMap<String, String>,
        constant_imports: &HashMap<String, String>,
        namespace: &Option<String>,
    ) {
        let scope = NameScope {
            use_map,
            constant_imports,
            namespace,
        };
        let any_aliases = classes.iter().any(|c| !c.type_aliases.is_empty());

        for class in classes.iter_mut() {
            // A type alias is scoped to the class that declares it, so only
            // its own alias names are kept from being qualified as classes.
            let alias_names: Vec<Atom> = class.type_aliases.keys().copied().collect();
            Self::qualify_class_references(class, scope);
            if class.laravel.is_some() {
                Self::qualify_laravel_names(class, scope);
            }
            Self::qualify_generic_args_and_bounds(class, scope, &alias_names);

            // Resolve class-like names in method return types and property
            // type hints so that cross-file resolution works correctly.
            // For example, if a method returns `Country` and the file has
            // `use Acme\Core\Enums\Country`, the return type becomes
            // the FQN `Acme\Core\Enums\Country`.
            //
            // Template params and type alias names are excluded to avoid
            // mangling generic types and locally-defined type aliases.
            let skip_names: Vec<String> = class
                .template_params
                .iter()
                .chain(&alias_names)
                .map(|a| a.to_string())
                .collect();
            let resolver = scope.type_resolver(&skip_names);
            let native_resolver = scope.native_resolver(&skip_names);

            // Also resolve class-like names inside type alias definitions
            // so that `@phpstan-type ActiveUser User` where `User` is
            // imported via `use App\Models\User` becomes `App\Models\User`.
            for def in class.type_aliases.values_mut() {
                match def {
                    TypeAliasDef::Import { source_class, .. } => {
                        // Imported alias — resolve the source class name.
                        let resolved_class = resolve_to_fqn(source_class, use_map, namespace);
                        if resolved_class != *source_class {
                            *source_class = resolved_class;
                        }
                    }
                    TypeAliasDef::Local { body, params } if params.is_empty() => {
                        qualify_in_place([body], &resolver);
                    }
                    // A generic alias's parameters are names of its own,
                    // not classes.
                    TypeAliasDef::Local { body, params } => {
                        let mut alias_skip = skip_names.clone();
                        alias_skip.extend(params.iter().map(|p| p.name.to_string()));
                        let resolver = scope.type_resolver(&alias_skip);
                        qualify_in_place([body], &resolver);
                        for param in params.iter_mut() {
                            qualify_in_place(
                                param.bound.iter_mut().chain(param.default.iter_mut()),
                                &resolver,
                            );
                        }
                    }
                }
            }

            // The member types the docblock settled with a class the native
            // hint does not name, for loading the class to check.
            let mut unverified: Vec<UnverifiedDocType> = Vec::new();

            let (self_fqn, parent_fqn) = if class.kind == crate::types::ClassLikeKind::Trait {
                (None, None)
            } else {
                // `file_namespace` is not filled in yet, so `fqn()` would
                // give the short name.
                (
                    Some(crate::util::build_fqn(&class.name, namespace.as_deref())),
                    class.parent_class.map(|p| p.to_string()),
                )
            };

            // A `@see self::foo()` in a trait points into the trait itself.
            let own_fqn = crate::util::build_fqn(&class.name, namespace.as_deref());
            let see_keywords = (Some(own_fqn.as_str()), class.parent_class.as_deref());
            qualify_see_refs(&mut class.see_refs, scope, see_keywords.0, see_keywords.1);

            for method in class.methods.make_mut() {
                let method = Arc::make_mut(method);
                Self::qualify_method_names(
                    method,
                    scope,
                    &skip_names,
                    &resolver,
                    (self_fqn.as_deref(), parent_fqn.as_deref()),
                    &mut unverified,
                );
                if let Some(extras) = method.extras.as_deref_mut() {
                    qualify_see_refs(&mut extras.see_refs, scope, see_keywords.0, see_keywords.1);
                }
            }
            for prop in class.properties.make_mut() {
                if !prop.see_refs.is_empty() {
                    let see_refs = &mut Arc::make_mut(prop).see_refs;
                    qualify_see_refs(see_refs, scope, see_keywords.0, see_keywords.1);
                }
            }
            if class.constants.iter().any(|c| !c.see_refs.is_empty()) {
                for constant in class.constants.make_mut() {
                    if !constant.see_refs.is_empty() {
                        let see_refs = &mut Arc::make_mut(constant).see_refs;
                        qualify_see_refs(see_refs, scope, see_keywords.0, see_keywords.1);
                    }
                }
            }
            Self::qualify_property_names(
                class,
                &skip_names,
                &resolver,
                &native_resolver,
                parent_fqn.as_deref(),
                &mut unverified,
            );

            Self::qualify_constant_names(class, scope, &resolver, &native_resolver);

            // Resolve type names inside `@property` / `@property-read` /
            // `@property-write` and `@method` tags.  Their type strings use
            // short names relative to the declaring file's imports, and a
            // cross-file consumer has no access to this file's use-map.
            if let Some(doc) = class.doc_members.as_ref() {
                if let Some(resolved) =
                    Self::resolve_doc_member_types(doc, scope, &skip_names, &resolver)
                {
                    class.doc_members = Some(resolved);
                }
                if let Some(doc) = class.doc_members.as_deref() {
                    Self::collect_unverified_tag_types(doc, &mut unverified);
                }
            }
            unverified.sort_unstable_by(|a, b| {
                (a.member.as_str(), a.slot).cmp(&(b.member.as_str(), b.slot))
            });
            class.unverified_doc_types = unverified.into_boxed_slice();
        }

        // A member signature is read from every file that uses the class,
        // where the alias names it would no longer be in scope.
        if any_aliases {
            crate::type_engine::type_ops::aliases::expand_local_type_aliases(classes);
        }
    }

    /// Qualify the classes a declaration names outright: its parent,
    /// interfaces, traits (with their `insteadof` and `as` adaptations),
    /// `@phpstan-require-extends` / `-implements` and `@mixin` classes.
    fn qualify_class_references(class: &mut ClassInfo, scope: NameScope<'_>) {
        let NameScope {
            use_map, namespace, ..
        } = scope;
        if let Some(ref parent) = class.parent_class {
            let resolved = resolve_to_fqn(parent, use_map, namespace);
            class.parent_class = Some(atom(&resolved));
        }
        class.used_traits = class
            .used_traits
            .iter()
            .map(|t| atom(&resolve_to_fqn(t, use_map, namespace)))
            .collect();

        class.interfaces = class
            .interfaces
            .iter()
            .map(|i| atom(&resolve_to_fqn(i, use_map, namespace)))
            .collect();

        if let Some(doctrine) = class.doctrine.as_deref_mut() {
            if let Some(ref repository) = doctrine.repository {
                doctrine.repository = Some(atom(&resolve_to_fqn(repository, use_map, namespace)));
            }
            for (_, target) in &mut doctrine.associations {
                if let Some(name) = target {
                    *name = atom(&resolve_to_fqn(name, use_map, namespace));
                }
            }
        }

        // Resolve the `@phpstan-require-extends` base class to its
        // fully-qualified name so it is loadable cross-file.
        if let Some(ref required) = class.require_extends {
            class.require_extends = Some(atom(&resolve_to_fqn(required, use_map, namespace)));
        }

        class.require_implements = class
            .require_implements
            .iter()
            .map(|i| atom(&resolve_to_fqn(i, use_map, namespace)))
            .collect();

        // Resolve trait names in `insteadof` precedence adaptations
        for prec in &mut class.trait_precedences {
            prec.trait_name = atom(&resolve_to_fqn(&prec.trait_name, use_map, namespace));
            prec.insteadof = prec
                .insteadof
                .iter()
                .map(|t| atom(&resolve_to_fqn(t, use_map, namespace)))
                .collect();
        }

        // Resolve trait names in `as` alias adaptations
        for alias in &mut class.trait_aliases {
            if let Some(ref t) = alias.trait_name {
                alias.trait_name = Some(atom(&resolve_to_fqn(t, use_map, namespace)));
            }
        }

        // Resolve mixin names to fully-qualified names.
        // Skip names that match a template parameter — these are
        // not class names but placeholders that will be substituted
        // with concrete types when the generic class is instantiated
        // (e.g. `@template TWraps` + `@mixin TWraps`).
        class.mixins = class
            .mixins
            .iter()
            .map(|m| {
                if class.template_params.contains(m) {
                    *m
                } else {
                    atom(&resolve_to_fqn(m, use_map, namespace))
                }
            })
            .collect();
    }

    /// Qualify the classes a class's Laravel metadata names: its custom
    /// collection, factory and builder, a factory's model, a facade's
    /// accessor, its policy, pivot classes and casts.
    fn qualify_laravel_names(class: &mut ClassInfo, scope: NameScope<'_>) {
        let NameScope {
            use_map, namespace, ..
        } = scope;
        if let Some(laravel) = class.laravel.as_deref_mut() {
            let resolver = |name: &str| -> String { resolve_to_fqn(name, use_map, namespace) };

            // Resolve custom collection class name to FQN.
            if let Some(collection) = laravel.custom_collection.take() {
                laravel.custom_collection = Some(collection.resolve_names(&resolver));
            }
            if let Some(factory) = laravel.custom_factory.take() {
                laravel.custom_factory = Some(factory.resolve_names(&resolver));
            }

            // Resolve custom builder class name to FQN.
            if let Some(builder) = laravel.custom_builder.take() {
                laravel.custom_builder = Some(builder.resolve_names(&resolver));
            }

            // Resolve a Laravel factory's explicitly configured model
            // class to an FQN. Class-constant initializers follow the
            // file's imports and namespace; literal class strings were
            // marked absolute while being extracted and therefore remain
            // unchanged.
            if let Some(model) = laravel.factory_model.take() {
                laravel.factory_model = Some(model.resolve_names(&resolver));
            }
        }

        // Resolve a facade's `getFacadeAccessor()` class reference to an
        // FQN so the concrete class it forwards to is loadable from any
        // file, not just the one that imported it.
        if let Some(crate::types::FacadeAccessor::Class(written)) =
            class.laravel().and_then(|l| l.facade_accessor)
        {
            let resolved = atom(&resolve_to_fqn(&written, use_map, namespace));
            class.laravel_mut().facade_accessor =
                Some(crate::types::FacadeAccessor::Class(resolved));
        }
        // Resolve the `#[UsePolicy]` class name to an FQN so the policy is
        // loadable cross-file.
        if let Some(policy) = class.laravel().and_then(|l| l.policy_class.clone()) {
            class.laravel_mut().policy_class = Some(resolve_to_fqn(&policy, use_map, namespace));
        }
        if let Some(related) = class
            .laravel
            .as_deref_mut()
            .and_then(|l| l.related_classes.as_deref_mut())
        {
            let resolve = |name: &mut String| *name = resolve_to_fqn(name, use_map, namespace);
            related.observers.iter_mut().for_each(resolve);
            related.resource.iter_mut().for_each(resolve);
            related.resource_collection.iter_mut().for_each(resolve);
        }

        // Resolve custom pivot class names (`->using(X::class)`) to FQNs so
        // that hover shows the fully-qualified pivot class and it is
        // loadable cross-file.
        if class
            .laravel()
            .is_some_and(|l| l.belongs_to_many_pivots.iter().any(|p| p.using.is_some()))
        {
            for pivot in class.laravel_mut().belongs_to_many_pivots.iter_mut() {
                if let Some(using) = &pivot.using {
                    pivot.using = Some(resolve_to_fqn(using, use_map, namespace));
                }
            }
        }

        // Resolve cast class names to FQN so that custom cast
        // classes like `DecimalCast` (imported via `use`) are
        // loadable cross-file when `cast_type_to_php_type` calls
        // the class loader.
        if let Some(laravel) = class.laravel.as_deref_mut() {
            let resolve = |name: &str| resolve_to_fqn(name, use_map, namespace);
            let sources = laravel.cast_sources.as_deref_mut().into_iter();
            for (_, cast_type) in laravel
                .casts_definitions
                .iter_mut()
                .chain(sources.flat_map(|s| s.property.iter_mut().chain(s.method.iter_mut())))
            {
                // Built-in strings (`boolean`, `datetime:Y-m-d`) are left
                // alone. Class names, including the enum or collection a
                // framework cast's `of()` / `using()` names, are resolved
                // against this file's imports. A name that already
                // contains `\` is not passed through `resolve_to_fqn`,
                // which would prepend the file's namespace onto it.
                *cast_type = crate::laravel::qualify_cast_type(cast_type, resolve);
            }
        }
    }

    /// Qualify the type arguments of a class's `@extends`, `@implements`,
    /// `@use` and `@mixin` generics, and its `@template` bounds and
    /// defaults.
    ///
    /// `all_alias_names` names every type alias the file declares.
    fn qualify_generic_args_and_bounds(
        class: &mut ClassInfo,
        scope: NameScope<'_>,
        all_alias_names: &[Atom],
    ) {
        // Resolve type arguments in @extends, @implements, and @use
        // generics so that after generic substitution, return types
        // and property types are fully-qualified and can be resolved
        // across files via PSR-4.
        //
        // Template params of the current class must be skipped so
        // that forwarded params (e.g. `@use BuildsQueries<TModel>`
        // where TModel is a class-level template) remain as bare
        // names and match substitution map keys later.
        //
        // Type alias names are skipped too: they are expanded once
        // every class's names have been qualified.
        let tpl_params: Vec<String> = class
            .template_params
            .iter()
            .map(|a| a.to_string())
            .collect();
        let generic_arg_skip: Vec<String> = tpl_params
            .iter()
            .cloned()
            .chain(all_alias_names.iter().map(|a| a.to_string()))
            .collect();
        for generics in [
            &mut class.extends_generics,
            &mut class.implements_generics,
            &mut class.use_generics,
            &mut class.mixin_generics,
        ] {
            Self::resolve_generics_type_args(generics, scope, &generic_arg_skip);
        }

        // `self` and `parent` in an `@extends Base<self>` argument name the
        // declaring class and its parent, however far down the hierarchy
        // the inherited member is later called.  In a trait they name the
        // using class, which is not known here.
        if class.kind != crate::types::ClassLikeKind::Trait {
            let self_fqn = crate::util::build_fqn(&class.name, scope.namespace.as_deref());
            let parent_fqn = class.parent_class;
            for (_, args) in class
                .extends_generics
                .iter_mut()
                .chain(&mut class.implements_generics)
                .chain(&mut class.use_generics)
            {
                for arg in args.iter_mut() {
                    if arg.contains_bare_self() {
                        *arg = arg.replace_bare_self(&self_fqn);
                    }
                    if let Some(parent) = parent_fqn
                        && arg.contains_bare_parent()
                    {
                        *arg = arg.replace_bare_parent(&parent);
                    }
                }
            }
        }

        // Resolve template parameter bounds (`@template T of Bound`)
        // so that short names like `PDependNode` become FQNs like
        // `PDepend\Source\AST\ASTNode`.  Without this, mixin
        // resolution that falls back to bounds gets unresolvable
        // short names.
        qualify_in_place(
            class
                .template_param_bounds
                .values_mut()
                .chain(class.template_param_defaults.values_mut()),
            &scope.type_resolver(&generic_arg_skip),
        );
    }

    /// Qualify the class names in `method`'s types, recording each type its
    /// docblock settled with a class the native hint does not name.
    ///
    /// The native hints are qualified along with everything else.  `class_skip` names
    /// the class's templates and the file's type aliases, `class_resolver`
    /// qualifies against them, and `keyword_fqns` are the classes `self`
    /// and `parent` name (`None` in a trait).
    fn qualify_method_names(
        method: &mut MethodInfo,
        scope: NameScope<'_>,
        class_skip: &[String],
        class_resolver: &dyn Fn(&str) -> String,
        keyword_fqns: (Option<&str>, Option<&str>),
        unverified: &mut Vec<UnverifiedDocType>,
    ) {
        // A method's own template params are skipped along with the
        // class-level ones, so that names like `T` in
        // `@return Collection<T>` are not namespace-resolved.
        let method_skip: Vec<String>;
        let owned_resolver;
        let docblock_names: &[String];
        let resolver: &dyn Fn(&str) -> String;
        if method.template_params().is_empty() {
            docblock_names = class_skip;
            resolver = class_resolver;
        } else {
            method_skip = class_skip
                .iter()
                .cloned()
                .chain(method.template_params().iter().map(|a| a.to_string()))
                .collect();
            docblock_names = &method_skip;
            owned_resolver = scope.type_resolver(&method_skip);
            resolver = &owned_resolver;
        }
        let native_resolver = scope.native_resolver(docblock_names);

        // Asked before qualifying, which can tell a class name the
        // docblock wrote apart from the native hint's.
        let return_from_docblock = method.return_type != method.native_return_type;
        if return_from_docblock {
            qualify_in_place(&mut method.return_type, resolver);
            qualify_in_place(&mut method.native_return_type, &native_resolver);
        } else {
            qualify_in_place(&mut method.return_type, &native_resolver);
            method.native_return_type = method.return_type.clone();
        }
        let (self_fqn, parent_fqn) = keyword_fqns;
        for param in method.parameters.make_mut() {
            crate::parser::qualify_param_default_keyword(param, self_fqn, parent_fqn);
            qualify_param(param, resolver, &native_resolver, scope);
        }
        // An unqualified constant left in a default is the namespace's when
        // it declares one and the global one otherwise, which only an index
        // of the declared constants can say, so the default is read with
        // the namespace it was written in.
        if let Some(namespace) = scope.namespace.as_deref()
            && method.parameters.iter().any(|param| {
                param
                    .default_value
                    .as_deref()
                    .is_some_and(super::initializers::names_unqualified_constant)
            })
        {
            method.extras_mut().default_namespace = Some(atom(namespace));
        }
        Self::record_unverified_method_types(method, class_skip, return_from_docblock, unverified);
        let Some(extras) = method.extras.as_deref_mut() else {
            return;
        };
        // The conditional return type and `@throws` name classes.
        // `@psalm-if-this-is` and `@psalm-this-out` are matched
        // against the receiver's type, and the method's own
        // `@template T of Bound` bounds are matched against the
        // concrete types filling them.  Both sides of those
        // comparisons have to be spelled the same way, and the
        // receiver arrives fully qualified.
        qualify_in_place(
            extras
                .conditional_return
                .iter_mut()
                .chain(&mut extras.throws)
                .chain(&mut extras.if_this_is)
                .chain(&mut extras.self_out)
                .chain(extras.template_param_bounds.values_mut())
                .chain(
                    extras
                        .template_param_defaults
                        .iter_mut()
                        .map(|(_, default)| default),
                )
                .chain(
                    extras
                        .type_assertions
                        .iter_mut()
                        .map(|assertion| &mut assertion.asserted_type),
                ),
            resolver,
        );
    }

    /// Qualify the class names a macro's signature spells, given the context
    /// of the `file` its closure is written in and the closure's `offset`
    /// there.
    ///
    /// The macro becomes a method of a class declared elsewhere, whose file
    /// has none of these imports.
    #[cfg(feature = "laravel")]
    pub(crate) fn qualify_macro_signature(
        method: &mut MethodInfo,
        file: &crate::types::FileContext,
        offset: u32,
    ) {
        let scope = NameScope {
            use_map: file.use_map_at(offset),
            constant_imports: &file.symbol_imports_at(offset).constants,
            namespace: file.namespace_at(offset),
        };
        let resolver = scope.type_resolver(&[]);
        Self::qualify_method_names(method, scope, &[], &resolver, (None, None), &mut Vec::new());
    }

    /// Qualify the class names in each property's type hint, recording each
    /// type its docblock settled with a class the native hint does not
    /// name.
    ///
    /// A native `parent` is checked as the class it names, `parent_fqn`, so
    /// a docblock naming an unrelated class gives way to it.
    fn qualify_property_names(
        class: &mut ClassInfo,
        skip_names: &[String],
        resolver: &dyn Fn(&str) -> String,
        native_resolver: &dyn Fn(&str) -> String,
        parent_fqn: Option<&str>,
        unverified: &mut Vec<UnverifiedDocType>,
    ) {
        let not_a_class = |name: &str| skip_names.iter().any(|skipped| skipped == name);
        for prop in class.properties.make_mut() {
            if !prop.get_assertions.is_empty() {
                let mut assertions = prop.get_assertions.clone();
                if qualify_in_place(
                    assertions
                        .iter_mut()
                        .map(|assertion| &mut assertion.asserted_type),
                    resolver,
                ) {
                    Arc::make_mut(prop).get_assertions = assertions;
                }
            }
            let Some(hint) = prop.type_hint.as_ref() else {
                continue;
            };
            let from_docblock = prop.native_type_hint.as_ref() != Some(hint);
            let (resolved, native) = if from_docblock {
                let native = prop.native_type_hint.as_ref();
                (
                    hint.resolve_names(resolver),
                    native.map(|native| native.resolve_names(native_resolver)),
                )
            } else {
                let resolved = hint.resolve_names(native_resolver);
                (resolved.clone(), Some(resolved))
            };
            let native_parent_named = match (native.as_ref(), parent_fqn) {
                (Some(native), Some(parent)) if from_docblock => {
                    Some(native.replace_bare_parent(parent))
                }
                _ => None,
            };
            if from_docblock
                && let Some(native) = native_to_verify(
                    &resolved,
                    native_parent_named.as_ref().or(native.as_ref()),
                    false,
                    &not_a_class,
                )
            {
                unverified.push(UnverifiedDocType {
                    member: prop.name,
                    slot: DocTypeSlot::Property,
                    native,
                });
            }
            if resolved != *hint || native != prop.native_type_hint {
                let prop = Arc::make_mut(prop);
                prop.type_hint = Some(resolved);
                prop.native_type_hint = native;
            }
        }
    }

    /// Qualify the classes and constants each constant's initializer and
    /// the classes its declared type (`const Foo C = …`) name.  The
    /// initializer stays source text, and the file that reads the constant
    /// has none of this file's imports.
    fn qualify_constant_names(
        class: &mut ClassInfo,
        scope: NameScope<'_>,
        resolver: &dyn Fn(&str) -> String,
        native_resolver: &dyn Fn(&str) -> String,
    ) {
        for i in 0..class.constants.len() {
            let qualified = class.constants[i].value.as_deref().and_then(|value| {
                qualify_initializer(
                    value,
                    scope.use_map,
                    scope.constant_imports,
                    scope.namespace,
                )
            });
            let typed = class.constants[i]
                .type_hint
                .as_ref()
                .map(|hint| hint.resolve_names(native_resolver))
                .filter(|resolved| Some(resolved) != class.constants[i].type_hint.as_ref());
            let documented = class.constants[i]
                .doc_type
                .as_ref()
                .map(|doc| doc.resolve_names(resolver))
                .filter(|resolved| Some(resolved) != class.constants[i].doc_type.as_ref());
            if qualified.is_none() && typed.is_none() && documented.is_none() {
                continue;
            }
            let constant = Arc::make_mut(&mut class.constants.make_mut()[i]);
            if qualified.is_some() {
                constant.value = qualified;
            }
            if typed.is_some() {
                constant.type_hint = typed;
            }
            if documented.is_some() {
                constant.doc_type = documented;
            }
        }
    }

    /// Record each type `method` settled from its docblock that names a class
    /// the native hint does not, for loading the class to check (see
    /// [`docblock_narrowing`]).
    ///
    /// Runs once the method's types are qualified, the return type only
    /// when the docblock settled it (`return_from_docblock`).
    /// `class_scoped` names the class's templates and the file's type
    /// aliases.
    fn record_unverified_method_types(
        method: &MethodInfo,
        class_scoped: &[String],
        return_from_docblock: bool,
        out: &mut Vec<UnverifiedDocType>,
    ) {
        let not_a_class = |name: &str| {
            class_scoped.iter().any(|skipped| skipped == name)
                || method.template_params().iter().any(|t| t == name)
        };
        if return_from_docblock
            && let Some(settled) = &method.return_type
            && docblock_narrowing::needs_class_hierarchy(
                settled,
                method.native_return_type.as_ref(),
                &not_a_class,
            )
        {
            out.push(UnverifiedDocType {
                member: method.name,
                slot: DocTypeSlot::Return,
                native: method
                    .native_return_type
                    .clone()
                    .unwrap_or_else(PhpType::mixed),
            });
        }
        for (position, param) in method.parameters.iter().enumerate() {
            if let Some(settled) = &param.type_hint
                && param.native_type_hint.as_ref() != Some(settled)
                && docblock_narrowing::needs_class_hierarchy(
                    settled,
                    param.native_type_hint.as_ref(),
                    &not_a_class,
                )
            {
                out.push(UnverifiedDocType {
                    member: method.name,
                    slot: DocTypeSlot::Param(position as u32),
                    native: match &param.native_type_hint {
                        Some(native) if param.defaults_to_null() => native.clone().or_null(),
                        Some(native) => native.clone(),
                        None => PhpType::mixed(),
                    },
                });
            }
        }
    }

    /// Resolve short class names in the `@property` and `@method` tags that
    /// were parsed out of a class-level docblock.
    ///
    /// The tag types are written against the declaring file's imports, so
    /// they are qualified here while that use-map is still in scope.  A
    /// consumer in another file only ever sees the resolved form.
    ///
    /// Returns `None` when nothing changed, so the common case keeps
    /// sharing the existing `Arc` rather than rebuilding it.
    /// Record each `@property` and `@method` tag type that pairs a `Foo[]`
    /// with a class (`Collection|Foo[]`), for loading the class to read
    /// with the class hierarchy the way a `@param` or `@return` is.  A tag
    /// has no native hint, so the slot is checked against `mixed`.
    fn collect_unverified_tag_types(
        doc: &DocblockMembers,
        unverified: &mut Vec<UnverifiedDocType>,
    ) {
        let pairs = |ty: &Option<PhpType>| {
            ty.as_ref()
                .is_some_and(crate::docblock::pairs_element_array_with_class)
        };
        let mut record = |member: Atom, slot: DocTypeSlot| {
            unverified.push(UnverifiedDocType {
                member,
                slot,
                native: PhpType::mixed(),
            });
        };
        for prop in &doc.properties {
            if pairs(&prop.type_hint) {
                record(prop.name, DocTypeSlot::TagProperty);
            }
        }
        for method in &doc.methods {
            if pairs(&method.return_type) {
                record(method.name, DocTypeSlot::TagReturn);
            }
            for (position, param) in method.parameters.iter().enumerate() {
                if pairs(&param.type_hint) {
                    record(method.name, DocTypeSlot::TagParam(position as u32));
                }
            }
        }
    }

    fn resolve_doc_member_types(
        doc: &Arc<DocblockMembers>,
        scope: NameScope<'_>,
        skip_names: &[String],
        resolver: &dyn Fn(&str) -> String,
    ) -> Option<Arc<DocblockMembers>> {
        let mut changed = false;

        let properties: Vec<DocProperty> = doc
            .properties
            .iter()
            .map(|prop| {
                let mut prop = prop.clone();
                changed |= qualify_in_place(&mut prop.type_hint, resolver);
                prop
            })
            .collect();

        let methods: Vec<Arc<MethodInfo>> = doc
            .methods
            .iter()
            .map(|m| {
                // `@method foo<T>(T $x): T` declares its own template
                // params, which must not be namespace-qualified.
                let method_skip: Vec<String>;
                let owned_resolver;
                let method_resolver: &dyn Fn(&str) -> String = if m.template_params().is_empty() {
                    resolver
                } else {
                    method_skip = skip_names
                        .iter()
                        .cloned()
                        .chain(m.template_params().iter().map(|a| a.to_string()))
                        .collect();
                    owned_resolver = scope.type_resolver(&method_skip);
                    &owned_resolver
                };

                let mut resolved = (**m).clone();
                let mut method_changed =
                    qualify_in_place(&mut resolved.return_type, method_resolver);
                for param in resolved.parameters.make_mut() {
                    if qualify_in_place(&mut param.type_hint, method_resolver) {
                        param.native_type_hint = param.type_hint.clone();
                        method_changed = true;
                    }
                }
                if let Some(extras) = resolved.extras.as_deref_mut() {
                    method_changed |= qualify_in_place(
                        extras.template_param_bounds.values_mut(),
                        method_resolver,
                    );
                }

                if method_changed {
                    changed = true;
                    Arc::new(resolved)
                } else {
                    Arc::clone(m)
                }
            })
            .collect();

        changed.then(|| {
            Arc::new(DocblockMembers {
                methods,
                properties,
            })
        })
    }

    /// Resolve type arguments in a generics list (e.g. `@extends`, `@implements`,
    /// `@use`) to fully-qualified names.
    ///
    /// Each entry is `(ClassName, [TypeArg1, TypeArg2, …])`.  The class name
    /// itself is resolved (e.g. `HasFactory` → `App\Concerns\HasFactory`),
    /// and each type argument that looks like a class name (i.e. not a scalar
    /// like `int`, `string`, etc.) is also resolved.
    ///
    /// `skip_names` contains template parameter names that must NOT be
    /// resolved.  Without this, a forwarded template param like `TModel`
    /// in `@use BuildsQueries<TModel>` would be namespace-qualified to
    /// e.g. `Illuminate\Database\Eloquent\TModel`, preventing it from
    /// matching substitution map keys during generic resolution.
    fn resolve_generics_type_args(
        generics: &mut [(Atom, Vec<PhpType>)],
        scope: NameScope<'_>,
        skip_names: &[String],
    ) {
        let resolver = scope.type_resolver(skip_names);
        for (class_name, type_args) in generics.iter_mut() {
            // Resolve the base class/trait/interface name
            let resolved: String = resolve_to_fqn(class_name, scope.use_map, scope.namespace);
            *class_name = atom(&resolved);

            // Resolve each type argument (now PhpType) via resolve_names
            qualify_in_place(type_args.iter_mut(), &resolver);
        }
    }

    /// Build a resolver closure that resolves class-like names to FQNs,
    /// skipping template parameters, type aliases, and keyword types.
    ///
    /// The returned closure is suitable for passing to
    /// `PhpType::resolve_names()`.  `is_keyword_type` inside `resolve_names`
    /// already handles scalar and keyword types; this closure additionally
    /// skips names in `skip_names` (template params and type alias names).
    ///
    /// A bare name no class import claims is read as a `use const` alias
    /// when it is spelled exactly like one (constant names are
    /// case-sensitive), since a type may name a constant
    /// (`$flag is PREG_SPLIT_NO_EMPTY`, `key-of<TABLE>`).
    fn build_type_resolver<'a>(
        use_map: &'a HashMap<String, String>,
        constant_imports: &'a HashMap<String, String>,
        namespace: &'a Option<String>,
        skip_names: &'a [String],
    ) -> impl Fn(&str) -> String + 'a {
        move |name: &str| {
            if skip_names.iter().any(|s| s == name) {
                return name.to_string();
            }
            if let Some(fqn) = constant_imports.get(name)
                && lookup_import(use_map, name).is_none()
            {
                return fqn.clone();
            }
            resolve_to_fqn(name, use_map, namespace)
        }
    }
}

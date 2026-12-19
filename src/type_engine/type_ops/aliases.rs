//! Type aliases: `@phpstan-type` / `@psalm-type` definitions and
//! `@phpstan-import-type` imports, resolved to the types they stand for
//! ([`resolve_type_alias_typed`], [`expand_nested_type_aliases`]) and
//! expanded into the member signatures that name them.
//!
//! An alias is scoped to the class that declares or imports it, but a member
//! signature is read by every file that uses the class.  Once the signature
//! has left its declaring file nothing records which class a bare alias name
//! belongs to, so the name is replaced by its definition while that scope is
//! still known:
//!
//! - **Local aliases** are expanded when the declaring file is parsed
//!   ([`expand_local_type_aliases`]), where every class of the file is in
//!   scope.
//! - **Imported aliases** name a class in another file, which may not be
//!   loadable yet and can change independently of the importer.  They are
//!   linked when the class is loaded ([`link_imported_type_aliases`]), and
//!   the linked copy is cached until the class or a class it read an import
//!   from changes.
//!
//! A generic alias (`@phpstan-type Pair<A, B> array{A, B}`) is expanded the
//! same way, with the arguments of each use (`Pair<int, string>`) put in
//! place of its parameters ([`AliasExpansion::apply`]).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use crate::atom::{Atom, atom};
use crate::class_lookup::{Fqn, ResolvedClassLoader, find_class_by_fqn};
use crate::php_type::{PhpType, TypeKind, is_builtin_non_class_type};
use crate::types::*;

/// Replace every alias of `classes` named in their member signatures with
/// its definition.
///
/// Called on the classes of one file (one namespace block) after their names
/// have been qualified.  An alias is visible only in the class (or trait)
/// that declares it, and a class-level `@template` of the same name hides
/// it.  An alias named after a built-in type (`@phpstan-type int Foo`) is
/// invalid and never replaces the built-in.  An alias body that names
/// another alias is expanded first.  An alias that names itself, directly
/// or through other local aliases, is invalid and stands for `mixed`, as
/// PHPStan types it as an error.
pub(crate) fn expand_local_type_aliases(classes: &mut [ClassInfo]) {
    let mut names: Vec<String> = Vec::new();
    for class in classes.iter() {
        for name in class.type_aliases.keys() {
            if !is_builtin_non_class_type(name) && !names.iter().any(|n| n == name.as_str()) {
                names.push(name.to_string());
            }
        }
    }
    if names.is_empty() {
        return;
    }

    let per_class: Vec<AliasSubs> = {
        let mut expander = LocalAliasExpander {
            classes,
            names: &names,
            memo: HashMap::new(),
        };
        (0..classes.len())
            .map(|i| {
                let mut subs = AliasSubs::default();
                for name in &names {
                    if classes[i]
                        .template_params
                        .iter()
                        .any(|t| t == name.as_str())
                    {
                        continue;
                    }
                    if let Some(expanded) = expander.lookup(i, name) {
                        subs.insert(name.clone(), expanded);
                    }
                }
                subs
            })
            .collect()
    };

    for (class, subs) in classes.iter_mut().zip(per_class) {
        if !subs.is_empty() {
            substitute_member_aliases(class, &subs);
        }
    }
}

struct LocalAliasExpander<'a> {
    classes: &'a [ClassInfo],
    names: &'a [String],
    /// Finished expansions, keyed by the declaring class's index.
    memo: HashMap<(usize, Atom), AliasExpansion>,
}

impl LocalAliasExpander<'_> {
    /// The expansion of `name` as seen from the class at `from`, or `None`
    /// when it is not a local alias in that scope.
    fn lookup(&mut self, from: usize, name: &str) -> Option<AliasExpansion> {
        let name = crate::atom::atom(name);
        let owner = from;
        // An import is linked during class resolution instead.
        let Some(TypeAliasDef::Local { body, params }) =
            self.classes[owner].type_aliases.get(&name)
        else {
            return None;
        };
        let key = (owner, name);
        if let Some(done) = self.memo.get(&key) {
            return Some(done.clone());
        }
        // A cyclic alias never recurses, and an acyclic one can only reach
        // other acyclic aliases or cyclic ones, so the walk terminates.
        let expanded = if local_alias_is_cyclic(&self.classes[owner], &name) {
            AliasExpansion::plain(PhpType::mixed())
        } else {
            let mut subs = AliasSubs::default();
            for alias in self.names {
                // A parameter of the alias hides another alias of its name.
                if params.iter().any(|p| p.name == alias.as_str()) {
                    continue;
                }
                if body.references_any_template_param(std::slice::from_ref(alias))
                    && let Some(expanded) = self.lookup(owner, alias)
                {
                    subs.insert(alias.clone(), expanded);
                }
            }
            AliasExpansion {
                body: subs.apply(body),
                params: params
                    .iter()
                    .map(|p| TypeAliasParam {
                        name: p.name,
                        bound: p.bound.as_ref().map(|b| subs.apply(b)),
                        default: p.default.as_ref().map(|d| subs.apply(d)),
                    })
                    .collect(),
            }
        };
        self.memo.insert(key, expanded.clone());
        Some(expanded)
    }
}

/// Whether the local alias `name` of `class` names itself, directly
/// (`@phpstan-type A A[]`) or through other local aliases of the class.
fn local_alias_is_cyclic(class: &ClassInfo, name: &Atom) -> bool {
    let local: Vec<String> = class
        .type_aliases
        .iter()
        .filter(|(n, d)| matches!(d, TypeAliasDef::Local { .. }) && !is_builtin_non_class_type(n))
        .map(|(n, _)| n.to_string())
        .collect();
    let mut stack: Vec<&str> = vec![name.as_str()];
    let mut seen: Vec<&str> = Vec::new();
    while let Some(current) = stack.pop() {
        let Some(TypeAliasDef::Local { body, .. }) = class.type_aliases.get(&atom(current)) else {
            continue;
        };
        for alias in &local {
            if body.references_any_template_param(std::slice::from_ref(alias)) {
                if alias.as_str() == name.as_str() {
                    return true;
                }
                if !seen.contains(&alias.as_str()) {
                    seen.push(alias.as_str());
                    stack.push(alias.as_str());
                }
            }
        }
    }
    false
}

/// A copy of `class` with the aliases it imports with
/// `@phpstan-import-type` linked into the member signatures it declares
/// itself, or `None` when none of them names one.
///
/// The second value is whether every import resolved: a source class that
/// cannot be loaded yet may be indexed later, so a result missing one is
/// not worth keeping.
///
/// The members a class inherits are linked when their declaring class is
/// loaded, with that class's imports rather than the inheriting class's.
pub(crate) fn link_imported_type_aliases(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> (Option<ClassInfo>, bool) {
    let mut subs = AliasSubs::default();
    let mut complete = true;
    for (name, def) in class.type_aliases.iter() {
        let TypeAliasDef::Import {
            source_class,
            original_name,
        } = def
        else {
            continue;
        };
        if class.template_params.contains(name) {
            continue;
        }
        match resolve_imported_type_alias(source_class, original_name, &[], class_loader) {
            Some(resolved) => {
                subs.insert(name.to_string(), resolved);
            }
            // An import of an alias its source class does not declare names
            // nothing, which PHPStan and Psalm type as `mixed` rather than
            // reading the alias name as a class.
            None if class_loader(Fqn::new(source_class))
                .is_some_and(|source| !source.type_aliases.contains_key(&atom(original_name))) =>
            {
                subs.insert(name.to_string(), AliasExpansion::plain(PhpType::mixed()));
            }
            None => complete = false,
        }
    }
    if subs.is_empty() {
        return (None, complete);
    }
    let mut linked = class.clone();
    let changed = substitute_member_aliases(&mut linked, &subs);
    (changed.then_some(linked), complete)
}

/// Whether `class` imports any type alias.
pub(crate) fn has_imported_type_aliases(class: &ClassInfo) -> bool {
    class
        .type_aliases
        .values()
        .any(|d| matches!(d, TypeAliasDef::Import { .. }))
}

/// Substitute `aliases` into every signature `class` declares: methods,
/// properties, constants, `@method` / `@property` tags, the bounds and
/// defaults of its templates, and the type arguments of `@extends` /
/// `@implements` / `@use` / `@mixin`.  A method's
/// own `@template` of the same name hides an alias inside that method.
///
/// Returns whether anything changed.  Members that name no alias keep
/// their shared `Arc`.
pub(crate) fn substitute_member_aliases(class: &mut ClassInfo, aliases: &AliasSubs) -> bool {
    let keys: Vec<String> = aliases.keys();
    let mut changed = false;

    if class.methods.iter().any(|m| method_names_alias(m, &keys)) {
        for method in class.methods.make_mut() {
            if method_names_alias(method, &keys) {
                substitute_in_method(Arc::make_mut(method), aliases);
                changed = true;
            }
        }
    }

    if class
        .properties
        .iter()
        .any(|p| property_names_alias(p, &keys))
    {
        for prop in class.properties.make_mut() {
            if property_names_alias(prop, &keys) {
                let prop = Arc::make_mut(prop);
                prop.type_hint = prop.type_hint.as_ref().map(|t| aliases.apply(t));
                changed = true;
            }
        }
    }

    if class
        .constants
        .iter()
        .any(|c| constant_names_alias(c, &keys))
    {
        for constant in class.constants.make_mut() {
            if constant_names_alias(constant, &keys) {
                let constant = Arc::make_mut(constant);
                constant.type_hint = constant.type_hint.as_ref().map(|t| aliases.apply(t));
                constant.doc_type = constant.doc_type.as_ref().map(|t| aliases.apply(t));
                changed = true;
            }
        }
    }

    if let Some(doc) = class.doc_members.as_deref() {
        let names_alias = doc.methods.iter().any(|m| method_names_alias(m, &keys))
            || doc
                .properties
                .iter()
                .any(|p| names_any(p.type_hint.as_ref(), &keys));
        if names_alias {
            let mut doc = doc.clone();
            for method in &mut doc.methods {
                if method_names_alias(method, &keys) {
                    substitute_in_method(Arc::make_mut(method), aliases);
                }
            }
            for prop in &mut doc.properties {
                let ty = &mut prop.type_hint;
                if names_any(ty.as_ref(), &keys) {
                    *ty = ty.as_ref().map(|t| aliases.apply(t));
                }
            }
            class.doc_members = Some(Arc::new(doc));
            changed = true;
        }
    }

    for bounds in [
        &mut class.template_param_bounds,
        &mut class.template_param_defaults,
    ] {
        for ty in bounds.values_mut() {
            if ty.references_any_template_param(&keys) {
                *ty = aliases.apply(ty);
                changed = true;
            }
        }
    }

    for generics in [
        &mut class.extends_generics,
        &mut class.implements_generics,
        &mut class.use_generics,
        &mut class.mixin_generics,
    ] {
        for (_, args) in generics.iter_mut() {
            for arg in args.iter_mut() {
                if arg.references_any_template_param(&keys) {
                    *arg = aliases.apply(arg);
                    changed = true;
                }
            }
        }
    }

    changed
}

fn names_any(ty: Option<&PhpType>, keys: &[String]) -> bool {
    ty.is_some_and(|t| t.references_any_template_param(keys))
}

fn property_names_alias(prop: &PropertyInfo, keys: &[String]) -> bool {
    names_any(prop.type_hint.as_ref(), keys)
}

fn constant_names_alias(constant: &ConstantInfo, keys: &[String]) -> bool {
    names_any(constant.type_hint.as_ref(), keys) || names_any(constant.doc_type.as_ref(), keys)
}

/// Whether [`substitute_in_method`] would rewrite anything in `method`.
fn method_names_alias(method: &MethodInfo, keys: &[String]) -> bool {
    let visible: Vec<String>;
    let keys = if method.template_params().is_empty() {
        keys
    } else {
        visible = keys
            .iter()
            .filter(|k| !method.template_params().iter().any(|t| t == k.as_str()))
            .cloned()
            .collect();
        &visible
    };
    if keys.is_empty() {
        return false;
    }
    names_any(method.return_type.as_ref(), keys)
        || names_any(method.conditional_return(), keys)
        || names_any(method.if_this_is(), keys)
        || names_any(method.self_out(), keys)
        || method
            .type_assertions()
            .iter()
            .any(|a| a.asserted_type.references_any_template_param(keys))
        || method
            .template_param_bounds()
            .values()
            .any(|b| b.references_any_template_param(keys))
        || method
            .template_param_defaults()
            .iter()
            .any(|(_, d)| d.references_any_template_param(keys))
        || method.parameters.iter().any(|p| {
            names_any(p.type_hint.as_ref(), keys) || names_any(p.param_out_type.as_ref(), keys)
        })
}

fn substitute_in_method(method: &mut MethodInfo, aliases: &AliasSubs) {
    let visible: AliasSubs;
    let aliases = if method
        .template_params()
        .iter()
        .any(|t| aliases.contains(t.as_str()))
    {
        visible = aliases.without(method.template_params());
        &visible
    } else {
        aliases
    };
    let sub = |ty: &mut Option<PhpType>| {
        if let Some(t) = ty.as_mut() {
            *t = aliases.apply(t);
        }
    };
    sub(&mut method.return_type);
    if let Some(extras) = method.extras.as_deref_mut() {
        sub(&mut extras.conditional_return);
        sub(&mut extras.if_this_is);
        sub(&mut extras.self_out);
        for assertion in &mut extras.type_assertions {
            assertion.asserted_type = aliases.apply(&assertion.asserted_type);
        }
        for bound in extras.template_param_bounds.values_mut() {
            *bound = aliases.apply(bound);
        }
        for (_, default) in extras.template_param_defaults.iter_mut() {
            *default = aliases.apply(default);
        }
    }
    let keys: Vec<String> = aliases.keys();
    if method.parameters.iter().any(|p| {
        names_any(p.type_hint.as_ref(), &keys) || names_any(p.param_out_type.as_ref(), &keys)
    }) {
        let is_virtual = method.is_virtual;
        for param in method.parameters.make_mut() {
            // A `@method` tag's parameter mirrors its docblock type into
            // the native slot, which has to follow it.
            if is_virtual && param.native_type_hint == param.type_hint {
                sub(&mut param.native_type_hint);
            }
            sub(&mut param.type_hint);
            sub(&mut param.param_out_type);
        }
    }
}

/// Look up a type alias by name and fully expand alias chains.
///
/// Returns the fully expanded type definition string if `hint` is a
/// known alias, or `None` if it is not. Follows up to 10 levels of
/// alias indirection to handle aliases that reference other aliases.
///
/// For imported aliases, the source class is loaded and the original
/// alias is resolved from its `type_aliases` map.
///
/// Pass an empty `owning_class_name` to search all classes without
/// priority (used by the array-key completion path).
pub(crate) fn resolve_type_alias_typed(
    ty: &PhpType,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    let mut current = ty.clone();
    let mut last_resolved: Option<PhpType> = None;

    for _ in 0..10 {
        // Only a name, bare or with arguments (`Pair<int, string>`), can be
        // a type alias.
        let (name, args): (&str, &[PhpType]) = match current.kind() {
            TypeKind::Named(name) => (name, &[]),
            TypeKind::Generic(g) => (g.name.as_str(), &g.args),
            _ => break,
        };

        let expanded = resolve_type_alias_once(name, owning_class_name, all_classes, class_loader);

        match expanded {
            Some(expansion) => {
                let php_type = expansion.apply(args);
                current = php_type.clone();
                last_resolved = Some(php_type);
            }
            None => break,
        }
    }

    last_resolved
}

/// Expand every type alias named anywhere inside `ty` (`Shape|null`,
/// `list<Row>`), or `None` when it names none.
///
/// [`resolve_type_alias_typed`] only expands a type that *is* an alias; a
/// declared type that merely contains one needs this walk.  An alias body
/// that names another alias is expanded too, up to the same ten levels the
/// chain lookup allows, so a cycle stops rather than recursing forever.
pub(crate) fn expand_nested_type_aliases(
    ty: &PhpType,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    // Aliases are declared on a class in the file, so a file that declares
    // none cannot name one.
    if all_classes.iter().all(|c| c.type_aliases.is_empty()) {
        return None;
    }
    fn walk(
        ty: &PhpType,
        depth: u8,
        owning_class_name: &str,
        all_classes: &[Arc<ClassInfo>],
        class_loader: &ResolvedClassLoader<'_>,
    ) -> PhpType {
        if depth >= 10 {
            return ty.clone();
        }
        if matches!(ty.kind(), TypeKind::Named(_) | TypeKind::Generic(_))
            && let Some(expanded) =
                resolve_type_alias_typed(ty, owning_class_name, all_classes, class_loader)
        {
            return walk(
                &expanded,
                depth + 1,
                owning_class_name,
                all_classes,
                class_loader,
            );
        }
        if matches!(ty.kind(), TypeKind::Named(_)) {
            return ty.clone();
        }
        ty.map_children(&|child| walk(child, depth, owning_class_name, all_classes, class_loader))
    }
    let expanded = walk(ty, 0, owning_class_name, all_classes, class_loader);
    (expanded != *ty).then_some(expanded)
}

/// [`expand_nested_type_aliases`] for a type read off a member of `class`,
/// which may be declared in another file.
///
/// The file-scoped lookup only sees the classes of the file being
/// analysed, but a member signature names the aliases of the class that
/// declares it. An inherited or trait-imported member no longer records
/// that class, so a bare alias name the file cannot resolve is looked up
/// on `class`, the traits it uses and its ancestors, nearest first.
pub(crate) fn expand_member_type_aliases(
    ty: &PhpType,
    class: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if let Some(expanded) = expand_nested_type_aliases(ty, &class.fqn(), all_classes, class_loader)
    {
        return Some(expanded);
    }
    let (name, args): (&str, &[PhpType]) = match ty.kind() {
        TypeKind::Named(name) => (name, &[]),
        TypeKind::Generic(g) => (g.name.as_str(), &g.args),
        _ => return None,
    };
    if is_builtin_non_class_type(name) {
        return None;
    }
    let name = atom(name);
    let mut queue: Vec<Arc<ClassInfo>> = Vec::new();
    let mut visited = crate::atom::AtomSet::default();
    let mut loaded_current: Option<Arc<ClassInfo>> = None;
    let mut index = 0;
    loop {
        let current: &ClassInfo = loaded_current.as_deref().unwrap_or(class);
        if let Some(def) = current.type_aliases.get(&name) {
            let expanded =
                expand_type_alias_def(current, &name, def, all_classes, class_loader)?.apply(args);
            return Some(
                expand_nested_type_aliases(&expanded, &current.fqn(), all_classes, class_loader)
                    .unwrap_or(expanded),
            );
        }
        for related in current
            .used_traits
            .iter()
            .chain(current.parent_class.iter())
        {
            if visited.insert(*related)
                && let Some(loaded) = class_loader(Fqn::new(related))
            {
                queue.push(loaded);
            }
        }
        loaded_current = Some(Arc::clone(queue.get(index)?));
        index += 1;
    }
}

/// Whether `name` names a type alias where [`resolve_type_alias_typed`]
/// looks for one: on the owning class, or without one on any class of the
/// file.
pub(crate) fn names_type_alias(
    name: &str,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
) -> bool {
    if is_builtin_non_class_type(name) {
        return false;
    }
    let name = atom(name);
    if !owning_class_name.is_empty() {
        return find_class_by_fqn(all_classes, owning_class_name)
            .is_some_and(|class| class.type_aliases.contains_key(&name));
    }
    all_classes
        .iter()
        .any(|class| class.type_aliases.contains_key(&name))
}

/// Single-level alias lookup (no chaining).
fn resolve_type_alias_once(
    name: &str,
    owning_class_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<AliasExpansion> {
    if is_builtin_non_class_type(name) {
        return None;
    }
    let name = atom(name);

    // An alias is scoped to the class that declares it.
    if !owning_class_name.is_empty() {
        let class = find_class_by_fqn(all_classes, owning_class_name)?;
        let def = class.type_aliases.get(&name)?;
        return expand_type_alias_def(class, &name, def, all_classes, class_loader);
    }

    // Without an owning class (the array-key completion path), any class
    // of the file may hold it.
    all_classes.iter().find_map(|cls| {
        let def = cls.type_aliases.get(&name)?;
        expand_type_alias_def(cls, &name, def, all_classes, class_loader)
    })
}

/// Expand a [`TypeAliasDef`] into what it stands for.
///
/// For local aliases, returns the definition directly, or `mixed` when the
/// alias `name` of `class` names itself.
/// For imports, loads the source class and returns the original alias
/// definition.
fn expand_type_alias_def(
    class: &ClassInfo,
    name: &Atom,
    def: &TypeAliasDef,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<AliasExpansion> {
    match def {
        TypeAliasDef::Local { .. } if local_alias_is_cyclic(class, name) => {
            Some(AliasExpansion::plain(PhpType::mixed()))
        }
        TypeAliasDef::Local { body, params } => Some(AliasExpansion {
            body: body.clone(),
            params: params.clone(),
        }),
        TypeAliasDef::Import {
            source_class,
            original_name,
        } => resolve_imported_type_alias(source_class, original_name, all_classes, class_loader),
    }
}

/// Resolve an imported type alias reference.
///
/// Loads the source class by `source_class_name` and looks up
/// `original_name` in its `type_aliases` map.
pub(crate) fn resolve_imported_type_alias(
    source_class_name: &str,
    original_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<AliasExpansion> {
    let visiting = std::cell::RefCell::new(Vec::new());
    resolve_imported_alias_in_source(
        source_class_name,
        original_name,
        all_classes,
        class_loader,
        &visiting,
    )
}

/// [`resolve_imported_type_alias`], with the imports already being
/// resolved on the way here.
///
/// An imported alias is written in its source class's scope, so any alias
/// its body names (`array{r: RDto}` under `@import-type RDto from R`) is
/// that class's, not the importer's, and is expanded there. An import of an
/// import is followed the same way. `visiting` holds the `(class, alias)`
/// pairs being resolved, so an alias that names itself through a cycle of
/// imports resolves to `mixed` where it recurs, as PHPStan gives up on a
/// circular alias. Leaving the name there instead would hand it back to the
/// caller's own alias walk, which would expand the cycle once more per
/// level it allows.
fn resolve_imported_alias_in_source(
    source_class_name: &str,
    original_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    visiting: &std::cell::RefCell<Vec<(String, String)>>,
) -> Option<AliasExpansion> {
    let source_class = find_class_by_fqn(all_classes, source_class_name)
        .cloned()
        .or_else(|| class_loader(Fqn::new(source_class_name)))?;
    let def = source_class.type_aliases.get(&atom(original_name))?;

    let key = (source_class_name.to_string(), original_name.to_string());
    if visiting.borrow().contains(&key) {
        return Some(AliasExpansion::plain(PhpType::mixed()));
    }
    visiting.borrow_mut().push(key);
    let resolved = match def {
        TypeAliasDef::Local { .. }
            if local_alias_is_cyclic(&source_class, &atom(original_name)) =>
        {
            Some(AliasExpansion::plain(PhpType::mixed()))
        }
        TypeAliasDef::Local { body, params } => {
            // A template of the source class means nothing in the
            // importer, so it stands for its bound there.
            let foreign_templates: HashMap<String, PhpType> = source_class
                .template_params
                .iter()
                .filter(|t| !params.iter().any(|p| p.name == **t))
                .map(|t| {
                    let bound = source_class.template_param_bounds.get(t).cloned();
                    (t.to_string(), bound.unwrap_or_else(PhpType::mixed))
                })
                .collect();
            let expand = |ty: &PhpType| {
                expand_aliases_in_source(ty, &source_class, params, class_loader, visiting)
                    .substitute(&foreign_templates)
            };
            Some(AliasExpansion {
                body: expand(body),
                params: params
                    .iter()
                    .map(|p| TypeAliasParam {
                        name: p.name,
                        bound: p.bound.as_ref().map(expand),
                        default: p.default.as_ref().map(expand),
                    })
                    .collect(),
            })
        }
        TypeAliasDef::Import {
            source_class,
            original_name,
        } => resolve_imported_alias_in_source(
            source_class,
            original_name,
            &[],
            class_loader,
            visiting,
        ),
    };
    visiting.borrow_mut().pop();
    resolved
}

/// Expand the aliases `source_class` declares or imports wherever they are
/// named inside `ty`, except those hidden by a parameter in `shadowing` of
/// the alias `ty` belongs to.
fn expand_aliases_in_source(
    ty: &PhpType,
    source_class: &ClassInfo,
    shadowing: &[TypeAliasParam],
    class_loader: &ResolvedClassLoader<'_>,
    visiting: &std::cell::RefCell<Vec<(String, String)>>,
) -> PhpType {
    if source_class.type_aliases.is_empty() {
        return ty.clone();
    }
    let walk = |child: &PhpType| {
        expand_aliases_in_source(child, source_class, shadowing, class_loader, visiting)
    };
    let (name, args): (Atom, &[PhpType]) = match ty.kind() {
        TypeKind::Named(name) => (*name, &[]),
        TypeKind::Generic(g) => (g.name, &g.args),
        _ => return ty.map_children(&walk),
    };
    if let Some(def) = source_class.type_aliases.get(&name)
        && !shadowing.iter().any(|p| p.name == name)
    {
        let args: Vec<PhpType> = args.iter().map(walk).collect();
        let expanded = match def {
            TypeAliasDef::Local { body, params } => {
                let key = (source_class.fqn().to_string(), name.to_string());
                if visiting.borrow().contains(&key) {
                    return PhpType::mixed();
                }
                visiting.borrow_mut().push(key);
                let expansion = AliasExpansion {
                    body: expand_aliases_in_source(
                        body,
                        source_class,
                        params,
                        class_loader,
                        visiting,
                    ),
                    params: params.clone(),
                };
                visiting.borrow_mut().pop();
                Some(expansion)
            }
            TypeAliasDef::Import {
                source_class,
                original_name,
            } => resolve_imported_alias_in_source(
                source_class,
                original_name,
                &[],
                class_loader,
                visiting,
            ),
        };
        return match expanded {
            Some(expansion) => expansion.apply(&args),
            None => ty.clone(),
        };
    }
    ty.map_children(&walk)
}

/// What an alias stands for: its definition, and for a generic alias the
/// parameters the arguments of a use replace in it.
#[derive(Debug, Clone)]
pub(crate) struct AliasExpansion {
    body: PhpType,
    params: Vec<TypeAliasParam>,
}

impl AliasExpansion {
    fn plain(body: PhpType) -> Self {
        Self {
            body,
            params: Vec::new(),
        }
    }

    /// The alias applied to `args`.  A parameter without an argument takes
    /// its default, which may name the parameters before it, or else its
    /// bound, or else `mixed`.  Arguments to an alias without parameters
    /// are ignored.
    pub(crate) fn apply(&self, args: &[PhpType]) -> PhpType {
        if self.params.is_empty() {
            return self.body.clone();
        }
        let mut subs: HashMap<String, PhpType> = HashMap::with_capacity(self.params.len());
        for (i, param) in self.params.iter().enumerate() {
            let arg = match args.get(i) {
                Some(arg) => arg.clone(),
                None => param
                    .default
                    .as_ref()
                    .or(param.bound.as_ref())
                    .map_or_else(PhpType::mixed, |t| t.substitute(&subs)),
            };
            subs.insert(param.name.to_string(), arg);
        }
        self.body.substitute(&subs)
    }
}

/// A set of aliases to expand in a type, by name.
#[derive(Debug, Default)]
pub(crate) struct AliasSubs {
    /// Every alias, with a generic one applied to no arguments, for a bare
    /// use of its name.
    bare: HashMap<String, PhpType>,
    /// The generic aliases, for a use with arguments.
    generic: HashMap<String, AliasExpansion>,
}

impl AliasSubs {
    fn insert(&mut self, name: String, expansion: AliasExpansion) {
        self.bare.insert(name.clone(), expansion.apply(&[]));
        if expansion.params.is_empty() {
            self.generic.remove(&name);
        } else {
            self.generic.insert(name, expansion);
        }
    }

    fn is_empty(&self) -> bool {
        self.bare.is_empty()
    }

    fn contains(&self, name: &str) -> bool {
        self.bare.contains_key(name)
    }

    fn keys(&self) -> Vec<String> {
        self.bare.keys().cloned().collect()
    }

    /// The aliases not named in `hidden`.
    fn without(&self, hidden: &[Atom]) -> Self {
        let visible = |name: &String| !hidden.iter().any(|h| h == name.as_str());
        Self {
            bare: self
                .bare
                .iter()
                .filter(|(k, _)| visible(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            generic: self
                .generic
                .iter()
                .filter(|(k, _)| visible(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    /// `ty` with every alias of the set replaced by what it stands for.
    fn apply(&self, ty: &PhpType) -> PhpType {
        let applied = if self.generic.is_empty() {
            Cow::Borrowed(ty)
        } else {
            Cow::Owned(self.apply_generic(ty))
        };
        applied.substitute(&self.bare)
    }

    /// Replace each use of a generic alias with arguments.  A bare name is
    /// left for [`PhpType::substitute`].
    fn apply_generic(&self, ty: &PhpType) -> PhpType {
        if let TypeKind::Generic(g) = ty.kind()
            && let Some(expansion) = self.generic.get(g.name.as_str())
        {
            let args: Vec<PhpType> = g.args.iter().map(|a| self.apply_generic(a)).collect();
            return expansion.apply(&args);
        }
        ty.map_children(&|child| self.apply_generic(child))
    }
}

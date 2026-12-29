//! Override stubs: a class declaration that corrects another declaration
//! of the same class instead of replacing it.
//!
//! An override declares only the members it corrects.  Laid over the real
//! class ([`overlay_class`]), each member it declares takes the types its
//! declaration gives (return type, parameter types, templates, assertions)
//! while the real member keeps its parameter list, modifiers and position,
//! so a call is still checked against the signature the installed version
//! has and go-to-definition still lands in the real code.  This is how
//! PHPStan reads a stub file.
//!
//! Two sources lay overrides over a class, highest priority first:
//!
//! 1. The stub paths (`[stubs] paths`, Composer stub packages, the
//!    editor's stub directory), see [`super::external_stubs`].  A member
//!    the real class lacks is added, so a stub can also declare what the
//!    real class only handles by magic.
//! 2. The override stubs PHPantom ships, the `.php` files under
//!    `overrides/` embedded at build time.  They only correct what the
//!    real class declares, members and `@method`/`@property` tags alike,
//!    so an override written for one version of a framework adds nothing
//!    to another version that lacks a member, and an override never
//!    introduces a class a project does not have.  Laid over the code's
//!    declaration, beneath a stub path's, or over a stub path's own when
//!    nothing else declares the class.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;

use crate::Backend;
use crate::atom::{Atom, AtomMap};
use crate::types::{
    ClassInfo, ConstantInfo, DocProperty, DocblockMembers, MethodExtras, MethodInfo, ParameterInfo,
    PropertyInfo,
};

include!(concat!(env!("OUT_DIR"), "/override_stubs_generated.rs"));

/// The override state of one [`Backend`].
#[derive(Default)]
pub(crate) struct ClassOverrides {
    /// The classes the bundled override stubs declare, keyed by FQN as
    /// written.  Parsed the first time a lookup needs them.
    bundled: OnceLock<AtomMap<Arc<ClassInfo>>>,
    /// The last overlay built for each class and source (a stub path's
    /// or PHPantom's), reused while neither the override nor the class
    /// beneath it has been replaced, so a class keeps one identity for
    /// the caches keyed on it.
    overlays: Mutex<HashMap<(Atom, bool), Overlay>>,
}

struct Overlay {
    over: Arc<ClassInfo>,
    base: Arc<ClassInfo>,
    merged: Arc<ClassInfo>,
}

impl ClassOverrides {
    /// Forget every overlay built, after the stub paths changed.
    pub(crate) fn clear(&self) {
        self.overlays.lock().clear();
    }
}

impl Backend {
    /// The classes the bundled override stubs declare.
    fn bundled_overrides(&self) -> &AtomMap<Arc<ClassInfo>> {
        self.class_overrides.bundled.get_or_init(|| {
            let mut classes = AtomMap::default();
            for (_, content) in OVERRIDE_STUBS {
                for class in self.parse_php_resolved(content) {
                    classes.insert(class.fqn(), Arc::new(class));
                }
            }
            classes
        })
    }

    /// `class` with the bundled override of its name laid over it, or
    /// `class` itself when PHPantom ships none.
    pub(crate) fn with_bundled_override(&self, class: Arc<ClassInfo>) -> Arc<ClassInfo> {
        match self.bundled_overrides().get(&class.fqn()) {
            Some(over) => self.overlay(Arc::clone(over), class, false),
            None => class,
        }
    }

    /// `over` laid over `base` (see [`overlay_class`]), built once per
    /// pair.
    pub(super) fn overlay(
        &self,
        over: Arc<ClassInfo>,
        base: Arc<ClassInfo>,
        add_missing: bool,
    ) -> Arc<ClassInfo> {
        let key = (base.fqn(), add_missing);
        if let Some(overlay) = self.class_overrides.overlays.lock().get(&key)
            && Arc::ptr_eq(&overlay.over, &over)
            && Arc::ptr_eq(&overlay.base, &base)
        {
            return Arc::clone(&overlay.merged);
        }
        let merged = Arc::new(overlay_class(&base, &over, add_missing));
        self.class_overrides.overlays.lock().insert(
            key,
            Overlay {
                over,
                base,
                merged: Arc::clone(&merged),
            },
        );
        merged
    }
}

/// `base` with what `over` declares laid over it.
///
/// A member both declare takes `over`'s types and keeps `base`'s
/// signature (see [`overlay_method`]), a method of `over` also correcting
/// a `@method` tag of `base`.  A member only `over` declares is added when
/// `add_missing` is set.  The class keeps `base`'s identity,
/// position and hierarchy, gaining the templates and generic arguments
/// `over` declares.
pub(crate) fn overlay_class(base: &ClassInfo, over: &ClassInfo, add_missing: bool) -> ClassInfo {
    let mut merged = base.clone();
    let mut overlaid: Vec<Atom> = Vec::new();
    // A method the real class only declares with a `@method` tag, such as
    // a facade's, is corrected by an override's method of the same name:
    // a tag cannot carry parameter tags like `@param-closure-this`.
    let mut doc: Option<DocblockMembers> = None;
    let base_doc = || base.doc_members.as_deref().cloned().unwrap_or_default();

    if !over.methods.is_empty() {
        let methods = merged.methods.make_mut();
        for method in over.methods.iter() {
            let is_named = |m: &Arc<MethodInfo>| m.name.eq_ignore_ascii_case(&method.name);
            if let Some(i) = methods.iter().position(is_named) {
                methods[i] = Arc::new(overlay_method(&methods[i], method));
            } else if let Some(i) = base.doc_methods().iter().position(is_named) {
                let doc = doc.get_or_insert_with(base_doc);
                doc.methods[i] = Arc::new(overlay_method(&doc.methods[i], method));
            } else if add_missing {
                methods.push(Arc::new(unplaced_method(method)));
            } else {
                continue;
            }
            overlaid.push(method.name);
        }
        merged.rebuild_method_index();
    }

    if !over.properties.is_empty() {
        let properties = merged.properties.make_mut();
        for property in over.properties.iter() {
            match properties.iter().position(|p| p.name == property.name) {
                Some(i) => properties[i] = Arc::new(overlay_property(&properties[i], property)),
                None if add_missing => properties.push(Arc::new(PropertyInfo {
                    name_offset: 0,
                    ..PropertyInfo::clone(property)
                })),
                None => continue,
            }
            overlaid.push(property.name);
        }
    }

    if !over.constants.is_empty() {
        let constants = merged.constants.make_mut();
        for constant in over.constants.iter() {
            match constants.iter().position(|c| c.name == constant.name) {
                Some(i) => constants[i] = Arc::new(overlay_constant(&constants[i], constant)),
                None if add_missing => constants.push(Arc::new(ConstantInfo {
                    name_offset: 0,
                    ..ConstantInfo::clone(constant)
                })),
                None => continue,
            }
        }
    }

    if let Some(over_doc) = over.doc_members.as_deref() {
        let doc = doc.get_or_insert_with(base_doc);
        for method in &over_doc.methods {
            match doc
                .methods
                .iter()
                .position(|m| m.name.eq_ignore_ascii_case(&method.name))
            {
                Some(i) => doc.methods[i] = Arc::new(overlay_method(&doc.methods[i], method)),
                None if add_missing => doc.methods.push(Arc::clone(method)),
                None => continue,
            }
            overlaid.push(method.name);
        }
        for property in &over_doc.properties {
            match doc.properties.iter().position(|p| p.name == property.name) {
                Some(i) => doc.properties[i] = overlay_doc_property(&doc.properties[i], property),
                None if add_missing => doc.properties.push(property.clone()),
                None => continue,
            }
            overlaid.push(property.name);
        }
    }
    if let Some(doc) = doc
        && (!doc.methods.is_empty() || !doc.properties.is_empty())
    {
        merged.doc_members = Some(Arc::new(doc));
    }

    // A docblock type waiting on the class loader belongs to the
    // declaration it came from.
    if !overlaid.is_empty() {
        let is_overlaid = |member: &Atom| overlaid.iter().any(|m| m.eq_ignore_ascii_case(member));
        let mut pending: Vec<_> = base
            .unverified_doc_types
            .iter()
            .filter(|doc| !is_overlaid(&doc.member))
            .cloned()
            .collect();
        pending.extend(
            over.unverified_doc_types
                .iter()
                .filter(|doc| is_overlaid(&doc.member))
                .cloned(),
        );
        merged.unverified_doc_types = pending.into_boxed_slice();
    }

    if !over.template_params.is_empty() {
        merged.template_params = over.template_params.clone();
        merged.template_param_bounds = over.template_param_bounds.clone();
        merged.template_param_defaults = over.template_param_defaults.clone();
        merged.covariant_template_mask = over.covariant_template_mask;
    }
    overlay_generics(&mut merged.extends_generics, &over.extends_generics);
    overlay_generics(&mut merged.implements_generics, &over.implements_generics);
    overlay_generics(&mut merged.use_generics, &over.use_generics);
    overlay_generics(&mut merged.mixin_generics, &over.mixin_generics);
    add_names(&mut merged.mixins, &over.mixins);
    for (name, alias) in &over.type_aliases {
        merged.type_aliases.insert(*name, alias.clone());
    }
    if over.deprecation_message.is_some() {
        merged.deprecation_message = over.deprecation_message.clone();
        merged.deprecated_replacement = over.deprecated_replacement.clone();
    }

    if add_missing {
        if merged.parent_class.is_none() {
            merged.parent_class = over.parent_class;
        }
        add_names(&mut merged.interfaces, &over.interfaces);
        add_names(&mut merged.used_traits, &over.used_traits);
    }

    merged
}

/// `real` with the types `over` declares for it.
///
/// The parameter list stays `real`'s, each parameter taking the type of
/// the one `over` declares by the same name, so an override written
/// against one version of a signature keeps fitting a version that added
/// or dropped a parameter.  The return type, templates, assertions and the
/// rest of what a docblock says come from `over`, falling back to `real`'s
/// where `over` says nothing.  Modifiers and position stay `real`'s.
pub(crate) fn overlay_method(real: &MethodInfo, over: &MethodInfo) -> MethodInfo {
    let parameters: Vec<ParameterInfo> = real
        .parameters
        .iter()
        .map(
            |param| match over.parameters.iter().find(|p| p.name == param.name) {
                Some(typed) => overlay_parameter(param, typed),
                None => param.clone(),
            },
        )
        .collect();

    let mut extras = over.extras.as_deref().cloned().unwrap_or_default();
    if let Some(real_extras) = real.extras.as_deref() {
        // Read from the body or the real parameter list, not the docblock.
        extras.has_attribute_setter = real_extras.has_attribute_setter;
        extras.relation_has_default = real_extras.relation_has_default;
        extras.record_relations = real_extras.record_relations.clone();
        extras.record_table = real_extras.record_table;
        extras.default_namespace = real_extras.default_namespace;
        fill_extras(&mut extras, real_extras);
    } else {
        extras.default_namespace = None;
    }

    let declares_return = over.return_type.is_some();
    MethodInfo {
        name: real.name,
        name_offset: real.name_offset,
        parameters: parameters.into(),
        return_type: over
            .return_type
            .clone()
            .or_else(|| real.return_type.clone()),
        native_return_type: real.native_return_type.clone(),
        description: over
            .description
            .clone()
            .or_else(|| real.description.clone()),
        is_static: real.is_static,
        visibility: real.visibility,
        has_scope_attribute: real.has_scope_attribute,
        is_abstract: real.is_abstract,
        is_final: real.is_final,
        is_virtual: real.is_virtual,
        is_macro: real.is_macro,
        is_inferred_return: !declares_return && real.is_inferred_return,
        since: real.since,
        is_pure: over.is_pure || real.is_pure,
        is_impure: over.is_impure || real.is_impure,
        reads_func_args: real.reads_func_args,
        is_no_discard: over.is_no_discard || real.is_no_discard,
        extras: extras.into_option(),
    }
}

/// The docblock facts `over` leaves unsaid, taken from `real`.
fn fill_extras(extras: &mut MethodExtras, real: &MethodExtras) {
    if extras.return_description.is_none() {
        extras.return_description = real.return_description.clone();
    }
    if extras.links.is_empty() {
        extras.links = real.links.clone();
    }
    if extras.see_refs.is_empty() {
        extras.see_refs = real.see_refs.clone();
    }
    if extras.deprecation_message.is_none() && !extras.not_deprecated {
        extras.deprecation_message = real.deprecation_message.clone();
        extras.deprecated_replacement = real.deprecated_replacement.clone();
    }
    extras.no_named_arguments |= real.no_named_arguments;
    if extras.throws.is_empty() {
        extras.throws = real.throws.clone();
    }
}

/// `real` with the types `over`, its namesake in the override, declares.
fn overlay_parameter(real: &ParameterInfo, over: &ParameterInfo) -> ParameterInfo {
    ParameterInfo {
        type_hint: over.type_hint.clone().or_else(|| real.type_hint.clone()),
        description: over
            .description
            .clone()
            .or_else(|| real.description.clone()),
        closure_this_type: over
            .closure_this_type
            .clone()
            .or_else(|| real.closure_this_type.clone()),
        param_out_type: over
            .param_out_type
            .clone()
            .or_else(|| real.param_out_type.clone()),
        callable_invocation: over.callable_invocation.or(real.callable_invocation),
        expected_values: over
            .expected_values
            .clone()
            .or_else(|| real.expected_values.clone()),
        ..real.clone()
    }
}

/// A member only the override declares, which has no position in the
/// file the class is read from.
fn unplaced_method(method: &MethodInfo) -> MethodInfo {
    MethodInfo {
        name_offset: 0,
        ..method.clone()
    }
}

fn overlay_property(real: &PropertyInfo, over: &PropertyInfo) -> PropertyInfo {
    let typed_by = if over.type_hint.is_some() { over } else { real };
    PropertyInfo {
        type_hint: typed_by.type_hint.clone(),
        type_is_inferred: typed_by.type_is_inferred,
        description: over
            .description
            .clone()
            .or_else(|| real.description.clone()),
        deprecation_message: over
            .deprecation_message
            .clone()
            .or_else(|| real.deprecation_message.clone()),
        ..real.clone()
    }
}

fn overlay_constant(real: &ConstantInfo, over: &ConstantInfo) -> ConstantInfo {
    ConstantInfo {
        type_hint: over.type_hint.clone().or_else(|| real.type_hint.clone()),
        doc_type: over.doc_type.clone().or_else(|| real.doc_type.clone()),
        description: over
            .description
            .clone()
            .or_else(|| real.description.clone()),
        deprecation_message: over
            .deprecation_message
            .clone()
            .or_else(|| real.deprecation_message.clone()),
        ..real.clone()
    }
}

fn overlay_doc_property(real: &DocProperty, over: &DocProperty) -> DocProperty {
    DocProperty {
        name: real.name,
        type_hint: over.type_hint.clone().or_else(|| real.type_hint.clone()),
        write_only: over.write_only,
    }
}

/// `generics` with each entry of `over` replacing the one for the same
/// class, or added.
fn overlay_generics(
    generics: &mut Vec<(Atom, Vec<crate::php_type::PhpType>)>,
    over: &[(Atom, Vec<crate::php_type::PhpType>)],
) {
    for (name, args) in over {
        match generics
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            Some(entry) => entry.1 = args.clone(),
            None => generics.push((*name, args.clone())),
        }
    }
}

fn add_names(names: &mut Vec<Atom>, over: &[Atom]) {
    for name in over {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(*name);
        }
    }
}

#[cfg(test)]
#[path = "class_overrides_tests.rs"]
mod tests;

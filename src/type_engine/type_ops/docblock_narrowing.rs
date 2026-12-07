//! Keeping a docblock type only where it narrows the native hint.
//!
//! PHP enforces a declaration's native hint, so a docblock type may stand in
//! for it only when every value the docblock describes is one the hint
//! accepts (PHPStan's `TypehintHelper::decideType`).  The parser makes that
//! call from the two types alone as it reads the declaration, which it cannot
//! do for a class the hint does not name: whether that class narrows the hint
//! takes the class hierarchy, and a docblock name that looks like the hint's
//! (`DateTimeImmutable` inside `namespace App`) may not even be the same
//! class.
//!
//! The parser lets the docblock win there, and records the type together
//! with the native hint qualified ([`names_class_beyond_native`],
//! [`UnverifiedDocType`]).  Loading the declaration keeps the docblock type
//! only where the class hierarchy confirms that it narrows the hint, and
//! puts the hint back otherwise ([`verify_class`], [`verify_function`]), the
//! way a class's imported type aliases are linked when it is loaded.

use std::sync::Arc;

use crate::atom::atom;
use crate::class_lookup::ResolvedClassLoader;
use crate::docblock::{holds_no_object, members_native_can_hold, pairs_element_array_with_class};
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, DocTypeSlot, FunctionInfo, MethodInfo, UnverifiedDocType};

/// Whether `settled`, the type a declaration settled on in place of the
/// native hint `native`, names a class `native` does not.
///
/// Both types have their class names qualified.  Only a class a value can be
/// an instance of counts: a type argument (`Collection<User>`) is nothing
/// PHP enforces, and neither is a keyword (`static`) or a name
/// `not_a_class` claims (a template or a type alias).  A native hint that
/// names no class, or names `self`, `static` or `parent`, whose class is not
/// known by name, is left to the parser's judgement.
///
/// A `Foo[]` paired with a class (`Foo[]|Collection`) counts too: whether
/// it says what the class holds takes the class hierarchy as well
/// ([`read_element_arrays`]).
pub(crate) fn names_class_beyond_native(
    settled: &PhpType,
    native: &PhpType,
    not_a_class: &dyn Fn(&str) -> bool,
) -> bool {
    hint_names_classes(native)
        && (pairs_element_array_with_class(settled)
            || alternatives(settled)
                .iter()
                .any(|alternative| is_beyond(alternative, native, not_a_class)))
}

/// Whether the native hint `native` names a class by its name, and nothing
/// that stands for a class it does not name (`self`, `static`, `parent`).
///
/// Cheap enough to run before the hint is qualified, to skip qualifying
/// one that names no class.
pub(crate) fn hint_names_classes(native: &PhpType) -> bool {
    let mut names_one = false;
    for alternative in alternatives(native) {
        for part in intersected(alternative) {
            if part.is_self_like() {
                return false;
            }
            names_one |= instance_class(part).is_some();
        }
    }
    names_one
}

/// `class` with each of its [`ClassInfo::unverified_doc_types`] put back to
/// the native hint, unless `class_loader` confirms that the docblock type
/// narrows it, and with a `Foo[]|Collection` read as a `Collection` of `Foo`
/// ([`read_element_arrays`]).  `None` when nothing changes.
///
/// `class_loader` takes resolved names.
pub(crate) fn verify_class(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<ClassInfo> {
    let mut verified: Option<ClassInfo> = None;
    for unverified in class.unverified_doc_types.iter() {
        let current = verified.as_ref().unwrap_or(class);
        let Some(target) = find_member(current, unverified) else {
            continue;
        };
        let (settled, method) = match target {
            Member::Property(index) => (current.properties[index].type_hint.as_ref(), None),
            Member::Method(index) => {
                let method = &*current.methods[index];
                (method_slot(method, unverified.slot), Some(method))
            }
            Member::TagProperty(index) => {
                (current.doc_properties()[index].type_hint.as_ref(), None)
            }
            Member::TagMethod(index) => {
                let method = &*current.doc_methods()[index];
                (method_slot(method, unverified.slot), Some(method))
            }
        };
        let not_a_class = |name: &str| {
            current.template_params.iter().any(|t| t == name)
                || current.type_aliases.keys().any(|alias| alias == name)
                || method.is_some_and(|method| method.template_params().iter().any(|t| t == name))
        };
        let Some(settled) = settled else {
            continue;
        };
        let Some(verified_type) =
            verify_type(settled, &unverified.native, &not_a_class, class_loader)
        else {
            continue;
        };
        let class = verified.get_or_insert_with(|| class.clone());
        let verified_type = Some(verified_type);
        match target {
            Member::Method(index) => {
                let method = Arc::make_mut(&mut class.methods.make_mut()[index]);
                set_method_slot(method, unverified.slot, verified_type);
            }
            Member::Property(index) => {
                Arc::make_mut(&mut class.properties.make_mut()[index]).type_hint = verified_type;
            }
            Member::TagProperty(index) => {
                if let Some(doc) = class.doc_members.as_mut() {
                    Arc::make_mut(doc).properties[index].type_hint = verified_type;
                }
            }
            Member::TagMethod(index) => {
                if let Some(doc) = class.doc_members.as_mut() {
                    let method = Arc::make_mut(&mut Arc::make_mut(doc).methods[index]);
                    set_method_slot(method, unverified.slot, verified_type);
                }
            }
        }
    }
    verified
}

/// [`verify_class`] for a function's own
/// [`FunctionInfo::unverified_doc_types`].
pub(crate) fn verify_function(function: &mut FunctionInfo, class_loader: &ResolvedClassLoader<'_>) {
    let not_a_class = |name: &str| function.template_params.iter().any(|t| t == name);
    let changed: Vec<(DocTypeSlot, PhpType)> = function
        .unverified_doc_types
        .iter()
        .filter_map(|unverified| {
            let settled = match unverified.slot {
                DocTypeSlot::Return => function.return_type.as_ref(),
                DocTypeSlot::Param(position) => function
                    .parameters
                    .get(position as usize)
                    .and_then(|param| param.type_hint.as_ref()),
                DocTypeSlot::Property
                | DocTypeSlot::TagProperty
                | DocTypeSlot::TagReturn
                | DocTypeSlot::TagParam(_) => None,
            }?;
            let verified = verify_type(settled, &unverified.native, &not_a_class, class_loader)?;
            Some((unverified.slot, verified))
        })
        .collect();
    for (slot, verified_type) in changed {
        match slot {
            DocTypeSlot::Return => function.return_type = Some(verified_type),
            DocTypeSlot::Param(position) => {
                if let Some(param) = function.parameters.make_mut().get_mut(position as usize) {
                    param.type_hint = Some(verified_type);
                }
            }
            DocTypeSlot::Property
            | DocTypeSlot::TagProperty
            | DocTypeSlot::TagReturn
            | DocTypeSlot::TagParam(_) => {}
        }
    }
}

/// Whether a declaration slot that settled on `settled` in place of the
/// native hint `native` (`None` when it has none) has to wait for loading
/// the declaration to know what it holds.
///
/// That is when `settled` names a class beyond the hint
/// ([`names_class_beyond_native`]), names one where the hint holds no
/// object at all (a `Collection` in the docblock of an `array` parameter),
/// or pairs a `Foo[]` with a class, whatever the hint
/// ([`read_element_arrays`]).  Both types have their class names qualified.
pub(crate) fn needs_class_hierarchy(
    settled: &PhpType,
    native: Option<&PhpType>,
    not_a_class: &dyn Fn(&str) -> bool,
) -> bool {
    pairs_element_array_with_class(settled)
        || native.is_some_and(|native| {
            names_class_beyond_native(settled, native, not_a_class)
                || (holds_no_object(native)
                    && alternatives(settled)
                        .iter()
                        .any(|alternative| is_instance(alternative, not_a_class)))
        })
}

/// What a slot that settled on `settled` in place of the native hint
/// `native` holds once the class hierarchy is known, or `None` when it
/// stays `settled`.
fn verify_type(
    settled: &PhpType,
    native: &PhpType,
    not_a_class: &dyn Fn(&str) -> bool,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    let read = read_with_class_hierarchy(settled, native, not_a_class, class_loader);
    let current = read.as_ref().unwrap_or(settled);
    if narrows_native(current, native, not_a_class, class_loader) {
        read
    } else {
        Some(native.clone())
    }
}

/// `settled`, the type a slot settled on in place of the native hint
/// `native`, read again once the class hierarchy is known, or `None` when
/// that changes nothing.
///
/// A `Foo[]` it pairs with a `Traversable` class says what the class holds
/// ([`read_element_arrays`]), a class the hint can never hold goes (a
/// `Collection` on an `array` parameter, which PHP rejects), and a `Foo[]`
/// still left under a native `iterable` is the `iterable<Foo>` it means
/// there.  Whether the classes it names narrow the hint is
/// [`narrows_native`]'s question.
pub(crate) fn read_with_class_hierarchy(
    settled: &PhpType,
    native: &PhpType,
    not_a_class: &dyn Fn(&str) -> bool,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    let read = read_element_arrays(settled, native, class_loader);
    let current = read.as_ref().unwrap_or(settled);
    let kept = without_instances_native_excludes(current, native, not_a_class);
    let current = kept.as_ref().unwrap_or(current);
    let widened = if native
        .non_null_type()
        .as_ref()
        .unwrap_or(native)
        .is_iterable()
    {
        crate::docblock::element_arrays_as_iterables(current)
    } else {
        None
    };
    widened.or(kept).or(read)
}

/// `ty` without the alternatives that are instances of a class, when no
/// value of `native` is an object, or `None` when it has none to drop.
/// Nothing at all left is the native hint itself.
fn without_instances_native_excludes(
    ty: &PhpType,
    native: &PhpType,
    not_a_class: &dyn Fn(&str) -> bool,
) -> Option<PhpType> {
    if !holds_no_object(native) {
        return None;
    }
    let members = alternatives(ty);
    if !members
        .iter()
        .any(|alternative| is_instance(alternative, not_a_class))
    {
        return None;
    }
    let mut kept: Vec<PhpType> = members
        .iter()
        .filter(|alternative| !is_instance(alternative, not_a_class))
        .cloned()
        .collect();
    if kept.is_empty() {
        return Some(native.clone());
    }
    // `alternatives` leaves out the `null` a `?` adds.
    if matches!(ty.kind(), TypeKind::Nullable(_)) {
        kept.push(PhpType::null());
    }
    Some(PhpType::union(kept))
}

/// Whether `alternative`, one alternative of a type, is an instance of a
/// class: one it names, or an intersection with one.
fn is_instance(alternative: &PhpType, not_a_class: &dyn Fn(&str) -> bool) -> bool {
    intersected(alternative)
        .iter()
        .any(|part| instance_class(part).is_some_and(|class| !not_a_class(class)))
}

/// `settled` with each `Foo[]` it pairs with a `Traversable` class read as
/// that class intersected with `iterable<Foo>` (`Foo[]|Collection` is a
/// `Collection&iterable<Foo>`), PHPStan's reading of the pre-generics
/// idiom.  A class that says what it yields takes the arrays only when each
/// `Foo` is one of those, so `CollectionOfInts|string[]` stays as it is.
/// When no class takes them, the arrays are dropped where `native` cannot
/// hold them.  `None` when `settled` pairs no array with a class.
///
/// Only `Foo[]` counts, as for PHPStan: `array<Foo>` and `list<Foo>` say
/// they are arrays.
fn read_element_arrays(
    settled: &PhpType,
    native: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if !pairs_element_array_with_class(settled) {
        return None;
    }
    let TypeKind::Union(members) = settled.kind() else {
        return None;
    };
    let element = PhpType::union(
        members
            .iter()
            .filter_map(|member| match member.kind() {
                TypeKind::Array(inner) => Some(PhpType::clone(inner)),
                _ => None,
            })
            .collect(),
    );
    let traversable = PhpType::named(atom("Traversable"));
    let mut read = false;
    let rest: Vec<PhpType> = members
        .iter()
        .filter(|member| !matches!(member.kind(), TypeKind::Array(_)))
        .map(|member| {
            if matches!(member.kind(), TypeKind::Named(_))
                && let Some(class) = instance_class(member)
                && crate::class_lookup::is_subtype_of_typed(member, &traversable, class_loader)
                && yields_any_of(class, &element, class_loader)
            {
                read = true;
                // `mixed[]|Collection` says nothing a `Collection` does not.
                if element.is_mixed() {
                    member.clone()
                } else {
                    PhpType::intersection(vec![
                        member.clone(),
                        PhpType::generic("iterable", vec![element.clone()]),
                    ])
                }
            } else {
                member.clone()
            }
        })
        .collect();
    if read {
        return Some(PhpType::union(rest));
    }
    Some(
        members_native_can_hold(settled, native)
            .map_or_else(|| native.clone(), |kept| kept.into_owned()),
    )
}

/// Whether the `Traversable` class `class` may yield every `element`: it
/// says nothing about what it yields, or what it says covers `element`.
///
/// Read off the class's own declaration (its generic annotations and
/// `current()`), which is all the unlinked classes loading reads can say.
/// A template of the class's own (`Generator`'s `TValue`) yields whatever
/// its bound allows.
fn yields_any_of(class: &str, element: &PhpType, class_loader: &ResolvedClassLoader<'_>) -> bool {
    let Some(info) = class_loader(crate::class_lookup::Fqn::new(class)) else {
        return true;
    };
    let Some(yielded) =
        crate::type_engine::variable::iterable_elements::extract_iterable_element_type_from_class(
            &info,
            class_loader,
        )
    else {
        return true;
    };
    let yielded = if info.template_params.is_empty() {
        yielded
    } else {
        let bounds: std::collections::HashMap<String, PhpType> = info
            .template_params
            .iter()
            .map(|param| {
                let bound = info.template_param_bounds.get(param).cloned();
                (param.to_string(), bound.unwrap_or_else(PhpType::mixed))
            })
            .collect();
        yielded.substitute(&bounds)
    };
    yielded
        .union_members()
        .iter()
        .any(|member| member.is_mixed())
        || element.equivalent(&yielded)
        || crate::class_lookup::is_subtype_of_typed(element, &yielded, class_loader)
}

/// Whether every class `settled` names beyond the native hint `native` is
/// one `native` accepts, as `class_loader` sees the hierarchy, so that
/// `settled` may stand in for the hint.
///
/// `class_loader` takes resolved names, and `not_a_class` claims the
/// templates and type aliases in scope, which say nothing about a class.
pub(crate) fn narrows_native(
    settled: &PhpType,
    native: &PhpType,
    not_a_class: &dyn Fn(&str) -> bool,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    !hint_names_classes(native)
        || alternatives(settled)
            .iter()
            // `object` and `mixed` name no class, but each takes in every
            // class the hint names and more besides.
            .filter(|alternative| {
                alternative.is_object()
                    || alternative.is_mixed()
                    || is_beyond(alternative, native, not_a_class)
            })
            .all(|alternative| {
                crate::class_lookup::is_subtype_of_typed(alternative, native, class_loader)
            })
}

/// The type in `method`'s `slot`, a parameter or the return type.
fn method_slot(method: &MethodInfo, slot: DocTypeSlot) -> Option<&PhpType> {
    match slot {
        DocTypeSlot::Param(position) | DocTypeSlot::TagParam(position) => method
            .parameters
            .get(position as usize)
            .and_then(|param| param.type_hint.as_ref()),
        _ => method.return_type.as_ref(),
    }
}

/// Set the type in `method`'s `slot`, a parameter or the return type.
///
/// A `@method` tag's parameter has no native hint, so it is taken as
/// written there too, the way qualifying the tag's names keeps it.
fn set_method_slot(method: &mut MethodInfo, slot: DocTypeSlot, ty: Option<PhpType>) {
    match slot {
        DocTypeSlot::Param(position) => {
            if let Some(param) = method.parameters.make_mut().get_mut(position as usize) {
                param.type_hint = ty;
            }
        }
        DocTypeSlot::TagParam(position) => {
            if let Some(param) = method.parameters.make_mut().get_mut(position as usize) {
                param.native_type_hint = ty.clone();
                param.type_hint = ty;
            }
        }
        _ => method.return_type = ty,
    }
}

/// Where the member an [`UnverifiedDocType`] belongs to sits in its class.
#[derive(Clone, Copy)]
enum Member {
    Method(usize),
    Property(usize),
    /// A class-level `@property` tag.
    TagProperty(usize),
    /// A class-level `@method` tag.
    TagMethod(usize),
}

/// The member of `class` that `unverified` was recorded for.
fn find_member(class: &ClassInfo, unverified: &UnverifiedDocType) -> Option<Member> {
    match unverified.slot {
        DocTypeSlot::Property => class
            .properties
            .iter()
            .position(|prop| prop.name == unverified.member)
            .map(Member::Property),
        DocTypeSlot::TagProperty => class
            .doc_properties()
            .iter()
            .position(|prop| prop.name == unverified.member)
            .map(Member::TagProperty),
        DocTypeSlot::TagReturn | DocTypeSlot::TagParam(_) => class
            .doc_methods()
            .iter()
            .position(|method| method.name == unverified.member)
            .map(Member::TagMethod),
        DocTypeSlot::Return | DocTypeSlot::Param(_) => class
            .methods
            .iter()
            .position(|method| method.name == unverified.member)
            .map(Member::Method),
    }
}

/// Whether `alternative`, one alternative of a settled type, is a class the
/// native hint does not name, or an intersection with one.
fn is_beyond(alternative: &PhpType, native: &PhpType, not_a_class: &dyn Fn(&str) -> bool) -> bool {
    intersected(alternative).iter().any(|part| {
        instance_class(part)
            .is_some_and(|class| !hint_names_class(native, class) && !not_a_class(class))
    })
}

/// Whether the native hint `native` names `class`.
fn hint_names_class(native: &PhpType, class: &str) -> bool {
    alternatives(native).iter().any(|alternative| {
        intersected(alternative).iter().any(|part| {
            instance_class(part).is_some_and(|hinted| hinted.eq_ignore_ascii_case(class))
        })
    })
}

/// The alternatives of a union, or the type under a `?`, or `ty` itself.
///
/// The `null` a `?` adds is left out: it is no class.  A template stays
/// whole, bound and all (see [`instance_class`]).
fn alternatives(ty: &PhpType) -> &[PhpType] {
    if ty.as_template_param().is_some() {
        return std::slice::from_ref(ty);
    }
    match ty.kind() {
        TypeKind::Union(members) => members,
        TypeKind::Nullable(inner) => std::slice::from_ref(inner),
        _ => std::slice::from_ref(ty),
    }
}

/// The parts of an intersection, or `ty` itself.
fn intersected(ty: &PhpType) -> &[PhpType] {
    if ty.as_template_param().is_some() {
        return std::slice::from_ref(ty);
    }
    match ty.kind() {
        TypeKind::Intersection(members) => members,
        _ => std::slice::from_ref(ty),
    }
}

/// The class `ty` holds an instance of, when it names one: `Foo` or
/// `Foo<T>`, not `list<Foo>`, `static` or `mixed`.
///
/// A template is none, even marked with a bound that names classes: the
/// declaration's own template stands in for whatever its call binds, which
/// is the call's to check.
fn instance_class(ty: &PhpType) -> Option<&str> {
    if ty.as_template_param().is_some() {
        return None;
    }
    let name = match ty.kind() {
        TypeKind::Named(name) => name.as_str(),
        TypeKind::Generic(generic) => generic.name.as_str(),
        _ => return None,
    };
    let name = name.strip_prefix('\\').unwrap_or(name);
    (!crate::php_type::is_keyword_type(name)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beyond(settled: &str, native: &str) -> bool {
        names_class_beyond_native(&PhpType::parse(settled), &PhpType::parse(native), &|name| {
            name == "T"
        })
    }

    #[test]
    fn a_class_the_hint_does_not_name_is_beyond_it() {
        assert!(beyond("App\\DateTimeImmutable", "DateTimeImmutable"));
        assert!(beyond("App\\Sub|null", "?App\\Base"));
        assert!(beyond("App\\Sub&Countable", "App\\Base"));
        assert!(beyond("App\\Sub<int>", "App\\Base"));
    }

    #[test]
    fn what_the_hint_names_is_not_beyond_it() {
        assert!(!beyond("App\\Base<int, App\\User>", "App\\Base"));
        assert!(!beyond("App\\Base|null", "?App\\Base"));
        assert!(!beyond("app\\base", "App\\Base"));
        assert!(!beyond("App\\Base&Countable", "Countable&App\\Base"));
    }

    #[test]
    fn templates_keywords_and_non_classes_are_not_beyond_the_hint() {
        assert!(!beyond("T", "App\\Base"));
        assert!(!beyond("static", "App\\Base"));
        assert!(!beyond("$this", "App\\Base"));
        assert!(!beyond("list<App\\User>", "App\\Base"));
        assert!(!beyond("mixed", "App\\Base"));
    }

    #[test]
    fn a_hint_naming_no_class_by_name_is_left_alone() {
        assert!(!beyond("App\\User", "object"));
        assert!(!beyond("App\\Collection<int, App\\User>", "iterable"));
        assert!(!beyond("App\\Sub", "self"));
        assert!(!beyond("App\\Sub", "static|null"));
        assert!(!beyond("App\\Sub", "App\\Base|parent"));
    }
}

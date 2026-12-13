//! The base fields a Drupal entity class defines and the properties a field
//! item class declares.

use crate::drupal::sites::{
    BaseFieldInclude, BaseFieldMethodSite, BaseFieldName, BaseFieldSite, DefaultTarget,
    FieldItemSite, FieldTarget, ItemPropertySite, MethodScope, PropertyDefinitionsSite,
};
use crate::parser::resolved_string_literal;
use crate::symbol_map::extraction::prelude::*;

const BASE_FIELD_DEFINITION: &str = "Drupal\\Core\\Field\\BaseFieldDefinition";

/// Whether a method named `name` declares base fields: an entity class's
/// `baseFieldDefinitions()`, or a helper such as
/// `ownerBaseFieldDefinitions()`.
fn is_base_field_method(name: &[u8]) -> bool {
    name.eq_ignore_ascii_case(b"baseFieldDefinitions") || name.ends_with(b"BaseFieldDefinitions")
}

/// Record the base fields each base field method of a class or trait
/// creates, and the base field methods it calls (see
/// [`crate::drupal::fields`]).  `name_offset` is that of the class's or
/// trait's name.
pub(crate) fn emit_drupal_base_field_methods(
    members: &Sequence<'_, ClassLikeMember<'_>>,
    name_offset: u32,
    ctx: &mut ExtractionCtx<'_>,
) {
    // The name every base field method ends with, which a method that only
    // takes or unsets its parent's fields has without naming
    // `BaseFieldDefinition`.
    if !ctx.drupal || !ctx.content.contains("aseFieldDefinitions") {
        return;
    }
    let mut owner = None;
    for member in members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        if !is_base_field_method(method.name.value) {
            continue;
        }
        let Some(owner) = *owner.get_or_insert_with(|| {
            ctx.resolved_name_at(name_offset)
                .map(|fqn| crate::atom::atom(fqn.trim_start_matches('\\')))
        }) else {
            return;
        };
        let mut found = BaseFieldSites::default();
        mago_syntax::walker::Walker::walk_method(&BaseFieldWalker, method, &mut found);
        let fields: Vec<BaseFieldSite> = found
            .keyed
            .iter()
            .filter_map(|keyed| base_field(keyed.key, keyed.value, &found, ctx))
            .collect();
        // The fields it unsets from the array it returns.
        let returned: Vec<&[u8]> = found
            .returned
            .iter()
            .filter_map(|value| match value {
                Expression::Variable(Variable::Direct(variable)) => Some(variable.name),
                _ => None,
            })
            .collect();
        let removed: Vec<BaseFieldName> = found
            .unset
            .iter()
            .filter(|access| {
                matches!(access.array, Expression::Variable(Variable::Direct(variable))
                    if returned.contains(&variable.name))
            })
            .filter_map(|access| base_field_name(access.index, ctx).map(|(name, _, _)| name))
            .collect();
        let includes: Vec<BaseFieldInclude> = found
            .calls
            .into_iter()
            .filter_map(|call| {
                let scope = match call.class {
                    Expression::Parent(_) => MethodScope::Parent,
                    Expression::Static(_) => MethodScope::Static,
                    Expression::Self_(_) => MethodScope::Self_,
                    _ => return None,
                };
                let ClassLikeMemberSelector::Identifier(name) = &call.method else {
                    return None;
                };
                is_base_field_method(name.value).then(|| BaseFieldInclude {
                    scope,
                    method: crate::atom::atom_bytes(name.value),
                })
            })
            .collect();
        ctx.drupal_state
            .base_field_methods
            .push(BaseFieldMethodSite {
                owner,
                method: crate::atom::atom_bytes(method.name.value),
                fields,
                includes,
                removed,
            });
    }
}

/// The base field `NAME` keys to `VALUE`, when `VALUE` is a
/// `BaseFieldDefinition::create('type')` chain and `NAME` a string or an
/// entity type's key lookup.
fn base_field(
    name: &Expression<'_>,
    value: &Expression<'_>,
    found: &BaseFieldSites<'_, '_>,
    ctx: &ExtractionCtx<'_>,
) -> Option<BaseFieldSite> {
    let (field_type, target) = base_field_creation(value, found, ctx)?;
    let at = name.span().start.offset;
    let bundle_condition = found.bundle_branches.iter().find_map(|(then, otherwise)| {
        if then.has_offset(at) {
            Some(true)
        } else {
            otherwise
                .filter(|otherwise| otherwise.has_offset(at))
                .map(|_| false)
        }
    });
    let (name, start, end) = base_field_name(name, ctx)?;
    Some(BaseFieldSite {
        name,
        field_type,
        target,
        bundle_condition,
        start,
        end,
    })
}

/// The base field `NAME` names, a string or an entity type's key lookup,
/// with its byte range.
fn base_field_name(
    name: &Expression<'_>,
    ctx: &ExtractionCtx<'_>,
) -> Option<(BaseFieldName, u32, u32)> {
    match name {
        Expression::Call(Call::Method(call)) => {
            let ClassLikeMemberSelector::Identifier(method) = &call.method else {
                return None;
            };
            let Some(Argument::Positional(argument)) = call.argument_list.arguments.first() else {
                return None;
            };
            let (key, _, _) = resolved_string_literal(argument.value, ctx.content)?;
            let name = if method.value.eq_ignore_ascii_case(b"getKey") {
                BaseFieldName::Key(key.to_string())
            } else if method.value.eq_ignore_ascii_case(b"getRevisionMetadataKey") {
                BaseFieldName::RevisionMetadataKey(key.to_string())
            } else {
                return None;
            };
            let span = name_span(call);
            Some((name, span.0, span.1))
        }
        _ => {
            let (literal, start, end) = resolved_string_literal(name, ctx.content)?;
            Some((
                BaseFieldName::Literal(literal.to_string()),
                start as u32,
                end as u32,
            ))
        }
    }
}

/// The byte range of a key lookup call.
fn name_span(call: &MethodCall<'_>) -> (u32, u32) {
    let span = call.span();
    (span.start.offset, span.end.offset)
}

/// The field type a `BaseFieldDefinition::create('type')` chain creates a
/// field of, and the entity type the last `setSetting('target_type', …)`
/// of the chain names.
fn base_field_creation(
    value: &Expression<'_>,
    found: &BaseFieldSites<'_, '_>,
    ctx: &ExtractionCtx<'_>,
) -> Option<(String, Option<FieldTarget>)> {
    let mut target_type = None;
    let mut current = value;
    loop {
        match current {
            Expression::Parenthesized(inner) => current = inner.expression,
            Expression::Call(Call::Method(call)) => {
                // The outermost call runs last, so its setting wins.
                if target_type.is_none()
                    && let ClassLikeMemberSelector::Identifier(method) = &call.method
                    && method.value.eq_ignore_ascii_case(b"setSetting")
                    && let [
                        Argument::Positional(setting),
                        Argument::Positional(target),
                        ..,
                    ] = call.argument_list.arguments.as_slice()
                    && resolved_string_literal(setting.value, ctx.content)
                        .is_some_and(|(setting, _, _)| setting == "target_type")
                {
                    target_type = field_target(target.value, found, ctx);
                }
                current = call.object;
            }
            Expression::Call(Call::StaticMethod(call)) => {
                let Expression::Identifier(class) = call.class else {
                    return None;
                };
                let ClassLikeMemberSelector::Identifier(method) = &call.method else {
                    return None;
                };
                let class = ctx
                    .resolved_name_at(class.span().start.offset)
                    .unwrap_or_else(|| bytes_to_str(class.value()));
                if !method.value.eq_ignore_ascii_case(b"create")
                    || !class
                        .trim_start_matches('\\')
                        .eq_ignore_ascii_case(BASE_FIELD_DEFINITION)
                {
                    return None;
                }
                let (field_type, _, _) =
                    crate::call_args::first_param_arg(&call.argument_list, "type").and_then(
                        |argument| resolved_string_literal(argument.value(), ctx.content),
                    )?;
                return Some((field_type.to_string(), target_type));
            }
            _ => return None,
        }
    }
}

/// Record what a field item class declares about its field type's items:
/// the properties of its `propertyDefinitions()`, and the target its
/// `defaultStorageSettings()` gives (see [`crate::drupal::field_items`]).
/// `name_offset` is that of the class's name.
pub(crate) fn emit_drupal_field_item_sites(
    members: &Sequence<'_, ClassLikeMember<'_>>,
    name_offset: u32,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal
        || !(ctx.content.contains("propertyDefinitions")
            || ctx.content.contains("defaultStorageSettings"))
    {
        return;
    }
    let method = |name: &[u8]| {
        members.iter().find_map(|member| match member {
            ClassLikeMember::Method(method) if method.name.value.eq_ignore_ascii_case(name) => {
                Some(method)
            }
            _ => None,
        })
    };
    let property_definitions =
        method(b"propertyDefinitions").map(|method| property_definitions(method, ctx));
    let default_target =
        method(b"defaultStorageSettings").and_then(|method| default_target(method, ctx));
    if property_definitions.is_none() && default_target.is_none() {
        return;
    }
    let Some(owner) = ctx
        .resolved_name_at(name_offset)
        .map(|fqn| crate::atom::atom(fqn.trim_start_matches('\\')))
    else {
        return;
    };
    ctx.drupal_state.field_items.push(FieldItemSite {
        owner,
        property_definitions,
        default_target,
    });
}

/// The properties a `propertyDefinitions()` method declares.
fn property_definitions(method: &Method<'_>, ctx: &ExtractionCtx<'_>) -> PropertyDefinitionsSite {
    let mut found = BaseFieldSites::default();
    mago_syntax::walker::Walker::walk_method(&BaseFieldWalker, method, &mut found);
    // The keys of the array the method returns.
    let returned: Vec<&[u8]> = found
        .returned
        .iter()
        .filter_map(|value| match value {
            Expression::Variable(Variable::Direct(variable)) => Some(variable.name),
            _ => None,
        })
        .collect();
    let is_returned = |array: &Expression<'_>| {
        matches!(array, Expression::Variable(Variable::Direct(variable))
            if returned.contains(&variable.name))
    };
    let literal_key = |key: &Expression<'_>| {
        resolved_string_literal(key, ctx.content).map(|(key, _, _)| key.to_string())
    };
    let properties = found
        .keyed
        .iter()
        .filter(|keyed| keyed.assigned.is_some_and(is_returned))
        .filter_map(|keyed| {
            Some(ItemPropertySite {
                name: literal_key(keyed.key)?,
                data_type: created_data_type(keyed.value, ctx),
            })
        })
        .collect();
    let removed = found
        .unset
        .iter()
        .filter(|access| is_returned(access.array))
        .filter_map(|access| literal_key(access.index))
        .collect();
    let takes_parent = found.calls.iter().any(|call| {
        matches!(call.class, Expression::Parent(_))
            && matches!(&call.method, ClassLikeMemberSelector::Identifier(name)
                if name.value.eq_ignore_ascii_case(b"propertyDefinitions"))
    });
    PropertyDefinitionsSite {
        properties,
        removed,
        takes_parent,
    }
}

/// What a `defaultStorageSettings()` that returns an array literal, or
/// literals joined to `parent::defaultStorageSettings()` with `+`, says the
/// `target_type` setting is.  `None` when it says nothing.
fn default_target(method: &Method<'_>, ctx: &ExtractionCtx<'_>) -> Option<DefaultTarget> {
    let MethodBody::Concrete(body) = &method.body else {
        return None;
    };
    let returned = body
        .statements
        .iter()
        .find_map(|statement| match statement {
            Statement::Return(r#return) => r#return.value,
            _ => None,
        })?;
    // `+` keeps the keys of its left operand, so the first one that writes
    // the setting wins, the parent's included.
    let mut operands = vec![returned];
    let mut from_parent = false;
    while let Some(operand) = operands.pop() {
        match operand {
            Expression::Parenthesized(inner) => operands.push(inner.expression),
            Expression::Binary(binary)
                if matches!(binary.operator, BinaryOperator::Addition(_)) =>
            {
                operands.push(binary.rhs);
                operands.push(binary.lhs);
            }
            Expression::Call(Call::StaticMethod(call))
                if matches!(call.class, Expression::Parent(_))
                    && matches!(&call.method, ClassLikeMemberSelector::Identifier(name)
                        if name.value.eq_ignore_ascii_case(b"defaultStorageSettings")) =>
            {
                from_parent = true;
            }
            _ => {
                // An operand that is no array literal, such as a constant,
                // says nothing that can be read.
                let Some(entries) = crate::parser::array_literal_elements(operand) else {
                    continue;
                };
                for entry in entries.iter() {
                    if let ArrayElement::KeyValue(entry) = entry
                        && resolved_string_literal(entry.key, ctx.content)
                            .is_some_and(|(key, _, _)| key == "target_type")
                    {
                        let target = resolved_string_literal(entry.value, ctx.content)
                            .map(|(target, _, _)| target.to_string());
                        return Some(if from_parent {
                            DefaultTarget::FromParent {
                                otherwise: Some(target),
                            }
                        } else {
                            DefaultTarget::Declared(target)
                        });
                    }
                }
            }
        }
    }
    from_parent.then_some(DefaultTarget::FromParent { otherwise: None })
}

/// The data type a data definition chain such as
/// `DataReferenceDefinition::create('entity')->setLabel(…)` creates.
fn created_data_type(value: &Expression<'_>, ctx: &ExtractionCtx<'_>) -> Option<String> {
    let mut current = value;
    loop {
        match current {
            Expression::Parenthesized(inner) => current = inner.expression,
            Expression::Call(Call::Method(call)) => current = call.object,
            Expression::Call(Call::StaticMethod(call)) => {
                let ClassLikeMemberSelector::Identifier(method) = &call.method else {
                    return None;
                };
                if !method.value.eq_ignore_ascii_case(b"create") {
                    return None;
                }
                let argument = call.argument_list.arguments.first()?;
                return resolved_string_literal(argument.value(), ctx.content)
                    .map(|(data_type, _, _)| data_type.to_string());
            }
            _ => return None,
        }
    }
}

/// The entity type the value of a `target_type` setting names: a string, or
/// the entity type's bundle entity type.
fn field_target(
    value: &Expression<'_>,
    found: &BaseFieldSites<'_, '_>,
    ctx: &ExtractionCtx<'_>,
) -> Option<FieldTarget> {
    let bundle_variable = matches!(value, Expression::Variable(Variable::Direct(variable))
        if found.bundle_variables.contains(&variable.name));
    if bundle_variable || reads_bundle_entity_type(value) {
        return Some(FieldTarget::BundleEntityType);
    }
    resolved_string_literal(value, ctx.content)
        .map(|(target, _, _)| FieldTarget::EntityType(target.to_string()))
}

/// Whether `value` is a `->getBundleEntityType()` call.
fn reads_bundle_entity_type(value: &Expression<'_>) -> bool {
    matches!(value, Expression::Call(Call::Method(call))
        if matches!(&call.method, ClassLikeMemberSelector::Identifier(method)
            if method.value.eq_ignore_ascii_case(b"getBundleEntityType")))
}

/// The keyed values, the static calls, and the unset keys of a base field
/// or property definition method.
#[derive(Default)]
struct BaseFieldSites<'ast, 'arena> {
    /// Each `$fields[KEY] = VALUE` and each `KEY => VALUE` array entry.
    keyed: Vec<Keyed<'ast, 'arena>>,
    calls: Vec<&'ast StaticMethodCall<'arena>>,
    /// The array access of each `unset($fields[KEY])`.
    unset: Vec<&'ast ArrayAccess<'arena>>,
    /// The value of each `return`.
    returned: Vec<&'ast Expression<'arena>>,
    /// The variables assigned `$entity_type->getBundleEntityType()`.
    bundle_variables: Vec<&'arena [u8]>,
    /// The branches of each `if` that tests the entity type's bundle entity
    /// type: the one taken when it has one, and the `else` taken when not.
    bundle_branches: Vec<(mago_span::Span, Option<mago_span::Span>)>,
}

struct Keyed<'ast, 'arena> {
    key: &'ast Expression<'arena>,
    value: &'ast Expression<'arena>,
    /// The variable a `$fields[KEY] = VALUE` assigns to; `None` for an
    /// array entry.
    assigned: Option<&'ast Expression<'arena>>,
}

struct BaseFieldWalker;

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, BaseFieldSites<'ast, 'arena>>
    for BaseFieldWalker
{
    crate::ast_walk::iterative_binary_walk!(BaseFieldSites<'ast, 'arena>);

    fn walk_in_assignment(
        &self,
        assignment: &'ast Assignment<'arena>,
        found: &mut BaseFieldSites<'ast, 'arena>,
    ) {
        if let (AssignmentOperator::Assign(_), Expression::Variable(Variable::Direct(variable))) =
            (&assignment.operator, assignment.lhs)
            && reads_bundle_entity_type(assignment.rhs)
        {
            found.bundle_variables.push(variable.name);
        }
        if let (AssignmentOperator::Assign(_), Expression::ArrayAccess(access)) =
            (&assignment.operator, assignment.lhs)
        {
            found.keyed.push(Keyed {
                key: access.index,
                value: assignment.rhs,
                assigned: Some(access.array),
            });
        }
    }

    fn walk_in_if(&self, r#if: &'ast If<'arena>, found: &mut BaseFieldSites<'ast, 'arena>) {
        let mut condition = r#if.condition;
        while let Expression::Parenthesized(inner) = condition {
            condition = inner.expression;
        }
        let tests_bundle = match condition {
            Expression::Assignment(assignment) => reads_bundle_entity_type(assignment.rhs),
            other => reads_bundle_entity_type(other),
        };
        if tests_bundle
            && let IfBody::Statement(body) = &r#if.body
            && body.else_if_clauses.is_empty()
        {
            found.bundle_branches.push((
                body.statement.span(),
                body.else_clause
                    .as_ref()
                    .map(|clause| clause.statement.span()),
            ));
        }
    }

    fn walk_in_return(
        &self,
        r#return: &'ast Return<'arena>,
        found: &mut BaseFieldSites<'ast, 'arena>,
    ) {
        found.returned.extend(r#return.value);
    }

    fn walk_in_unset(&self, unset: &'ast Unset<'arena>, found: &mut BaseFieldSites<'ast, 'arena>) {
        for value in unset.values.iter() {
            if let Expression::ArrayAccess(access) = value {
                found.unset.push(access);
            }
        }
    }

    fn walk_in_array(&self, array: &'ast Array<'arena>, found: &mut BaseFieldSites<'ast, 'arena>) {
        push_base_field_entries(array.elements.iter(), found);
    }

    fn walk_in_legacy_array(
        &self,
        array: &'ast LegacyArray<'arena>,
        found: &mut BaseFieldSites<'ast, 'arena>,
    ) {
        push_base_field_entries(array.elements.iter(), found);
    }

    fn walk_in_static_method_call(
        &self,
        call: &'ast StaticMethodCall<'arena>,
        found: &mut BaseFieldSites<'ast, 'arena>,
    ) {
        found.calls.push(call);
    }
}

fn push_base_field_entries<'ast, 'arena>(
    elements: impl Iterator<Item = &'ast ArrayElement<'arena>>,
    found: &mut BaseFieldSites<'ast, 'arena>,
) where
    'arena: 'ast,
{
    for element in elements {
        if let ArrayElement::KeyValue(entry) = element {
            found.keyed.push(Keyed {
                key: entry.key,
                value: entry.value,
                assigned: None,
            });
        }
    }
}

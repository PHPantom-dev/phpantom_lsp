//! Quick-fix for an attribute a component tag passes that the component
//! does not declare: add it to the anonymous component's `@props`, or a
//! promoted constructor parameter for it to the component class.
//!
//! Laravel puts an undeclared attribute in the component's attribute bag,
//! so the tag is not wrong; the fix is for an author who meant the
//! component to read it as data.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::blade::component_members::ComponentTarget;
use crate::blade::component_tags::{
    DYNAMIC_COMPONENT, TagKind, TagPart, is_slot_tag_name, tag_token_at,
};
use crate::template::attribute_names::camel_case_attr_name;
use crate::text_position::{byte_range_to_lsp_range, position_to_byte_offset};

impl Backend {
    /// Offer to declare the attribute under the cursor in the component
    /// its tag renders, when the component does not declare it yet.
    pub(crate) fn collect_add_component_prop_actions(
        &self,
        uri: &str,
        _content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_blade_file(uri) {
            return;
        }
        let Some(source) = self.get_file_content_arc(uri) else {
            return;
        };
        let offset = position_to_byte_offset(&source, params.range.start);
        let Some(token) = tag_token_at(&source, offset) else {
            return;
        };
        let TagPart::Attribute { bound } = token.part else {
            return;
        };
        if token.kind != TagKind::Blade
            || is_slot_tag_name(&token.name)
            || token.name == DYNAMIC_COMPONENT
        {
            return;
        }
        let written = &source[token.range.clone()];
        if !names_component_data(written) {
            return;
        }
        let Some(target) = self.component_target(token.kind, &token.name) else {
            return;
        };
        if self.component_attribute(&target, written).is_some() {
            return;
        }
        let variable = camel_case_attr_name(written);
        let tag = format!("<x-{}>", token.name);
        let action = match &target {
            ComponentTarget::Anonymous { view } => self.add_prop_action(view, &variable, &tag),
            ComponentTarget::Class { fqn, .. } => {
                self.add_constructor_parameter_action(fqn, &variable, bound, &tag)
            }
            ComponentTarget::Livewire { .. } => None,
        };
        if let Some(action) = action {
            out.push(CodeActionResponse::CodeAction(action));
        }
    }

    /// Add `variable` to the `@props` of the anonymous component `view`,
    /// writing a `@props` line when the template has none.
    fn add_prop_action(&self, view: &str, variable: &str, tag: &str) -> Option<CodeAction> {
        let path = self.blade_view_path(view)?;
        let target_uri = crate::util::path_to_url(&path)?;
        if self.is_vendor_uri(target_uri.as_str()) {
            return None;
        }
        let source = self.blade_view_source(view)?;
        let edit = match crate::blade::signature::props_entry_insertion(&source) {
            Some((at, joint)) => TextEdit {
                range: byte_range_to_lsp_range(&source, at, at),
                new_text: format!("{joint}'{variable}'"),
            },
            // A `@props` whose argument is not an array literal cannot take
            // an entry.
            None if crate::blade::signature::has_props_directive(&source) => return None,
            None => TextEdit {
                range: Range::default(),
                new_text: format!("@props(['{variable}'])\n\n"),
            },
        };
        Some(quick_fix(
            format!("Add '{variable}' to the @props of {tag}"),
            target_uri,
            vec![edit],
        ))
    }

    /// Add a promoted constructor parameter `$variable` to the component
    /// class `fqn`, writing a constructor when the class has none of its
    /// own.
    fn add_constructor_parameter_action(
        &self,
        fqn: &str,
        variable: &str,
        bound: bool,
        tag: &str,
    ) -> Option<CodeAction> {
        let fqn = fqn.trim_start_matches('\\');
        let class = self.find_or_load_class(fqn)?;
        let class_uri = self.class_declaration_uri(fqn)?;
        if self.is_vendor_uri(&class_uri) {
            return None;
        }
        let source = self.get_file_content(&class_uri)?;
        // A plain attribute's value is always text; a bound one is
        // whatever its expression is.
        let ty = if bound { "mixed" } else { "string" };
        let constructor = class
            .methods
            .iter()
            .find(|method| method.name.eq_ignore_ascii_case("__construct"));
        let edit = match constructor {
            Some(constructor) => {
                // After an optional parameter, PHP deprecates a required one.
                let optional = constructor
                    .parameters
                    .iter()
                    .any(|param| !param.is_required && !param.is_variadic);
                if constructor.parameters.iter().any(|param| param.is_variadic) {
                    return None;
                }
                let parameter = match (optional, bound) {
                    (true, true) => format!("public mixed ${variable} = null"),
                    (true, false) => format!("public ?{ty} ${variable} = null"),
                    (false, _) => format!("public {ty} ${variable}"),
                };
                parameter_insertion(&source, constructor.name_offset as usize, &parameter)?
            }
            None => {
                let at = constructor_insertion_offset(&source, &class)?;
                let indent: String = source[at..]
                    .chars()
                    .take_while(|ch| *ch == ' ' || *ch == '\t')
                    .collect();
                let indent = if indent.is_empty() {
                    "    ".to_string()
                } else {
                    indent
                };
                TextEdit {
                    range: byte_range_to_lsp_range(&source, at, at),
                    new_text: format!(
                        "{indent}public function __construct(public {ty} ${variable})\n{indent}{{\n{indent}}}\n\n"
                    ),
                }
            }
        };
        Some(quick_fix(
            format!("Add constructor parameter '${variable}' to {tag}"),
            crate::util::parse_url(&class_uri)?,
            vec![edit],
        ))
    }
}

/// Whether an attribute written as `name` can be component data: one Blade
/// leaves in the attribute bag by its nature (`class`, a `data-` or `aria-`
/// attribute, an Alpine or Livewire binding, an escaped `::` attribute) is
/// meant for the HTML the component renders.
fn names_component_data(name: &str) -> bool {
    !(matches!(name, "class" | "style" | "id")
        || name.starts_with(':')
        || name.starts_with('@')
        || name.starts_with("x-")
        || name.starts_with("data-")
        || name.starts_with("aria-")
        || name.contains(':')
        || name.contains('.'))
}

/// The edit adding `parameter` as the last parameter of the function whose
/// name starts at `name_offset` in `source`.
fn parameter_insertion(source: &str, name_offset: usize, parameter: &str) -> Option<TextEdit> {
    let open = name_offset + source.get(name_offset..)?.find('(')?;
    let close = crate::text_scan::find_matching_forward_bytes(source.as_bytes(), open, b'(', b')')?;
    let inner = &source[open + 1..close];
    let last = inner.trim_end();
    let at = open + 1 + last.len();
    let new_text = if last.trim().is_empty() {
        parameter.to_string()
    } else if inner.contains('\n') {
        // One parameter per line: the new one gets a line of its own,
        // indented like the one before it, and keeps a trailing comma if
        // the list has one.
        let previous_line = last.rsplit('\n').next().unwrap_or_default();
        let indent: String = previous_line
            .chars()
            .take_while(|ch| *ch == ' ' || *ch == '\t')
            .collect();
        match last.strip_suffix(',') {
            Some(_) => format!("\n{indent}{parameter},"),
            None => format!(",\n{indent}{parameter}"),
        }
    } else if last.ends_with(',') {
        format!(" {parameter}")
    } else {
        format!(", {parameter}")
    };
    Some(TextEdit {
        range: byte_range_to_lsp_range(source, at, at),
        new_text,
    })
}

/// Where a new constructor goes in `class`: at the start of the line its
/// first method (with that method's docblock and attributes) is written
/// on, or before the class's closing brace when it has no method.
fn constructor_insertion_offset(source: &str, class: &crate::types::ClassInfo) -> Option<usize> {
    let line_start = |at: usize| source[..at].rfind('\n').map_or(0, |nl| nl + 1);
    let first_method = class
        .methods
        .iter()
        .filter(|method| method.name_offset > class.start_offset)
        .map(|method| method.name_offset as usize)
        .min();
    let Some(name_at) = first_method else {
        return Some(line_start((class.end_offset as usize).min(source.len())));
    };
    let mut at = line_start(name_at);
    // Step up over the docblock and attributes the method carries.
    while at > 0 {
        let previous = line_start(at - 1);
        let text = source[previous..at].trim();
        if text.starts_with("/**") || text.starts_with('*') || text.starts_with("#[") {
            at = previous;
        } else {
            break;
        }
    }
    Some(at)
}

/// A quick fix whose edit lands in `uri`.
fn quick_fix(title: String, uri: Uri, edits: Vec<TextEdit>) -> CodeAction {
    CodeAction {
        title,
        kind: Some(CodeActionKind::QuickFix),
        diagnostics: None,
        edit: Some(crate::code_actions::single_file_edit(uri, edits)),
        command: None,
        is_preferred: None,
        disabled: None,
        data: None,
        tags: None,
    }
}

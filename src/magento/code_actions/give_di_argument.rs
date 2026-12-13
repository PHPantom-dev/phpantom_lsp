//! "Give $name through di.xml" for Magento: on a constructor parameter of
//! a class in one of the project's own modules, write the `<argument>`
//! that gives it a value in the module's `etc/di.xml`.
//!
//! ```xml
//! <type name="Acme\Shop\Model\Cart">
//!     <arguments>
//!         <argument name="logger" xsi:type="object">Psr\Log\LoggerInterface</argument>
//!     </arguments>
//! </type>
//! ```
//!
//! The argument's `xsi:type` follows the parameter: `object` for a class,
//! `const` for a default naming a class constant, and `string`, `number`,
//! `boolean`, or `array` by the parameter's type or else its default.  Its
//! value is the class or the default, for the user to edit, and the
//! `di.xml` opens on it.  The file, the `<type>`, or its `<arguments>` is
//! created when the module has none.

use mago_span::HasSpan;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::code_actions::cursor_context::{CursorContext, MemberContext, find_cursor_context};
use crate::magento::code_actions::add_view_model::close_empty;
use crate::magento::code_actions::create_hook::{
    DI_SCHEMA, indent_unit, insert_at, root_insertion, xml_escape,
};
use crate::magento::di::di_name;
use crate::magento::di_document::read_di_document;
use crate::php_type::PhpType;
use crate::types::{ClassLikeKind, ParameterInfo};
use crate::xml::{XmlEvent, read};

/// The constructor parameter at the cursor, as the AST has it.
struct ParameterAt {
    /// Its name, without the `$`.
    name: String,
    /// Where its default value starts, when it has one.
    default_start: Option<u32>,
}

impl Backend {
    /// Offer to give the constructor parameter at the cursor a value in
    /// its module's `di.xml`.
    pub(crate) fn collect_give_magento_di_argument_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() || !uri.ends_with(".php") {
            return;
        }
        let Some(module) = self.project_module_at(uri) else {
            return;
        };
        let cursor = crate::text_position::position_to_offset(content, params.range.start);
        let Some(at) = crate::parser::with_parsed_program(
            content,
            "give_magento_di_argument",
            |program, _| constructor_parameter_at(&program.statements, cursor),
        ) else {
            return;
        };

        let ctx = self.file_context(uri);
        let Some(class) = crate::class_lookup::find_class_at_offset(&ctx.classes, cursor) else {
            return;
        };
        if class.kind != ClassLikeKind::Class {
            return;
        }
        let Some(parameter) = class
            .methods
            .iter()
            .find(|method| method.name.eq_ignore_ascii_case("__construct"))
            .and_then(|constructor| {
                constructor
                    .parameters
                    .iter()
                    .find(|parameter| parameter.name.trim_start_matches('$') == at.name)
            })
        else {
            return;
        };
        if parameter.is_variadic {
            return;
        }
        let class_fqn = class.fqn().to_string();

        let xml_path = module.dir.join("etc").join(crate::magento::di::DI_FILE);
        let existing = self.xml_at_path(&xml_path);
        if existing.as_deref().is_some_and(|content| {
            read_di_document(content)
                .arguments
                .iter()
                .any(|argument| argument.owner == class_fqn && argument.name.name == at.name)
        }) {
            return;
        }
        if existing.is_none() && !self.caps().file_create {
            return;
        }

        let resolve_class = |written: &str, offset: u32| -> String {
            if written.eq_ignore_ascii_case("self") || written.eq_ignore_ascii_case("static") {
                class_fqn.clone()
            } else if written.eq_ignore_ascii_case("parent") {
                class
                    .parent_class
                    .map(|parent| parent.to_string())
                    .unwrap_or_else(|| written.to_string())
            } else {
                ctx.resolve_name_at(written, offset)
            }
        };
        let (xsi_type, value) =
            argument_value(parameter, &class_fqn, at.default_start, &resolve_class);
        let child = format!(
            "<argument name=\"{}\" xsi:type=\"{xsi_type}\">{}</argument>",
            xml_escape(&at.name),
            xml_escape(&value)
        );
        let value_at = child.find('>').map_or(0, |at| at + 1);

        let Some(xml_uri) = crate::util::path_to_url(&xml_path) else {
            return;
        };
        let (ops, edit, open_at) = match existing {
            Some(xml) => {
                let Some(edit) = argument_edit(&xml, &class_fqn, &child) else {
                    return;
                };
                let open_at = edit
                    .new_text
                    .find(&child)
                    .map(|at| position_after(edit.range.start, &edit.new_text[..at + value_at]))
                    .unwrap_or(edit.range.start);
                (Vec::new(), edit, open_at)
            }
            None => {
                let unit = "    ";
                let text = format!(
                    "<?xml version=\"1.0\"?>\n<config xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"{DI_SCHEMA}\">\n{}</config>\n",
                    type_block(&class_fqn, &child, "", unit)
                );
                let open_at = text
                    .find(&child)
                    .map(|at| position_after(Position::default(), &text[..at + value_at]))
                    .unwrap_or_default();
                let create = DocumentChange::CreateFile(CreateFile {
                    uri: xml_uri.clone(),
                    options: Some(CreateFileOptions {
                        overwrite: Some(false),
                        ignore_if_exists: Some(true),
                    }),
                    annotation_id: None,
                });
                let edit = TextEdit {
                    range: Range::default(),
                    new_text: text,
                };
                (vec![create], edit, open_at)
            }
        };

        out.push(CodeActionResponse::CodeAction(CodeAction {
            title: format!("Give ${} through di.xml", at.name),
            kind: Some(CodeActionKind::Refactor),
            diagnostics: None,
            edit: Some(crate::code_actions::document_changes_edit(
                ops,
                [(xml_uri.clone(), vec![edit])],
            )),
            command: Some(self.build_code_lens_command(
                "Open di.xml".to_string(),
                xml_uri,
                open_at,
            )),
            is_preferred: None,
            disabled: None,
            data: None,
            tags: None,
        }));
    }
}

/// The parameter of a constructor's signature the cursor is on.
fn constructor_parameter_at(
    statements: &mago_syntax::cst::Sequence<'_, mago_syntax::cst::Statement<'_>>,
    cursor: u32,
) -> Option<ParameterAt> {
    let CursorContext::InClassLike {
        member: MemberContext::Method(method, false),
        ..
    } = find_cursor_context(statements, cursor)
    else {
        return None;
    };
    if !method.name.value.eq_ignore_ascii_case(b"__construct") {
        return None;
    }
    let parameter = method.parameter_list.parameters.iter().find(|parameter| {
        let span = parameter.span();
        span.start.offset <= cursor && cursor <= span.end.offset
    })?;
    let name = crate::atom::bytes_to_str(parameter.variable.name);
    Some(ParameterAt {
        name: name.trim_start_matches('$').to_string(),
        default_start: parameter
            .default_value
            .as_ref()
            .map(|default| default.value.span().start.offset),
    })
}

/// The `xsi:type` of the argument giving `parameter` its value, and the
/// value to start from.  `resolve_class` resolves a class name written in
/// the default at an offset.
fn argument_value(
    parameter: &ParameterInfo,
    class_fqn: &str,
    default_start: Option<u32>,
    resolve_class: &dyn Fn(&str, u32) -> String,
) -> (&'static str, String) {
    let default = parameter
        .default_value
        .as_deref()
        .map(str::trim)
        .filter(|default| !default.eq_ignore_ascii_case("null"));

    // A class constant: `Foo::BAR` gives its value, `Foo::class` its name.
    if let Some(default) = default
        && let Some((written, constant)) = default.split_once("::")
    {
        let written = written.trim();
        let constant = constant.trim();
        if is_name(written.trim_start_matches('\\')) && is_name(constant) {
            let class = resolve_class(written, default_start.unwrap_or(0));
            let class = class.trim_start_matches('\\');
            return if constant.eq_ignore_ascii_case("class") {
                ("string", class.to_string())
            } else {
                ("const", format!("{class}::{constant}"))
            };
        }
    }

    let native = parameter.native_type_hint.as_ref();
    let hint = native.map(|ty| ty.non_null_type().unwrap_or_else(|| ty.clone()));
    if let Some(hint) = &hint {
        if let Some(name) = hint.base_name() {
            let class = if name.eq_ignore_ascii_case("self") || name.eq_ignore_ascii_case("static")
            {
                class_fqn.to_string()
            } else {
                name.to_string()
            };
            return ("object", class);
        }
        if let Some(kind) = scalar_kind(hint) {
            let value = default
                .filter(|default| literal_kind(default) == Some(kind))
                .map(literal_value)
                .unwrap_or_default();
            return (kind, value);
        }
    }

    match default.and_then(|default| literal_kind(default).map(|kind| (kind, default))) {
        Some((kind, default)) => (kind, literal_value(default)),
        None => ("string", String::new()),
    }
}

/// The `xsi:type` a value of the scalar or array type `ty` is written as.
fn scalar_kind(ty: &PhpType) -> Option<&'static str> {
    if ty.is_int() || ty.is_float() {
        Some("number")
    } else if ty.is_bool() || ty.is_true() || ty.is_false() {
        Some("boolean")
    } else if ty.is_string_type() {
        Some("string")
    } else if ty.is_array_like() || ty.to_string().eq_ignore_ascii_case("iterable") {
        Some("array")
    } else {
        None
    }
}

/// The `xsi:type` a literal default is written as.
fn literal_kind(default: &str) -> Option<&'static str> {
    let lower = default.to_ascii_lowercase();
    if default.starts_with(['\'', '"']) {
        Some("string")
    } else if lower == "true" || lower == "false" {
        Some("boolean")
    } else if default.starts_with('[') || lower.starts_with("array(") {
        Some("array")
    } else if default
        .trim_start_matches(['-', '+'])
        .starts_with(|c: char| c.is_ascii_digit() || c == '.')
    {
        Some("number")
    } else {
        None
    }
}

/// The text of the argument for a literal default.  An array's items are
/// left for the user to write.
fn literal_value(default: &str) -> String {
    match literal_kind(default) {
        Some("string") => unquote(default),
        Some("boolean") => default.to_ascii_lowercase(),
        Some("number") => default.replace('_', ""),
        _ => String::new(),
    }
}

/// The value of a PHP string literal.  A double-quoted one with
/// interpolation is taken as written.
fn unquote(literal: &str) -> String {
    let quote = literal.chars().next().unwrap_or('\'');
    let inner = literal
        .strip_prefix(quote)
        .and_then(|rest| rest.strip_suffix(quote))
        .unwrap_or(literal);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(next) if next == quote || next == '\\' => out.push(next),
            Some('n') if quote == '"' => out.push('\n'),
            Some('t') if quote == '"' => out.push('\t'),
            Some('$') if quote == '"' => out.push('$'),
            Some(next) => {
                out.push('\\');
                out.push(next);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.split('\\').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// A `<type>` of `owner` whose `<arguments>` hold `child`, each line
/// starting with `indent`.
fn type_block(owner: &str, child: &str, indent: &str, unit: &str) -> String {
    format!(
        "{indent}{unit}<type name=\"{}\">\n{indent}{unit}{unit}<arguments>\n{indent}{unit}{unit}{unit}{child}\n{indent}{unit}{unit}</arguments>\n{indent}{unit}</type>\n",
        xml_escape(owner)
    )
}

/// The edit to `content`, a `di.xml`, that adds `child` to the
/// `<arguments>` of its first `<type>` of `owner`, adding the arguments or
/// the type when it has none.
fn argument_edit(content: &str, owner: &str, child: &str) -> Option<TextEdit> {
    let unit = indent_unit(content);
    // The `<type>`'s start tag, once found: where it starts and ends.
    let mut found: Option<(usize, usize)> = None;
    let mut depth = 0usize;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                match found {
                    None if depth == 1
                        && name == "type"
                        && element
                            .attribute(&["name"])
                            .is_some_and(|value| di_name(&value.value) == owner) =>
                    {
                        if element.is_empty {
                            let indent =
                                crate::code_actions::indent_of_line_at(content, element.start());
                            return Some(close_empty(
                                content,
                                element.end(),
                                format!(
                                    ">\n{indent}{unit}<arguments>\n{indent}{unit}{unit}{child}\n{indent}{unit}</arguments>\n{indent}</type>"
                                ),
                            ));
                        }
                        found = Some((element.start(), element.end()));
                    }
                    Some(_) if depth == 2 && name == "arguments" => {
                        let indent =
                            crate::code_actions::indent_of_line_at(content, element.start());
                        if element.is_empty {
                            return Some(close_empty(
                                content,
                                element.end(),
                                format!(">\n{indent}{unit}{child}\n{indent}</arguments>"),
                            ));
                        }
                        return Some(insert_at(
                            content,
                            element.end(),
                            format!("\n{indent}{unit}{child}"),
                        ));
                    }
                    _ => {}
                }
                if !element.is_empty {
                    depth += 1;
                }
            }
            XmlEvent::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 1 && found.is_some() {
                    break;
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    match found {
        Some((start, end)) => {
            let indent = crate::code_actions::indent_of_line_at(content, start);
            Some(insert_at(
                content,
                end,
                format!(
                    "\n{indent}{unit}<arguments>\n{indent}{unit}{unit}{child}\n{indent}{unit}</arguments>"
                ),
            ))
        }
        None => root_insertion(content, type_block(owner, child, "", unit)),
    }
}

/// Where the end of `text`, inserted at `start`, is.
pub(super) fn position_after(start: Position, text: &str) -> Position {
    let utf16 = |text: &str| text.encode_utf16().count() as u32;
    match text.rfind('\n') {
        Some(at) => Position::new(
            start.line + text.matches('\n').count() as u32,
            utf16(&text[at + 1..]),
        ),
        None => Position::new(start.line, start.character + utf16(text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameter(native: Option<&str>, default: Option<&str>) -> ParameterInfo {
        ParameterInfo {
            default_value: default.map(str::to_string),
            ..crate::test_fixtures::make_param("$value", native, default.is_none())
        }
    }

    fn value(native: Option<&str>, default: Option<&str>) -> (&'static str, String) {
        let resolve = |written: &str, _: u32| match written {
            "self" => "Acme\\Shop\\Model\\Cart".to_string(),
            "State" => "Magento\\Framework\\App\\State".to_string(),
            other => other.trim_start_matches('\\').to_string(),
        };
        argument_value(
            &parameter(native, default),
            "Acme\\Shop\\Model\\Cart",
            Some(0),
            &resolve,
        )
    }

    #[test]
    fn a_class_is_an_object() {
        assert_eq!(
            value(Some("?Psr\\Log\\LoggerInterface"), Some("null")),
            ("object", "Psr\\Log\\LoggerInterface".to_string())
        );
    }

    #[test]
    fn a_scalar_takes_its_default() {
        assert_eq!(value(Some("int"), Some("10")), ("number", "10".to_string()));
        assert_eq!(
            value(Some("bool"), Some("FALSE")),
            ("boolean", "false".to_string())
        );
        assert_eq!(
            value(Some("string"), Some("'it\\'s'")),
            ("string", "it's".to_string())
        );
        assert_eq!(
            value(Some("array"), Some("[1, 2]")),
            ("array", String::new())
        );
        assert_eq!(value(Some("?string"), None), ("string", String::new()));
    }

    #[test]
    fn an_untyped_parameter_follows_its_default() {
        assert_eq!(value(None, Some("1.5")), ("number", "1.5".to_string()));
        assert_eq!(value(None, Some("array()")), ("array", String::new()));
        assert_eq!(value(None, None), ("string", String::new()));
    }

    #[test]
    fn a_class_constant_is_a_const() {
        assert_eq!(
            value(Some("string"), Some("State::MODE_DEFAULT")),
            (
                "const",
                "Magento\\Framework\\App\\State::MODE_DEFAULT".to_string()
            )
        );
        assert_eq!(
            value(None, Some("self::LIMIT")),
            ("const", "Acme\\Shop\\Model\\Cart::LIMIT".to_string())
        );
        assert_eq!(
            value(Some("string"), Some("\\Acme\\Shop\\Model\\Item::class")),
            ("string", "Acme\\Shop\\Model\\Item".to_string())
        );
    }

    #[test]
    fn arguments_go_in_the_types_arguments() {
        let child = "<argument name=\"limit\" xsi:type=\"number\">10</argument>";
        let content = "<config>\n    <type name=\"Acme\\Shop\\Model\\Cart\">\n        <arguments>\n            <argument name=\"a\" xsi:type=\"string\">x</argument>\n        </arguments>\n    </type>\n</config>\n";
        let edit = argument_edit(content, "Acme\\Shop\\Model\\Cart", child).unwrap();
        assert_eq!(edit.range.start, Position::new(2, 19));
        assert_eq!(edit.new_text, format!("\n            {child}"));
    }

    #[test]
    fn a_type_without_arguments_gets_them() {
        let child = "<argument name=\"limit\" xsi:type=\"number\">10</argument>";
        let content = "<config>\n    <type name=\"\\Acme\\Shop\\Model\\Cart\">\n        <plugin name=\"p\" type=\"P\"/>\n    </type>\n</config>\n";
        let edit = argument_edit(content, "Acme\\Shop\\Model\\Cart", child).unwrap();
        assert_eq!(edit.range.start, Position::new(1, 39));
        assert_eq!(
            edit.new_text,
            format!("\n        <arguments>\n            {child}\n        </arguments>")
        );

        let content = "<config>\n    <type name=\"Acme\\Shop\\Model\\Cart\"/>\n</config>\n";
        let edit = argument_edit(content, "Acme\\Shop\\Model\\Cart", child).unwrap();
        assert_eq!(
            edit.new_text,
            format!(
                ">\n        <arguments>\n            {child}\n        </arguments>\n    </type>"
            )
        );
    }

    #[test]
    fn a_missing_type_is_added_to_the_root() {
        let child = "<argument name=\"limit\" xsi:type=\"number\">10</argument>";
        let content = "<config>\n    <preference for=\"A\" type=\"B\"/>\n</config>\n";
        let edit = argument_edit(content, "Acme\\Shop\\Model\\Cart", child).unwrap();
        assert_eq!(edit.range.start, Position::new(2, 0));
        assert_eq!(
            edit.new_text,
            format!(
                "    <type name=\"Acme\\Shop\\Model\\Cart\">\n        <arguments>\n            {child}\n        </arguments>\n    </type>\n"
            )
        );
    }

    #[test]
    fn the_position_after_inserted_text() {
        assert_eq!(
            position_after(Position::new(3, 4), "ab"),
            Position::new(3, 6)
        );
        assert_eq!(
            position_after(Position::new(3, 4), "ab\n  c"),
            Position::new(4, 3)
        );
    }
}

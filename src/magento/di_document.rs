//! A `di.xml` as a document: the constructor parameters its arguments name
//! and the classes and virtual types its object values name, for
//! navigation, completion, and diagnostics.
//!
//! ```xml
//! <type name="Acme\Shop\Model\Cart">
//!     <arguments>
//!         <argument name="logger" xsi:type="object">Acme\Shop\Model\Logger</argument>
//!     </arguments>
//! </type>
//! ```
//!
//! An `<argument>` of a type's or virtual type's `<arguments>` names a
//! parameter of the constructor of the class it is (a virtual type's being
//! the class at the end of its chain).  A value whose `xsi:type` is
//! `object`, as an argument or an item of an array argument, is a class or
//! a virtual type the object manager builds.
//!
//! ```xml
//! <argument name="indexerId" xsi:type="const">Acme\Shop\Model\Indexer::INDEXER_ID</argument>
//! <argument name="mode" xsi:type="init_parameter">Magento\Framework\App\State::PARAM_MODE</argument>
//! ```
//!
//! A value whose `xsi:type` is `const` is the value of the class constant
//! it names, and one of `init_parameter` the deployment setting whose key
//! that constant holds.  Both are read with PHP's `constant()`, so the
//! class must be there and the constant public on it, or Magento throws as
//! it builds the object.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionResponse, Diagnostic,
    DiagnosticSeverity, Position, Range, TextEdit,
};

use crate::Backend;
use crate::atom::atom;
use crate::class_lookup::Fqn;
use crate::hover::MemberKindForOrigin;
use crate::service_arguments::Target;
use crate::symbol_map::{ClassRefContext, DocblockMemberRef, SubjectText, SymbolKind, SymbolSpan};
use crate::types::{ClassInfo, ClassLikeKind, Visibility};
use crate::xml::{Element, XmlEvent, read};

use super::di::{di_name, is_di_uri};

/// Diagnostic code for an argument the constructor does not take.
pub(crate) const INVALID_MAGENTO_DI_ARGUMENT_CODE: &str = "invalid_magento_di_argument";

/// A name written in a `di.xml`, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NameSite {
    pub(crate) name: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// An `<argument>` of a type's or virtual type's `<arguments>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArgumentSite {
    /// The type or virtual type whose constructor it fills.
    pub(crate) owner: String,
    pub(crate) name: NameSite,
}

/// A `<plugin>` that names its class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginSite {
    /// The type or virtual type it is registered on.
    pub(crate) owner: String,
    /// Whether it is written in a `<virtualType>`.
    pub(crate) in_virtual_type: bool,
    /// Its `type`.
    pub(crate) class: NameSite,
}

/// A class constant a value of `xsi:type` `const` or `init_parameter`
/// names as `Class::NAME`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConstantSite {
    /// The class, without a leading `\`.
    pub(crate) class: NameSite,
    pub(crate) constant: NameSite,
}

/// What a `di.xml` names.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct DiDocument {
    pub(crate) arguments: Vec<ArgumentSite>,
    pub(crate) plugins: Vec<PluginSite>,
    /// The values whose `xsi:type` is `object`.
    pub(crate) objects: Vec<NameSite>,
    /// The values whose `xsi:type` is `const` or `init_parameter`.
    pub(crate) constants: Vec<ConstantSite>,
    /// The other names of a class or virtual type: a type's or virtual
    /// type's `name`, a virtual type's `type`, a preference's `for` and
    /// `type`, and a plugin's `type`.
    pub(crate) types: Vec<NameSite>,
}

/// One open element, and what its children mean.
struct Frame<'a> {
    name: &'a str,
    /// The type or virtual type a `<type>` or `<virtualType>` declares.
    owner: Option<String>,
    /// What its text is.
    value: Value,
}

/// What the text of an element is, by its `xsi:type`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    /// A class or virtual type.
    Object,
    /// A class constant, `Class::NAME`.
    Constant,
    Other,
}

fn value_kind(element: &Element<'_>) -> Value {
    match element.attribute(&["xsi:type"]).map(|ty| ty.value) {
        Some(ty) => match ty.trim() {
            "object" => Value::Object,
            "const" | "init_parameter" => Value::Constant,
            _ => Value::Other,
        },
        None => Value::Other,
    }
}

/// The class constant `value` names as `Class::NAME`.  A class written
/// `self`, `static`, or `parent` has none to read from outside a class.
fn constant_site(value: crate::xml::XmlValue<'_>, content: &str) -> Option<ConstantSite> {
    use super::xml_names::{is_class_name, is_identifier};
    let value = value.trimmed(content)?;
    let raw = &content[value.start..value.end];
    let (written, constant) = raw.split_once("::")?;
    let class = written.trim_start_matches('\\');
    if !is_class_name(class)
        || !is_identifier(constant)
        || ["self", "static", "parent"]
            .iter()
            .any(|word| class.eq_ignore_ascii_case(word))
    {
        return None;
    }
    let class_end = value.start + written.len();
    Some(ConstantSite {
        class: NameSite {
            name: class.to_string(),
            start: class_end - class.len(),
            end: class_end,
        },
        constant: NameSite {
            name: constant.to_string(),
            start: class_end + 2,
            end: value.end,
        },
    })
}

/// The type whose `<arguments>` hold an element opened inside `stack`,
/// when the element is one of those arguments.
fn argument_owner<'s>(stack: &'s [Frame<'_>]) -> Option<&'s str> {
    match stack {
        [.., owner, arguments] if arguments.name == "arguments" => owner.owner.as_deref(),
        _ => None,
    }
}

fn name_site(value: crate::xml::XmlValue<'_>, content: &str) -> Option<NameSite> {
    let value = value.trimmed(content)?;
    let name = di_name(&value.value);
    (!name.is_empty()).then(|| NameSite {
        name: name.to_string(),
        start: value.end - name.len(),
        end: value.end,
    })
}

/// Read what `content`, a `di.xml`, names.
pub(crate) fn read_di_document(content: &str) -> DiDocument {
    let mut document = DiDocument::default();
    let mut stack: Vec<Frame<'_>> = Vec::new();
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                let mut owner = None;
                let type_attributes: &[&str] = match name {
                    "type" | "virtualType" if stack.len() == 1 => {
                        owner = element
                            .attribute(&["name"])
                            .map(|value| di_name(&value.value).to_string())
                            .filter(|owner| !owner.is_empty());
                        if name == "type" {
                            &["name"]
                        } else {
                            &["name", "type"]
                        }
                    }
                    "preference" => &["for", "type"],
                    "plugin" => &["type"],
                    _ => &[],
                };
                for attribute in type_attributes {
                    if let Some(site) = element
                        .attribute(&[attribute])
                        .and_then(|value| name_site(value, content))
                    {
                        document.types.push(site);
                    }
                }
                if name == "plugin"
                    && let [_, owner] = stack.as_slice()
                    && let Some(owner_name) = &owner.owner
                    && let Some(class) = element
                        .attribute(&["type"])
                        .and_then(|value| name_site(value, content))
                {
                    document.plugins.push(PluginSite {
                        owner: owner_name.clone(),
                        in_virtual_type: owner.name == "virtualType",
                        class,
                    });
                }
                if name == "argument"
                    && let Some(owner) = argument_owner(&stack)
                    && let Some(site) = element
                        .attribute(&["name"])
                        .and_then(|value| name_site(value, content))
                {
                    document.arguments.push(ArgumentSite {
                        owner: owner.to_string(),
                        name: site,
                    });
                }
                if !element.is_empty {
                    stack.push(Frame {
                        name,
                        owner,
                        value: value_kind(&element),
                    });
                }
            }
            XmlEvent::Text(text) => match stack.last().map(|frame| frame.value) {
                Some(Value::Object) => document.objects.extend(name_site(text, content)),
                Some(Value::Constant) => document.constants.extend(constant_site(text, content)),
                _ => {}
            },
            XmlEvent::End(_) => {
                stack.pop();
            }
        }
    }
    document
}

/// The spans of a `di.xml`: each argument as a parameter of the constructor
/// it fills, each constant a value names, and each class or virtual type
/// name the generic scan of class names misses, which is one without a
/// namespace.  The generic scan reads a `Class::NAME` as a method, so the
/// constant's span comes first and is the one kept.
pub(crate) fn di_spans(content: &str) -> Vec<SymbolSpan> {
    let document = read_di_document(content);
    let file = super::di::read_di_file(content);
    let mut spans = super::declaration_names::name_spans(
        super::declaration_names::NamedKind::Plugin,
        file.plugins
            .iter()
            .zip(super::di::plugin_declarations("", None, &file))
            .map(|(plugin, declaration)| (declaration, plugin.name_start, plugin.name_end)),
    );
    for site in &document.constants {
        spans.push(SymbolSpan {
            start: site.constant.start as u32,
            end: site.constant.end as u32,
            kind: SymbolKind::MemberAccess {
                subject_text: SubjectText::owned(site.class.name.clone()),
                member_name: atom(&site.constant.name),
                is_static: true,
                is_method_call: false,
                docblock_ref: DocblockMemberRef::No,
                is_array_callable: false,
                is_nullsafe: false,
                usage: crate::symbol_map::PropertyUse::Read,
            },
        });
    }
    let constant_classes = document.constants.into_iter().map(|site| site.class);
    for argument in document.arguments {
        spans.push(SymbolSpan {
            start: argument.name.start as u32,
            end: argument.name.end as u32,
            kind: SymbolKind::ServiceArgument {
                name: atom(&argument.name.name),
                native_type: None,
                targets: Arc::new(vec![Target::MagentoType {
                    name: atom(&argument.owner),
                }]),
            },
        });
    }
    for site in document
        .objects
        .into_iter()
        .chain(document.types)
        .chain(constant_classes)
    {
        if site.name.contains('\\') {
            continue;
        }
        spans.push(SymbolSpan {
            start: site.start as u32,
            end: site.end as u32,
            kind: SymbolKind::ClassReference {
                name: atom(&site.name),
                is_fqn: true,
                context: ClassRefContext::Other,
            },
        });
    }
    spans
}

/// What the cursor in a `di.xml` is typing.
#[derive(Debug, PartialEq, Eq)]
enum CompletionSite {
    /// An argument's name, of the constructor of `owner`.
    Argument { owner: String, start: usize },
    /// A class: an object value, or an attribute naming a class.  Where
    /// `di.xml` takes a virtual type too, `virtual_types` is set.
    Class { start: usize, virtual_types: bool },
    /// A constant of `class`, after the `::` of a `const` or
    /// `init_parameter` value.
    Constant { class: String, start: usize },
}

fn completion_site(content: &str, cursor: usize) -> Option<CompletionSite> {
    let mut stack: Vec<Frame<'_>> = Vec::new();
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                if element.start() > cursor {
                    return None;
                }
                for (attribute, value) in element.attributes() {
                    if !(value.start..=value.end).contains(&cursor) {
                        continue;
                    }
                    let class = |virtual_types| {
                        Some(CompletionSite::Class {
                            start: value.start,
                            virtual_types,
                        })
                    };
                    return match (name, attribute) {
                        ("argument", "name") => Some(CompletionSite::Argument {
                            owner: argument_owner(&stack)?.to_string(),
                            start: value.start,
                        }),
                        ("preference", "for") => class(false),
                        ("preference", "type") | ("virtualType" | "plugin", "type") => class(true),
                        ("type", "name") if stack.len() == 1 => class(true),
                        _ => None,
                    };
                }
                if element.is_empty {
                    continue;
                }
                let end = element.end();
                let value = value_kind(&element);
                if value != Value::Other && cursor >= end {
                    let text_end = content[end..]
                        .find('<')
                        .map_or(content.len(), |at| end + at);
                    if cursor <= text_end {
                        let text = &content[end..text_end];
                        let start = (end + (text.len() - text.trim_start().len())).min(cursor);
                        if value == Value::Object {
                            return Some(CompletionSite::Class {
                                start,
                                virtual_types: true,
                            });
                        }
                        let typed = &content[start..cursor];
                        return Some(match typed.find("::") {
                            Some(at) => CompletionSite::Constant {
                                class: di_name(&typed[..at]).to_string(),
                                start: start + at + 2,
                            },
                            None => CompletionSite::Class {
                                start,
                                virtual_types: false,
                            },
                        });
                    }
                }
                let owner = (matches!(name, "type" | "virtualType") && stack.len() == 1)
                    .then(|| element.attribute(&["name"]))
                    .flatten()
                    .map(|value| di_name(&value.value).to_string());
                stack.push(Frame {
                    name,
                    owner,
                    value: Value::Other,
                });
            }
            XmlEvent::End(_) => {
                stack.pop();
            }
            XmlEvent::Text(_) => {}
        }
    }
    None
}

impl Backend {
    /// The class a type or virtual type named in `di.xml` is: a virtual
    /// type's class, or the class of that name.
    fn magento_di_class(&self, name: &str) -> Option<Arc<ClassInfo>> {
        let class = self.magento_virtual_type_class(name);
        self.find_or_load_class(class.as_deref().unwrap_or(name))
    }

    /// The parameter names of the constructor `class` has, its own or
    /// inherited, without their `$`.  `None` when it has none.
    fn constructor_parameter_names(&self, class: &ClassInfo) -> Option<(Vec<String>, bool)> {
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let declaring = crate::hover::find_declaring_class(
            class,
            "__construct",
            &MemberKindForOrigin::Method,
            &class_loader,
        );
        let constructor = declaring.get_method("__construct")?;
        let is_variadic = constructor.parameters.iter().any(|p| p.is_variadic);
        Some((
            constructor
                .parameters
                .iter()
                .map(|p| p.bare_name().to_string())
                .collect(),
            is_variadic,
        ))
    }

    /// Complete an argument's name, or a class or virtual type, in a
    /// `di.xml`.
    pub(crate) fn magento_di_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() || !is_di_uri(uri) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let (owner, start) = match completion_site(content, cursor)? {
            CompletionSite::Argument { owner, start } => (owner, start),
            CompletionSite::Class {
                start,
                virtual_types,
            } => {
                return self.magento_class_name_completion(
                    uri,
                    content,
                    start,
                    position,
                    virtual_types,
                    false,
                );
            }
            CompletionSite::Constant { class, start } => {
                return self.magento_di_constant_completion(&class, content, start, position);
            }
        };
        let class = self.magento_di_class(&owner)?;
        let (names, _) = self.constructor_parameter_names(&class)?;
        let typed = &content[start..cursor];
        let names: Vec<String> = names
            .into_iter()
            .filter(|name| {
                name.as_bytes()
                    .get(..typed.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(typed.as_bytes()))
            })
            .collect();
        crate::completion::string_keys::string_key_response(
            names,
            CompletionItemKind::Variable,
            content,
            start,
            position,
        )
    }

    /// Complete the public constants of `class`, its inherited ones
    /// included, after the `::` of a `const` or `init_parameter` value.
    fn magento_di_constant_completion(
        &self,
        class: &str,
        content: &str,
        start: usize,
        position: Position,
    ) -> Option<CompletionResponse> {
        let merged = self.magento_di_merged_class(class)?;
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let typed = content.get(start..cursor)?.as_bytes();
        let range = Range {
            start: crate::text_position::offset_to_position(content, start),
            end: position,
        };
        let mut items: Vec<CompletionItem> = merged
            .constants
            .iter()
            .filter(|constant| {
                constant.visibility == Visibility::Public
                    && constant
                        .name
                        .as_bytes()
                        .get(..typed.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(typed))
            })
            .map(|constant| CompletionItem {
                label: constant.name.to_string(),
                kind: Some(if constant.is_enum_case {
                    CompletionItemKind::EnumMember
                } else {
                    CompletionItemKind::Constant
                }),
                detail: constant
                    .value
                    .clone()
                    .or_else(|| constant.enum_value.clone()),
                filter_text: Some(constant.name.to_string()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: constant.name.to_string(),
                })),
                ..CompletionItem::default()
            })
            .collect();
        items.sort_by(|a, b| a.label.cmp(&b.label));
        items.dedup_by(|a, b| a.label == b.label);
        (!items.is_empty()).then_some(CompletionResponse::CompletionItemList(items))
    }

    /// The class `name` with its inherited members, when it loads.
    fn magento_di_merged_class(&self, name: &str) -> Option<Arc<ClassInfo>> {
        let class = self.find_or_load_class(name)?;
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        Some(crate::virtual_members::resolve_class_fully_cached(
            &class,
            &class_loader,
            &self.resolved_class_cache,
        ))
    }

    /// Report the arguments of a `di.xml` the constructor they fill does
    /// not take, the plugins on a type Magento cannot intercept, and the
    /// object values that name neither a class nor a virtual type.
    ///
    /// Arguments given to an interface are left alone: Magento passes them
    /// on to the classes that implement it.  So are those of a class that
    /// does not load, has no constructor, or has a variadic one.
    pub(crate) fn collect_magento_di_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_magento_project() || !is_di_uri(uri) {
            return;
        }
        let document = read_di_document(content);
        let mut constructors: std::collections::HashMap<String, Option<(String, Vec<String>)>> =
            std::collections::HashMap::new();
        for argument in &document.arguments {
            let Some(constructor) =
                constructors
                    .entry(argument.owner.clone())
                    .or_insert_with(|| {
                        let class = self.magento_di_class(&argument.owner)?;
                        if class.kind == ClassLikeKind::Interface {
                            return None;
                        }
                        let (names, is_variadic) = self.constructor_parameter_names(&class)?;
                        (!is_variadic).then(|| (class.fqn().to_string(), names))
                    })
            else {
                continue;
            };
            let (class, names) = constructor;
            if names.contains(&argument.name.name) {
                continue;
            }
            let Some(range) = self.offset_range_to_lsp_range(
                uri,
                content,
                argument.name.start,
                argument.name.end,
            ) else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                INVALID_MAGENTO_DI_ARGUMENT_CODE,
                format!(
                    "Unknown argument '{}' for the constructor of {class}",
                    argument.name.name
                ),
            ));
        }
        for plugin in &document.plugins {
            let message = if plugin.in_virtual_type || self.is_magento_virtual_type(&plugin.owner) {
                match self.magento_virtual_type_class(&plugin.owner) {
                    Some(class) => format!(
                        "Magento never runs a plugin on the virtual type {}: register it on {class}",
                        plugin.owner
                    ),
                    None => format!(
                        "Magento never runs a plugin on the virtual type {}",
                        plugin.owner
                    ),
                }
            } else if let Some(reason) = self
                .find_or_load_class(&plugin.owner)
                .and_then(|class| self.magento_never_intercepted(&class))
            {
                if reason == super::plugins::NeverIntercepted::Final {
                    format!(
                        "Magento cannot intercept the final class {}, so this plugin never runs",
                        plugin.owner
                    )
                } else {
                    format!(
                        "Magento generates no interceptor for {}, which implements NoninterceptableInterface, so this plugin never runs",
                        plugin.owner
                    )
                }
            } else {
                continue;
            };
            let Some(range) =
                self.offset_range_to_lsp_range(uri, content, plugin.class.start, plugin.class.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                super::plugins::INVALID_MAGENTO_PLUGIN_CODE,
                message,
            ));
        }
        for object in &document.objects {
            if self.find_or_load_class(&object.name).is_some()
                || self.is_magento_virtual_type(&object.name)
            {
                continue;
            }
            let Some(range) =
                self.offset_range_to_lsp_range(uri, content, object.start, object.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                crate::diagnostics::unknown_classes::UNKNOWN_CLASS_CODE,
                format!("Class or virtual type {} not found", object.name),
            ));
        }
        for site in &document.constants {
            let (target, code, message) = match self.magento_di_merged_class(&site.class.name) {
                None => (
                    &site.class,
                    crate::diagnostics::unknown_classes::UNKNOWN_CLASS_CODE,
                    format!("Class {} not found", site.class.name),
                ),
                Some(class) => {
                    let owner = class.fqn();
                    let name = &site.constant.name;
                    let message = match class
                        .constants
                        .iter()
                        .find(|constant| constant.name == name.as_str())
                    {
                        Some(constant) if constant.visibility == Visibility::Public => continue,
                        Some(constant) => format!(
                            "Constant {owner}::{name} is {}, so Magento cannot read it",
                            if constant.visibility == Visibility::Private {
                                "private"
                            } else {
                                "protected"
                            }
                        ),
                        None => format!("Constant {owner}::{name} not found"),
                    };
                    (
                        &site.constant,
                        crate::diagnostics::unknown_members::UNKNOWN_MEMBER_CODE,
                        message,
                    )
                }
            };
            let Some(range) =
                self.offset_range_to_lsp_range(uri, content, target.start, target.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                code,
                message,
            ));
        }
        self.collect_disabled_plugin_diagnostics(uri, content, out);
        self.collect_replaced_plugin_diagnostics(uri, content, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <preference for="Acme\Api\CartInterface" type="Acme\Model\Cart"/>
    <virtualType name="acmeLogger" type="Magento\Framework\Logger\Monolog">
        <arguments>
            <argument name="name" xsi:type="string">acme</argument>
            <argument name="handlers" xsi:type="array">
                <item name="system" xsi:type="object">Acme\Logger\Handler</item>
            </argument>
        </arguments>
    </virtualType>
    <type name="Acme\Model\Cart">
        <arguments>
            <argument name="logger" xsi:type="object"> acmeLogger </argument>
        </arguments>
        <plugin name="limit" type="Acme\Plugin\Limit"/>
    </type>
</config>"#;

    fn site(name: &str, needle: &str) -> NameSite {
        let start = XML.find(needle).unwrap() + needle.find(name).unwrap();
        NameSite {
            name: name.to_string(),
            start,
            end: start + name.len(),
        }
    }

    #[test]
    fn arguments_objects_and_type_names_are_read() {
        let document = read_di_document(XML);
        assert_eq!(
            document.arguments,
            vec![
                ArgumentSite {
                    owner: "acmeLogger".to_string(),
                    name: site("name", "\"name\" xsi:type"),
                },
                ArgumentSite {
                    owner: "acmeLogger".to_string(),
                    name: site("handlers", "\"handlers\""),
                },
                ArgumentSite {
                    owner: "Acme\\Model\\Cart".to_string(),
                    name: site("logger", "\"logger\""),
                },
            ]
        );
        assert_eq!(
            document.objects,
            vec![
                site("Acme\\Logger\\Handler", ">Acme\\Logger\\Handler<"),
                site("acmeLogger", "> acmeLogger"),
            ]
        );
        let types: Vec<&str> = document.types.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            types,
            vec![
                "Acme\\Api\\CartInterface",
                "Acme\\Model\\Cart",
                "acmeLogger",
                "Magento\\Framework\\Logger\\Monolog",
                "Acme\\Model\\Cart",
                "Acme\\Plugin\\Limit",
            ]
        );
    }

    #[test]
    fn an_item_named_like_an_argument_is_no_argument() {
        let document = read_di_document(XML);
        assert!(document.arguments.iter().all(|a| a.name.name != "system"));
    }

    #[test]
    fn completion_sites() {
        let at = |needle: &str, offset: usize| XML.find(needle).unwrap() + offset;
        assert_eq!(
            completion_site(XML, at("\"logger\"", 3)),
            Some(CompletionSite::Argument {
                owner: "Acme\\Model\\Cart".to_string(),
                start: at("\"logger\"", 1),
            })
        );
        assert_eq!(
            completion_site(XML, at("> acmeLogger", 5)),
            Some(CompletionSite::Class {
                start: at("> acmeLogger", 2),
                virtual_types: true,
            })
        );
        assert_eq!(
            completion_site(XML, at("Magento\\Framework\\Logger", 3)),
            Some(CompletionSite::Class {
                start: at("Magento\\Framework\\Logger", 0),
                virtual_types: true,
            })
        );
        for (needle, virtual_types) in [
            ("Acme\\Api\\CartInterface", false),
            ("Acme\\Model\\Cart\"/>", true),
            ("Acme\\Model\\Cart\">", true),
            ("Acme\\Plugin\\Limit", true),
        ] {
            assert_eq!(
                completion_site(XML, at(needle, 3)),
                Some(CompletionSite::Class {
                    start: at(needle, 0),
                    virtual_types,
                }),
                "{needle}"
            );
        }
        assert_eq!(completion_site(XML, at("\"acmeLogger\"", 2)), None);
        assert_eq!(completion_site(XML, at("\"system\"", 2)), None);
        assert_eq!(completion_site(XML, at(">acme</", 2)), None);

        let empty = "<config><type name=\"A\\B\"><arguments><argument name=\"x\" xsi:type=\"object\"></argument></arguments></type></config>";
        let cursor = empty.find("></argument").unwrap() + 1;
        assert_eq!(
            completion_site(empty, cursor),
            Some(CompletionSite::Class {
                start: cursor,
                virtual_types: true,
            })
        );
    }

    #[test]
    fn names_without_a_namespace_get_spans_of_their_own() {
        let names: Vec<String> = di_spans(XML)
            .into_iter()
            .filter_map(|span| match span.kind {
                SymbolKind::ClassReference { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(
            names,
            vec!["acmeLogger".to_string(), "acmeLogger".to_string()]
        );
    }

    #[test]
    fn constants_are_read_from_const_and_init_parameter_values() {
        let xml = r#"<config><type name="A\B"><arguments>
    <argument name="id" xsi:type="const"> \Acme\Model\Indexer::INDEXER_ID </argument>
    <argument name="mode" xsi:type="init_parameter">Magento\Framework\App\State::PARAM_MODE</argument>
    <argument name="items" xsi:type="array">
        <item name="pdo" xsi:type="const">PDO::ATTR_ERRMODE</item>
        <item name="self" xsi:type="const">self::X</item>
        <item name="global" xsi:type="const">PHP_EOL</item>
        <item name="text" xsi:type="string">Acme\Model\Indexer::INDEXER_ID</item>
    </argument>
</arguments></type></config>"#;
        let at = |needle: &str| xml.find(needle).unwrap();
        let read: Vec<(String, usize, String, usize, usize)> = read_di_document(xml)
            .constants
            .into_iter()
            .map(|site| {
                (
                    site.class.name,
                    site.class.start,
                    site.constant.name,
                    site.constant.start,
                    site.constant.end,
                )
            })
            .collect();
        assert_eq!(
            read,
            vec![
                (
                    "Acme\\Model\\Indexer".to_string(),
                    at("Acme\\Model\\Indexer::INDEXER_ID "),
                    "INDEXER_ID".to_string(),
                    at("INDEXER_ID "),
                    at("INDEXER_ID ") + "INDEXER_ID".len(),
                ),
                (
                    "Magento\\Framework\\App\\State".to_string(),
                    at("Magento\\Framework\\App\\State"),
                    "PARAM_MODE".to_string(),
                    at("PARAM_MODE"),
                    at("PARAM_MODE") + "PARAM_MODE".len(),
                ),
                (
                    "PDO".to_string(),
                    at("PDO::"),
                    "ATTR_ERRMODE".to_string(),
                    at("ATTR_ERRMODE"),
                    at("ATTR_ERRMODE") + "ATTR_ERRMODE".len(),
                ),
            ]
        );

        // The constant is a static constant access; the class without a
        // namespace gets a span of its own.
        let spans = di_spans(xml);
        assert!(spans.iter().any(|span| matches!(
            &span.kind,
            SymbolKind::MemberAccess { member_name, is_static: true, is_method_call: false, .. }
                if member_name.as_str() == "PARAM_MODE"
        )));
        assert!(spans.iter().any(|span| matches!(
            &span.kind,
            SymbolKind::ClassReference { name, .. } if name.as_str() == "PDO"
        )));
    }

    #[test]
    fn a_constant_value_completes_its_class_then_its_constants() {
        let xml = r#"<argument name="id" xsi:type="const">\Acme\Model\Indexer::IN</argument>"#;
        let class = xml.find("\\Acme").unwrap();
        assert_eq!(
            completion_site(xml, class + 4),
            Some(CompletionSite::Class {
                start: class,
                virtual_types: false,
            })
        );
        let constant = xml.find("IN<").unwrap();
        assert_eq!(
            completion_site(xml, constant + 2),
            Some(CompletionSite::Constant {
                class: "Acme\\Model\\Indexer".to_string(),
                start: constant,
            })
        );
    }
}

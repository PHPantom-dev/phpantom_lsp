//! The classes and methods Magento's XML files name.
//!
//! ```xml
//! <job name="acme_cleanup" instance="Acme\Shop\Cron\Cleanup" method="execute"/>
//! <service class="Acme\Shop\Api\CartRepositoryInterface" method="getById"/>
//! ```
//!
//! A cron job (`crontab.xml`), a web API route's service (`webapi.xml`), and
//! a message queue handler (`communication.xml`) name a method in an
//! attribute of its own beside the class.  Each pair is one reference to the
//! method, of the class or of the class of the virtual type it names.  The
//! method attribute completes the class's public methods, and a method
//! Magento cannot call is reported.  The queue files name theirs as
//! `Class::method`, which every resource document reads already.
//!
//! The same files, and the others that name classes where Magento builds or
//! loads one, are where a class that is not there is reported: one nothing
//! declares, Magento does not generate, and no virtual type names, in the
//! namespace of a module the project has.  What a module that is not
//! installed declares is not known to be missing.  A GraphQL schema names
//! its resolvers as `@resolver(class: "…")`, with the backslashes doubled.
//!
//! Every other XML file of a module's `etc` (`config.xml`, `indexer.xml`,
//! `widget.xml`, a module's own files) has a format of its own, which is not
//! read.  What one of its attributes or texts holds is taken as a class when
//! it is a name with a vendor and a module before it (`Acme\Shop\Model\Cart`),
//! the shape of a class name in a module's namespace.
//!
//! A layout's `<action method="…">` calls the method on its block, of the
//! class the `<block>` or the `<referenceBlock>` names, or, for a
//! `<referenceBlock>` that names none, of the class the layouts declare the
//! block with.  A block is a `DataObject`, whose `__call` stores and reads
//! data for any `get`, `set`, `uns`, or `has` name, so only a method it
//! would not answer either is reported.  An argument of `xsi:type="helper"`
//! calls `Class::method`, which Magento checks with `method_exists()` and
//! calls from outside the class, so it must be declared and public.

use tower_lsp_server::gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionList, CompletionResponse,
    Diagnostic, DiagnosticSeverity, Position, Range, TextEdit,
};

use crate::Backend;
use crate::atom::atom;
use crate::class_lookup::Fqn;
use crate::symbol_map::{ClassRefContext, DocblockMemberRef, SubjectText, SymbolKind, SymbolSpan};
use crate::types::Visibility;
use crate::xml::{TypingSite, XmlEvent, XmlValue, read, typing_site};

/// The files whose class names are read, by what they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum XmlKind {
    Di,
    Events,
    Crontab,
    Webapi,
    Communication,
    /// `queue_consumer.xml`, and the older `queue.xml`.
    Queue,
    System,
    ExtensionAttributes,
    Layout,
    UiComponent,
    /// `schema.graphqls`, which is no XML.
    GraphQl,
    /// Another XML file of `etc`, whose format is not read; see the module
    /// documentation.
    Other,
}

/// The kind of the file at `uri`, when it is one whose class names are
/// read.
pub(crate) fn xml_kind(uri: &str) -> Option<XmlKind> {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    let (dir, file) = path.rsplit_once('/')?;
    if file.ends_with(".xml") {
        match dir.rsplit('/').next() {
            Some("layout" | "page_layout") => return Some(XmlKind::Layout),
            Some("ui_component") => return Some(XmlKind::UiComponent),
            _ => {}
        }
    }
    if !dir.split('/').any(|part| part == "etc") {
        return None;
    }
    Some(match file {
        "di.xml" => XmlKind::Di,
        "events.xml" => XmlKind::Events,
        "crontab.xml" => XmlKind::Crontab,
        "webapi.xml" => XmlKind::Webapi,
        "communication.xml" => XmlKind::Communication,
        "queue_consumer.xml" | "queue.xml" => XmlKind::Queue,
        "system.xml" => XmlKind::System,
        "extension_attributes.xml" => XmlKind::ExtensionAttributes,
        "schema.graphqls" => XmlKind::GraphQl,
        _ if file.ends_with(".xml") && !NAMES_NO_CLASS.contains(&file) => XmlKind::Other,
        _ => return None,
    })
}

/// The files of `etc` that name no class, which readers of their own read
/// for the names they do hold.
const NAMES_NO_CLASS: [&str; 5] = [
    "module.xml",
    "acl.xml",
    "menu.xml",
    "routes.xml",
    "db_schema.xml",
];

/// Whether `name`, read from a file of [`XmlKind::Other`], is a class name
/// below a vendor's and a module's namespace.
fn is_module_class_name(name: &str) -> bool {
    name.matches('\\').count() >= 2
}

/// A class or virtual type an XML file names, without a leading `\`, and
/// where its name is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClassSite {
    pub(crate) name: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// A method named beside its class, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MethodSite {
    pub(crate) class: String,
    pub(crate) name: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// What an XML file names.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct XmlNames {
    pub(crate) classes: Vec<ClassSite>,
    /// Each method named beside its class, and each a layout's `<action>`
    /// calls on its block, whose class may be a [`LAYOUT_BLOCK_SUBJECT`].
    pub(crate) methods: Vec<MethodSite>,
    /// Each method a layout's `helper` argument calls.
    pub(crate) helpers: Vec<MethodSite>,
}

/// What a layout's `<action>` in a `<referenceBlock>` that names no class
/// calls its method on: the block of the name after this prefix, which no
/// class name has, whose class the layouts declare.
pub(crate) const LAYOUT_BLOCK_SUBJECT: &str = "block:";

pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_alphabetic())
        && chars.all(|c| c == '_' || c.is_alphanumeric())
}

pub(crate) fn is_class_name(name: &str) -> bool {
    name.split('\\').all(is_identifier)
}

/// The class `value` names: its text up to a `::method` or a `[]` (the list
/// of an extension attribute's type), without a leading `\`.
fn class_site(value: XmlValue<'_>, content: &str) -> Option<ClassSite> {
    let value = value.trimmed(content)?;
    let raw = &content[value.start..value.end];
    let raw = raw.split_once("::").map_or(raw, |(class, _)| class);
    let raw = raw.strip_suffix("[]").unwrap_or(raw).trim_end();
    let name = raw.trim_start_matches('\\');
    let start = value.start + (raw.len() - name.len());
    is_class_name(name).then(|| ClassSite {
        name: name.to_string(),
        start,
        end: start + name.len(),
    })
}

fn method_site(class: &str, value: XmlValue<'_>, content: &str) -> Option<MethodSite> {
    let value = value.trimmed(content)?;
    let name = &content[value.start..value.end];
    is_identifier(name).then(|| MethodSite {
        class: class.to_string(),
        name: name.to_string(),
        start: value.start,
        end: value.end,
    })
}

/// The method a layout's `helper` attribute, `value`, names after its
/// class.
fn helper_site(value: XmlValue<'_>, content: &str) -> Option<MethodSite> {
    let class = class_site(value, content)?;
    let rest = content.get(class.end..)?.strip_prefix("::")?;
    let length = rest
        .find(|c: char| c != '_' && !c.is_alphanumeric())
        .unwrap_or(rest.len());
    let name = &rest[..length];
    let start = class.end + 2;
    is_identifier(name).then(|| MethodSite {
        class: class.name,
        name: name.to_string(),
        start,
        end: start + name.len(),
    })
}

/// What a layout's `<action>` directly in `element` calls its method on,
/// when `element` is a block: the class it names, `Template` for a
/// `<block>` that names none, and the block's name for a `<referenceBlock>`
/// that names none (see [`LAYOUT_BLOCK_SUBJECT`]).
fn layout_block_subject(element: &crate::xml::Element<'_>) -> Option<String> {
    let attribute = |name: &str| {
        element
            .attribute(&[name])
            .map(|value| super::di::di_name(&value.value).to_string())
            .filter(|value| !value.is_empty())
    };
    match element.name() {
        "block" => {
            Some(attribute("class").unwrap_or_else(|| super::layout::TEMPLATE_BLOCK.to_string()))
        }
        "referenceBlock" => attribute("class")
            .or_else(|| attribute("name").map(|name| format!("{LAYOUT_BLOCK_SUBJECT}{name}"))),
        _ => None,
    }
}

/// What the `<action>` whose tag starts at `tag_at` in `content`, a layout,
/// calls its method on (see [`layout_block_subject`]).
fn layout_action_subject(content: &str, tag_at: usize) -> Option<String> {
    let mut blocks: Vec<Option<String>> = Vec::new();
    for event in read(content.get(..tag_at)?) {
        match event {
            XmlEvent::Start(element) if !element.is_empty => {
                blocks.push(layout_block_subject(&element));
            }
            XmlEvent::End(_) => {
                blocks.pop();
            }
            _ => {}
        }
    }
    blocks.pop().flatten()
}

/// The attribute holding the class and the one holding the method of the
/// elements of `kind` that name a method beside its class.
fn method_pair(kind: XmlKind, element: &str) -> Option<(&'static str, &'static str)> {
    match (kind, element) {
        (XmlKind::Crontab, "job") => Some(("instance", "method")),
        (XmlKind::Webapi, "service") => Some(("class", "method")),
        (XmlKind::Communication, "handler") => Some(("type", "method")),
        _ => None,
    }
}

/// The attributes of an element of `kind` that name a class.  `depth` is
/// how many elements hold it.  A `di.xml`'s object values are read by
/// [`super::di_document`], which reports them itself.
fn class_attributes(kind: XmlKind, element: &str, depth: usize) -> &'static [&'static str] {
    match (kind, element) {
        (XmlKind::Di, "preference") => &["for", "type"],
        (XmlKind::Di, "type") if depth == 1 => &["name"],
        (XmlKind::Di, "virtualType") => &["type"],
        (XmlKind::Di, "plugin") => &["type"],
        (XmlKind::Events, "observer") => &["instance"],
        (XmlKind::Queue, "consumer") => &["handler", "consumerInstance"],
        (XmlKind::Queue, "queue") => &["handler"],
        (XmlKind::ExtensionAttributes, "extension_attributes") => &["for"],
        (XmlKind::ExtensionAttributes, "attribute") => &["type"],
        (XmlKind::Layout, "block" | "referenceBlock") => &["class"],
        (XmlKind::Layout, "argument" | "item") => &["helper"],
        (XmlKind::UiComponent, _) => &["class", "provider"],
        _ => &[],
    }
}

/// Whether the text of an element of `kind` names a class.
fn names_class_in_text(kind: XmlKind, element: &str, is_object: bool) -> bool {
    match kind {
        XmlKind::Layout | XmlKind::UiComponent => is_object,
        XmlKind::System => matches!(element, "source_model" | "backend_model" | "frontend_model"),
        _ => false,
    }
}

/// Whether an attribute value of an element of `kind` is a class only when
/// it has a namespace: an extension attribute's type may be a scalar, and a
/// UI component's class or provider a name of another kind.
fn needs_namespace(kind: XmlKind) -> bool {
    matches!(kind, XmlKind::ExtensionAttributes | XmlKind::UiComponent)
}

/// Read the classes and methods `content`, a file of `kind`, names.
pub(crate) fn read_xml_names(kind: XmlKind, content: &str) -> XmlNames {
    if kind == XmlKind::GraphQl {
        return XmlNames {
            classes: graphql_classes(content),
            ..XmlNames::default()
        };
    }
    let mut names = XmlNames::default();
    // Whether each open element's text names a class.
    let mut stack: Vec<bool> = Vec::new();
    // What an `<action>` in each open element of a layout calls its method
    // on.
    let mut blocks: Vec<Option<String>> = Vec::new();
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                if kind == XmlKind::Layout {
                    if name == "action"
                        && let Some(Some(subject)) = blocks.last()
                        && let Some(method) = element
                            .attribute(&["method"])
                            .and_then(|value| method_site(subject, value, content))
                    {
                        names.methods.push(method);
                    }
                    if matches!(name, "argument" | "item")
                        && let Some(helper) = element
                            .attribute(&["helper"])
                            .and_then(|value| helper_site(value, content))
                    {
                        names.helpers.push(helper);
                    }
                    if !element.is_empty {
                        blocks.push(layout_block_subject(&element));
                    }
                }
                if kind == XmlKind::Other {
                    names
                        .classes
                        .extend(element.attributes().filter_map(|(_, value)| {
                            class_site(value, content)
                                .filter(|site| is_module_class_name(&site.name))
                        }));
                }
                for attribute in class_attributes(kind, name, stack.len()) {
                    if let Some(site) = element
                        .attribute(&[attribute])
                        .and_then(|value| class_site(value, content))
                        .filter(|site| !needs_namespace(kind) || site.name.contains('\\'))
                    {
                        names.classes.push(site);
                    }
                }
                if let Some((class_attribute, method_attribute)) = method_pair(kind, name)
                    && let Some(class) = element
                        .attribute(&[class_attribute])
                        .and_then(|value| class_site(value, content))
                {
                    if let Some(method) = element
                        .attribute(&[method_attribute])
                        .and_then(|value| method_site(&class.name, value, content))
                    {
                        names.methods.push(method);
                    }
                    names.classes.push(class);
                }
                if !element.is_empty {
                    let is_object = element
                        .attribute(&["xsi:type"])
                        .is_some_and(|ty| ty.value.trim() == "object");
                    stack
                        .push(kind == XmlKind::Other || names_class_in_text(kind, name, is_object));
                }
            }
            XmlEvent::Text(text) => {
                if stack.last() == Some(&true)
                    && let Some(site) = class_site(text, content)
                    && (kind != XmlKind::Other || is_module_class_name(&site.name))
                {
                    names.classes.push(site);
                }
            }
            XmlEvent::End(_) => {
                stack.pop();
                if kind == XmlKind::Layout {
                    blocks.pop();
                }
            }
        }
    }
    names
}

/// The classes a GraphQL schema names in a `class:` argument (of
/// `@resolver`, `@typeResolver`, and the like), whose string doubles each
/// backslash.  The site covers the name as written, doubled backslashes
/// included.
fn graphql_classes(content: &str) -> Vec<ClassSite> {
    const ARGUMENT: &str = "class:";
    let mut classes = Vec::new();
    let mut from = 0;
    while let Some(found) = content[from..].find(ARGUMENT) {
        let after = from + found + ARGUMENT.len();
        from = after;
        let rest = &content[after..];
        let Some(quoted) = rest.trim_start().strip_prefix('"') else {
            continue;
        };
        let open = after + (rest.len() - quoted.len());
        let Some(length) = quoted.find(['"', '\n']) else {
            break;
        };
        from = open + length;
        let written = &quoted[..length];
        let trimmed = written.trim_start_matches('\\');
        let name = trimmed.replace("\\\\", "\\");
        if !name.contains('\\') || !is_class_name(&name) {
            continue;
        }
        let start = open + (written.len() - trimmed.len());
        classes.push(ClassSite {
            name,
            start,
            end: open + written.len(),
        });
    }
    classes
}

/// The classes a GraphQL schema's `@resolver` directives name, leaving out
/// the other directives' (`@typeResolver`, `@cache(cacheIdentity: …)`).
pub(crate) fn graphql_resolver_classes(content: &str) -> Vec<ClassSite> {
    const DIRECTIVE: &str = "@resolver";
    let mut classes = Vec::new();
    let mut from = 0;
    while let Some(found) = content[from..].find(DIRECTIVE) {
        let after = from + found + DIRECTIVE.len();
        from = after;
        let rest = &content[after..];
        if rest.starts_with(|c: char| c == '_' || c.is_alphanumeric()) {
            continue;
        }
        let Some(arguments) = rest.trim_start().strip_prefix('(') else {
            continue;
        };
        let open = after + (rest.len() - arguments.len());
        let close = arguments.find(')').unwrap_or(arguments.len());
        classes.extend(
            graphql_classes(&arguments[..close])
                .into_iter()
                .map(|site| ClassSite {
                    start: site.start + open,
                    end: site.end + open,
                    ..site
                }),
        );
        from = open + close;
    }
    classes
}

/// Where the class name the cursor at `cursor` is typing starts, in a file
/// of `kind` other than a `di.xml` (whose sites [`super::di_document`]
/// finds): at each site [`read_xml_names`] reads a class from.  In a file
/// whose format is not read, that is any value once a `\` is typed in it.
pub(crate) fn class_typing_start(kind: XmlKind, content: &str, cursor: usize) -> Option<usize> {
    let start = match kind {
        XmlKind::Di => return None,
        XmlKind::GraphQl => graphql_class_typing_start(content, cursor)?,
        XmlKind::Other => match typing_site(content, cursor)? {
            TypingSite::Attribute { start, .. } | TypingSite::Text { start, .. } => content
                .get(start..cursor)?
                .contains('\\')
                .then_some(start)?,
        },
        _ => match typing_site(content, cursor)? {
            TypingSite::Attribute {
                element,
                attribute,
                start,
            } => {
                let names_class = class_attributes(kind, element, 1).contains(&attribute)
                    || method_pair(kind, element).is_some_and(|(class, _)| class == attribute);
                names_class.then_some(start)?
            }
            TypingSite::Text {
                element,
                tag,
                start,
            } => {
                let is_object =
                    attribute_in(tag, "xsi:type").is_some_and(|ty| ty.trim() == "object");
                names_class_in_text(kind, element, is_object).then_some(start)?
            }
        },
    };
    content
        .get(start..cursor)?
        .bytes()
        .all(|b| b == b'\\' || b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80)
        .then_some(start)
}

/// Where the class name the cursor is typing in a GraphQL schema's
/// `class: "…"` argument starts, the cursor being inside the quotes.
fn graphql_class_typing_start(content: &str, cursor: usize) -> Option<usize> {
    let before = content.get(..cursor)?;
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let quote = before.rfind('"')?;
    // An even count of quotes before it on the line means it opens one.
    if quote < line_start || before[line_start..quote].matches('"').count() % 2 != 0 {
        return None;
    }
    before[..quote]
        .trim_end()
        .ends_with("class:")
        .then_some(quote + 1)
}

/// The spans of a file of `kind`: each method named beside its class or
/// called by a layout, and each class or virtual type without a namespace,
/// which the generic scan of class names misses.  A file whose format is
/// not read has neither.
pub(crate) fn xml_name_spans(kind: XmlKind, content: &str) -> Vec<SymbolSpan> {
    if kind == XmlKind::Other {
        return Vec::new();
    }
    let names = read_xml_names(kind, content);
    let mut spans = Vec::new();
    for method in names.methods.into_iter().chain(names.helpers) {
        spans.push(SymbolSpan {
            start: method.start as u32,
            end: method.end as u32,
            kind: SymbolKind::MemberAccess {
                subject_text: SubjectText::owned(method.class),
                member_name: atom(&method.name),
                is_static: false,
                is_method_call: true,
                docblock_ref: DocblockMemberRef::No,
                is_array_callable: false,
                is_nullsafe: false,
            },
        });
    }
    for class in names.classes {
        if class.name.contains('\\') {
            continue;
        }
        spans.push(SymbolSpan {
            start: class.start as u32,
            end: class.end as u32,
            kind: SymbolKind::ClassReference {
                name: atom(&class.name),
                is_fqn: true,
                context: ClassRefContext::Other,
            },
        });
    }
    spans
}

impl Backend {
    /// Whether `uri` is a Magento file whose class and method names are
    /// read, and judged.
    pub(crate) fn reads_magento_xml_names(&self, uri: &str) -> bool {
        self.is_magento_project() && xml_kind(uri).is_some()
    }

    /// The class `name` a Magento file names stands for: the class of the
    /// virtual type of that name, or the class itself.
    pub(crate) fn magento_named_class(&self, name: &str) -> String {
        self.magento_virtual_type_class(name)
            .unwrap_or_else(|| name.to_string())
    }

    /// The classes a method a Magento file names is called on: those the
    /// layouts give the block a [`LAYOUT_BLOCK_SUBJECT`] names (none when
    /// they give it none, or too many to tell), or the class `subject`
    /// names (see [`Self::magento_named_class`]).
    pub(crate) fn magento_subject_classes(&self, subject: &str) -> Vec<String> {
        match subject.strip_prefix(LAYOUT_BLOCK_SUBJECT) {
            Some(block) => self
                .magento_layout_names()
                .block_classes(block)
                .map(<[String]>::to_vec)
                .unwrap_or_default(),
            None => vec![self.magento_named_class(subject)],
        }
    }

    /// Report each class a Magento file names that is not there; see the
    /// module documentation.
    pub(crate) fn collect_magento_xml_name_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let Some(kind) = xml_kind(uri) else {
            return;
        };
        let names = read_xml_names(kind, content);
        if names.classes.is_empty() && names.methods.is_empty() {
            return;
        }
        self.collect_magento_xml_method_diagnostics(kind, uri, content, &names.methods, out);
        self.collect_magento_xml_method_diagnostics(
            XmlKind::Other,
            uri,
            content,
            &names.helpers,
            out,
        );
        if kind == XmlKind::Webapi {
            self.collect_magento_webapi_route_diagnostics(uri, content, &names.methods, out);
        }
        let components = self.magento_components();
        for class in &names.classes {
            let mut parts = class.name.split('\\');
            let (Some(vendor), Some(module), Some(_)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if components.module(&format!("{vendor}_{module}")).is_none()
                || self.find_or_load_class(&class.name).is_some()
                || self.is_magento_virtual_type(&class.name)
                // A file whose format is not read may name a namespace.
                || (kind == XmlKind::Other && self.is_likely_namespace_not_class(&class.name))
            {
                continue;
            }
            let Some(range) = self.offset_range_to_lsp_range(uri, content, class.start, class.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                crate::diagnostics::unknown_classes::UNKNOWN_CLASS_CODE,
                format!("Class {} not found", class.name),
            ));
        }
    }

    /// Report each method named beside its class that Magento cannot call:
    /// one the class, or the virtual type's class, does not have, or has
    /// but not public.  A class that does not load is left alone; its name
    /// is judged on its own.  Cron jobs and queue handlers are called as
    /// callables, so a class with `__call` takes any name there, while a
    /// web API route's method is read by reflection and must be declared.
    /// A layout's action is called the same way, on a block whose `__call`
    /// answers the data accessors (see [`super::data_object`]), and is
    /// reported only when no class the block may be has it.  A layout's
    /// helper methods come as [`XmlKind::Other`], since `method_exists()`
    /// must find them.
    fn collect_magento_xml_method_diagnostics(
        &self,
        kind: XmlKind,
        uri: &str,
        content: &str,
        methods: &[MethodSite],
        out: &mut Vec<Diagnostic>,
    ) {
        if methods.is_empty() {
            return;
        }
        'methods: for method in methods {
            let mut message = None;
            for class in self.magento_subject_classes(&method.class) {
                let Some(class) = self.find_or_load_class(&class) else {
                    continue 'methods;
                };
                let Some(problem) = self.magento_xml_method_problem(kind, &class, &method.name)
                else {
                    continue 'methods;
                };
                message.get_or_insert(problem);
            }
            let Some(message) = message else {
                continue;
            };
            let Some(range) =
                self.offset_range_to_lsp_range(uri, content, method.start, method.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                crate::diagnostics::unknown_members::UNKNOWN_MEMBER_CODE,
                message,
            ));
        }
    }

    /// Why Magento cannot call `method` on `class` from a file of `kind`
    /// (see [`Self::collect_magento_xml_method_diagnostics`]), or `None`
    /// when it can.
    fn magento_xml_method_problem(
        &self,
        kind: XmlKind,
        class: &crate::types::ClassInfo,
        method: &str,
    ) -> Option<String> {
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let merged = crate::virtual_members::resolve_class_fully_cached(
            class,
            &class_loader,
            &self.resolved_class_cache,
        );
        let found = merged
            .methods
            .iter()
            .find(|candidate| candidate.name.eq_ignore_ascii_case(method));
        if kind == XmlKind::Layout
            && found.is_none_or(|found| found.visibility != Visibility::Public)
            && merged
                .methods
                .iter()
                .any(|candidate| candidate.name.eq_ignore_ascii_case("__call"))
            && !crate::magento::data_object::rejects_magic_call(class, method, &class_loader)
        {
            return None;
        }
        match found {
            Some(found) if found.visibility == Visibility::Public => None,
            Some(found) => Some(format!(
                "Method {}::{}() is {}, so Magento cannot call it",
                class.fqn(),
                found.name,
                match found.visibility {
                    Visibility::Private => "private",
                    _ => "protected",
                }
            )),
            None if matches!(
                kind,
                XmlKind::Crontab | XmlKind::Communication | XmlKind::Queue
            ) && merged
                .methods
                .iter()
                .any(|candidate| candidate.name.eq_ignore_ascii_case("__call")) =>
            {
                None
            }
            None => Some(format!("Method {}::{}() not found", class.fqn(), method)),
        }
    }

    /// Report each web API route whose service method, or a data interface
    /// it takes or returns, Magento cannot describe; see
    /// [`super::webapi_docblocks`].
    fn collect_magento_webapi_route_diagnostics(
        &self,
        uri: &str,
        content: &str,
        methods: &[MethodSite],
        out: &mut Vec<Diagnostic>,
    ) {
        let mut nodes = std::collections::HashMap::new();
        for method in methods {
            let problems = self.webapi_route_problems(&method.class, &method.name, &mut nodes);
            let Some(first) = problems.first() else {
                continue;
            };
            let Some(range) =
                self.offset_range_to_lsp_range(uri, content, method.start, method.end)
            else {
                continue;
            };
            let message = match problems.len() {
                1 => format!("Magento cannot serve this route: {first}"),
                2 => format!("Magento cannot serve this route: {first} (and 1 more method)"),
                more => format!(
                    "Magento cannot serve this route: {first} (and {} more methods)",
                    more - 1
                ),
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                super::webapi_docblocks::WEBAPI_DOCBLOCK_CODE,
                message,
            ));
        }
    }

    /// Complete a class name where a Magento file other than a `di.xml`
    /// names one; see [`class_typing_start`].
    pub(crate) fn magento_xml_class_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() {
            return None;
        }
        let kind = xml_kind(uri)?;
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = class_typing_start(kind, content, cursor)?;
        self.magento_class_name_completion(
            uri,
            content,
            start,
            position,
            false,
            kind == XmlKind::GraphQl,
        )
    }

    /// The classes and namespaces below the name typed from `start` to
    /// `position`, inserted by their fully-qualified names, and the virtual
    /// types beside them when `virtual_types` is set.  `doubled` is for a
    /// GraphQL schema, whose strings double each backslash.
    pub(crate) fn magento_class_name_completion(
        &self,
        uri: &str,
        content: &str,
        start: usize,
        position: Position,
        virtual_types: bool,
        doubled: bool,
    ) -> Option<CompletionResponse> {
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let written = content.get(start..cursor)?;
        let prefix = if doubled {
            written.replace("\\\\", "\\")
        } else {
            written.to_string()
        };
        let no_imports = std::collections::HashMap::new();
        let (mut items, _) = self.build_class_name_completions(
            crate::completion::context::class_completion::ClassCompletionParams {
                file_use_map: &no_imports,
                file_namespace: &None,
                prefix: &prefix,
                content,
                context: crate::completion::context::class_completion::ClassNameContext::UseImport,
                position,
                affinity_table_override: None,
                uri,
            },
        );
        let range = Range {
            start: crate::text_position::offset_to_position(content, start),
            end: position,
        };
        let double = |text: &mut String| {
            if doubled {
                *text = text.replace('\\', "\\\\");
            }
        };
        for item in &mut items {
            let mut new_text = match item.text_edit.take() {
                Some(CompletionItemTextEdit::TextEdit(edit)) => edit.new_text,
                _ => item
                    .insert_text
                    .clone()
                    .unwrap_or_else(|| item.label.clone()),
            };
            double(&mut new_text);
            if let Some(filter) = &mut item.filter_text {
                double(filter);
            }
            item.insert_text = None;
            item.text_edit = Some(CompletionItemTextEdit::TextEdit(TextEdit {
                range,
                new_text,
            }));
        }
        if virtual_types {
            let typed = prefix.trim_start_matches('\\').as_bytes();
            let config = self.magento_di();
            let mut names: Vec<&str> = config
                .virtual_type_names()
                .filter(|name| {
                    name.as_bytes()
                        .get(..typed.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(typed))
                })
                .collect();
            names.sort_unstable();
            names.dedup();
            items.extend(names.into_iter().map(|name| CompletionItem {
                label: name.to_string(),
                kind: Some(CompletionItemKind::Class),
                detail: Some(match self.magento_virtual_type_class(name) {
                    Some(class) => format!("virtual type of {class}"),
                    None => "virtual type".to_string(),
                }),
                // Beside the namespaces (`0!_`), ahead of the classes.
                sort_text: Some(format!("0#_{}", name.to_lowercase())),
                filter_text: Some(name.to_string()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: name.to_string(),
                })),
                ..CompletionItem::default()
            }));
        }
        (!items.is_empty()).then_some(CompletionResponse::CompletionList(CompletionList {
            is_incomplete: true,
            items,
            apply_kind: None,
            item_defaults: None,
        }))
    }

    /// Complete the public methods of the class a cron job, a web API
    /// route's service, or a queue handler names, in its method attribute,
    /// of the block a layout's `<action>` is in, in its `method`, and of the
    /// class a layout's `helper` argument names, after its `::`.
    pub(crate) fn magento_xml_method_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() {
            return None;
        }
        let kind = xml_kind(uri)?;
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let TypingSite::Attribute {
            element,
            attribute,
            start,
        } = typing_site(content, cursor)?
        else {
            return None;
        };
        let (subject, start) = match (kind, element, attribute) {
            (XmlKind::Layout, "action", "method") => {
                let tag_at = content[..start].rfind('<')?;
                (layout_action_subject(content, tag_at)?, start)
            }
            (XmlKind::Layout, "argument" | "item", "helper") => {
                let (class, _) = content[start..cursor].split_once("::")?;
                (
                    class.trim().trim_start_matches('\\').to_string(),
                    start + class.len() + 2,
                )
            }
            _ => {
                let (class_attribute, method_attribute) = method_pair(kind, element)?;
                if attribute != method_attribute {
                    return None;
                }
                let class = tag_attribute(content, start, cursor, class_attribute)?;
                (class.trim().trim_start_matches('\\').to_string(), start)
            }
        };
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let typed = content.get(start..cursor)?;
        let mut names: Vec<String> = Vec::new();
        for class in self.magento_subject_classes(&subject) {
            let Some(class) = self.find_or_load_class(&class) else {
                continue;
            };
            let merged = crate::virtual_members::resolve_class_fully_cached(
                &class,
                &class_loader,
                &self.resolved_class_cache,
            );
            names.extend(
                merged
                    .methods
                    .iter()
                    .filter(|method| {
                        method.visibility == Visibility::Public
                            && !method.name.starts_with("__")
                            && method
                                .name
                                .as_bytes()
                                .get(..typed.len())
                                .is_some_and(|head| head.eq_ignore_ascii_case(typed.as_bytes()))
                    })
                    .map(|method| method.name.to_string()),
            );
        }
        names.sort();
        names.dedup();
        crate::completion::laravel_string_keys::string_key_response(
            names,
            CompletionItemKind::Method,
            content,
            start,
            position,
        )
    }
}

/// The value of the attribute `name` of the opening tag a value starting at
/// `start` is being typed in, with the cursor at `cursor`.  The tag may be
/// unfinished: the attributes before the value are read first, then those
/// after it, up to the tag's `>`.
pub(crate) fn tag_attribute<'a>(
    content: &'a str,
    start: usize,
    cursor: usize,
    name: &str,
) -> Option<&'a str> {
    let tag_at = content[..start].rfind('<')?;
    // The value's opening quote is the byte before `start`.
    let before = &content[tag_at + 1..start - 1];
    if let Some(value) = attribute_in(before, name) {
        return Some(value);
    }
    let quote = content[..start].chars().next_back()?;
    let rest = &content[cursor..];
    let after_value = rest.find([quote, '<', '>'])?;
    if !rest[after_value..].starts_with(quote) {
        return None;
    }
    let rest = &rest[after_value + 1..];
    let mut end = rest.len();
    let mut open: Option<char> = None;
    for (at, c) in rest.char_indices() {
        match open {
            Some(q) if c == q => open = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => open = Some(c),
            None if c == '>' || c == '<' => {
                end = at;
                break;
            }
            None => {}
        }
    }
    attribute_in(&rest[..end], name)
}

/// The value of the attribute `name` among the complete attributes of
/// `text`, the inside of an opening tag or part of it.
fn attribute_in<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = text;
    loop {
        let eq = rest.find('=')?;
        let attribute = rest[..eq].trim_end();
        let attribute = attribute
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or(attribute);
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let value = &after[1..];
        let close = value.find(quote)?;
        if attribute == name {
            return Some(&value[..close]);
        }
        rest = &value[close + 1..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(uri: &str) -> Option<XmlKind> {
        xml_kind(uri)
    }

    #[test]
    fn files_are_known_by_name_and_folder() {
        let module = "file:///shop/app/code/Acme/Shop";
        assert_eq!(
            kinds(&format!("{module}/etc/crontab.xml")),
            Some(XmlKind::Crontab)
        );
        assert_eq!(
            kinds(&format!("{module}/etc/adminhtml/system.xml")),
            Some(XmlKind::System)
        );
        assert_eq!(
            kinds(&format!("{module}/etc/schema.graphqls")),
            Some(XmlKind::GraphQl)
        );
        assert_eq!(
            kinds(&format!("{module}/view/frontend/layout/default.xml")),
            Some(XmlKind::Layout)
        );
        assert_eq!(
            kinds(&format!(
                "{module}/view/adminhtml/ui_component/acme_listing.xml"
            )),
            Some(XmlKind::UiComponent)
        );
        assert_eq!(
            kinds(&format!("{module}/etc/indexer.xml")),
            Some(XmlKind::Other)
        );
        assert_eq!(
            kinds(&format!("{module}/etc/adminhtml/system/payment.xml")),
            Some(XmlKind::Other)
        );
        assert_eq!(kinds(&format!("{module}/crontab.xml")), None);
        assert_eq!(kinds(&format!("{module}/etc/module.xml")), None);
        assert_eq!(kinds(&format!("{module}/etc/indexer.xsd")), None);
    }

    #[test]
    fn a_file_whose_format_is_not_read_names_classes_with_a_module_namespace() {
        let indexer = r#"<config>
    <indexer id="acme_cart" view_id="acme_cart" class="\Acme\Shop\Model\Indexer\Cart">
        <title translate="true">Acme\Shop carts</title>
        <fieldset name="cart" source="Acme\Shop\Model\ResourceModel\Cart\Collection::create">
            <field name="id" handler="Acme\Handler"/>
        </fieldset>
    </indexer>
    <payment><model>Acme\Shop\Model\Method\Free</model><title>Acme\Shop\Not A Class</title></payment>
</config>"#;
        assert_eq!(
            classes(&read_xml_names(XmlKind::Other, indexer)),
            vec![
                site(indexer, "Acme\\Shop\\Model\\Indexer\\Cart"),
                site(
                    indexer,
                    "Acme\\Shop\\Model\\ResourceModel\\Cart\\Collection"
                ),
                site(indexer, "Acme\\Shop\\Model\\Method\\Free"),
            ]
        );
    }

    fn site(content: &str, name: &str) -> (String, usize, usize) {
        let start = content.find(name).unwrap();
        (name.to_string(), start, start + name.len())
    }

    fn classes(names: &XmlNames) -> Vec<(String, usize, usize)> {
        names
            .classes
            .iter()
            .map(|class| (class.name.clone(), class.start, class.end))
            .collect()
    }

    #[test]
    fn a_method_beside_its_class_is_read_with_it() {
        let xml = r#"<config>
    <group id="default">
        <job name="acme_cleanup" instance="\Acme\Shop\Cron\Cleanup" method="execute">
            <schedule>0 * * * *</schedule>
        </job>
        <job name="acme_virtual" instance="acmeCleanup" method="run"/>
        <job name="acme_broken" instance="Acme\Shop\Cron\Cleanup" method="not a method"/>
    </group>
</config>"#;
        let names = read_xml_names(XmlKind::Crontab, xml);
        let methods: Vec<(&str, &str, usize)> = names
            .methods
            .iter()
            .map(|method| (method.class.as_str(), method.name.as_str(), method.start))
            .collect();
        assert_eq!(
            methods,
            vec![
                (
                    "Acme\\Shop\\Cron\\Cleanup",
                    "execute",
                    site(xml, "execute").1
                ),
                ("acmeCleanup", "run", site(xml, "run\"").1),
            ]
        );
        let start = xml.find("Acme\\Shop\\Cron\\Cleanup").unwrap();
        assert_eq!(
            classes(&names)[0],
            ("Acme\\Shop\\Cron\\Cleanup".to_string(), start, start + 22)
        );
    }

    #[test]
    fn a_layout_calls_actions_on_its_block_and_helpers_by_name() {
        let layout = r#"<page><body>
    <block class="\Acme\Shop\Block\Links" name="acme.links">
        <action method="setActive"><argument name="path" xsi:type="string">acme</argument></action>
        <block name="acme.child"><action method="setLabel"/></block>
        <container name="acme.box"><action method="notOnABlock"/></container>
    </block>
    <referenceBlock name="page.title">
        <action method="setPageTitle"/>
        <arguments>
            <argument name="title" xsi:type="helper" helper="Acme\Shop\Helper\Data::getTitle"/>
        </arguments>
    </referenceBlock>
    <referenceBlock name="acme.links" class="Acme\Shop\Block\Other"><action method="setOther"/></referenceBlock>
</body></page>"#;
        let names = read_xml_names(XmlKind::Layout, layout);
        let methods: Vec<(&str, &str, usize)> = names
            .methods
            .iter()
            .map(|method| (method.class.as_str(), method.name.as_str(), method.start))
            .collect();
        assert_eq!(
            methods,
            vec![
                (
                    "Acme\\Shop\\Block\\Links",
                    "setActive",
                    site(layout, "setActive").1
                ),
                (
                    super::super::layout::TEMPLATE_BLOCK,
                    "setLabel",
                    site(layout, "setLabel").1
                ),
                (
                    "block:page.title",
                    "setPageTitle",
                    site(layout, "setPageTitle").1
                ),
                (
                    "Acme\\Shop\\Block\\Other",
                    "setOther",
                    site(layout, "setOther").1
                ),
            ]
        );
        assert_eq!(
            names
                .helpers
                .iter()
                .map(|helper| (helper.class.as_str(), helper.name.as_str(), helper.start))
                .collect::<Vec<_>>(),
            vec![(
                "Acme\\Shop\\Helper\\Data",
                "getTitle",
                site(layout, "getTitle").1
            )]
        );
        assert!(
            classes(&names).contains(&site(layout, "Acme\\Shop\\Helper\\Data")),
            "the helper's class is a class the layout names"
        );
    }

    #[test]
    fn webapi_and_communication_name_methods_too() {
        let webapi = r#"<routes><route url="/V1/acme/carts/:id" method="GET"><service class="Acme\Shop\Api\CartRepositoryInterface" method="getById"/></route></routes>"#;
        let names = read_xml_names(XmlKind::Webapi, webapi);
        assert_eq!(names.methods.len(), 1);
        assert_eq!(names.methods[0].name, "getById");
        assert_eq!(names.classes.len(), 1);

        let communication = r#"<config><topic name="acme.export" request="string"><handler name="acmeExport" type="Acme\Shop\Model\Export" method="process"/></topic></config>"#;
        let names = read_xml_names(XmlKind::Communication, communication);
        assert_eq!(names.methods[0].class, "Acme\\Shop\\Model\\Export");
        assert_eq!(names.methods[0].name, "process");
    }

    #[test]
    fn class_positions_of_the_other_files() {
        let layout = r#"<page><body>
    <block class="Acme\Shop\Block\Cart" name="acme.cart">
        <arguments>
            <argument name="view_model" xsi:type="object">Acme\Shop\ViewModel\Cart</argument>
            <argument name="label" xsi:type="string">Acme\Shop\Not\A\Class</argument>
        </arguments>
    </block>
</body></page>"#;
        let names: Vec<String> = read_xml_names(XmlKind::Layout, layout)
            .classes
            .into_iter()
            .map(|class| class.name)
            .collect();
        assert_eq!(
            names,
            vec!["Acme\\Shop\\Block\\Cart", "Acme\\Shop\\ViewModel\\Cart"]
        );

        let queue = r#"<config><consumer name="acme" queue="acme" handler="Acme\Shop\Model\Consumer::process"/></config>"#;
        assert_eq!(
            classes(&read_xml_names(XmlKind::Queue, queue)),
            vec![site(queue, "Acme\\Shop\\Model\\Consumer")]
        );

        let system = r#"<config><system><section id="acme"><group id="g"><field id="f"><source_model>Magento\Config\Model\Config\Source\Yesno</source_model><label>Acme\Shop\Label</label></field></group></section></system></config>"#;
        assert_eq!(
            classes(&read_xml_names(XmlKind::System, system)),
            vec![site(
                system,
                "Magento\\Config\\Model\\Config\\Source\\Yesno"
            )]
        );

        let attributes = r#"<config><extension_attributes for="Acme\Shop\Api\Data\CartInterface"><attribute code="note" type="string"/><attribute code="items" type="Acme\Shop\Api\Data\ItemInterface[]"/></extension_attributes></config>"#;
        assert_eq!(
            classes(&read_xml_names(XmlKind::ExtensionAttributes, attributes)),
            vec![
                site(attributes, "Acme\\Shop\\Api\\Data\\CartInterface"),
                site(attributes, "Acme\\Shop\\Api\\Data\\ItemInterface"),
            ]
        );
    }

    #[test]
    fn di_objects_are_left_to_the_di_document() {
        let di = r#"<config>
    <preference for="Acme\Shop\Api\CartInterface" type="Acme\Shop\Model\Cart"/>
    <virtualType name="acmeLogger" type="Magento\Framework\Logger\Monolog"/>
    <type name="Acme\Shop\Model\Cart">
        <arguments><argument name="logger" xsi:type="object">acmeLogger</argument></arguments>
        <plugin name="limit" type="Acme\Shop\Plugin\Limit"/>
    </type>
</config>"#;
        let names: Vec<String> = read_xml_names(XmlKind::Di, di)
            .classes
            .into_iter()
            .map(|class| class.name)
            .collect();
        assert_eq!(
            names,
            vec![
                "Acme\\Shop\\Api\\CartInterface",
                "Acme\\Shop\\Model\\Cart",
                "Magento\\Framework\\Logger\\Monolog",
                "Acme\\Shop\\Model\\Cart",
                "Acme\\Shop\\Plugin\\Limit",
            ]
        );
    }

    #[test]
    fn graphql_resolvers_have_their_backslashes_doubled() {
        let schema = r#"type Query {
    acmeCart(id: Int): Cart @resolver(class: "\\Acme\\Shop\\Model\\Resolver\\Cart") @doc(description: "class: not a class")
    other: Cart @resolver(class:"Acme\\Shop\\Model\\Resolver\\Other")
}"#;
        let names = read_xml_names(XmlKind::GraphQl, schema);
        let written = "Acme\\\\Shop\\\\Model\\\\Resolver\\\\Cart";
        let start = schema.find(written).unwrap();
        assert_eq!(
            classes(&names),
            vec![
                (
                    "Acme\\Shop\\Model\\Resolver\\Cart".to_string(),
                    start,
                    start + written.len()
                ),
                (
                    "Acme\\Shop\\Model\\Resolver\\Other".to_string(),
                    schema
                        .find("Acme\\\\Shop\\\\Model\\\\Resolver\\\\Other")
                        .unwrap(),
                    schema.find("Other\")").unwrap() + "Other".len()
                ),
            ]
        );
    }

    #[test]
    fn class_names_are_typed_where_they_are_read() {
        // `|` marks the cursor; the start is where the name begins.
        let start = |kind: XmlKind, typed: &str| {
            let cursor = typed.find('|').unwrap();
            let content = typed.replace('|', "");
            class_typing_start(kind, &content, cursor)
        };
        let events = r#"<config><event name="e"><observer name="o" instance="Acme\Shop\Obs|"/></event></config>"#;
        assert_eq!(
            start(XmlKind::Events, events),
            Some(events.find("Acme").unwrap())
        );
        assert_eq!(
            start(
                XmlKind::Events,
                r#"<config><event name="e"><observer name="ob|" instance=""/></event></config>"#
            ),
            None
        );
        let cron = r#"<config><group id="default"><job name="j" instance="|" method="execute"/></group></config>"#;
        assert_eq!(start(XmlKind::Crontab, cron), Some(cron.find('|').unwrap()));
        let system = "<field id=\"f\">\n    <source_model>Magento\\Config|</source_model>";
        assert_eq!(
            start(XmlKind::System, system),
            Some(system.find("Magento").unwrap())
        );
        let layout = r#"<arguments><argument name="a" xsi:type="object">Acme\|</argument><argument name="b" xsi:type="string">Acme\</argument></arguments>"#;
        assert_eq!(
            start(XmlKind::Layout, layout),
            Some(layout.find("Acme").unwrap())
        );
        let label = r#"<argument name="b" xsi:type="string">Acme\|</argument>"#;
        assert_eq!(start(XmlKind::Layout, label), None);
        // The method part of a queue handler is not a class.
        let queue = r#"<consumer name="c" handler="Acme\Shop\Model\Consumer::pro|"/>"#;
        assert_eq!(start(XmlKind::Queue, queue), None);
        // A `di.xml` finds its own sites.
        assert_eq!(start(XmlKind::Di, r#"<preference for="Acme|"/>"#), None);
        // A file whose format is not read, once a namespace is typed.
        assert_eq!(start(XmlKind::Other, r#"<indexer id="acme|"#), None);
        let attribute = r#"<indexer id="acme" class="Acme\Shop\|"#;
        assert_eq!(
            start(XmlKind::Other, attribute),
            Some(attribute.find("Acme").unwrap())
        );
        let text = "<payment>\n    <model>Acme\\|";
        assert_eq!(
            start(XmlKind::Other, text),
            Some(text.find("Acme").unwrap())
        );

        let schema = "type Query {\n    cart: Cart @resolver(class: \"\\\\Acme\\\\Sh|\") @doc(description: \"x\")\n}";
        assert_eq!(
            start(XmlKind::GraphQl, schema),
            Some(schema.find("\\\\Acme").unwrap())
        );
        let description = "    cart: Cart @resolver(class: \"A\") @doc(description: \"x|\")";
        assert_eq!(start(XmlKind::GraphQl, description), None);
    }

    #[test]
    fn methods_and_unqualified_names_get_spans() {
        let xml = r#"<config><group id="default"><job name="a" instance="acmeCleanup" method="run"/></group></config>"#;
        let spans = xml_name_spans(XmlKind::Crontab, xml);
        assert_eq!(spans.len(), 2);
        assert!(matches!(
            &spans[0].kind,
            SymbolKind::MemberAccess { member_name, .. } if member_name.as_str() == "run"
        ));
        assert!(matches!(
            &spans[1].kind,
            SymbolKind::ClassReference { name, .. } if name.as_str() == "acmeCleanup"
        ));
    }
}

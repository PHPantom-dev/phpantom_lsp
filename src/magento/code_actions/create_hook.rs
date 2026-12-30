//! "Create plugin" and "Create observer" for Magento: write the class that
//! hooks into another module and register it, in a module of the project's
//! own: the one the file is in, or, in a package's file, each of them.
//!
//! On a call to a method Magento intercepts, or on its declaration, offer a
//! `before`, `after`, and `around` plugin: a class in the module's `Plugin`
//! namespace whose method takes what Magento passes it (the subject, then
//! `$result` for `after` or `callable $proceed` for `around`, then the
//! method's own parameters), registered on the class the call is made on
//! in the module's `etc/di.xml`.  On an event name, offer an observer: a
//! class in the module's `Observer` namespace implementing
//! `ObserverInterface`, attached to the event in the module's
//! `etc/events.xml`.  Either file is created when the module has none.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::hover::MemberKindForOrigin;
use crate::magento::Module;
use crate::magento::plugins::{PluginKind, not_intercepted};
use crate::php_type::PhpType;
use crate::symbol_map::{StringKeyKind, SymbolKind};
use crate::types::{ClassInfo, ClassLikeKind, MethodInfo};

const OBSERVER: &str = "Magento\\Framework\\Event\\Observer";
const OBSERVER_INTERFACE: &str = "Magento\\Framework\\Event\\ObserverInterface";

pub(super) const DI_SCHEMA: &str = "urn:magento:framework:ObjectManager/etc/config.xsd";
const EVENTS_SCHEMA: &str = "urn:magento:framework:Event/etc/events.xsd";

/// A method a plugin can intercept: the class it is registered on, the
/// method as that class has it, and the class declaring the method, whose
/// file the method's parameter defaults are written in.
struct Interception {
    subject: Arc<ClassInfo>,
    method: MethodInfo,
    declaring: Arc<ClassInfo>,
}

/// A class to create in a module, and the XML that registers it.
pub(super) struct NewHook {
    pub(super) class_path: PathBuf,
    pub(super) source: String,
    /// Where in `source` to open the new file.
    pub(super) open_at: Position,
    pub(super) xml_path: PathBuf,
    /// The XML file's text, when it does not exist yet.
    pub(super) xml_new: Option<String>,
    /// The edit to the XML file, when it exists.
    pub(super) xml_edit: Option<TextEdit>,
    /// Edits to other files the registration needs.
    pub(super) also: Vec<(PathBuf, TextEdit)>,
}

impl Backend {
    /// Offer to create a `before`, `after`, or `around` plugin for the
    /// method called or declared at the cursor.
    pub(crate) fn collect_create_magento_plugin_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() || !self.caps().file_create {
            return;
        }
        let interceptions = self.interceptions_at(uri, content, params);
        if interceptions.is_empty() {
            return;
        }
        let (modules, named) = self.hook_modules(uri);
        for interception in &interceptions {
            for module in &modules {
                for kind in [PluginKind::Before, PluginKind::After, PluginKind::Around] {
                    let Some(hook) = self.plugin_hook(module, interception, kind, content) else {
                        continue;
                    };
                    let title = format!(
                        "Create {} plugin for {}::{}(){}",
                        kind_word(kind),
                        crate::util::short_name(&interception.subject.fqn()),
                        interception.method.name,
                        in_module(module, named)
                    );
                    if let Some(action) = self.hook_action(title, hook) {
                        out.push(action);
                    }
                }
            }
        }
    }

    /// Offer to create an observer of the event whose name is at the
    /// cursor.
    pub(crate) fn collect_create_magento_observer_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() || !self.caps().file_create {
            return;
        }
        let Some(event) = self.magento_event_name_at(uri, content, params) else {
            return;
        };
        let strict_types = !uri.ends_with(".php") || has_strict_types(content);
        let (modules, named) = self.hook_modules(uri);
        for module in &modules {
            let Some(hook) = self.observer_hook(module, &event, strict_types) else {
                continue;
            };
            let title = format!("Create observer for {event}{}", in_module(module, named));
            if let Some(action) = self.hook_action(title, hook) {
                out.push(action);
            }
        }
    }

    /// The module of the project's own that holds the file `uri`.  A module
    /// Composer installed is not one to write to.
    pub(super) fn project_module_at(&self, uri: &str) -> Option<Module> {
        let path = crate::util::uri_to_path(uri)?;
        let components = self.magento_components();
        let module = components.module_at(&path)?;
        self.is_project_module(module).then(|| module.clone())
    }

    fn is_project_module(&self, module: &Module) -> bool {
        self.package_info_for_path(&module.dir).0 == crate::ClassCompletionOrigin::Project
    }

    /// The modules a plugin, an observer, or a preference created from the
    /// file `uri` can go in: the project's module holding the file, or each
    /// of the project's modules when the file is in none of them, such as
    /// a package's.  The second is whether there is a choice, which the
    /// action's title then names.
    pub(super) fn hook_modules(&self, uri: &str) -> (Vec<Module>, bool) {
        if let Some(module) = self.project_module_at(uri) {
            return (vec![module], false);
        }
        let components = self.magento_components();
        let modules = components
            .modules()
            .iter()
            .filter(|module| self.is_project_module(module))
            .cloned()
            .collect();
        (modules, true)
    }

    /// The name of the event the cursor is on.  A `dispatch()` call's is
    /// a key behind a typed receiver, which only the full lookup finds.
    fn magento_event_name_at(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
    ) -> Option<String> {
        match self
            .lookup_symbol_at_position(uri, content, params.range.start)?
            .kind
        {
            SymbolKind::StringKey {
                kind: StringKeyKind::MagentoEvent,
                key,
                ..
            } if !key.is_empty() => Some(key),
            _ => None,
        }
    }

    /// The methods a plugin could intercept at the cursor: the one a call
    /// reaches on each class its subject can be, or the one declared there.
    fn interceptions_at(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
    ) -> Vec<Interception> {
        let Some(symbol_map) = self.symbol_map_for(uri) else {
            return Vec::new();
        };
        let cursor =
            crate::text_position::position_to_byte_offset(content, params.range.start) as u32;
        let Some(span) = symbol_map.spans.iter().find(|span| {
            span.start <= cursor
                && cursor <= span.end
                && matches!(
                    span.kind,
                    SymbolKind::MemberAccess {
                        is_static: false,
                        is_method_call: true,
                        ..
                    } | SymbolKind::MemberDeclaration {
                        is_static: false,
                        is_method: true,
                        ..
                    }
                )
        }) else {
            return Vec::new();
        };
        let ctx = self.file_context(uri);
        let (method, subjects): (&str, Vec<Arc<ClassInfo>>) = match &span.kind {
            SymbolKind::MemberDeclaration { name, .. } => {
                let Some(class) =
                    crate::class_lookup::find_class_at_offset(&ctx.classes, span.start).and_then(
                        |found| {
                            ctx.classes
                                .iter()
                                .find(|class| std::ptr::eq(class.as_ref(), found))
                                .cloned()
                        },
                    )
                else {
                    return Vec::new();
                };
                (name.as_str(), vec![class])
            }
            SymbolKind::MemberAccess {
                subject_text,
                member_name,
                docblock_ref,
                ..
            } if !docblock_ref.is_reference() => {
                let Some(source) = symbol_map.source(content) else {
                    return Vec::new();
                };
                let mut subjects: Vec<Arc<ClassInfo>> = Vec::new();
                for fqn in self.resolve_subject_to_fqns(
                    subject_text.as_str(source),
                    false,
                    &ctx,
                    span.start,
                    content,
                ) {
                    if let Some(class) = self.find_or_load_class(&fqn)
                        && !subjects.iter().any(|known| known.fqn() == class.fqn())
                    {
                        subjects.push(class);
                    }
                }
                (member_name.as_str(), subjects)
            }
            _ => return Vec::new(),
        };

        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let mut out = Vec::new();
        for subject in subjects {
            // Magento cannot extend a final class with its interceptor, and
            // a trait or an enum is no type the object manager builds.
            if !matches!(
                subject.kind,
                ClassLikeKind::Class | ClassLikeKind::Interface
            ) || subject.kind == ClassLikeKind::Class && subject.is_final
            {
                continue;
            }
            let merged = crate::virtual_members::resolve_class_fully_cached(
                &subject,
                &class_loader,
                &self.resolved_class_cache,
            );
            let Some(found) = merged.methods.iter().find(|candidate| {
                !candidate.is_virtual && candidate.name.eq_ignore_ascii_case(method)
            }) else {
                continue;
            };
            if not_intercepted(found).is_some() {
                continue;
            }
            let declaring = crate::hover::find_declaring_class(
                &subject,
                &found.name,
                &MemberKindForOrigin::Method,
                &class_loader,
            );
            out.push(Interception {
                subject,
                method: MethodInfo::clone(found),
                declaring,
            });
        }
        out
    }

    /// The plugin of `kind` for `interception`, in `module`.
    fn plugin_hook(
        &self,
        module: &Module,
        interception: &Interception,
        kind: PluginKind,
        content: &str,
    ) -> Option<NewHook> {
        let subject = interception.subject.fqn().to_string();
        let method = &interception.method;
        let subject_short = crate::util::short_name(&subject);
        let base = format!(
            "{}{}Plugin",
            subject_short
                .strip_suffix("Interface")
                .filter(|rest| !rest.is_empty())
                .unwrap_or(subject_short),
            upper_first(&method.name)
        );
        let (class_name, class_path) = free_class_file(&module.dir.join("Plugin"), &base)?;
        let namespace = self.hook_namespace(module, "Plugin", &class_path);
        let class_fqn = format!("{namespace}\\{class_name}");

        let declaring = interception.declaring.fqn().to_string();
        let origin = self.origin_scope(&interception.declaring, method);
        let mut names = NameWriter::new(&namespace, &class_name);
        let relative = |ty: &PhpType| {
            let subs = HashMap::from([
                (
                    "self".to_string(),
                    PhpType::named(crate::atom::atom(&declaring)),
                ),
                (
                    "static".to_string(),
                    PhpType::named(crate::atom::atom(&subject)),
                ),
            ]);
            let ty = ty.substitute(&subs);
            (!crate::magento::plugins::is_relative(&ty)).then_some(ty)
        };

        let (parameters, arguments) = written_parameters(method, &origin, &mut names, &relative);

        // What the intercepted method returns, as a native hint.  `void`
        // and `never` are left to the bodies below.
        let returned = method.native_return_type.as_ref();
        let is_void = returned.is_some_and(|ty| ty.is_void());
        let result_hint = returned
            .filter(|ty| !ty.is_void() && !ty.to_string().eq_ignore_ascii_case("never"))
            .and_then(relative)
            .map(|ty| names.write(&ty));

        let subject_param = format!("{} $subject", names.write_class(&subject));
        let method_name = format!("{}{}", kind_word(kind), upper_first(&method.name));
        let mut signature = vec![subject_param];
        let (return_hint, body) = match kind {
            PluginKind::Before => (Some("?array".to_string()), "return null;".to_string()),
            PluginKind::After => {
                signature.push(match &result_hint {
                    Some(hint) => format!("{hint} $result"),
                    None => "$result".to_string(),
                });
                if is_void {
                    (Some("void".to_string()), String::new())
                } else {
                    (result_hint.clone(), "return $result;".to_string())
                }
            }
            PluginKind::Around => {
                signature.push("callable $proceed".to_string());
                let call = format!("$proceed({})", arguments.join(", "));
                if is_void {
                    (Some("void".to_string()), format!("{call};"))
                } else {
                    (result_hint.clone(), format!("return {call};"))
                }
            }
        };
        signature.extend(parameters);

        let indent = "    ";
        let mut members = format!(
            "{indent}public function {method_name}({}){}\n{indent}{{\n",
            signature.join(", "),
            return_hint
                .map(|hint| format!(": {hint}"))
                .unwrap_or_default()
        );
        if !body.is_empty() {
            members.push_str(&format!("{indent}{indent}{body}\n"));
        }
        members.push_str(&format!("{indent}}}\n"));
        let source = render_class(
            &namespace,
            &class_name,
            None,
            &names,
            &members,
            has_strict_types(content),
        );
        let open_at = position_of(
            &source,
            &format!("function {method_name}("),
            "function ".len(),
        );

        let config = self.magento_di();
        let taken: Vec<&str> = config
            .plugins_on(&subject)
            .map(|plugin| plugin.name.as_str())
            .collect();
        let plugin_name = free_xml_name(
            &format!("{}_{}", snake(&module.name), snake(&class_name)),
            &taken,
        );
        let child = format!(
            "<plugin name=\"{}\" type=\"{}\"/>",
            xml_escape(&plugin_name),
            xml_escape(&class_fqn)
        );
        drop(config);
        let xml_path = module.dir.join("etc").join("di.xml");
        let (xml_new, xml_edit) =
            self.registration_edit(&xml_path, DI_SCHEMA, Some(("type", &subject)), &child)?;
        Some(NewHook {
            class_path,
            source,
            open_at,
            xml_path,
            xml_new,
            xml_edit,
            also: Vec::new(),
        })
    }

    /// The observer of `event`, in `module`.
    fn observer_hook(&self, module: &Module, event: &str, strict_types: bool) -> Option<NewHook> {
        let base: String = event
            .split(|c: char| !c.is_ascii_alphanumeric())
            .map(upper_first)
            .collect();
        if !base.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        let (class_name, class_path) = free_class_file(&module.dir.join("Observer"), &base)?;
        let namespace = self.hook_namespace(module, "Observer", &class_path);
        let class_fqn = format!("{namespace}\\{class_name}");
        let mut names = NameWriter::new(&namespace, &class_name);
        let interface = names.write_class(OBSERVER_INTERFACE);
        let observer = names.write_class(OBSERVER);
        let members =
            format!("    public function execute({observer} $observer): void\n    {{\n    }}\n");
        let source = render_class(
            &namespace,
            &class_name,
            Some(&format!("implements {interface}")),
            &names,
            &members,
            strict_types,
        );
        let open_at = position_of(&source, "function execute(", "function ".len());
        let child = format!(
            "<observer name=\"{}\" instance=\"{}\"/>",
            xml_escape(&format!("{}_{}", snake(&module.name), snake(&class_name))),
            xml_escape(&class_fqn)
        );
        let xml_path = module
            .dir
            .join("etc")
            .join(crate::magento::events::EVENTS_FILE);
        let (xml_new, xml_edit) =
            self.registration_edit(&xml_path, EVENTS_SCHEMA, Some(("event", event)), &child)?;
        Some(NewHook {
            class_path,
            source,
            open_at,
            xml_path,
            xml_new,
            xml_edit,
            also: Vec::new(),
        })
    }

    /// The namespace of a class created at `path` in `module`'s `folder`:
    /// the one Composer's PSR-4 mapping gives the file, or else the one
    /// Magento's naming gives the module (`Vendor_Module` is
    /// `Vendor\Module`).
    pub(super) fn hook_namespace(&self, module: &Module, folder: &str, path: &Path) -> String {
        let root = self.workspace_root().read().clone();
        let mapped = root.and_then(|root| {
            let mappings = self.psr4_mappings().read();
            crate::composer::resolve_namespace_from_path(&mappings, &root, path)
        });
        match mapped {
            Some((Some(namespace), _)) => namespace,
            _ => format!("{}\\{folder}", module.name.replace('_', "\\")),
        }
    }

    /// The file `xml_path` registering a class with `child`, in the
    /// `<container name="owner">` of `owner` or else in the root: the
    /// file's text when it does not exist, or the edit that adds it.
    /// `None` when the existing file has no `<config>` to add it to.
    pub(super) fn registration_edit(
        &self,
        xml_path: &Path,
        schema: &str,
        owner: Option<(&str, &str)>,
        child: &str,
    ) -> Option<(Option<String>, Option<TextEdit>)> {
        match self.xml_at_path(xml_path) {
            Some(content) => {
                let edit = registration_in(&content, owner, child)?;
                Some((None, Some(edit)))
            }
            None => {
                let body = match owner {
                    Some((container, owner)) => format!(
                        "    <{container} name=\"{}\">\n        {child}\n    </{container}>\n",
                        xml_escape(owner)
                    ),
                    None => format!("    {child}\n"),
                };
                Some((
                    Some(format!(
                        "<?xml version=\"1.0\"?>\n<config xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"{schema}\">\n{body}</config>\n"
                    )),
                    None,
                ))
            }
        }
    }

    /// The text of the XML file at `path`: its open buffer's, else what is
    /// on disk.
    pub(super) fn xml_at_path(&self, path: &Path) -> Option<String> {
        self.open_buffer_at_path(path)
            .map(|buffer| buffer.to_string())
            .or_else(|| std::fs::read_to_string(path).ok())
    }

    /// The code action creating `hook`'s class and registering it, which
    /// opens the new class.
    pub(super) fn hook_action(&self, title: String, hook: NewHook) -> Option<CodeActionResponse> {
        let class_uri = crate::util::path_to_url(&hook.class_path)?;
        let xml_uri = crate::util::path_to_url(&hook.xml_path)?;
        let create = |uri: &Uri| {
            DocumentChange::CreateFile(CreateFile {
                uri: uri.clone(),
                options: Some(CreateFileOptions {
                    overwrite: Some(false),
                    ignore_if_exists: Some(true),
                }),
                annotation_id: None,
            })
        };
        let whole = |text: String| TextEdit {
            range: Range::default(),
            new_text: text,
        };
        let mut ops = vec![create(&class_uri)];
        let mut edits = vec![(class_uri.clone(), vec![whole(hook.source)])];
        if let Some(text) = hook.xml_new {
            ops.push(create(&xml_uri));
            edits.push((xml_uri, vec![whole(text)]));
        } else if let Some(edit) = hook.xml_edit {
            edits.push((xml_uri, vec![edit]));
        }
        for (path, edit) in hook.also {
            edits.push((crate::util::path_to_url(&path)?, vec![edit]));
        }
        Some(CodeActionResponse::CodeAction(CodeAction {
            title,
            kind: Some(CodeActionKind::Refactor),
            diagnostics: None,
            edit: Some(crate::code_actions::document_changes_edit(ops, edits)),
            command: Some(self.build_code_lens_command(
                "Open the new class".to_string(),
                class_uri,
                hook.open_at,
            )),
            is_preferred: None,
            disabled: None,
            data: None,
            tags: None,
        }))
    }

    /// How the names written in the signature of `method`, declared in
    /// `declaring`, read.
    pub(super) fn origin_scope(&self, declaring: &ClassInfo, method: &MethodInfo) -> OriginScope {
        // A file loaded on demand has no parse state, so its imports are
        // read from its source.
        let block = self
            .class_declaration_uri(&declaring.fqn())
            .and_then(|uri| {
                let content = self.get_file_content_arc(&uri)?;
                Some(self.import_block_in(&uri, &content, method.name_offset as usize))
            });
        let (use_map, namespace) = match block {
            Some(block) => (block.use_map, block.namespace),
            None => (
                HashMap::new(),
                declaring
                    .file_namespace
                    .map(|namespace| namespace.to_string()),
            ),
        };
        OriginScope {
            use_map,
            namespace,
            declaring: declaring.fqn().to_string(),
            parent: declaring.parent_class.map(|parent| parent.to_string()),
        }
    }
}

/// The end of an action's title naming `module`, when there is a choice of
/// module.
pub(super) fn in_module(module: &Module, named: bool) -> String {
    if named {
        format!(" in {}", module.name)
    } else {
        String::new()
    }
}

/// The `before`, `after`, or `around` of a plugin method's name.
fn kind_word(kind: PluginKind) -> &'static str {
    match kind {
        PluginKind::Before => "before",
        PluginKind::After => "after",
        PluginKind::Around => "around",
    }
}

pub(super) fn upper_first(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// `name` in `snake_case`: `Acme_Shop` is `acme_shop` and
/// `QuoteAddProductPlugin` is `quote_add_product_plugin`.
fn snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let mut previous_lower = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            if previous_lower {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
            previous_lower = false;
        } else if c.is_ascii_alphanumeric() {
            out.push(c);
            previous_lower = true;
        } else {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            previous_lower = false;
        }
    }
    out
}

/// The first of `base`, `base2`, `base3`, … with no file in `dir`, and
/// that file.
pub(super) fn free_class_file(dir: &Path, base: &str) -> Option<(String, PathBuf)> {
    (1..100).find_map(|n| {
        let name = if n == 1 {
            base.to_string()
        } else {
            format!("{base}{n}")
        };
        let path = dir.join(format!("{name}.php"));
        (!path.exists()).then_some((name, path))
    })
}

/// The first of `base`, `base_2`, … not among `taken`.
fn free_xml_name(base: &str, taken: &[&str]) -> String {
    let mut name = base.to_string();
    let mut n = 1;
    while taken.contains(&name.as_str()) {
        n += 1;
        name = format!("{base}_{n}");
    }
    name
}

pub(super) fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(super) fn has_strict_types(content: &str) -> bool {
    content.split("declare").skip(1).take(3).any(|rest| {
        let compact: String = rest
            .chars()
            .take(40)
            .filter(|c| !c.is_whitespace())
            .collect();
        compact.starts_with("(strict_types=1)")
    })
}

/// The position `skip` bytes past where `needle` is in `source`.
pub(super) fn position_of(source: &str, needle: &str, skip: usize) -> Position {
    let offset = source.find(needle).map_or(0, |at| at + skip);
    crate::text_position::offset_to_position(source, offset)
}

/// The edit to `content`, an XML configuration, that adds `child` to the
/// `<container>` of the root element named `owner`, or a new one of those
/// at the end of the root.  With no owner, `child` goes at the end of the
/// root.
fn registration_in(content: &str, owner: Option<(&str, &str)>, child: &str) -> Option<TextEdit> {
    use crate::xml::{XmlEvent, read};

    let unit = indent_unit(content);
    let Some((container, owner)) = owner else {
        return root_insertion(content, format!("{unit}{child}\n"));
    };
    let mut depth = 0usize;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                if depth == 1
                    && !element.is_empty
                    && element.name() == container
                    && element
                        .attribute(&["name"])
                        .is_some_and(|name| crate::magento::di::di_name(name.value.trim()) == owner)
                {
                    let indent = crate::code_actions::indent_of_line_at(content, element.start());
                    let at = element.end();
                    return Some(insert_at(content, at, format!("\n{indent}{unit}{child}")));
                }
                if !element.is_empty {
                    depth += 1;
                }
            }
            XmlEvent::End(_) => depth = depth.saturating_sub(1),
            XmlEvent::Text(_) => {}
        }
    }

    let block = format!(
        "{unit}<{container} name=\"{}\">\n{unit}{unit}{child}\n{unit}</{container}>\n",
        xml_escape(owner)
    );
    root_insertion(content, block)
}

/// The edit to `content`, an XML configuration, that adds the lines
/// `block` at the end of its root.
pub(super) fn root_insertion(content: &str, block: String) -> Option<TextEdit> {
    root_insertion_in(content, "config", block)
}

/// The edit to `content`, an XML file whose root element is `root`, that
/// adds the lines `block` at the end of the root.
pub(super) fn root_insertion_in(content: &str, root: &str, block: String) -> Option<TextEdit> {
    let close = content.rfind(&format!("</{root}>"))?;
    let line_start = content[..close].rfind('\n').map_or(0, |at| at + 1);
    if content[line_start..close].trim().is_empty() {
        Some(insert_at(content, line_start, block))
    } else {
        Some(insert_at(content, close, format!("\n{block}")))
    }
}

/// The indentation one level of `content`'s elements is written with.
pub(super) fn indent_unit(content: &str) -> &str {
    content
        .lines()
        .find_map(|line| {
            let trimmed = line.trim_start();
            let indent = &line[..line.len() - trimmed.len()];
            (!indent.is_empty() && trimmed.starts_with('<')).then_some(indent)
        })
        .unwrap_or("    ")
}

pub(super) fn insert_at(content: &str, offset: usize, text: String) -> TextEdit {
    let position = crate::text_position::offset_to_position(content, offset);
    TextEdit {
        range: Range::new(position, position),
        new_text: text,
    }
}

/// Write the new class file.
pub(super) fn render_class(
    namespace: &str,
    class_name: &str,
    heritage: Option<&str>,
    names: &NameWriter,
    members: &str,
    strict_types: bool,
) -> String {
    let mut source = String::from("<?php\n\n");
    if strict_types {
        source.push_str("declare(strict_types=1);\n\n");
    }
    source.push_str(&format!("namespace {namespace};\n\n"));
    let imports = names.imports();
    if !imports.is_empty() {
        for fqn in imports {
            source.push_str(&format!("use {fqn};\n"));
        }
        source.push('\n');
    }
    source.push_str(&format!("class {class_name}"));
    if let Some(heritage) = heritage {
        source.push_str(&format!(" {heritage}"));
    }
    source.push_str(&format!("\n{{\n{members}}}\n"));
    source
}

/// Writes class names in a new file, importing each it can: one in the
/// file's own namespace needs no import, and a short name already taken
/// (by the class itself or another import) is written fully qualified.
pub(super) struct NameWriter {
    namespace: Option<String>,
    class_name: String,
    /// Short name to FQN.
    use_map: HashMap<String, String>,
}

impl NameWriter {
    pub(super) fn new(namespace: &str, class_name: &str) -> Self {
        Self {
            namespace: Some(namespace.to_string()),
            class_name: class_name.to_string(),
            use_map: HashMap::new(),
        }
    }

    /// The name to write for the class `fqn`.
    pub(super) fn write_class(&mut self, fqn: &str) -> String {
        let fqn = fqn.trim_start_matches('\\');
        let short = crate::util::short_name(fqn);
        let in_namespace = self.namespace.as_deref().is_some_and(|namespace| {
            fqn.strip_suffix(short)
                .and_then(|rest| rest.strip_suffix('\\'))
                == Some(namespace)
        });
        if !in_namespace
            && fqn.contains('\\')
            && !short.eq_ignore_ascii_case(&self.class_name)
            && !self
                .use_map
                .iter()
                .any(|(known, known_fqn)| known.eq_ignore_ascii_case(short) && known_fqn != fqn)
        {
            self.use_map.insert(short.to_string(), fqn.to_string());
        }
        crate::names::shorten_class_fqn(fqn, &self.use_map, &self.namespace)
    }

    /// `ty`, whose names are resolved, as written in the file.
    pub(super) fn write(&mut self, ty: &PhpType) -> String {
        // Register every class name first, so the type is written with
        // the imports it needs.
        let names: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
        let _ = ty.resolve_names(&|name| {
            names.borrow_mut().push(name.to_string());
            name.to_string()
        });
        for name in names.into_inner() {
            self.write_class(&name);
        }
        ty.resolve_names(&|name| {
            crate::names::shorten_class_fqn(name, &self.use_map, &self.namespace)
        })
        .to_string()
    }

    /// The FQNs to import, sorted.
    pub(super) fn imports(&self) -> Vec<&str> {
        let mut imports: Vec<&str> = self.use_map.values().map(String::as_str).collect();
        imports.sort_unstable();
        imports
    }
}

/// `method`'s parameters as a new file writes them, each native hint as
/// `hint` gives it (dropped when `None`), and the arguments that pass them
/// on.  `origin` is where the method was declared.
pub(super) fn written_parameters(
    method: &MethodInfo,
    origin: &OriginScope,
    names: &mut NameWriter,
    hint: &dyn Fn(&PhpType) -> Option<PhpType>,
) -> (Vec<String>, Vec<String>) {
    let mut parameters: Vec<String> = Vec::new();
    let mut arguments: Vec<String> = Vec::new();
    for parameter in method.native_parameters() {
        let mut text = String::new();
        if let Some(hint) = parameter.native_type_hint.as_ref().and_then(hint) {
            text.push_str(&names.write(&hint));
            text.push(' ');
        }
        if parameter.is_reference {
            text.push('&');
        }
        let variable = format!("${}", parameter.name.trim_start_matches('$'));
        if parameter.is_variadic {
            text.push_str("...");
            arguments.push(format!("...{variable}"));
        } else {
            arguments.push(variable.clone());
        }
        text.push_str(&variable);
        if let Some(default) = &parameter.default_value {
            text.push_str(" = ");
            text.push_str(&origin.requalify(default, names));
        }
        parameters.push(text);
    }
    (parameters, arguments)
}

/// Where an intercepted method's signature was written: the file of the
/// class declaring it, whose imports and namespace its names read through.
pub(super) struct OriginScope {
    use_map: HashMap<String, String>,
    namespace: Option<String>,
    declaring: String,
    parent: Option<String>,
}

impl OriginScope {
    /// `default` as written in the new file: each class name before a `::`
    /// resolved where it was written and written again for the new file.
    /// The rest (literals, global constants) reads the same anywhere.
    fn requalify(&self, default: &str, names: &mut NameWriter) -> String {
        let bytes = default.as_bytes();
        let mut out = String::with_capacity(default.len());
        let mut at = 0;
        while at < bytes.len() {
            let c = bytes[at];
            if c == b'\'' || c == b'"' {
                let start = at;
                at += 1;
                while at < bytes.len() && bytes[at] != c {
                    if bytes[at] == b'\\' {
                        at += 1;
                    }
                    at += 1;
                }
                at = (at + 1).min(bytes.len());
                out.push_str(&default[start..at]);
            } else if c.is_ascii_alphabetic() || c == b'_' || c == b'\\' {
                let start = at;
                while at < bytes.len()
                    && (bytes[at].is_ascii_alphanumeric()
                        || bytes[at] == b'_'
                        || bytes[at] == b'\\')
                {
                    at += 1;
                }
                let word = &default[start..at];
                let is_class = default[at..].trim_start().starts_with("::")
                    && (start == 0 || bytes[start - 1] != b'$');
                if is_class {
                    out.push_str(&self.class_text(word, names));
                } else {
                    out.push_str(word);
                }
            } else {
                // A multi-byte character is copied whole.
                let len = default[at..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&default[at..at + len]);
                at += len;
            }
        }
        out
    }

    fn class_text(&self, written: &str, names: &mut NameWriter) -> String {
        let fqn = if written.eq_ignore_ascii_case("self") || written.eq_ignore_ascii_case("static")
        {
            self.declaring.clone()
        } else if written.eq_ignore_ascii_case("parent") {
            match &self.parent {
                Some(parent) => parent.clone(),
                None => return written.to_string(),
            }
        } else {
            crate::names::resolve_to_fqn(written, &self.use_map, &self.namespace)
        };
        names.write_class(&fqn)
    }
}

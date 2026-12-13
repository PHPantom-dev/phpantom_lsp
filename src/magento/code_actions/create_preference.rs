//! "Create preference" for Magento: replace a class or an interface with a
//! class in one of the project's own modules, registered with
//! `<preference for="…" type="…"/>` in the module's `etc/di.xml`.
//!
//! Offered on a class or interface name in PHP and in `di.xml`, in the
//! project's module the file is in, or, in a package's file, once for each
//! of the project's modules.  The new class extends the class, or
//! implements the interface, with stubs of the methods it has to
//! implement.  Of the global preferences of one name, the one the module
//! Magento loads last declares wins, so when the module declaring the
//! preference in effect loads after the chosen one, it is added to the
//! chosen module's `<sequence>`.  A module that declares the preference in
//! effect itself has its preference's `type` changed instead.

use std::collections::HashSet;
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::hover::MemberKindForOrigin;
use crate::magento::code_actions::add_view_model::close_empty;
use crate::magento::code_actions::create_hook::{
    DI_SCHEMA, NameWriter, NewHook, OriginScope, free_class_file, has_strict_types, in_module,
    indent_unit, insert_at, position_of, render_class, written_parameters, xml_escape,
};
use crate::magento::di::{Sequences, di_name, is_di_uri, load_order};
use crate::magento::{MagentoComponents, Module};
use crate::php_type::PhpType;
use crate::symbol_map::SymbolKind;
use crate::types::{ClassInfo, ClassLikeKind, MethodInfo, Visibility};
use crate::xml::{XmlEvent, read};

/// How the preference is registered in the chosen module.
enum Registration {
    /// A new `<preference>` in the module's `di.xml`, and the module that
    /// declares the preference in effect, when the chosen one has to be
    /// sequenced after it.
    Add { after: Option<String> },
    /// The module declares the preference in effect already: change its
    /// `type`.
    Replace,
}

impl Backend {
    /// Offer to replace the class or interface named at the cursor with a
    /// preference in a module of the project's own.
    pub(crate) fn collect_create_magento_preference_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project()
            || !self.caps().file_create
            || (uri.ends_with(".xml") && !is_di_uri(uri))
        {
            return;
        }
        let Some(target) = self.preference_target_at(uri, content, params) else {
            return;
        };
        let (modules, named) = self.hook_modules(uri);
        if modules.is_empty() {
            return;
        }
        let components = self.magento_components();
        let target_fqn = target.fqn().to_string();
        let declaring_module = self.preference_module(&components, &target_fqn);
        let sequences = self.module_sequences(&components);
        // Sorting every module is only needed when a module declares the
        // preference in effect.
        let order: std::cell::OnceCell<Vec<&str>> = std::cell::OnceCell::new();
        let position = |name: &str| {
            order
                .get_or_init(|| {
                    load_order(components.modules(), |module| {
                        sequences.get(&module.name).cloned().unwrap_or_default()
                    })
                    .into_iter()
                    .map(|module| module.name.as_str())
                    .collect()
                })
                .iter()
                .position(|known| *known == name)
        };
        let strict_types = !uri.ends_with(".php") || has_strict_types(content);

        for module in &modules {
            let registration = match &declaring_module {
                None => Registration::Add { after: None },
                Some(declaring) if *declaring == module.name => Registration::Replace,
                Some(declaring) => {
                    // A module the declaring one loads after can never load
                    // after it: Magento refuses the cycle.
                    if sequenced_after(&sequences, declaring, &module.name) {
                        continue;
                    }
                    let loads_before = matches!(
                        (position(declaring), position(&module.name)),
                        (Some(declaring), Some(chosen)) if declaring < chosen
                    );
                    Registration::Add {
                        after: (!loads_before).then(|| declaring.clone()),
                    }
                }
            };
            let Some(hook) = self.preference_hook(module, &target, registration, strict_types)
            else {
                continue;
            };
            let title = format!(
                "Create preference for {}{}",
                crate::util::short_name(&target_fqn),
                in_module(module, named)
            );
            if let Some(action) = self.hook_action(title, hook) {
                out.push(action);
            }
        }
    }

    /// The class or interface named at the cursor that a preference can
    /// replace: one Magento's object manager can build a subclass of.
    fn preference_target_at(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
    ) -> Option<Arc<ClassInfo>> {
        let offset = crate::text_position::position_to_offset(content, params.range.start);
        let span = self.lookup_symbol_map(uri, offset)?;
        let fqn = match &span.kind {
            SymbolKind::ClassReference { name, is_fqn, .. } => {
                if *is_fqn {
                    name.trim_start_matches('\\').to_string()
                } else {
                    self.file_context(uri).resolve_name_at(name, span.start)
                }
            }
            SymbolKind::ClassDeclaration { name } => {
                self.file_context(uri).resolve_name_at(name, span.start)
            }
            _ => return None,
        };
        let class = self.find_or_load_class(&fqn)?;
        match class.kind {
            ClassLikeKind::Interface => Some(class),
            ClassLikeKind::Class if !class.is_final => Some(class),
            _ => None,
        }
    }

    /// The module whose `di.xml` declares the global preference in effect
    /// for `name`.  `None` when there is none, or when `app/etc/di.xml`,
    /// which Magento reads before every module's, declares it.
    fn preference_module(&self, components: &MagentoComponents, name: &str) -> Option<String> {
        let di = self.magento_di();
        let declared = di
            .effective_preferences(name)
            .into_iter()
            .find(|declared| declared.area.is_none())?;
        let path = crate::util::uri_to_path(declared.uri())?;
        components
            .module_at(&path)
            .map(|module| module.name.clone())
    }

    /// The class replacing `target` in `module`, and its registration.
    fn preference_hook(
        &self,
        module: &Module,
        target: &Arc<ClassInfo>,
        registration: Registration,
        strict_types: bool,
    ) -> Option<NewHook> {
        let target_fqn = target.fqn().to_string();
        let is_interface = target.kind == ClassLikeKind::Interface;
        let (folder, base) = preference_location(&target_fqn, is_interface);
        let mut dir = module.dir.clone();
        dir.extend(&folder);
        let (class_name, class_path) = free_class_file(&dir, &base)?;
        let namespace = self.hook_namespace(module, &folder.join("\\"), &class_path);
        let class_fqn = format!("{namespace}\\{class_name}");

        let mut names = NameWriter::new(&namespace, &class_name);
        let supertype = names.write_class(&target_fqn);
        let heritage = if is_interface {
            format!("implements {supertype}")
        } else {
            format!("extends {supertype}")
        };
        let stubs = self.method_stubs(target, &namespace, &class_name, &mut names);
        let members = stubs
            .iter()
            .map(|(_, stub)| stub.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let source = render_class(
            &namespace,
            &class_name,
            Some(&heritage),
            &names,
            &members,
            strict_types,
        );
        let open_at = match stubs.first() {
            Some((method, _)) => {
                position_of(&source, &format!("function {method}("), "function ".len())
            }
            None => position_of(&source, &format!("class {class_name}"), "class ".len()),
        };

        let xml_path = module.dir.join("etc").join(crate::magento::di::DI_FILE);
        let (xml_new, xml_edit, also) = match registration {
            Registration::Replace => {
                let content = self.xml_at_path(&xml_path)?;
                let edit = preference_type_edit(&content, &target_fqn, &class_fqn)?;
                (None, Some(edit), Vec::new())
            }
            Registration::Add { after } => {
                let child = format!(
                    "<preference for=\"{}\" type=\"{}\"/>",
                    xml_escape(&target_fqn),
                    xml_escape(&class_fqn)
                );
                let (xml_new, xml_edit) =
                    self.registration_edit(&xml_path, DI_SCHEMA, None, &child)?;
                let mut also = Vec::new();
                if let Some(after) = after {
                    let module_xml = module.dir.join("etc").join("module.xml");
                    let content = self.xml_at_path(&module_xml)?;
                    also.push((module_xml, sequence_edit(&content, &module.name, &after)?));
                }
                (xml_new, xml_edit, also)
            }
        };
        Some(NewHook {
            class_path,
            source,
            open_at,
            xml_path,
            xml_new,
            xml_edit,
            also,
        })
    }

    /// The stubs of the methods a class extending or implementing `target`
    /// has to implement, each with its method's name, written as
    /// implement-methods writes them.
    fn method_stubs(
        &self,
        target: &Arc<ClassInfo>,
        namespace: &str,
        class_name: &str,
        names: &mut NameWriter,
    ) -> Vec<(String, String)> {
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let mut shell = ClassInfo {
            name: crate::atom::atom(class_name),
            file_namespace: Some(crate::atom::atom(namespace)),
            ..ClassInfo::default()
        };
        if target.kind == ClassLikeKind::Interface {
            shell.interfaces = vec![target.fqn()];
        } else {
            shell.parent_class = Some(target.fqn());
        }
        let missing =
            crate::code_actions::implement_methods::collect_missing_methods(&shell, &class_loader);

        let mut stubs = Vec::new();
        for method in &missing {
            let declaring = crate::hover::find_declaring_class(
                target,
                &method.name,
                &MemberKindForOrigin::Method,
                &class_loader,
            );
            let origin = self.origin_scope(&declaring, method);
            stubs.push((
                method.name.to_string(),
                method_stub(method, &declaring.fqn(), &origin, names),
            ));
        }
        stubs
    }
}

/// The stub of `method`, declared in `declaring`, in the new class.
fn method_stub(
    method: &MethodInfo,
    declaring: &str,
    origin: &OriginScope,
    names: &mut NameWriter,
) -> String {
    // A parameter's `self` is the declaring class: the new class's own
    // would narrow it.  A returned `self` or `static` reads the same in the
    // new class, which may narrow a return type.
    let declaring = PhpType::named(crate::atom::atom(declaring));
    let parameter_hint = |ty: &PhpType| {
        let subs = std::collections::HashMap::from([("self".to_string(), declaring.clone())]);
        let ty = ty.substitute(&subs);
        (!crate::magento::plugins::is_relative(&ty)).then_some(ty)
    };
    let (parameters, _) = written_parameters(method, origin, names, &parameter_hint);
    let returned = method
        .native_return_type
        .clone()
        .or_else(|| crate::signature_render::docblock_return_hint(method))
        .filter(|ty| {
            !ty.to_string()
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '\\'))
                .any(|word| word.eq_ignore_ascii_case("parent"))
        })
        .map(|ty| format!(": {}", names.write(&ty)))
        .unwrap_or_default();
    let visibility = match method.visibility {
        Visibility::Protected => "protected",
        Visibility::Public | Visibility::Private => "public",
    };
    let modifier = if method.is_static { "static " } else { "" };
    format!(
        "    {visibility} {modifier}function {}({}){returned}\n    {{\n    }}\n",
        method.name,
        parameters.join(", ")
    )
}

/// Where the class replacing `target` goes in a module: the folders below
/// the module, as the namespace below the module's names them, and the
/// class's name.  It mirrors where `target` is in its own module (or its
/// framework library, `Magento\Framework\Event`), an interface's `Api`
/// folder becoming `Model` and its `Interface` suffix dropped, and goes in
/// `Model` when that leaves no folder.
fn preference_location(target: &str, is_interface: bool) -> (Vec<String>, String) {
    let parts: Vec<&str> = target.split('\\').collect();
    let short = parts.last().copied().unwrap_or(target);
    let prefix = if parts.starts_with(&["Magento", "Framework"]) {
        3
    } else {
        2
    };
    let mut folder: Vec<String> = if parts.len() > prefix + 1 {
        parts[prefix..parts.len() - 1]
            .iter()
            .map(|part| part.to_string())
            .collect()
    } else {
        Vec::new()
    };
    let mut base = short.to_string();
    if is_interface {
        if folder.first().is_some_and(|first| first == "Api") {
            folder[0] = "Model".to_string();
        }
        if let Some(rest) = short
            .strip_suffix("Interface")
            .filter(|rest| !rest.is_empty())
        {
            base = rest.to_string();
        }
    }
    if folder.is_empty() {
        folder.push("Model".to_string());
    }
    (folder, base)
}

/// Whether `module` loads after `other` by its `module.xml` sequence,
/// directly or through the modules it names.
fn sequenced_after(sequences: &Sequences, module: &str, other: &str) -> bool {
    let mut pending: Vec<&str> = vec![module];
    let mut seen: HashSet<&str> = HashSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name) {
            continue;
        }
        for related in sequences.get(name).into_iter().flatten() {
            if related == other {
                return true;
            }
            pending.push(related);
        }
    }
    false
}

/// The edit to `content`, a `di.xml`, that makes its global preference for
/// `target` the class `class`.
fn preference_type_edit(content: &str, target: &str, class: &str) -> Option<TextEdit> {
    let mut depth = 0usize;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                if depth == 1
                    && element.name() == "preference"
                    && element
                        .attribute(&["for"])
                        .is_some_and(|name| di_name(&name.value) == target)
                {
                    let value = element.attribute(&["type"])?;
                    return Some(TextEdit {
                        range: Range::new(
                            crate::text_position::offset_to_position(content, value.start),
                            crate::text_position::offset_to_position(content, value.end),
                        ),
                        new_text: xml_escape(class),
                    });
                }
                if !element.is_empty {
                    depth += 1;
                }
            }
            XmlEvent::End(_) => depth = depth.saturating_sub(1),
            XmlEvent::Text(_) => {}
        }
    }
    None
}

/// The edit to `content`, the `module.xml` of `module`, that adds `after`
/// to its `<sequence>`, created when it has none.
fn sequence_edit(content: &str, module: &str, after: &str) -> Option<TextEdit> {
    let unit = indent_unit(content);
    let entry = format!("<module name=\"{}\"/>", xml_escape(after));
    // The module's element: where its tag starts and ends, and whether it
    // is empty.
    let mut found: Option<(usize, usize, bool)> = None;
    let mut depth = 0usize;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                match found {
                    None if depth == 1
                        && name == "module"
                        && element
                            .attribute(&["name"])
                            .is_some_and(|value| value.value.trim() == module) =>
                    {
                        if element.is_empty {
                            let indent =
                                crate::code_actions::indent_of_line_at(content, element.start());
                            return Some(close_empty(
                                content,
                                element.end(),
                                format!(
                                    ">\n{indent}{unit}<sequence>\n{indent}{unit}{unit}{entry}\n{indent}{unit}</sequence>\n{indent}</module>"
                                ),
                            ));
                        }
                        found = Some((element.start(), element.end(), false));
                    }
                    Some(_) if depth == 2 && name == "sequence" => {
                        let indent =
                            crate::code_actions::indent_of_line_at(content, element.start());
                        if element.is_empty {
                            return Some(close_empty(
                                content,
                                element.end(),
                                format!(">\n{indent}{unit}{entry}\n{indent}</sequence>"),
                            ));
                        }
                        return Some(insert_at(
                            content,
                            element.end(),
                            format!("\n{indent}{unit}{entry}"),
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
    let (start, end, _) = found?;
    let indent = crate::code_actions::indent_of_line_at(content, start);
    Some(insert_at(
        content,
        end,
        format!(
            "\n{indent}{unit}<sequence>\n{indent}{unit}{unit}{entry}\n{indent}{unit}</sequence>"
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::preference_location;

    fn location(target: &str, is_interface: bool) -> (String, String) {
        let (folder, base) = preference_location(target, is_interface);
        (folder.join("/"), base)
    }

    #[test]
    fn a_class_mirrors_its_place_in_its_module() {
        assert_eq!(
            location("Magento\\Catalog\\Model\\Product\\Type", false),
            ("Model/Product".to_string(), "Type".to_string())
        );
    }

    #[test]
    fn an_interface_in_api_goes_in_model_without_its_suffix() {
        assert_eq!(
            location("Magento\\Quote\\Api\\Data\\CartInterface", true),
            ("Model/Data".to_string(), "Cart".to_string())
        );
    }

    #[test]
    fn a_framework_library_counts_as_the_module() {
        assert_eq!(
            location("Magento\\Framework\\Event\\ManagerInterface", true),
            ("Model".to_string(), "Manager".to_string())
        );
        assert_eq!(
            location("Magento\\Framework\\App\\Request\\Http", false),
            ("Request".to_string(), "Http".to_string())
        );
    }

    #[test]
    fn a_short_name_goes_in_model() {
        assert_eq!(
            location("Psr\\Log\\LoggerInterface", true),
            ("Model".to_string(), "Logger".to_string())
        );
    }
}

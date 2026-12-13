//! "Create service interface" for Magento: write an interface of a class's
//! public methods in its module's `Api` namespace, make the class implement
//! it, and register the class as the interface's preference in the module's
//! `etc/di.xml`, created when the module has none.
//!
//! Each method is declared with the docblock Magento's web API reads to
//! describe it (see [`crate::magento::webapi_docblocks`]): the method's own
//! documented types where it has them, else its native types in the form
//! Magento reads.

use std::path::PathBuf;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::magento::Module;
use crate::magento::code_actions::create_hook::{
    DI_SCHEMA, NameWriter, OriginScope, has_strict_types, position_of, written_parameters,
    xml_escape,
};
use crate::magento::code_actions::webapi_docblock::doc_type;
use crate::php_type::PhpType;
use crate::symbol_map::SymbolKind;
use crate::types::{ClassInfo, ClassLikeKind, MethodInfo, Visibility};

impl Backend {
    /// Offer to create a service interface for the class declared at the
    /// cursor.
    pub(crate) fn collect_create_magento_service_interface_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() || !self.caps().file_create || !uri.ends_with(".php") {
            return;
        }
        let Some(class) = self.service_class_at(uri, content, params) else {
            return;
        };
        let Some(module) = self.project_module_at(uri) else {
            return;
        };
        if let Some(action) = self.service_interface_action(uri, content, &module, &class) {
            out.push(action);
        }
    }

    /// The class declared at the cursor that a service interface can be
    /// made of: one the object manager can build, with public methods.
    fn service_class_at(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
    ) -> Option<std::sync::Arc<ClassInfo>> {
        let offset = crate::text_position::position_to_offset(content, params.range.start);
        let span = self.lookup_symbol_map(uri, offset)?;
        if !matches!(span.kind, SymbolKind::ClassDeclaration { .. }) {
            return None;
        }
        let file = self.file_context(uri);
        let class = file
            .classes
            .iter()
            .find(|class| class.keyword_offset <= span.start && span.start <= class.start_offset)?;
        (class.kind == ClassLikeKind::Class
            && !class.is_abstract
            && class.methods.iter().any(|method| is_service_method(method)))
        .then(|| std::sync::Arc::clone(class))
    }

    /// The action creating the service interface of `class`, in `module`.
    fn service_interface_action(
        &self,
        uri: &str,
        content: &str,
        module: &Module,
        class: &ClassInfo,
    ) -> Option<CodeActionResponse> {
        let class_fqn = class.fqn().to_string();
        let (folder, interface_name) = interface_location(&class_fqn);
        let mut dir = module.dir.clone();
        dir.extend(&folder);
        let interface_path: PathBuf = dir.join(format!("{interface_name}.php"));
        if interface_path.exists() {
            return None;
        }
        let namespace = self.hook_namespace(module, &folder.join("\\"), &interface_path);
        let interface_fqn = format!("{namespace}\\{interface_name}");

        let mut names = NameWriter::new(&namespace, &interface_name);
        let mut members: Vec<String> = Vec::new();
        for method in class
            .methods
            .iter()
            .filter(|method| is_service_method(method))
        {
            let origin = self.origin_scope(class, method);
            members.push(interface_method(
                method,
                &origin,
                &class_fqn,
                &interface_fqn,
                &mut names,
            ));
        }
        let first = members.first().and_then(|member| {
            let at = member.find("function ")? + "function ".len();
            let end = member[at..].find('(')? + at;
            Some(member[at..end].to_string())
        })?;
        let source = render_interface(
            &namespace,
            &interface_name,
            &names,
            &members.join("\n"),
            has_strict_types(content),
        );
        let open_at = position_of(&source, &format!("function {first}("), "function ".len());

        // The class implements the interface, imported unless its short
        // name is taken.
        let file = self.file_context(uri);
        let short = interface_name.as_str();
        let taken = short.eq_ignore_ascii_case(&class.name)
            || file
                .use_map
                .iter()
                .any(|(alias, fqn)| alias.eq_ignore_ascii_case(short) && *fqn != interface_fqn);
        let mut class_edits: Vec<TextEdit> = Vec::new();
        let written = if taken {
            format!("\\{interface_fqn}")
        } else {
            let use_block = crate::completion::use_edit::analyze_use_block(content);
            if !file.use_map.values().any(|fqn| *fqn == interface_fqn) {
                class_edits.extend(
                    crate::completion::use_edit::build_use_edit(
                        &interface_fqn,
                        &use_block,
                        &file.namespace,
                    )
                    .unwrap_or_default(),
                );
            }
            short.to_string()
        };
        let before_body = content[..class.start_offset as usize].trim_end().len();
        let heritage = if class.interfaces.is_empty() {
            format!(" implements {written}")
        } else {
            format!(", {written}")
        };
        class_edits.push(crate::magento::code_actions::create_hook::insert_at(
            content,
            before_body,
            heritage,
        ));

        let xml_path = module.dir.join("etc").join(crate::magento::di::DI_FILE);
        let child = format!(
            "<preference for=\"{}\" type=\"{}\"/>",
            xml_escape(&interface_fqn),
            xml_escape(&class_fqn)
        );
        let (xml_new, xml_edit) = self.registration_edit(&xml_path, DI_SCHEMA, None, &child)?;

        let interface_uri = crate::util::path_to_url(&interface_path)?;
        let xml_uri = crate::util::path_to_url(&xml_path)?;
        let class_uri: Uri = uri.parse().ok()?;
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
        let mut ops = vec![create(&interface_uri)];
        let mut edits = vec![
            (interface_uri.clone(), vec![whole(source)]),
            (class_uri, class_edits),
        ];
        if let Some(text) = xml_new {
            ops.push(create(&xml_uri));
            edits.push((xml_uri, vec![whole(text)]));
        } else if let Some(edit) = xml_edit {
            edits.push((xml_uri, vec![edit]));
        }
        Some(CodeActionResponse::CodeAction(CodeAction {
            title: format!("Create service interface for {}", class.name),
            kind: Some(CodeActionKind::Refactor),
            diagnostics: None,
            edit: Some(crate::code_actions::document_changes_edit(ops, edits)),
            command: Some(self.build_code_lens_command(
                "Open the new interface".to_string(),
                interface_uri,
                open_at,
            )),
            is_preferred: None,
            disabled: None,
            data: None,
            tags: None,
        }))
    }
}

/// Whether `method` belongs in a service interface: a public instance
/// method of the class's own, other than the constructor and the other
/// magic methods.
fn is_service_method(method: &MethodInfo) -> bool {
    method.visibility == Visibility::Public
        && !method.is_static
        && !method.is_virtual
        && !method.name.starts_with("__")
}

/// Where the service interface of the class `class` goes in its module:
/// the folders below the module, and the interface's name.  A class in
/// `Model` has its interface in the same place below `Api` (`Model\Data\Cart`
/// gets `Api\Data\CartInterface`), any other in `Api`.
fn interface_location(class: &str) -> (Vec<String>, String) {
    let parts: Vec<&str> = class.split('\\').collect();
    let short = parts.last().copied().unwrap_or(class);
    let mut folder = vec!["Api".to_string()];
    if parts.len() > 3 && parts[2] == "Model" {
        folder.extend(
            parts[3..parts.len() - 1]
                .iter()
                .map(|part| part.to_string()),
        );
    }
    (folder, format!("{short}Interface"))
}

/// The declaration of `method`, of the class `class`, in its service
/// interface `interface`, with the docblock Magento reads.
fn interface_method(
    method: &MethodInfo,
    origin: &OriginScope,
    class: &str,
    interface: &str,
    names: &mut NameWriter,
) -> String {
    // A parameter's `self` is the class: the interface's own would widen
    // what the class must accept beyond what it does.
    let class_type = PhpType::named(crate::atom::atom(class));
    let parameter_hint = |ty: &PhpType| {
        let subs = std::collections::HashMap::from([("self".to_string(), class_type.clone())]);
        Some(ty.substitute(&subs))
    };
    let (parameters, _) = written_parameters(method, origin, names, &parameter_hint);
    let native_return = method.native_return_type.clone().filter(|ty| {
        !ty.to_string()
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '\\'))
            .any(|word| word.eq_ignore_ascii_case("parent"))
    });
    let returned = native_return
        .as_ref()
        .map(|ty| format!(": {}", names.write(ty)))
        .unwrap_or_default();

    let mut lines: Vec<String> = Vec::new();
    if let Some(description) = method.description.as_deref().map(str::trim)
        && !description.is_empty()
    {
        lines.extend(description.lines().map(|line| line.trim_end().to_string()));
        lines.push(String::new());
    }
    for parameter in &method.parameters {
        let native = parameter.native_type_hint.as_ref();
        let ty = documented(parameter.type_hint.as_ref(), native, class)
            .or_else(|| native.map(|ty| doc_type(ty, class)))
            .unwrap_or_else(|| "mixed".to_string());
        let variadic = if parameter.is_variadic { "..." } else { "" };
        lines.push(format!(
            "@param {ty} {variadic}${}",
            parameter.name.trim_start_matches('$')
        ));
    }
    if let Some(ty) = documented(
        method.return_type.as_ref(),
        native_return.as_ref(),
        interface,
    )
    .or_else(|| native_return.as_ref().map(|ty| doc_type(ty, interface)))
    {
        lines.push(format!("@return {ty}"));
    }
    let docblock = crate::code_actions::render_docblock("    ", &lines, "\n");
    format!(
        "{docblock}    public function {}({}){returned};\n",
        method.name,
        parameters.join(", ")
    )
}

/// `documented`, a type a docblock gives a method of `class`, as Magento
/// reads it, where it says more than the `native` one.
fn documented(
    documented: Option<&PhpType>,
    native: Option<&PhpType>,
    class: &str,
) -> Option<String> {
    let documented = documented?;
    if native.is_some_and(|native| native.to_string() == documented.to_string()) {
        return None;
    }
    Some(doc_type(documented, class))
}

/// Write the new interface file.
fn render_interface(
    namespace: &str,
    name: &str,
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
    source.push_str(&format!("interface {name}\n{{\n{members}}}\n"));
    source
}

#[cfg(test)]
mod tests {
    use super::interface_location;

    fn location(class: &str) -> (String, String) {
        let (folder, name) = interface_location(class);
        (folder.join("/"), name)
    }

    #[test]
    fn a_model_has_its_interface_in_the_same_place_below_api() {
        assert_eq!(
            location("Acme\\Shop\\Model\\Data\\Cart"),
            ("Api/Data".to_string(), "CartInterface".to_string())
        );
        assert_eq!(
            location("Acme\\Shop\\Model\\CartRepository"),
            ("Api".to_string(), "CartRepositoryInterface".to_string())
        );
    }

    #[test]
    fn any_other_class_has_its_interface_in_api() {
        assert_eq!(
            location("Acme\\Shop\\Service\\Checkout"),
            ("Api".to_string(), "CheckoutInterface".to_string())
        );
    }
}

//! Web API services Magento cannot describe.
//!
//! ```php
//! interface CartRepositoryInterface {
//!     public function getById(int $cartId): CartInterface;   // no docblock
//! }
//! ```
//!
//! Magento builds a web API service's input and output from the docblocks
//! of its methods, not their native types (`Framework\Reflection\TypeProcessor`):
//!
//! - a method with no docblock throws "Each method must have a doc block";
//! - one whose docblock has no `@return` throws "Method's return type must
//!   be specified using @return annotation", unless the first interface of
//!   its class that has the method, or else the first parent class that has
//!   it, gives one;
//! - a service parameter with no native type whose `@param` type starts
//!   with `null` throws as well.
//!
//! The same holds for the methods of every data interface a service takes
//! or returns.  A type the service returns is serialised through every
//! public method Magento's `MethodsMap` reflects (not static, final, a
//! constructor, or magic), and one it takes is described through its
//! getters (`get`, `is`, or `has` with no required parameter).  Each such
//! type's getters lead on to more types, in the same direction.
//!
//! Which methods are reached is read once, from the routes the project's own
//! `webapi.xml` files declare (those outside `vendor/`), and kept until a
//! `webapi.xml`, a module, or a PHP file changes.  Each reached method is
//! judged afresh: in its own file at its name, and in the `webapi.xml` at
//! each route that reaches it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity};

use super::di::di_name;
use super::webapi::read_routes;
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ClassLikeKind, MethodInfo, Visibility};

/// The diagnostic code of a web API method Magento cannot describe.
pub(crate) const WEBAPI_DOCBLOCK_CODE: &str = "invalid_magento_webapi_docblock";

/// What Magento cannot read from a method's docblock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocProblem {
    /// The method has no docblock.
    NoDocblock,
    /// Neither the method nor what it inherits from has a `@return`.
    NoReturn,
    /// The `@param` type of the parameter at this index starts with `null`.
    NullFirstParam(usize),
}

/// The classes whose methods Magento reads from: each method, by the class
/// that declares it and its lowercased name, and whether it is a service
/// method (whose parameters are read too) rather than a data interface's.
#[derive(Default)]
pub(crate) struct WebapiReach {
    methods: HashMap<String, HashMap<String, bool>>,
}

impl WebapiReach {
    fn mark(&mut self, declaring: &str, method: &str, service: bool) {
        let entry = self
            .methods
            .entry(declaring.to_string())
            .or_default()
            .entry(method.to_ascii_lowercase())
            .or_insert(service);
        *entry |= service;
    }

    /// Whether the method `name` declared by `fqn` is read, and if so
    /// whether as a service method.
    fn role(&self, fqn: &str, name: &str) -> Option<bool> {
        self.methods
            .get(fqn)?
            .get(&name.to_ascii_lowercase())
            .copied()
    }
}

/// A data type a service reaches, and whether it is serialised as output
/// (every public method) rather than read as input (its getters).
type TypeNode = (String, bool);

/// The text after each `@name` tag of `doc`, in order.
fn tags<'a>(doc: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    doc.lines().filter_map(move |line| {
        let line = line.trim();
        let line = line.strip_prefix("/**").unwrap_or(line);
        let line = line.strip_suffix("*/").unwrap_or(line);
        let line = line.trim_start_matches('*').trim();
        let rest = line.strip_prefix('@')?;
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        (&rest[..end] == name).then(|| rest[end..].trim())
    })
}

fn has_return_tag(doc: &str) -> bool {
    tags(doc, "return").next().is_some()
}

/// The first type the `@param` tag of the parameter at `position` named
/// `$name` gives, as Laminas' `ParameterReflection::detectType()` finds the
/// tag: the one at the parameter's position when it names no variable or
/// this one, else the first that names this one.
fn first_param_type<'a>(doc: &'a str, position: usize, name: &str) -> Option<&'a str> {
    // Each tag's first type, when it gives one, and the variable it names.
    let params: Vec<(Option<&str>, &str)> = tags(doc, "param")
        .map(|text| {
            let mut parts = text.split_whitespace();
            let first = parts.next().unwrap_or("");
            if first.starts_with('$') {
                (None, first)
            } else {
                let variable = parts.next().filter(|part| part.starts_with('$'));
                (first.split('|').next(), variable.unwrap_or(""))
            }
        })
        .collect();
    let variable = format!("${}", name.trim_start_matches('$'));
    if let Some((types, named)) = params.get(position)
        && (named.is_empty() || *named == variable)
    {
        return *types;
    }
    params
        .iter()
        .find(|(_, named)| *named == variable)
        .and_then(|(types, _)| *types)
}

/// The data class a type leads Magento to: its first type other than
/// `null`, or the item type of a list, when that is a class.
fn reached_class(ty: &PhpType) -> Option<String> {
    let ty = match ty.kind() {
        TypeKind::Nullable(inner) => inner,
        _ => ty,
    };
    let first = ty
        .union_members()
        .into_iter()
        .find(|member| !member.is_null())?;
    let first = match first.kind() {
        TypeKind::Nullable(inner) => inner,
        _ => first,
    };
    let item = match first.kind() {
        TypeKind::Array(_) => first.extract_element_type()?,
        TypeKind::Generic(generic)
            if matches!(generic.name.as_str(), "array" | "list" | "non-empty-list") =>
        {
            first.extract_element_type()?
        }
        _ => first,
    };
    item.class_name()
        .map(|name| name.trim_start_matches('\\').to_string())
}

/// Whether a getter's name is one Magento describes a field by.
fn is_getter_name(name: &str) -> bool {
    name.starts_with("get") || name.starts_with("is") || name.starts_with("has")
}

/// The classes whose methods Magento leaves out of a data object's fields.
const BASE_MODEL_CLASSES: [&str; 2] = [
    "Magento\\Framework\\Model\\AbstractModel",
    "Magento\\Framework\\DataObject",
];

impl Backend {
    /// The methods the project's own web API routes reach, read on first use.
    fn magento_webapi_reach(&self) -> Arc<WebapiReach> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.webapi;
        if let Some(reach) = state.reach.read().as_ref() {
            return Arc::clone(reach);
        }
        let _building = state.building_reach.lock();
        if let Some(reach) = state.reach.read().as_ref() {
            return Arc::clone(reach);
        }
        let reach = Arc::new(self.read_webapi_reach());
        *state.reach.write() = Some(Arc::clone(&reach));
        reach
    }

    /// The folders of the project's own modules: those outside every
    /// Magento project's `vendor/`.
    fn magento_own_module_dirs(&self) -> Vec<std::path::PathBuf> {
        let vendors: Vec<std::path::PathBuf> = self
            .magento
            .projects
            .read()
            .iter()
            .map(|(root, vendor_dir, _)| {
                let vendor = root.join(vendor_dir);
                dunce::canonicalize(&vendor).unwrap_or(vendor)
            })
            .collect();
        self.magento_components()
            .modules()
            .iter()
            .filter(|module| !vendors.iter().any(|vendor| module.dir.starts_with(vendor)))
            .map(|module| module.dir.clone())
            .collect()
    }

    fn read_webapi_reach(&self) -> WebapiReach {
        let mut reach = WebapiReach::default();
        let mut queue: Vec<TypeNode> = Vec::new();
        for dir in self.magento_own_module_dirs() {
            let Some(content) = self.content_at_path(&dir.join("etc").join("webapi.xml")) else {
                continue;
            };
            for route in read_routes(&content) {
                let Some((declaring, method)) =
                    self.webapi_service_method(&route.class, &route.method)
                else {
                    continue;
                };
                reach.mark(&declaring.fqn(), &method.name, true);
                queue.extend(self.webapi_method_types(&method, true));
            }
        }
        let mut seen: HashSet<TypeNode> = HashSet::new();
        while let Some(node) = queue.pop() {
            if !seen.insert(node.clone()) {
                continue;
            }
            for (declaring, method) in self.webapi_data_methods(&node.0, node.1) {
                if let Some(declaring) = declaring {
                    reach.mark(&declaring.fqn(), &method.name, false);
                }
                if let Some(child) = method.return_type.as_ref().and_then(reached_class) {
                    queue.push((child, node.1));
                }
            }
        }
        reach
    }

    /// The method `name` of the service class `class` names, with the class
    /// that declares it, when it is public.
    fn webapi_service_method(
        &self,
        class: &str,
        name: &str,
    ) -> Option<(Arc<ClassInfo>, Arc<MethodInfo>)> {
        let class = self.find_or_load_class(di_name(class))?;
        let found = self.webapi_declaring(&class, name, &mut Vec::new())?;
        (found.1.visibility == Visibility::Public).then_some(found)
    }

    /// The data types a service method leads to: what it returns, as
    /// output, and its parameters, as input.  A method that is not a
    /// service's leads only to what it returns, in `output`'s direction.
    fn webapi_method_types(&self, method: &MethodInfo, service: bool) -> Vec<TypeNode> {
        let mut types = Vec::new();
        if let Some(child) = method.return_type.as_ref().and_then(reached_class) {
            types.push((child, true));
        }
        if service {
            for param in method.parameters.iter() {
                let ty = param.type_hint.as_ref().or(param.native_type_hint.as_ref());
                if let Some(child) = ty.and_then(reached_class) {
                    types.push((child, false));
                }
            }
        }
        types
    }

    /// The methods Magento reads from the data type `fqn`: every public
    /// method `MethodsMap` reflects when it is serialised as `output`, else
    /// its getters, each with the class that declares it when that is
    /// source this can read.
    fn webapi_data_methods(
        &self,
        fqn: &str,
        output: bool,
    ) -> Vec<(Option<Arc<ClassInfo>>, Arc<MethodInfo>)> {
        let Some(class) = self.find_or_load_class(fqn) else {
            return Vec::new();
        };
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let merged = crate::virtual_members::resolve_class_fully_cached(
            &class,
            &class_loader,
            &self.resolved_class_cache,
        );
        let mut methods = Vec::new();
        for method in merged.methods.iter() {
            let name = method.name.as_str();
            if method.visibility != Visibility::Public || method.is_virtual || method.is_static {
                continue;
            }
            let read = if output {
                !method.is_final && !name.starts_with("__")
            } else {
                is_getter_name(name) && method.parameters.iter().all(|param| !param.is_required)
            };
            if !read {
                continue;
            }
            let declaring = self
                .webapi_declaring(&class, name, &mut Vec::new())
                .map(|(declaring, _)| declaring);
            if declaring
                .as_ref()
                .is_some_and(|declaring| BASE_MODEL_CLASSES.contains(&declaring.fqn().as_str()))
            {
                continue;
            }
            methods.push((declaring, Arc::clone(method)));
        }
        methods
    }

    /// The class that declares the method `name` that `class` has, and the
    /// method as declared: the class's own, its traits', its parents', then
    /// its interfaces'.
    fn webapi_declaring(
        &self,
        class: &Arc<ClassInfo>,
        name: &str,
        seen: &mut Vec<String>,
    ) -> Option<(Arc<ClassInfo>, Arc<MethodInfo>)> {
        let fqn = class.fqn().to_string();
        if seen.contains(&fqn) {
            return None;
        }
        seen.push(fqn);
        if let Some(method) = class
            .methods
            .iter()
            .find(|method| !method.is_virtual && method.name.eq_ignore_ascii_case(name))
        {
            return Some((Arc::clone(class), Arc::clone(method)));
        }
        let parent = (class.kind != ClassLikeKind::Interface)
            .then_some(class.parent_class.as_ref())
            .flatten();
        let ancestors = class
            .used_traits
            .iter()
            .chain(parent)
            .chain(class.interfaces.iter());
        for ancestor in ancestors {
            if let Some(ancestor) = self.find_or_load_class(ancestor)
                && let Some(found) = self.webapi_declaring(&ancestor, name, seen)
            {
                return Some(found);
            }
        }
        None
    }

    /// Every interface `class` implements, as `getInterfaces()` lists them:
    /// its parent's first, then each of its own after the ones it extends.
    /// `seen` holds the classes visited, so that a cycle in broken code
    /// ends.
    fn webapi_interfaces(
        &self,
        class: &ClassInfo,
        out: &mut Vec<Arc<ClassInfo>>,
        seen: &mut Vec<String>,
    ) {
        let fqn = class.fqn().to_string();
        if seen.contains(&fqn) {
            return;
        }
        seen.push(fqn);
        if class.kind != ClassLikeKind::Interface
            && let Some(parent) = class
                .parent_class
                .as_ref()
                .and_then(|parent| self.find_or_load_class(parent))
        {
            self.webapi_interfaces(&parent, out, seen);
        }
        for interface in &class.interfaces {
            let Some(interface) = self.find_or_load_class(interface) else {
                continue;
            };
            self.webapi_interfaces(&interface, out, seen);
            if !out.iter().any(|known| known.fqn() == interface.fqn()) {
                out.push(interface);
            }
        }
    }

    /// The docblock of `method` as `declaring` declares it: `Some(None)`
    /// when it has none, and `None` when its source cannot be read.
    fn webapi_docblock(
        &self,
        declaring: &ClassInfo,
        method: &MethodInfo,
    ) -> Option<Option<String>> {
        if method.name_offset == 0 {
            return None;
        }
        let uri = self.class_declaration_uri(&declaring.fqn())?;
        let content = self.get_file_content_arc(&uri)?;
        Some(
            crate::parser::preceding_docblock_text(&content, method.name_offset as usize)
                .map(str::to_string),
        )
    }

    /// Whether Magento finds a `@return` for the method `name` declared by
    /// `declaring`, whose own docblock has none: in the first interface of
    /// the class that has the method, or else in the first parent class
    /// that has it.  One whose docblock cannot be read counts as having
    /// one.
    fn webapi_inherits_return(&self, declaring: &ClassInfo, name: &str) -> bool {
        // Whether the method as `ancestor` has it gives a `@return`: `None`
        // when the ancestor does not have it, `Some(None)` when it has no
        // docblock, which Magento throws for.
        let look = |ancestor: &Arc<ClassInfo>| -> Option<Option<bool>> {
            let (owner, method) = self.webapi_declaring(ancestor, name, &mut Vec::new())?;
            Some(match self.webapi_docblock(&owner, &method) {
                None => Some(true),
                Some(doc) => doc.as_deref().map(has_return_tag),
            })
        };
        let mut interfaces = Vec::new();
        self.webapi_interfaces(declaring, &mut interfaces, &mut Vec::new());
        match interfaces.iter().find_map(look) {
            Some(Some(true)) => return true,
            Some(None) => return false,
            _ => {}
        }
        if declaring.kind == ClassLikeKind::Interface {
            return false;
        }
        let mut parent = declaring.parent_class;
        let mut seen = Vec::new();
        while let Some(parent_name) = parent {
            if seen.contains(&parent_name) {
                break;
            }
            seen.push(parent_name);
            let Some(class) = self.find_or_load_class(&parent_name) else {
                return true;
            };
            if let Some(answer) = look(&class) {
                return answer == Some(true);
            }
            parent = class.parent_class;
        }
        false
    }

    /// What Magento cannot read from the docblock `doc` of `method`, as
    /// `declaring` declares it; `service` for a service method, whose
    /// parameters are read too.
    pub(crate) fn webapi_doc_problem(
        &self,
        declaring: &ClassInfo,
        method: &MethodInfo,
        doc: Option<&str>,
        service: bool,
    ) -> Option<DocProblem> {
        let Some(doc) = doc else {
            return Some(DocProblem::NoDocblock);
        };
        if !has_return_tag(doc) && !self.webapi_inherits_return(declaring, &method.name) {
            return Some(DocProblem::NoReturn);
        }
        if service {
            for (position, param) in method.parameters.iter().enumerate() {
                if param.native_type_hint.is_none()
                    && first_param_type(doc, position, &param.name) == Some("null")
                {
                    return Some(DocProblem::NullFirstParam(position));
                }
            }
        }
        None
    }

    /// Report each method of the PHP file at `uri` that the project's web API
    /// routes reach and Magento cannot describe; see the module
    /// documentation.
    pub(crate) fn collect_magento_webapi_docblock_diagnostics(
        &self,
        ctx: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let reach = self.magento_webapi_reach();
        if reach.methods.is_empty() {
            return;
        }
        for class in &ctx.file.classes {
            let fqn = class.fqn();
            if !reach.methods.contains_key(fqn.as_str()) {
                continue;
            }
            let reached: Vec<(&Arc<MethodInfo>, bool)> = class
                .methods
                .iter()
                .filter(|method| !method.is_virtual && method.name_offset != 0)
                .filter_map(|method| Some((method, reach.role(&fqn, &method.name)?)))
                .collect();
            if reached.is_empty() {
                continue;
            }
            let offsets: Vec<usize> = reached
                .iter()
                .map(|(method, _)| method.name_offset as usize)
                .collect();
            let docs = crate::parser::preceding_docblock_texts(content, &offsets);
            for ((method, service), doc) in reached.into_iter().zip(docs) {
                let Some(problem) = self.webapi_doc_problem(class, method, doc, service) else {
                    continue;
                };
                let start = method.name_offset as usize;
                let Some(range) =
                    self.offset_range_to_lsp_range(uri, content, start, start + method.name.len())
                else {
                    continue;
                };
                out.push(crate::diagnostics::helpers::make_diagnostic(
                    range,
                    DiagnosticSeverity::Warning,
                    WEBAPI_DOCBLOCK_CODE,
                    problem_message(&fqn, method, problem),
                ));
            }
        }
    }

    /// The problems a route serving `method` of `class` reaches, in the
    /// order they are met, each as its message.  `nodes` keeps each data
    /// type's problems and the types it leads to for the other routes of
    /// the same file.
    pub(crate) fn webapi_route_problems(
        &self,
        class: &str,
        method: &str,
        nodes: &mut HashMap<TypeNode, (Vec<String>, Vec<TypeNode>)>,
    ) -> Vec<String> {
        let Some((declaring, service_method)) = self.webapi_service_method(class, method) else {
            return Vec::new();
        };
        let mut problems = Vec::new();
        if let Some(doc) = self.webapi_docblock(&declaring, &service_method)
            && let Some(problem) =
                self.webapi_doc_problem(&declaring, &service_method, doc.as_deref(), true)
        {
            problems.push(problem_message(&declaring.fqn(), &service_method, problem));
        }
        let mut queue = self.webapi_method_types(&service_method, true);
        let mut seen: HashSet<TypeNode> = HashSet::new();
        while let Some(node) = queue.pop() {
            if !seen.insert(node.clone()) {
                continue;
            }
            if !nodes.contains_key(&node) {
                let evaluated = self.webapi_type_problems(&node);
                nodes.insert(node.clone(), evaluated);
            }
            let (found, children) = &nodes[&node];
            for problem in found {
                if !problems.contains(problem) {
                    problems.push(problem.clone());
                }
            }
            queue.extend(children.iter().rev().cloned());
        }
        problems
    }

    /// The problems of the methods Magento reads from one data type, and
    /// the types they lead to.
    fn webapi_type_problems(&self, node: &TypeNode) -> (Vec<String>, Vec<TypeNode>) {
        let mut problems = Vec::new();
        let mut children = Vec::new();
        for (declaring, method) in self.webapi_data_methods(&node.0, node.1) {
            if let Some(declaring) = declaring
                && let Some(doc) = self.webapi_docblock(&declaring, &method)
                && let Some(problem) =
                    self.webapi_doc_problem(&declaring, &method, doc.as_deref(), false)
            {
                problems.push(problem_message(&declaring.fqn(), &method, problem));
            }
            if let Some(child) = method.return_type.as_ref().and_then(reached_class) {
                children.push((child, node.1));
            }
        }
        (problems, children)
    }

    /// Forget which methods the routes reach, after a PHP file changed.
    pub(crate) fn note_magento_webapi_php_change(&self, uri: &str) {
        if uri.ends_with(".php") {
            self.magento.webapi.forget_reach();
        }
    }
}

/// The message of `problem`, found on `method` as `class` declares it.
pub(crate) fn problem_message(class: &str, method: &MethodInfo, problem: DocProblem) -> String {
    let name = &method.name;
    match problem {
        DocProblem::NoDocblock => format!(
            "{class}::{name}() has no docblock, so Magento cannot describe it for the web API"
        ),
        DocProblem::NoReturn => format!(
            "{class}::{name}() has no @return tag, so Magento cannot describe it for the web API"
        ),
        DocProblem::NullFirstParam(position) => format!(
            "The @param type of ${} in {class}::{name}() starts with null, so Magento cannot describe it for the web API",
            method
                .parameters
                .get(position)
                .map_or("", |param| param.name.trim_start_matches('$'))
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_read_from_each_line() {
        let doc = "/**\n * Get the cart.\n *\n * @param int|null $id The cart.\n * @return \\Acme\\Cart\n */";
        assert_eq!(
            tags(doc, "return").collect::<Vec<_>>(),
            vec!["\\Acme\\Cart"]
        );
        assert!(has_return_tag("/** @return int */"));
        assert!(!has_return_tag("/** @returns int */"));
        assert!(!has_return_tag("/** {@inheritdoc} */"));
    }

    #[test]
    fn a_param_tag_is_found_by_position_then_by_name() {
        let doc = "/**\n * @param null|int $a\n * @param string $b\n */";
        assert_eq!(first_param_type(doc, 0, "a"), Some("null"));
        assert_eq!(first_param_type(doc, 1, "b"), Some("string"));
        // Out of order, the tag naming the parameter is used.
        assert_eq!(first_param_type(doc, 1, "a"), Some("null"));
        assert_eq!(first_param_type(doc, 2, "c"), None);
        assert_eq!(first_param_type("/** @param $a */", 0, "a"), None);
    }

    #[test]
    fn the_first_class_other_than_null_is_reached() {
        let parse = |text: &str| reached_class(&PhpType::parse(text));
        assert_eq!(parse("null|\\Acme\\Cart"), Some("Acme\\Cart".to_string()));
        assert_eq!(parse("\\Acme\\Item[]"), Some("Acme\\Item".to_string()));
        assert_eq!(parse("?\\Acme\\Cart"), Some("Acme\\Cart".to_string()));
        assert_eq!(parse("int|\\Acme\\Cart"), None);
        assert_eq!(parse("string[]"), None);
    }
}

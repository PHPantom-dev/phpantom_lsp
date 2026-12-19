//! The variables WooCommerce's template loader hands a template.
//!
//! ```php
//! wc_get_template( 'emails/customer-completed-order.php', array( 'order' => $order ) );
//!
//! // templates/emails/customer-completed-order.php
//! $order->get_billing_first_name();   // $order: what the caller passed
//! ```
//!
//! `wc_get_template()` and `wc_get_template_html()` `extract()` their
//! `$args` array and include the template, so each key becomes one of the
//! template's variables.  The loader looks the name up in the theme, under
//! the template path the call gives (`woocommerce/` by default), and then
//! under the default path (the plugin's `templates/`), so a theme's
//! override and the template it overrides are handed the same variables.
//!
//! The project's own files that call the loader are tracked as they are
//! published.  A template's variables are read off the calls that name it
//! (see [`RenderSite`]), each resolved in the caller's scope through the
//! shared engine, and joined across callers.  They are what the template's
//! top level starts with (see `seed_top_level`), so a `@var` or an
//! assignment in the template still wins.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;
use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::Location;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::php_type::{PhpType, TypeKind};
use crate::symbol_map::{SymbolKind, SymbolMap};
use crate::text_position::LineIndex;

/// The functions that render a template, each taking the template's name,
/// its arguments, the template path in the theme, and the default path.
const RENDER_FUNCTIONS: [&str; 2] = ["wc_get_template", "wc_get_template_html"];

/// The folder of a theme WooCommerce's templates are overridden in when
/// the call names none: `WC()->template_path()`.
const THEME_FOLDER: &str = "woocommerce";

/// The folder the templates sit in when the call names no default path:
/// the `templates/` of `WC()->plugin_path()`.
const DEFAULT_FOLDER: &str = "templates";

/// Whether the function written as `name` is one of WooCommerce's template
/// loaders: the global function, unqualified or fully qualified.
fn is_render_function(name: &str) -> bool {
    let name = name.strip_prefix('\\').unwrap_or(name);
    RENDER_FUNCTIONS
        .iter()
        .any(|function| name.eq_ignore_ascii_case(function))
}

/// A call to a template loader whose template is known.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderSite {
    /// Where the call starts, which finds it again in the caller.
    offset: u32,
    /// The names the call may render: the literal it is given, or each
    /// literal the class assigns to the property it is given.
    names: Vec<String>,
    /// The folders the template is looked up in, relative to the theme or
    /// the plugin: the call's template path and the last folders of its
    /// default path.
    folders: Vec<String>,
}

impl RenderSite {
    /// Whether the call renders the file at `path`, written with `/`.
    fn renders(&self, path: &str) -> bool {
        self.names.iter().any(|name| {
            path.strip_suffix(name.as_str())
                .and_then(|rest| rest.strip_suffix('/'))
                .is_some_and(|folder_path| {
                    self.folders.iter().any(|folder| {
                        folder_path
                            .strip_suffix(folder.as_str())
                            .is_some_and(|rest| rest.ends_with('/'))
                    })
                })
        })
    }
}

/// Where a caller names a variable it hands a template: its URI and the
/// byte range.
type KeySource = (String, u32, u32);

/// A variable a template is handed, and the keys that hand it.
#[derive(Debug, Clone)]
pub(crate) struct HandedVariable {
    /// The name, without `$`.
    pub(crate) name: String,
    /// What the callers pass, joined.
    pub(crate) ty: PhpType,
    /// The array key that names it at each caller, or the whole argument
    /// when the call passes an array built elsewhere.
    pub(crate) sources: Vec<KeySource>,
}

/// The calls of one caller, and the symbol map they were read alongside.
struct ReadSites {
    read_with: Arc<SymbolMap>,
    sites: Arc<Vec<RenderSite>>,
}

/// The variables of one template, as of a class-lookup generation.
struct Handed {
    generation: u64,
    variables: Arc<Vec<HandedVariable>>,
}

/// The project files that call a template loader, what each call renders,
/// and the variables worked out for each template.
#[derive(Default)]
pub(crate) struct TemplateRenders {
    callers: RwLock<HashSet<String>>,
    /// The calls of each caller, read once per publish of it, with the
    /// symbol map they were read alongside: an entry read while the caller
    /// was being published again is told apart by its map.
    sites: Mutex<HashMap<String, ReadSites>>,
    /// The variables of each template asked about, kept until a caller is
    /// published again, a class is withdrawn, or a file is saved: they
    /// depend on what the callers' own scopes hold.
    handed: Mutex<HashMap<String, Handed>>,
}

thread_local! {
    /// The templates whose variables are being worked out on this thread.
    /// A template that renders itself, or one that renders it, is handed
    /// nothing on the inner visit.
    static RESOLVING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// A template's place in [`RESOLVING`], given up when dropped, so a walk
/// that unwinds does not leave the template unresolvable on its thread.
struct Resolving(String);

impl Resolving {
    /// Enter the template at `uri`; `None` when it is already being
    /// resolved on this thread.
    fn enter(uri: &str) -> Option<Self> {
        RESOLVING
            .with(|resolving| resolving.borrow_mut().insert(uri.to_string()))
            .then(|| Self(uri.to_string()))
    }
}

impl Drop for Resolving {
    fn drop(&mut self) {
        RESOLVING.with(|resolving| resolving.borrow_mut().remove(&self.0));
    }
}

/// Whether `map` holds a call to a template loader.
fn calls_render_function(map: &SymbolMap) -> bool {
    map.spans.iter().any(|span| {
        matches!(
            &span.kind,
            SymbolKind::FunctionCall {
                name,
                is_definition: false,
                ..
            } if is_render_function(name)
        )
    })
}

/// The argument at `position`, or the named argument `name`.
fn argument<'a, 'arena>(
    list: &'a ArgumentList<'arena>,
    position: usize,
    name: &str,
) -> Option<&'a Expression<'arena>> {
    let mut positional = 0;
    for argument in list.arguments.iter() {
        match argument {
            Argument::Positional(argument) if argument.ellipsis.is_none() => {
                if positional == position {
                    return Some(argument.value);
                }
                positional += 1;
            }
            Argument::Named(argument) if argument.name.value == name.as_bytes() => {
                return Some(argument.value);
            }
            _ => {}
        }
    }
    None
}

/// The string literal `expr` is, decoded.
fn literal<'arena>(expr: &Expression<'arena>, content: &str) -> Option<&'arena str> {
    crate::parser::resolved_string_literal_including_empty(expr, content).map(|(value, ..)| value)
}

/// The folders a path the call gives ends in, trimmed of slashes: the
/// literal itself, or the literal a concatenation ends with
/// (`plugin_dir_path( __FILE__ ) . 'templates/'`).  `None` when it ends in
/// something only known at runtime.
fn trailing_folders(expr: &Expression<'_>, content: &str) -> Option<String> {
    let mut expr = expr;
    loop {
        match expr {
            Expression::Parenthesized(inner) => expr = inner.expression,
            Expression::Binary(binary) if binary.operator.is_concatenation() => expr = binary.rhs,
            _ => break,
        }
    }
    // Only the folders after the last step up or across stand for
    // themselves (`__DIR__ . '/../views/'` ends in `views`).
    let path = literal(expr, content)?;
    let mut folders: Vec<&str> = Vec::new();
    for folder in path.split('/') {
        match folder {
            "" => {}
            "." | ".." => folders.clear(),
            folder => folders.push(folder),
        }
    }
    (!folders.is_empty()).then(|| folders.join("/"))
}

/// The folders a call looks its template up in: the theme's (its template
/// path) and the plugin's (the end of its default path).
fn folders(call: &ArgumentList<'_>, content: &str) -> Vec<String> {
    let mut folders = Vec::with_capacity(2);
    match argument(call, 2, "template_path") {
        None => folders.push(THEME_FOLDER.to_string()),
        Some(path) => match literal(path, content).map(|path| path.trim_matches('/')) {
            Some("") => folders.push(THEME_FOLDER.to_string()),
            Some(path) => folders.push(path.to_string()),
            None => {}
        },
    }
    match argument(call, 3, "default_path") {
        Some(path) if literal(path, content) != Some("") => {
            folders.extend(trailing_folders(path, content));
        }
        _ => folders.push(DEFAULT_FOLDER.to_string()),
    }
    folders
}

/// The calls and property literals of one file.
#[derive(Default)]
struct Found<'ast, 'arena> {
    calls: Vec<&'ast FunctionCall<'arena>>,
    /// Each class's span.
    classes: Vec<(u32, u32)>,
    /// Each string literal assigned to `$this->name`, or given as the
    /// default of a property: where, the property, and the literal.
    properties: Vec<(u32, &'arena str, &'arena str)>,
}

struct RenderWalker<'c> {
    content: &'c str,
}

impl<'ast, 'arena> Walker<'ast, 'arena, Found<'ast, 'arena>> for RenderWalker<'_> {
    crate::ast_walk::iterative_binary_walk!(Found<'ast, 'arena>);

    fn walk_in_function_call(
        &self,
        call: &'ast FunctionCall<'arena>,
        found: &mut Found<'ast, 'arena>,
    ) {
        if let Expression::Identifier(identifier) = call.function
            && is_render_function(bytes_to_str(identifier.value()))
        {
            found.calls.push(call);
        }
    }

    fn walk_in_class(&self, class: &'ast Class<'arena>, found: &mut Found<'ast, 'arena>) {
        let span = class.span();
        found.classes.push((span.start.offset, span.end.offset));
        for member in class.members.iter() {
            let ClassLikeMember::Property(Property::Plain(property)) = member else {
                continue;
            };
            for item in property.items.iter() {
                if let PropertyItem::Concrete(item) = item
                    && let Some(value) = literal(item.value, self.content)
                    && let Some(name) = crate::atom::literal_bytes_to_str(item.variable.name)
                {
                    found.properties.push((
                        item.span().start.offset,
                        name.trim_start_matches('$'),
                        value,
                    ));
                }
            }
        }
    }

    fn walk_in_assignment(
        &self,
        assignment: &'ast Assignment<'arena>,
        found: &mut Found<'ast, 'arena>,
    ) {
        if assignment.operator.is_assign()
            && let Some(name) = this_property(assignment.lhs)
            && let Some(value) = literal(assignment.rhs, self.content)
        {
            found
                .properties
                .push((assignment.span().start.offset, name, value));
        }
    }
}

/// The property `expr` reads off `$this`, when that is what it is.
fn this_property<'arena>(expr: &Expression<'arena>) -> Option<&'arena str> {
    let Expression::Access(Access::Property(access)) = expr else {
        return None;
    };
    let Expression::Variable(Variable::Direct(object)) = access.object else {
        return None;
    };
    let ClassLikeMemberSelector::Identifier(property) = &access.property else {
        return None;
    };
    (object.name == b"$this").then(|| bytes_to_str(property.value))
}

/// The template names the call's first argument gives: a literal, or the
/// literals the enclosing class assigns to the property it reads
/// (`$this->template_html`, which each of WooCommerce's emails sets).
fn template_names(call: &FunctionCall<'_>, found: &Found<'_, '_>, content: &str) -> Vec<String> {
    let Some(name) = argument(&call.argument_list, 0, "template_name") else {
        return Vec::new();
    };
    if let Some(name) = literal(name, content) {
        let name = name.trim_start_matches('/');
        return if name.is_empty() {
            Vec::new()
        } else {
            vec![name.to_string()]
        };
    }
    let Some(property) = this_property(name) else {
        return Vec::new();
    };
    let at = call.span().start.offset;
    let Some(&(start, end)) = found
        .classes
        .iter()
        .filter(|(start, end)| *start <= at && at < *end)
        .max_by_key(|(start, _)| *start)
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = found
        .properties
        .iter()
        .filter(|(offset, name, value)| {
            (start..end).contains(offset) && *name == property && !value.is_empty()
        })
        .map(|(_, _, value)| value.trim_start_matches('/').to_string())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The template loader calls in `content` whose template is known.
fn render_sites(content: &str) -> Vec<RenderSite> {
    crate::parser::with_parsed_program(content, "woocommerce_render_sites", |program, content| {
        let mut found = Found::default();
        RenderWalker { content }.walk_program(program, &mut found);
        found
            .calls
            .iter()
            .filter_map(|call| {
                let names = template_names(call, &found, content);
                let folders = folders(&call.argument_list, content);
                (!names.is_empty() && !folders.is_empty()).then(|| RenderSite {
                    offset: call.span().start.offset,
                    names,
                    folders,
                })
            })
            .collect()
    })
}

/// The path of the file at `uri`, written with `/`.
fn slash_path(uri: &str) -> Option<String> {
    let path = crate::util::uri_to_path(uri)?;
    Some(path.to_string_lossy().replace('\\', "/"))
}

/// Whether `name` can be bound by `extract()`.
fn is_variable_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.starts_with(|c: char| c.is_ascii_digit())
}

impl Backend {
    /// Keep the set of files that call a template loader in step with a
    /// published symbol map.  A caller published again may hand its
    /// templates something new, and so may every template it renders from,
    /// so the variables worked out so far go.
    ///
    /// A dependency's calls are left out, the way its hooks are.
    pub(crate) fn note_wordpress_template_renders(&self, uri: &str, map: &SymbolMap) {
        let calls = calls_render_function(map)
            && !self
                .workspace
                .vendor_uri_prefixes
                .lock()
                .iter()
                .any(|prefix| uri.starts_with(prefix.as_str()));
        let renders = &self.wordpress_templates;
        let was_calling = renders.callers.read().contains(uri);
        if !calls && !was_calling {
            return;
        }
        renders.sites.lock().remove(uri);
        renders.handed.lock().clear();
        if calls != was_calling {
            let mut callers = renders.callers.write();
            if calls {
                callers.insert(uri.to_string());
            } else {
                callers.remove(uri);
            }
        }
    }

    /// Forget a file that no longer exists.
    pub(crate) fn forget_wordpress_template_renders(&self, uri: &str) {
        let renders = &self.wordpress_templates;
        if renders.callers.write().remove(uri) {
            renders.sites.lock().remove(uri);
            renders.handed.lock().clear();
        }
    }

    /// Forget the variables worked out for every template, once a saved
    /// file may have changed what a caller's scope holds.
    pub(crate) fn forget_wordpress_template_variables(&self) {
        self.wordpress_templates.handed.lock().clear();
    }

    /// The calls of the caller at `uri` whose template is known.
    fn wordpress_render_sites(&self, uri: &str) -> Arc<Vec<RenderSite>> {
        let Some(map) = self.published_symbol_map(uri) else {
            return Arc::default();
        };
        if let Some(read) = self.wordpress_templates.sites.lock().get(uri)
            && Arc::ptr_eq(&read.read_with, &map)
        {
            return Arc::clone(&read.sites);
        }
        let sites = Arc::new(
            self.get_file_content_arc(uri)
                .map(|content| render_sites(&content))
                .unwrap_or_default(),
        );
        self.wordpress_templates.sites.lock().insert(
            uri.to_string(),
            ReadSites {
                read_with: map,
                sites: Arc::clone(&sites),
            },
        );
        sites
    }

    /// The variables WooCommerce's template loader hands the file at `uri`,
    /// read off the project's calls that render it.  `None` when no call
    /// renders it.
    pub(crate) fn wordpress_template_variables(
        &self,
        uri: &str,
    ) -> Option<Arc<Vec<HandedVariable>>> {
        if !uri.ends_with(".php") || self.wordpress_templates.callers.read().is_empty() {
            return None;
        }
        let generation = self.symbols.class_lookup_generation();
        if let Some(handed) = self.wordpress_templates.handed.lock().get(uri)
            && handed.generation == generation
        {
            return (!handed.variables.is_empty()).then(|| Arc::clone(&handed.variables));
        }
        let _resolving = Resolving::enter(uri)?;
        let variables = Arc::new(self.resolve_wordpress_template_variables(uri));
        self.wordpress_templates.handed.lock().insert(
            uri.to_string(),
            Handed {
                generation,
                variables: Arc::clone(&variables),
            },
        );
        (!variables.is_empty()).then_some(variables)
    }

    /// The variables handed to the template at `uri`, each name with its
    /// `$`, for the scope its top level starts with.
    pub(crate) fn wordpress_template_variables_seed(&self, uri: &str) -> Vec<(String, PhpType)> {
        self.wordpress_template_variables(uri)
            .map(|variables| {
                variables
                    .iter()
                    .map(|variable| (format!("${}", variable.name), variable.ty.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The names of the variables handed to the template at `uri`, each
    /// with its `$`, for completion.
    pub(crate) fn wordpress_template_variable_names(&self, uri: &str) -> Vec<String> {
        self.wordpress_template_variables(uri)
            .map(|variables| {
                variables
                    .iter()
                    .map(|variable| format!("${}", variable.name))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The type the variable `name` (with its `$`) is handed to the
    /// template at `uri` as.
    pub(crate) fn wordpress_template_variable_type(
        &self,
        uri: &str,
        name: &str,
    ) -> Option<PhpType> {
        let name = name.strip_prefix('$')?;
        self.wordpress_template_variables(uri)?
            .iter()
            .find(|variable| variable.name == name)
            .map(|variable| variable.ty.clone())
    }

    /// Go-to-definition on a template variable no code of the template
    /// assigns: the keys of the calls that hand it.
    pub(crate) fn wordpress_template_variable_definitions(
        &self,
        uri: &str,
        name: &str,
    ) -> Vec<Location> {
        let Some(variables) = self.wordpress_template_variables(uri) else {
            return Vec::new();
        };
        let Some(variable) = variables.iter().find(|variable| variable.name == name) else {
            return Vec::new();
        };
        let mut locations = Vec::with_capacity(variable.sources.len());
        for (caller, start, end) in &variable.sources {
            let (Some(target), Some(content)) = (
                crate::util::parse_url(caller),
                self.get_file_content_arc(caller),
            ) else {
                continue;
            };
            let lines = LineIndex::new(&content);
            locations.push(Location {
                uri: target,
                range: tower_lsp_server::gen_lsp_types::Range {
                    start: lines.position(*start as usize),
                    end: lines.position(*end as usize),
                },
            });
        }
        locations
    }

    /// Work out what the calls that render the template at `uri` hand it.
    fn resolve_wordpress_template_variables(&self, uri: &str) -> Vec<HandedVariable> {
        let Some(path) = slash_path(uri) else {
            return Vec::new();
        };
        let mut callers: Vec<String> = self
            .wordpress_templates
            .callers
            .read()
            .iter()
            .cloned()
            .collect();
        callers.sort_unstable();
        let mut passed: Vec<(String, Vec<PhpType>, Vec<KeySource>)> = Vec::new();
        for caller in &callers {
            let sites = self.wordpress_render_sites(caller);
            let offsets: Vec<u32> = sites
                .iter()
                .filter(|site| site.renders(&path))
                .map(|site| site.offset)
                .collect();
            if offsets.is_empty() {
                continue;
            }
            for (name, ty, start, end) in self.wordpress_passed_arguments(caller, &offsets) {
                let source = (caller.clone(), start, end);
                match passed.iter_mut().find(|(known, ..)| *known == name) {
                    Some((_, types, sources)) => {
                        types.push(ty);
                        sources.push(source);
                    }
                    None => passed.push((name, vec![ty], vec![source])),
                }
            }
        }
        passed
            .into_iter()
            .map(|(name, types, sources)| HandedVariable {
                name,
                ty: crate::template::call_site::join_call_site_types(types),
                sources,
            })
            .collect()
    }

    /// What the calls at `offsets` of the caller at `uri` pass in their
    /// arguments array: each variable's name, type, and the byte range of
    /// the key that names it.
    fn wordpress_passed_arguments(
        &self,
        uri: &str,
        offsets: &[u32],
    ) -> Vec<(String, PhpType, u32, u32)> {
        let Some(content) = self.get_file_content_arc(uri) else {
            return Vec::new();
        };
        // The caller is resolved in its own scope, whose offsets have
        // nothing to do with the file being walked on this thread.
        let _isolated = (
            crate::type_engine::variable::forward_walk::suspend_diagnostic_scope(),
            crate::type_engine::resolver::with_isolated_chain_cache(),
            crate::type_engine::call_resolution::isolated_type_engine_caches(),
        );
        let _parse = crate::parser::with_parse_cache_arc(Arc::clone(&content));
        let file = self.file_context_in(uri, &content);
        let loaders = self.file_loaders(&file);
        crate::parser::with_parsed_program(
            &content,
            "woocommerce_template_args",
            |program, content| {
                let mut found = Found::default();
                RenderWalker { content }.walk_program(program, &mut found);
                let mut passed = Vec::new();
                for call in &found.calls {
                    let at = call.span().start.offset;
                    if !offsets.contains(&at) {
                        continue;
                    }
                    let Some(args) = argument(&call.argument_list, 1, "args") else {
                        continue;
                    };
                    let resolve = |expr: &Expression<'_>| {
                        let offset = expr.span().start.offset;
                        let ctx = loaders.var_ctx_at(content, offset);
                        let ty = match expr {
                        Expression::Variable(Variable::Direct(variable)) => {
                            crate::type_engine::variable::resolution::resolve_variable_php_type(
                                ctx.var_query(bytes_to_str(variable.name), offset),
                            )
                        }
                        expr => crate::type_engine::variable::iterable_elements::resolve_expression_type(
                            expr, &ctx,
                        ),
                    }?;
                        // The template has no class of its own for `$this`,
                        // `self` or `static` to mean.
                        Some(match loaders.enclosing_class(offset) {
                            Some(class) => {
                                ty.resolve_self_refs(&class.fqn(), class.parent_class.as_deref())
                            }
                            None => ty,
                        })
                    };
                    if let Some(elements) = crate::parser::array_literal_elements(args) {
                        for element in elements.iter() {
                            let ArrayElement::KeyValue(entry) = element else {
                                continue;
                            };
                            let Some((key, start, end)) =
                                crate::parser::resolved_string_literal(entry.key, content)
                            else {
                                continue;
                            };
                            if !is_variable_name(key) {
                                continue;
                            }
                            let ty = resolve(entry.value).unwrap_or_else(PhpType::mixed);
                            passed.push((key.to_string(), ty, start as u32, end as u32));
                        }
                        continue;
                    }
                    let span = args.span();
                    if let Some(ty) = resolve(args)
                        && let TypeKind::ArrayShape(entries, _) = ty.kind()
                    {
                        for entry in entries {
                            if let Some(key) =
                                entry.key.as_deref().filter(|key| is_variable_name(key))
                            {
                                passed.push((
                                    key.to_string(),
                                    entry.value_type.clone(),
                                    span.start.offset,
                                    span.end.offset,
                                ));
                            }
                        }
                    }
                }
                passed
            },
        )
    }
}

#[cfg(test)]
#[path = "templates_tests.rs"]
mod tests;

//! The entity types a Drupal entity class declares, by attribute or by the
//! annotation older code uses, the route names Drupal's static and
//! constructor calls read, the libraries a render array attaches, and the
//! methods and functions a form or render array's callbacks name (see
//! [`crate::drupal`]).

mod base_field_spans;
mod callback_spans;
mod config_spans;
mod entity_type_spans;
mod hook_spans;
mod permission_spans;
mod plugin_spans;
mod render_spans;
mod route_spans;

use crate::drupal::hooks::DrupalFile;
use crate::drupal::sites::{
    BaseFieldMethodSite, ComputedHookSite, DrupalCallbackSite, DrupalFieldSites, DrupalRouteSite,
    EntityTypeSite, FieldItemSite, FileFacts, HookSite, ModuleGuard, PluginClassSite,
    PluginDeclarationSite, PluginManagerSite,
};
use crate::parser::resolved_string_literal;
use crate::symbol_map::extraction::prelude::*;
use callback_spans::has_callback_key;

pub(crate) use base_field_spans::{emit_drupal_base_field_methods, emit_drupal_field_item_sites};
pub(crate) use callback_spans::{emit_drupal_callback_assignment, emit_drupal_callback_spans};
pub(crate) use config_spans::{
    emit_drupal_config_target_entry_spans, emit_drupal_config_target_spans,
    emit_drupal_editable_config_spans, record_drupal_config_key_sites,
    record_drupal_config_list_sites, record_drupal_field_name_sites,
};
pub(crate) use entity_type_spans::{emit_drupal_entity_type_spans, is_entity_type_attribute};
pub(crate) use hook_spans::{
    emit_drupal_computed_hook_sites, emit_drupal_hook_attribute_spans, emit_drupal_hook_doc_span,
    emit_drupal_procedural_hook_span, hook_invocation, is_hook_attribute,
    record_drupal_hook_invocations,
};
pub(crate) use permission_spans::{
    emit_drupal_function_permission_spans, emit_drupal_requirement_permission_spans,
    emit_drupal_route_permission_spans, emit_drupal_static_permission_spans,
};
pub(crate) use plugin_spans::{
    emit_drupal_plugin_declarations, emit_drupal_plugin_manager, emit_drupal_static_plugin_span,
    record_drupal_plugin_sites,
};
pub(crate) use render_spans::{
    emit_drupal_attached_array_spans, emit_drupal_attached_assignment_spans,
    emit_drupal_render_array_assignment, emit_drupal_render_array_spans,
    emit_drupal_render_element_assignment, emit_drupal_render_element_reads,
    emit_drupal_render_element_spans,
};
pub(crate) use route_spans::{
    emit_drupal_route_attribute_spans, emit_drupal_route_builder_spans, emit_drupal_route_span,
    emit_drupal_url_spans, name_shape, record_drupal_route_parameter_sites,
};

/// What the walk keeps for Drupal while it reads a file.
pub(crate) struct ExtractionState {
    /// The entity types the file's entity classes declare.
    entity_types: Vec<EntityTypeSite>,
    base_field_methods: Vec<BaseFieldMethodSite>,
    field_items: Vec<FieldItemSite>,
    /// The classes the file's Drupal plugin declarations are written on.
    plugin_classes: Vec<PluginClassSite>,
    plugin_managers: Vec<PluginManagerSite>,
    plugins: Vec<PluginDeclarationSite>,
    /// Whether the file is a Drupal site's and says `#type`, the key a
    /// render array names its element under.  Spares every other file's
    /// arrays and assignments the look.
    type_keys: bool,
    /// Likewise for `#theme`, the key a render array names its theme hook
    /// under, which `#theme_wrappers` starts with.
    theme_keys: bool,
    /// Likewise for the keys a form or render array holds its callbacks
    /// under, such as `#submit` and `#pre_render`.
    callback_keys: bool,
    /// Likewise for `#attached`, the only key of a render array its
    /// libraries are attached under.
    attached: bool,
    route_patterns: Vec<String>,
    route_aliases: Vec<String>,
    /// The Drupal routes the file's `#[Route]` attributes declare.
    routes: Vec<DrupalRouteSite>,
    hooks: Vec<HookSite>,
    computed_hooks: Vec<ComputedHookSite>,
    callbacks: Vec<DrupalCallbackSite>,
    /// What the file holds of Drupal hooks, which its path says.
    file: DrupalFile,
    /// A procedural function with `#[ProceduralHookScanStop]` was read:
    /// Drupal's hook collector reads no function after it.
    hook_scan_stopped: bool,
    /// Whether the project is a Drupal site, so the file's module guards
    /// are read when the walk is done.
    enabled: bool,
}

impl ExtractionState {
    /// The state for `content`, a file of a Drupal site when `enabled`,
    /// whose path says it holds `file` of Drupal hooks.
    pub(crate) fn new(enabled: bool, content: &str, file: DrupalFile) -> Self {
        let says = |key: &[u8]| enabled && memchr::memmem::find(content.as_bytes(), key).is_some();
        Self {
            entity_types: Vec::new(),
            base_field_methods: Vec::new(),
            field_items: Vec::new(),
            plugin_classes: Vec::new(),
            plugin_managers: Vec::new(),
            plugins: Vec::new(),
            type_keys: says(b"#type"),
            theme_keys: says(b"#theme"),
            callback_keys: enabled && has_callback_key(content),
            attached: says(b"#attached"),
            route_patterns: Vec::new(),
            route_aliases: Vec::new(),
            routes: Vec::new(),
            hooks: Vec::new(),
            computed_hooks: Vec::new(),
            callbacks: Vec::new(),
            file,
            hook_scan_stopped: false,
            enabled,
        }
    }

    /// What the file records for Drupal, once the walk of `program` is
    /// done.
    pub(crate) fn finish(mut self, program: &Program<'_>, content: &str) -> FileFacts {
        self.entity_types.sort_by_key(|s| s.start);
        self.plugin_classes.sort_by_key(|s| s.start);
        self.plugins.sort_by_key(|s| s.start);
        self.hooks.sort_by_key(|s| s.start);
        self.hooks.dedup_by_key(|s| s.start);
        self.callbacks.sort_by_key(|s| s.start);
        self.callbacks.dedup_by_key(|s| s.start);
        self.callbacks.shrink_to_fit();
        FileFacts {
            entity_types: self.entity_types,
            fields: DrupalFieldSites {
                base_field_methods: self.base_field_methods,
                field_items: self.field_items,
                storage: None,
            }
            .boxed(),
            plugin_classes: self.plugin_classes,
            plugin_managers: self.plugin_managers,
            plugins: self.plugins,
            module_guards: if self.enabled {
                module_guards(program, content)
            } else {
                Vec::new()
            },
            route_patterns: self.route_patterns,
            route_aliases: self.route_aliases,
            routes: self.routes,
            hooks: self.hooks,
            computed_hooks: self.computed_hooks,
            callbacks: self.callbacks,
        }
    }
}

/// The annotations that open a line of the docblock `doc`: each one's name
/// as written, and the offset just past its `(`.
fn doc_annotations(doc: &str) -> impl Iterator<Item = (&str, usize)> {
    doc.match_indices('@').filter_map(move |(at, _)| {
        let line_start = doc[..at].rfind('\n').map_or(0, |newline| newline + 1);
        if !doc[line_start..at]
            .chars()
            .all(|c| c.is_whitespace() || c == '*' || c == '/')
        {
            return None;
        }
        let rest = &doc[at + 1..];
        let length = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '\\'))
            .unwrap_or(rest.len());
        let name = &rest[..length];
        let opens = rest[length..].starts_with('(');
        let capitalised = name
            .trim_start_matches('\\')
            .starts_with(|c: char| c.is_ascii_uppercase());
        (opens && capitalised).then_some((name, at + 1 + length + 1))
    })
}

/// A `key = "value"` pair of an annotation, with the keys of the `{…}`
/// blocks around it.
struct AnnotationEntry<'d> {
    path: Vec<&'d str>,
    key: &'d str,
    value_start: usize,
    value_end: usize,
    /// The value is a string; else it is a bare word, such as `TRUE`.
    quoted: bool,
}

/// Every `key = "value"` pair of the annotation whose arguments start at
/// `from` in `doc`, up to its closing parenthesis.  Keys may be quoted.
fn annotation_entries(doc: &str, from: usize) -> Vec<AnnotationEntry<'_>> {
    let bytes = doc.as_bytes();
    let mut entries = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    // The key read last, waiting for its `=`, and whether the `=` came.
    let mut key: Option<&str> = None;
    let mut assigned = false;
    let mut parens = 0usize;
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i + 1;
                let Some(len) = doc[start..].find('"') else {
                    break;
                };
                let end = start + len;
                if assigned {
                    if let Some(name) = key.take() {
                        entries.push(AnnotationEntry {
                            path: path.clone(),
                            key: name,
                            value_start: start,
                            value_end: end,
                            quoted: true,
                        });
                    }
                    assigned = false;
                } else {
                    key = Some(&doc[start..end]);
                }
                i = end + 1;
                continue;
            }
            b'=' => assigned = key.is_some(),
            b'{' => {
                if assigned && let Some(name) = key.take() {
                    path.push(name);
                } else {
                    path.push("");
                }
                assigned = false;
            }
            b'}' => {
                path.pop();
                key = None;
                assigned = false;
            }
            // A nested annotation's own pairs (`@Translation(context = …)`)
            // are not the entity type's.
            b'(' => {
                parens += 1;
                path.push("(");
                key = None;
                assigned = false;
            }
            b')' => {
                if parens == 0 {
                    break;
                }
                parens -= 1;
                path.pop();
                key = None;
                assigned = false;
            }
            b',' => {
                key = None;
                assigned = false;
            }
            byte if byte.is_ascii_alphabetic() || byte == b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if !assigned {
                    key = Some(&doc[start..i]);
                } else {
                    // A bare value: `TRUE`, a constant, or the name of a
                    // nested annotation.
                    if let Some(name) = key.take() {
                        entries.push(AnnotationEntry {
                            path: path.clone(),
                            key: name,
                            value_start: start,
                            value_end: i,
                            quoted: false,
                        });
                    }
                    assigned = false;
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    entries
}

/// The code `program` runs only when a module is installed (see
/// [`ModuleGuard`]): the branch an `if` takes when a `moduleExists('m')`
/// it requires holds, and the rest of a block after an `if` that leaves
/// it when one is false.
pub(crate) fn module_guards(program: &Program<'_>, content: &str) -> Vec<ModuleGuard> {
    use mago_syntax::cst::Node;
    let mut guards = Vec::new();
    let guard_list = |statements: &[Statement<'_>], end: u32, guards: &mut Vec<ModuleGuard>| {
        for statement in statements {
            let Statement::If(if_stmt) = statement else {
                continue;
            };
            let then: Vec<&Statement<'_>> = if_stmt.body.statements().iter().collect();
            let (Some(first), Some(last)) = (then.first(), then.last()) else {
                continue;
            };
            let mut required = Vec::new();
            collect_required_modules(if_stmt.condition, true, content, &mut required);
            for module in required {
                guards.push(ModuleGuard {
                    start: first.span().start.offset,
                    end: last.span().end.offset,
                    module,
                });
            }
            // `if (!moduleExists('m')) { return; }` with nothing else to
            // run guards what follows it.
            let has_else = !if_stmt.body.else_if_statements().is_empty()
                || if_stmt.body.else_statements().is_some();
            let leaves = then.iter().any(|statement| {
                crate::type_engine::type_ops::condition_facts::statement_leaves_block(
                    statement,
                    &|_| false,
                )
            });
            if !has_else && leaves {
                let mut missing = Vec::new();
                collect_required_modules(if_stmt.condition, false, content, &mut missing);
                let start = if_stmt.span().end.offset;
                for module in missing {
                    guards.push(ModuleGuard { start, end, module });
                }
            }
        }
    };
    guard_list(
        program.statements.as_slice(),
        program.span().end.offset,
        &mut guards,
    );
    crate::parser::for_each_node_with_ancestors(Node::Program(program), |node, _| {
        if let Node::Block(block) = node {
            guard_list(
                block.statements.as_slice(),
                block.span().end.offset,
                &mut guards,
            );
        }
    });
    guards
}

/// Add to `modules` each module whose `moduleExists('m')` must be `holds`
/// for `condition` to be true: the call itself, or under a `!`, an `&&`,
/// or, for a call that must be false, an `||`.
fn collect_required_modules(
    condition: &Expression<'_>,
    holds: bool,
    content: &str,
    modules: &mut Vec<String>,
) {
    match condition {
        Expression::Parenthesized(inner) => {
            collect_required_modules(inner.expression, holds, content, modules)
        }
        Expression::UnaryPrefix(unary) if matches!(unary.operator, UnaryPrefixOperator::Not(_)) => {
            collect_required_modules(unary.operand, !holds, content, modules)
        }
        Expression::Binary(binary)
            if (holds
                && matches!(
                    binary.operator,
                    BinaryOperator::And(_) | BinaryOperator::LowAnd(_)
                ))
                || (!holds
                    && matches!(
                        binary.operator,
                        BinaryOperator::Or(_) | BinaryOperator::LowOr(_)
                    )) =>
        {
            collect_required_modules(binary.lhs, holds, content, modules);
            collect_required_modules(binary.rhs, holds, content, modules);
        }
        Expression::Call(Call::Method(call)) if holds => {
            let ClassLikeMemberSelector::Identifier(name) = &call.method else {
                return;
            };
            if !bytes_to_str(name.value).eq_ignore_ascii_case("moduleExists") {
                return;
            }
            if let Some((module, _, _)) = call
                .argument_list
                .arguments
                .first()
                .and_then(|argument| resolved_string_literal(argument.value(), content))
                && !module.is_empty()
            {
                modules.push(module.to_string());
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;

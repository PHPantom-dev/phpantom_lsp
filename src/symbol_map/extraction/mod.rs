//! AST extraction for the symbol map.
//!
//! This module walks the `mago_syntax` AST and emits [`SymbolSpan`],
//! [`VarDefSite`], [`TemplateParamDef`], and [`CallSite`] entries for
//! every navigable symbol occurrence.  The entry point is
//! [`extract_symbol_map`].

use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::docblock::{
    DocblockSymbols, InlineDocblock, class_ref_span, class_ref_span_ctx, extract_docblock_symbols,
    extract_docblock_symbols_covering, get_docblock_text_with_offset, inline_docblocks_above,
    is_navigable_type,
};
use super::morph_columns::{record_morph_column_call, record_morph_column_comparison};
use super::{
    CallArg, CallArgKind, CallExpression, CallSites, ClassRefContext, DocblockMemberRef,
    MorphColumnSite, NestedRanges, PropertyUse, SelfStaticParentKind, SubjectText, SymbolKind,
    SymbolMap, SymbolSpan, TemplateParamDef, TypedReceiverSite, UntypedClosureSite, VarDefKind,
    VarDefSite,
};
use crate::atom::{bytes_to_str, literal_bytes_to_str};
use crate::magento::{
    emit_magento_enabled_modules, record_magento_module_registration,
    record_magento_string_constant, record_magento_template_call, record_magento_template_property,
};
use crate::names::OwnedResolvedNames;
use crate::util::strip_fqn_prefix;
use crate::yii::{
    emit_yii_active_record_spans, emit_yii_asset_bundle_spans, emit_yii_definition_spans,
    emit_yii_form_property_spans, emit_yii_route_argument_spans, mark_yii_param_reads_optional,
    note_yii_query_assignment, record_yii_alias, record_yii_css_class_sites, record_yii_param_read,
    record_yii_query_chain, record_yii_route_chain, record_yii_translator_sites,
    record_yii_url_argument_sites, record_yii_view_sites,
};

// ─── Extraction context ─────────────────────────────────────────────────────

/// Bundles the mutable accumulators and read-only context threaded through
/// every `extract_from_*` function.
///
/// Before this struct existed, each extractor took 7–8 parameters (the five
/// `Vec`s plus `trivias`, `content`, and sometimes `scope_start`).  Grouping
/// them here eliminates the `#[allow(clippy::too_many_arguments)]` annotations
/// that were required on 19 functions and makes it trivial to add new
/// accumulated data in the future without touching every call site.
pub(crate) struct ExtractionCtx<'a> {
    /// Navigable symbol spans (class refs, member accesses, variables, …).
    pub(crate) spans: Vec<SymbolSpan>,
    /// Where the name of each property used as something other than a read
    /// starts, and what it is used as (see [`property_uses`]).
    pub(crate) property_uses: Vec<(u32, PropertyUse)>,
    /// Start offsets of the docblocks the AST walk has already extracted
    /// symbols from, so the sweep for floating docblocks does not parse
    /// them a second time.
    pub(crate) walked_docblocks: Vec<u32>,
    /// Variable definition sites (assignments, parameters, foreach, …).
    pub(crate) var_defs: Vec<VarDefSite>,
    /// Scope ranges `(start, end)` for functions, methods, closures, etc.
    pub(crate) scopes: Vec<(u32, u32)>,
    /// Scope start offsets of arrow functions (inheriting scopes).
    pub(crate) arrow_fn_scopes: Vec<u32>,
    /// Body boundaries `(body_start, body_end)` for closures and arrow fns.
    /// For closures the body start is the `{` offset; for arrow functions
    /// it is the `=>` token offset.  Used by signature help suppression.
    pub(crate) body_scopes: Vec<(u32, u32)>,
    /// `(name token, body start)` for every named function-like this file
    /// declares.  A function's parameters sit between the two, and a closure
    /// written in a parameter's default value opens a scope in that stretch
    /// too, so pairing the two is what tells one function's parameter list
    /// from the next function's.
    pub(crate) named_function_bodies: Vec<(u32, u32)>,
    /// Narrowing block boundaries `(start, end)` for if-body, elseif-body,
    /// else-body, match-arm, and switch-case blocks.  Used by the
    /// diagnostic subject cache to determine whether two variable accesses
    /// are in the same narrowing context.  Accesses in the same block get
    /// the same instanceof narrowing applied and can share a cache entry.
    pub(crate) narrowing_blocks: Vec<(u32, u32)>,
    /// Offsets of `assert($var instanceof ...)` expression statements.
    /// Used as sequential narrowing boundaries in the diagnostic cache.
    pub(crate) assert_narrowing_offsets: Vec<u32>,
    /// `@template` parameter definitions with their scoping ranges.
    pub(crate) template_defs: Vec<TemplateParamDef>,
    /// Call-site records for signature help and conditional return types.
    pub(crate) call_sites: CallSites,
    /// `(start, args_start)` of each call written as a statement of its own.
    pub(crate) discarded_calls: Vec<(u32, u32)>,
    /// `(start, args_start)` of each function, method, and static method
    /// call.
    pub(crate) value_calls: Vec<(u32, u32)>,
    /// `args_start` of each call whose value nothing reads.
    pub(crate) unused_result_calls: Vec<u32>,
    /// See [`SymbolMap::implicit_accesses`].
    pub(crate) implicit_accesses: Vec<SymbolSpan>,
    /// Ranges where `break` is valid (loops and `switch`).
    pub(crate) breakable_scopes: Vec<(u32, u32)>,
    /// Ranges where `continue` is valid (loops only).
    pub(crate) loop_scopes: Vec<(u32, u32)>,
    /// Ranges of `switch` bodies (where `case/default` labels are valid).
    pub(crate) switch_scopes: Vec<(u32, u32)>,
    /// Ranges of static method bodies `(start_offset, end_offset)`.
    /// Used to detect whether `$this` is unavailable at a given offset.
    pub(crate) static_method_scopes: Vec<(u32, u32)>,
    /// Ranges of non-static (instance) method bodies.
    pub(crate) instance_method_scopes: Vec<(u32, u32)>,
    /// Trivia (comments, whitespace) from the parsed program.
    pub(crate) trivias: &'a [Trivia<'a>],
    /// The full source text of the file being extracted.
    pub(crate) content: &'a str,
    /// Semantic names resolved by `mago-names` for this file. Production
    /// indexing supplies this so Laravel-specific syntax does not guess from
    /// an alias or a namespace-local homonym. Syntax-only tests omit it.
    pub(crate) resolved_names: Option<&'a OwnedResolvedNames>,
    /// Framework references whose meaning depends on a workspace symbol being
    /// absent. They are activated after the batch publishes its declarations.
    pub(crate) conditional_string_key_spans: Vec<super::ConditionalSpan>,
    /// Closures and arrow functions passed as arguments to callable-typed
    /// parameters, used by inlay hints.
    pub(crate) untyped_closure_sites: Vec<UntypedClosureSite>,
    /// String keys whose receiver only a type settles, left for
    /// `Backend::typed_receiver_spans_for` to confirm.
    pub(crate) typed_receiver_sites: Vec<TypedReceiverSite>,
    /// Possible morph aliases whose model and type column are resolved lazily.
    pub(crate) morph_column_sites: Vec<MorphColumnSite>,
    /// The model argument of each authorization check that named one.
    pub(crate) gate_subjects: Vec<crate::symbol_map::GateSubject>,
    /// What the walk keeps for Symfony while it reads the file.
    pub(crate) symfony_state: crate::symfony::ExtractionState,
    /// What the file records for Twig.
    pub(crate) twig_facts: crate::twig::FileFacts,
    /// What the walk keeps for Drupal while it reads the file.
    pub(crate) drupal_state: crate::drupal::ExtractionState,
    /// Current conditional nesting depth (if/else, switch, while, for, etc.).
    /// Incremented when entering a conditional block, decremented when leaving.
    pub(crate) cond_nesting_depth: u16,
    /// Stack of block-end offsets for each conditional nesting level.
    /// The top of the stack is the end of the innermost conditional block.
    pub(crate) cond_block_end_stack: Vec<u32>,
    /// Whether the file imports from `Illuminate\Container\Attributes\`
    /// (checked once lazily, cached for all attribute inspections).
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub(crate) has_laravel_container_attrs: Option<bool>,
    /// Whether the file imports from `PHPUnit\Framework\Attributes\`, cached
    /// the same way as [`Self::has_laravel_container_attrs`].
    pub(crate) has_phpunit_attrs: Option<bool>,
    /// Whether the file imports from `Codeception\Attribute\`, cached the
    /// same way.
    pub(crate) has_codeception_attrs: Option<bool>,
    /// Whether the file imports from `Illuminate\Foundation\Http\Attributes\`,
    /// cached the same way.  Gates recognition of a short `#[RedirectToRoute]`
    /// as a route-name reference.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub(crate) has_laravel_http_attrs: Option<bool>,
    /// Whether the members currently being extracted belong to a class that
    /// syntactically extends an Artisan console command (or is `#[AsCommand]`
    /// decorated).  Gates recognition of `$this->call('cmd')` /
    /// `$this->callSilently('cmd')` as command-name references.
    pub(crate) in_console_command: bool,
    /// Whether the members currently being extracted belong to a class that
    /// syntactically extends `Illuminate\Mail\Mailable`.  Gates recognition
    /// of `$this->view('emails.shipped')` and of `new Content(view: …)` as
    /// view-name references.
    pub(crate) in_mailable: bool,
    /// The `@coversDefaultClass` of the class whose members are currently
    /// being extracted.  It is what gives `@covers ::name` on a test method
    /// a subject; without one that shape names a global function.
    pub(crate) covers_default_class: Option<crate::atom::Atom>,
    /// Whether the project builds a Symfony service container.  Gates the
    /// container calls recorded for the type engine to confirm, which
    /// `get()` and `set()` would otherwise record all over any other
    /// project.
    pub(crate) symfony: bool,
    /// Whether the project uses Laravel.  Gates the `env()` reads, the
    /// view-receiver sites and the morph column sites, which every plain
    /// `->make('x')` or `$x->prop === 'literal'` would otherwise record.
    pub(crate) laravel: bool,
    /// Whether the project builds a Symfony service container, as Symfony
    /// and Drupal both do.  Gates the container lookups recorded for the
    /// type engine to confirm as naming a service or a parameter.
    pub(crate) service_container: bool,
    /// Whether the project is a Drupal site.  Gates the lookups only
    /// Drupal makes, such as `\Drupal::service()`, the entity types an
    /// entity class declares, and the entity type IDs its manager reads.
    pub(crate) drupal: bool,
    /// Whether the project is a Magento project.  Gates the event names
    /// recorded for the type engine to confirm as dispatched by its event
    /// manager, and the template names a block's `setTemplate()` and
    /// `$_template` read.
    pub(crate) magento: bool,
    /// Whether the project uses Twig, outside Symfony too.  Gates the
    /// `render()` calls recorded for the type engine to confirm as naming
    /// a template.
    pub(crate) twig: bool,
    /// What the walk keeps for Yii while it reads the file.
    pub(crate) yii_state: crate::yii::ExtractionState<'a>,
    /// Where the name of the class being extracted is written, for the
    /// controller a renderer's `withController($this)` names and the class a
    /// Twig extension's `[$this, 'method']` callable calls.
    pub(crate) class_name_offset: Option<u32>,
    /// The `try` blocks whose `catch` copes with a missing name, by byte
    /// range, with the kinds of name it copes with (see
    /// [`crate::symbol_map::LookupGuards`]).
    pub(crate) lookup_guards: Vec<(u32, u32, u8)>,
    /// The variables and properties the file assigns a router or a Twig
    /// environment it builds itself, by their text, with the kind of name
    /// they hold as a guard bit (see [`crate::symbol_map::LookupGuards`]).
    pub(crate) own_receivers: Vec<(String, u8)>,
    /// Where the name of each lookup on something that may be one of
    /// [`Self::own_receivers`] starts, with the text of the receiver and the
    /// kind of name it looks up as a guard bit.
    pub(crate) own_receiver_lookups: Vec<(u32, String, u8)>,
    /// Whether the file declares a Twig loader class of its own.
    pub(crate) declares_twig_loader: bool,
    /// Whether the project is a Yii application, which [`Self::yii_dir`]
    /// says.  Gates the route definitions, the route arguments, and the URL
    /// generator calls recorded for the type engine to confirm.
    pub(crate) yii: bool,
    /// The routes the file declares.
    pub(crate) routes: Vec<crate::symbol_map::RouteSite>,
    /// Whether the project uses Tempest.  Gates the route attributes
    /// recorded for the type engine to confirm.
    pub(crate) tempest: bool,
    /// The Tempest route attributes and `uri()` calls found so far.
    pub(crate) tempest_routes: crate::tempest::FileRoutesBuilder,
    /// Whether the file is handed the Yii `$params` (see
    /// [`Frameworks::yii_params`]).
    pub(crate) yii_params: bool,
    /// What the walk keeps for Doctrine while it reads the file.
    pub(crate) doctrine_state: crate::doctrine::ExtractionState<'a>,
    /// The subject texts of the method chains read so far.
    pub(crate) spine_texts: SpineTexts,
    /// The methods `'Class::method'` strings and `['Class', 'method']`
    /// arrays name, kept aside until the walk ends so that a span a
    /// framework reads into the same strings (a view name, a column list)
    /// wins over the guess.  Each is the span with the extent of the
    /// strings it was read from.
    pub(crate) string_callables: Vec<(SymbolSpan, (u32, u32))>,
    /// The file's functions and methods that wrap `define()`, whose calls
    /// declare a constant the way a `define()` call does.
    pub(crate) define_wrappers: Vec<crate::parser::DefineWrapper>,
}

/// A variable token's name without its `$`.
pub(crate) fn bare_variable_name(raw: &[u8]) -> String {
    let name = bytes_to_str(raw);
    name.strip_prefix('$').unwrap_or(name).to_string()
}

/// Whether a string literal's `name` is a plain PHP identifier, so that
/// prose such as `[$a, 'some text']` or `#[CoversMethod(Foo::class, 'not a
/// name')]` is not turned into a symbol.
pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The [`SymbolKind::ClassReference`] span for a class name written as an
/// identifier in code.
fn identifier_class_ref(ident: &Identifier<'_>, context: ClassRefContext) -> SymbolSpan {
    let span = ident.span();
    class_ref_span_ctx(
        span.start.offset,
        span.end.offset,
        bytes_to_str(ident.value()),
        context,
    )
}

impl<'a> ExtractionCtx<'a> {
    /// Extract the symbols of a docblock attached to a node the walk is
    /// visiting.  `inherited_default` is the `@coversDefaultClass` of the
    /// enclosing class, if any.
    fn docblock_symbols(
        &mut self,
        docblock: &str,
        base_offset: u32,
        inherited_default: Option<crate::atom::Atom>,
    ) -> DocblockSymbols {
        self.walked_docblocks.push(base_offset);
        extract_docblock_symbols_covering(docblock, base_offset, &mut self.spans, inherited_default)
    }

    /// [`Self::docblock_symbols`] for a docblock written above a statement
    /// in a body, which may be a plain comment's.
    fn inline_docblock_symbols(&mut self, docblock: &InlineDocblock<'_>) -> DocblockSymbols {
        self.walked_docblocks.push(docblock.start);
        extract_docblock_symbols(&docblock.text, docblock.offset, &mut self.spans)
    }

    pub(crate) fn resolved_name_at(&self, offset: u32) -> Option<&'a str> {
        self.resolved_names.and_then(|names| names.get(offset))
    }

    /// Record that the variable `name` (without `$`) is defined by the
    /// token at `offset`, visible from `effective_from` in the scope that
    /// starts at `scope_start`, inside the conditional block the walk is
    /// currently in.
    fn push_var_def(
        &mut self,
        offset: u32,
        name: String,
        kind: VarDefKind,
        scope_start: u32,
        effective_from: u32,
    ) {
        self.var_defs.push(VarDefSite {
            offset,
            name,
            kind,
            scope_start,
            effective_from,
            nesting_depth: self.cond_nesting_depth,
            block_end: self
                .cond_block_end_stack
                .last()
                .copied()
                .unwrap_or(u32::MAX),
        });
    }

    /// Record a variable token `[start, end)` that both navigates (a
    /// `Variable` span) and defines the variable, effective at once.
    fn push_variable_definition(
        &mut self,
        (start, end): (u32, u32),
        name: String,
        kind: VarDefKind,
        scope_start: u32,
    ) {
        self.spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::Variable {
                name: crate::atom::atom(&name),
            },
        });
        self.push_var_def(start, name, kind, scope_start, start);
    }

    /// Move conditional string keys emitted since
    /// `start` into the dormant candidate list. The tail is normally one
    /// span, so removing in place avoids allocating a temporary vector on
    /// this already-rare path.
    #[cfg(feature = "laravel")]
    pub(crate) fn defer_string_key_spans_since(
        &mut self,
        start: usize,
        dependency: super::StringKeyDependency,
    ) {
        let spans = &mut self.spans;
        let candidates = &mut self.conditional_string_key_spans;
        for span in spans.drain(start..) {
            debug_assert!(matches!(&span.kind, SymbolKind::StringKey { .. }));
            candidates.push(super::ConditionalSpan::new(dependency, span));
        }
    }
}

/// The keys of an array literal of route parameters, or of a Yii URL
/// generator's route arguments, that are written out, each with the byte
/// range of its text.
#[cfg(any(feature = "drupal", feature = "yii"))]
pub(crate) fn parameter_keys<'arena>(
    parameters: &Expression<'arena>,
    content: &str,
) -> Vec<(&'arena str, u32, u32)> {
    let Some(entries) = crate::parser::array_literal_elements(parameters) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| match entry {
            ArrayElement::KeyValue(entry) => {
                crate::parser::resolved_string_literal(entry.key, content)
            }
            _ => None,
        })
        .filter(|(key, _, _)| !key.is_empty())
        .map(|(key, start, end)| (key, start as u32, end as u32))
        .collect()
}

/// The class whose members are being extracted, fully qualified.
#[cfg(any(feature = "magento", feature = "twig"))]
pub(crate) fn enclosing_class<'a>(ctx: &ExtractionCtx<'a>) -> Option<&'a str> {
    ctx.class_name_offset
        .and_then(|offset| ctx.resolved_name_at(offset))
        .map(|fqn| fqn.trim_start_matches('\\'))
}

/// Whether `expression` is `$this`.
#[cfg(any(feature = "magento", feature = "twig"))]
pub(crate) fn is_this(expression: &Expression<'_>) -> bool {
    matches!(expression, Expression::Variable(Variable::Direct(variable)) if variable.name == b"$this")
}

/// What the framework extractors outside this module read the walk with,
/// each item for the frameworks that read it.
#[cfg(any(
    feature = "doctrine",
    feature = "drupal",
    feature = "magento",
    feature = "twig",
    feature = "yii"
))]
pub(crate) mod prelude {
    #[cfg(any(
        feature = "doctrine",
        feature = "drupal",
        feature = "magento",
        feature = "twig",
        feature = "yii"
    ))]
    pub(crate) use super::ExtractionCtx;
    #[cfg(any(feature = "magento", feature = "twig"))]
    pub(crate) use super::enclosing_class;
    #[cfg(any(feature = "doctrine", feature = "drupal", feature = "yii"))]
    pub(crate) use super::is_identifier;
    #[cfg(any(feature = "magento", feature = "twig"))]
    pub(crate) use super::is_this;
    #[cfg(any(feature = "drupal", feature = "yii"))]
    pub(crate) use super::parameter_keys;
    #[cfg(feature = "magento")]
    pub(crate) use super::string_spans::argument_expr_for_parameter;
    #[cfg(any(feature = "doctrine", feature = "drupal", feature = "yii"))]
    pub(crate) use super::subject_text::expr_to_subject_text;
    #[cfg(any(feature = "drupal", feature = "twig", feature = "yii"))]
    pub(crate) use crate::atom::bytes_to_str;
    #[cfg(any(feature = "doctrine", feature = "drupal", feature = "yii"))]
    pub(crate) use crate::symbol_map::DocblockMemberRef;
    #[cfg(feature = "yii")]
    pub(crate) use crate::symbol_map::ReceiverClass;
    #[cfg(any(feature = "doctrine", feature = "drupal", feature = "yii"))]
    pub(crate) use crate::symbol_map::SubjectText;
    #[cfg(any(
        feature = "doctrine",
        feature = "drupal",
        feature = "magento",
        feature = "twig",
        feature = "yii"
    ))]
    pub(crate) use crate::symbol_map::SymbolKind;
    #[cfg(any(
        feature = "doctrine",
        feature = "drupal",
        feature = "magento",
        feature = "twig",
        feature = "yii"
    ))]
    pub(crate) use crate::symbol_map::SymbolSpan;
    #[cfg(feature = "yii")]
    pub(crate) use crate::symbol_map::TypedReceiverSite;
    #[cfg(any(
        feature = "doctrine",
        feature = "drupal",
        feature = "magento",
        feature = "twig",
        feature = "yii"
    ))]
    pub(crate) use mago_span::HasSpan;
    #[cfg(any(
        feature = "doctrine",
        feature = "drupal",
        feature = "magento",
        feature = "twig",
        feature = "yii"
    ))]
    pub(crate) use mago_syntax::cst::*;
}

mod class_like;
mod codeception;
mod expressions;
pub(crate) use expressions::callable_parameters;
#[cfg(feature = "wordpress")]
pub(crate) use expressions::{callable_function_span, callable_parameters_in};
mod keywords;
mod mock_methods;
mod phpunit;
mod property_uses;
mod receiver_sites;
mod statements;
pub(crate) mod string_spans;
mod subject_text;

use crate::doctrine::{
    emit_entity_field_spans, finish_dql, note_dql_body, note_dql_method, record_dql_call,
    record_dql_instantiation, record_dql_passes,
};
use crate::drupal::{
    emit_drupal_attached_array_spans, emit_drupal_attached_assignment_spans,
    emit_drupal_base_field_methods, emit_drupal_callback_assignment, emit_drupal_callback_spans,
    emit_drupal_computed_hook_sites, emit_drupal_config_target_entry_spans,
    emit_drupal_config_target_spans, emit_drupal_editable_config_spans,
    emit_drupal_entity_type_spans, emit_drupal_field_item_sites,
    emit_drupal_function_permission_spans, emit_drupal_hook_attribute_spans,
    emit_drupal_hook_doc_span, emit_drupal_plugin_declarations, emit_drupal_plugin_manager,
    emit_drupal_procedural_hook_span, emit_drupal_render_array_assignment,
    emit_drupal_render_array_spans, emit_drupal_render_element_assignment,
    emit_drupal_render_element_reads, emit_drupal_render_element_spans,
    emit_drupal_requirement_permission_spans, emit_drupal_route_attribute_spans,
    emit_drupal_route_builder_spans, emit_drupal_route_permission_spans, emit_drupal_route_span,
    emit_drupal_static_permission_spans, emit_drupal_static_plugin_span, emit_drupal_url_spans,
    record_drupal_config_key_sites, record_drupal_config_list_sites,
    record_drupal_field_name_sites, record_drupal_hook_invocations, record_drupal_plugin_sites,
    record_drupal_route_parameter_sites,
};
use crate::laravel::{
    emit_laravel_assignment_spans, emit_laravel_attribute_spans, emit_laravel_function_call_spans,
    emit_laravel_instantiation_spans, emit_laravel_method_call_spans,
    emit_laravel_route_group_spans, emit_laravel_static_call_spans, record_connection_property,
    record_view_property,
};
use crate::symfony::{
    emit_symfony_attribute_spans, emit_symfony_class_spans, emit_symfony_function_call_span,
    emit_symfony_instantiation_spans, note_route_configurator_assignment,
    note_routing_configurator_parameter, record_symfony_call_sites, record_symfony_declared_value,
    record_symfony_unreadable_routes, symfony_route_name_prefix, uses_symfony_configurators,
};
use crate::twig::{
    emit_twig_callable_attributes, emit_twig_callable_instantiation, emit_twig_global_declarations,
    note_twig_loader_class, record_template_action_context, record_twig_email_context,
    record_twig_render_context,
};
use class_like::*;
use codeception::*;
use expressions::*;
use keywords::*;
use mock_methods::*;
use phpunit::*;
use property_uses::*;
use receiver_sites::*;
use statements::*;
use string_spans::*;
pub(crate) use subject_text::expr_to_subject_text;
use subject_text::*;

pub(crate) use receiver_sites::receiver_method;
#[cfg(any(feature = "symfony", feature = "twig"))]
pub(crate) use receiver_sites::{attribute_arguments, attributes_named};
#[cfg(feature = "symfony")]
pub(crate) use receiver_sites::{hint_classes, literal_name_prefix};

/// Descend generically through a node the typed dispatchers have no arm for,
/// re-entering the typed extractors at the next expression or statement
/// boundary so new AST variants cannot create blind spots.
///
/// The explicit dispatchers thread real scope state (`scope_start`,
/// conditional nesting, the various `*_scopes` vectors); this fallback does
/// not reproduce it.  It only rescues variants that would otherwise contribute
/// nothing at all, so partial coverage (symbol spans, but no keyword emission
/// or var-def sites) is the intended result for those.
fn descend_unhandled<'a>(node: Node<'a, 'a>, ctx: &mut ExtractionCtx<'a>, scope_start: u32) {
    node.visit_children(|child| match child {
        Node::Expression(e) => extract_from_expression(e, ctx, scope_start),
        Node::Statement(s) => extract_from_statement(s, ctx, scope_start),
        other => descend_unhandled(other, ctx, scope_start),
    });
}

// ─── AST extraction ─────────────────────────────────────────────────────────

/// The frameworks whose names a symbol map records, by what the project
/// uses.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frameworks {
    /// The project is a Laravel application, which gates recording the
    /// variables `env()` and `Env::get()` read, and the view-receiver and
    /// morph column sites the type engine confirms.
    pub laravel: bool,
    /// The project is a Symfony application.
    pub symfony: bool,
    /// The project builds a Symfony service container: a Symfony or a
    /// Drupal project.
    pub service_container: bool,
    /// The project is a Drupal project.
    pub drupal: bool,
    /// The project uses Twig.
    pub twig: bool,
    /// The project uses Doctrine.
    pub doctrine: bool,
    /// The file is a Yii configuration file `yiisoft/config` hands the
    /// `$params`, whose reads of it are recorded.
    pub yii_params: bool,
    /// The project uses Tempest, which gates recording route attributes.
    pub tempest: bool,
    /// The project is a Magento project, which gates recording the event
    /// names its event manager's `dispatch()` takes.
    pub magento: bool,
}

#[cfg(test)]
impl Frameworks {
    /// Every framework, for tests that do not care which project they are in.
    pub(crate) const ALL: Self = Self {
        laravel: true,
        symfony: true,
        service_container: true,
        drupal: true,
        twig: true,
        doctrine: true,
        yii_params: false,
        tempest: true,
        magento: true,
    };
}

/// Build a [`SymbolMap`] from a parsed PHP program.
///
/// Walks every statement recursively and emits [`SymbolSpan`] entries for
/// every navigable symbol occurrence.
#[cfg(test)]
pub(crate) fn extract_symbol_map(program: &Program<'_>, content: &str) -> SymbolMap {
    extract_symbol_map_inner(
        program,
        content,
        None,
        Frameworks::ALL,
        None,
        crate::drupal::DrupalFile::Other,
        false,
    )
}

/// Build a [`SymbolMap`] using the semantic names produced by `mago-names`.
#[cfg(test)]
pub(crate) fn extract_symbol_map_with_resolved_names(
    program: &Program<'_>,
    content: &str,
    resolved_names: &OwnedResolvedNames,
) -> SymbolMap {
    let map = extract_symbol_map_inner(
        program,
        content,
        Some(resolved_names),
        Frameworks::ALL,
        None,
        crate::drupal::DrupalFile::Other,
        false,
    );
    #[cfg(feature = "laravel")]
    let map = {
        let mut map = map;
        map.refresh_conditional_string_key_spans(None, |_| false);
        map
    };
    map
}

#[cfg(any(
    feature = "doctrine",
    feature = "symfony",
    feature = "twig",
    feature = "wordpress",
    feature = "yii"
))]
/// Build a semantic map while retaining workspace-dependent Laravel spans as
/// dormant candidates for the publication lifecycle to settle.
///
/// `frameworks` says which frameworks' names to record, and `yii_dir` is the
/// file's directory when the project is a Yii application.
pub(crate) fn extract_symbol_map_for_index(
    program: &Program<'_>,
    content: &str,
    resolved_names: &OwnedResolvedNames,
    frameworks: Frameworks,
    yii_dir: Option<&std::path::Path>,
) -> SymbolMap {
    extract_symbol_map_inner(
        program,
        content,
        Some(resolved_names),
        frameworks,
        yii_dir,
        crate::drupal::DrupalFile::Other,
        false,
    )
}

/// [`extract_symbol_map_for_index`] for a file whose path says what it
/// holds of Drupal hooks and whether Laravel supplies a router variable.
pub(crate) fn extract_symbol_map_for_file(
    program: &Program<'_>,
    content: &str,
    resolved_names: &OwnedResolvedNames,
    frameworks: Frameworks,
    yii_dir: Option<&std::path::Path>,
    drupal_file: crate::drupal::DrupalFile,
    route_file: bool,
) -> SymbolMap {
    extract_symbol_map_inner(
        program,
        content,
        Some(resolved_names),
        frameworks,
        yii_dir,
        drupal_file,
        route_file,
    )
}

fn extract_symbol_map_inner(
    program: &Program<'_>,
    content: &str,
    resolved_names: Option<&OwnedResolvedNames>,
    frameworks: Frameworks,
    yii_dir: Option<&std::path::Path>,
    drupal_file: crate::drupal::DrupalFile,
    route_file: bool,
) -> SymbolMap {
    let Frameworks {
        symfony,
        laravel,
        service_container,
        drupal,
        twig,
        doctrine,
        yii_params,
        tempest,
        magento,
    } = frameworks;
    let mut ctx = ExtractionCtx {
        spans: Vec::new(),
        property_uses: Vec::new(),
        walked_docblocks: Vec::new(),
        var_defs: Vec::new(),
        scopes: Vec::new(),
        arrow_fn_scopes: Vec::new(),
        body_scopes: Vec::new(),
        named_function_bodies: Vec::new(),
        narrowing_blocks: Vec::new(),
        assert_narrowing_offsets: Vec::new(),
        template_defs: Vec::new(),
        call_sites: CallSites::default(),
        discarded_calls: Vec::new(),
        value_calls: Vec::new(),
        unused_result_calls: Vec::new(),
        implicit_accesses: Vec::new(),
        breakable_scopes: Vec::new(),
        loop_scopes: Vec::new(),
        switch_scopes: Vec::new(),
        static_method_scopes: Vec::new(),
        instance_method_scopes: Vec::new(),
        trivias: program.trivia.as_slice(),
        content,
        resolved_names,
        conditional_string_key_spans: Vec::new(),
        untyped_closure_sites: Vec::new(),
        typed_receiver_sites: Vec::new(),
        morph_column_sites: Vec::new(),
        gate_subjects: Vec::new(),
        symfony_state: Default::default(),
        twig_facts: Default::default(),
        drupal_state: crate::drupal::ExtractionState::new(drupal, content, drupal_file),
        cond_nesting_depth: 0,
        cond_block_end_stack: Vec::new(),
        has_laravel_container_attrs: None,
        has_phpunit_attrs: None,
        has_codeception_attrs: None,
        has_laravel_http_attrs: None,
        in_console_command: false,
        in_mailable: false,
        covers_default_class: None,
        symfony,
        laravel,
        service_container,
        drupal,
        magento,
        twig,
        lookup_guards: Vec::new(),
        own_receivers: Vec::new(),
        own_receiver_lookups: Vec::new(),
        declares_twig_loader: false,
        yii_state: crate::yii::ExtractionState::new(yii_dir),
        class_name_offset: None,
        yii: yii_dir.is_some(),
        routes: Vec::new(),
        tempest,
        tempest_routes: Default::default(),
        yii_params,
        doctrine_state: crate::doctrine::ExtractionState::new(doctrine),
        spine_texts: SpineTexts::default(),
        string_callables: Vec::new(),
        define_wrappers: crate::parser::find_define_wrappers(program.statements.iter()),
    };

    note_dql_body(0, program.statements.as_slice(), &mut ctx);
    for stmt in program.statements.iter() {
        extract_from_statement(stmt, &mut ctx, 0);
    }
    crate::laravel::emit_route_actions(program, route_file, &mut ctx);
    apply_lookup_guards(&mut ctx);
    finish_dql(&mut ctx);

    // ── Sweep all docblock trivia for floating references ───────────
    // Docblocks attached to classes, functions, methods, properties, and
    // certain statements are already processed during the AST walk above.
    // However, docblocks in other positions (e.g. inline `/** @see ... */`
    // inside array literals or after expressions) are never visited.
    // Scan every docblock trivia entry the walk did not reach, and every
    // plain comment that is one `@var` tag, which is read as the docblock
    // it stands for.  Any other plain comment is prose: as in PHPStan, no
    // tag in it is read.
    ctx.walked_docblocks.sort_unstable();
    for t in program.trivia.iter() {
        if !t.kind.is_comment()
            || ctx
                .walked_docblocks
                .binary_search(&t.span.start.offset)
                .is_ok()
        {
            continue;
        }
        if let Some(docblock) = InlineDocblock::read(t) {
            let _found = extract_docblock_symbols(&docblock.text, docblock.offset, &mut ctx.spans);
        }
    }

    // Emit comment spans for all comment trivia so semantic tokens
    // can highlight comments in Blade files.  For docblock comments, and
    // the plain comments read as one, also emit keyword spans for PHPDoc
    // tags.
    //
    // Multi-line block comments are split into one span per line so that
    // the semantic token layer can emit correct per-line lengths without
    // any post-processing.  The LSP protocol requires token `length` to
    // describe characters on a single line only.
    for t in program.trivia.iter() {
        if t.kind.is_comment() {
            let mut byte_cursor = t.span.start.offset as usize;
            for line_text in bytes_to_str(t.value).split('\n') {
                // `line_text` may end with '\r' on Windows; strip it for
                // length calculation but keep the byte advance correct.
                let display = line_text.trim_end_matches('\r');
                let display_len = display.len() as u32;
                if display_len > 0 {
                    ctx.spans.push(SymbolSpan {
                        start: byte_cursor as u32,
                        end: byte_cursor as u32 + display_len,
                        kind: SymbolKind::Comment,
                    });
                }
                // Advance past this segment plus the '\n' (line_text
                // includes '\r' if present, so +1 covers just the LF).
                byte_cursor += line_text.len() + 1;
            }
            if t.kind == TriviaKind::DocBlockComment
                || (t.kind == TriviaKind::MultiLineComment
                    && crate::docblock::VarComment::read(bytes_to_str(t.value)).is_some())
            {
                emit_phpdoc_tag_keywords(
                    bytes_to_str(t.value),
                    t.span.start.offset,
                    &mut ctx.spans,
                );
            }
        }
    }

    // Sort by start offset for binary search.
    ctx.spans.sort_by_key(|s| s.start);
    apply_property_uses(&mut ctx.spans, &ctx.property_uses);
    expressions::merge_string_callable_spans(&mut ctx.spans, &mut ctx.string_callables);

    // Deduplicate overlapping spans (keep the first / most specific).  One
    // piece of text can declare several names of a kind, as a route
    // declaration declares the names Symfony derives from it, and each
    // stays a declaration.
    ctx.spans.dedup_by(|b, a| {
        a.start == b.start && a.end == b.end && !crate::symbol_map::declares_another_name(a, b)
    });
    // Every workspace file keeps its map for the whole session, so drop
    // the growth slack and the room the dedup freed, and hold the
    // synthesised subjects in one allocation.
    ctx.spans.shrink_to_fit();
    SubjectText::pool(&mut ctx.spans);
    record_own_member_references(&mut ctx);
    ctx.implicit_accesses.shrink_to_fit();
    SubjectText::pool(&mut ctx.implicit_accesses);
    ctx.var_defs.shrink_to_fit();

    // Sort var_defs by (scope_start, offset) for efficient lookup.
    ctx.var_defs.sort_by(|a, b| {
        a.scope_start
            .cmp(&b.scope_start)
            .then(a.offset.cmp(&b.offset))
    });

    let mut var_defs_by_name: Vec<u32> = (0..ctx.var_defs.len() as u32).collect();
    var_defs_by_name.sort_by(|&a, &b| {
        let (a, b) = (&ctx.var_defs[a as usize], &ctx.var_defs[b as usize]);
        (a.scope_start, &a.name, a.offset).cmp(&(b.scope_start, &b.name, b.offset))
    });

    ctx.assert_narrowing_offsets.sort();
    ctx.arrow_fn_scopes.sort_unstable();
    ctx.named_function_bodies
        .sort_unstable_by_key(|pair| pair.0);

    // Sort template_defs by name_offset for binary search / reverse scan.
    ctx.template_defs.sort_by_key(|d| d.name_offset);

    // Sort call_sites by args_start for reverse-scan lookup.
    ctx.call_sites.finish();
    ctx.discarded_calls
        .sort_unstable_by_key(|&(_, args_start)| args_start);
    ctx.discarded_calls.shrink_to_fit();
    let used_result_calls = used_result_calls(ctx.value_calls, ctx.unused_result_calls);
    ctx.breakable_scopes.sort_by_key(|s| s.0);
    ctx.loop_scopes.sort_by_key(|s| s.0);
    ctx.switch_scopes.sort_by_key(|s| s.0);
    ctx.static_method_scopes.sort_by_key(|s| s.0);
    ctx.typed_receiver_sites.sort_by_key(|s| s.start);
    ctx.morph_column_sites.sort_by_key(|s| s.start);
    ctx.routes.shrink_to_fit();

    let mut map = SymbolMap {
        spans: ctx.spans,
        implicit_accesses: ctx.implicit_accesses,
        conditional_string_key_spans: ctx.conditional_string_key_spans,
        member_access_indices: crate::atom::AtomMap::default(),
        named_argument_indices: crate::atom::AtomMap::default(),
        var_defs: ctx.var_defs,
        var_defs_by_name,
        scopes: NestedRanges::new(ctx.scopes),
        arrow_fn_scopes: ctx.arrow_fn_scopes,
        body_scopes: ctx.body_scopes,
        named_function_bodies: ctx.named_function_bodies,
        narrowing_blocks: NestedRanges::new(ctx.narrowing_blocks),
        assert_narrowing_offsets: ctx.assert_narrowing_offsets,
        template_defs: ctx.template_defs,
        call_sites: ctx.call_sites,
        discarded_calls: ctx.discarded_calls,
        used_result_calls,
        breakable_scopes: ctx.breakable_scopes,
        loop_scopes: ctx.loop_scopes,
        switch_scopes: ctx.switch_scopes,
        static_method_scopes: ctx.static_method_scopes,
        instance_method_scopes: ctx.instance_method_scopes,
        untyped_closure_sites: ctx.untyped_closure_sites,
        typed_receiver_sites: ctx.typed_receiver_sites,
        morph_column_sites: ctx.morph_column_sites,
        gate_subjects: ctx.gate_subjects,
        symfony: ctx.symfony_state.finish(),
        twig: ctx.twig_facts,
        drupal: ctx.drupal_state.finish(program, content),
        routes: ctx.routes,
        tempest_routes: ctx.tempest_routes.finish(),
        doctrine: ctx.doctrine_state.finish(),
        declares_twig_loader: ctx.declares_twig_loader,
        yii: ctx.yii_state.finish(),
        source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
        source_hash: None,
    };
    map.rebuild_span_indices();
    map
}

/// The calls of `value_calls` that are not in `unused`: those whose value
/// something reads, sorted.
fn used_result_calls(mut value_calls: Vec<(u32, u32)>, mut unused: Vec<u32>) -> Vec<(u32, u32)> {
    value_calls.sort_unstable_by_key(|&(_, args_start)| args_start);
    unused.sort_unstable();
    let mut unused = unused.into_iter().peekable();
    value_calls.retain(|&(_, call)| {
        while unused.next_if(|&u| u < call).is_some() {}
        unused.peek() != Some(&call)
    });
    value_calls.shrink_to_fit();
    value_calls
}

/// Record each unqualified `@see name()` as the access to a member of the
/// documented class it may be, beside its function span.
fn record_own_member_references(ctx: &mut ExtractionCtx<'_>) {
    for span in &ctx.spans {
        let SymbolKind::FunctionCall {
            name,
            is_docblock_reference: true,
            ..
        } = &span.kind
        else {
            continue;
        };
        if name.contains('\\') {
            continue;
        }
        let is_method_call = ctx
            .content
            .get(span.end as usize..)
            .is_some_and(|rest| rest.starts_with("()"));
        ctx.implicit_accesses.push(SymbolSpan {
            start: span.start,
            end: span.end,
            kind: SymbolKind::MemberAccess {
                subject_text: SubjectText::owned("self".to_string()),
                member_name: *name,
                is_static: true,
                is_method_call,
                docblock_ref: DocblockMemberRef::SeeOwnMember,
                is_array_callable: false,
                is_nullsafe: false,
                usage: PropertyUse::Read,
            },
        });
    }
}

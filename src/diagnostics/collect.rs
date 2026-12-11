//! Running the diagnostic collectors over one file: the fast pass, and the
//! slow pass over the whole file or the regions an edit touched.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::type_engine::resolver::LendsLoaders;

use super::{helpers, incremental};

/// A slow diagnostic collector: appends what it finds in the file to the
/// list.
type SlowCollectFn =
    fn(&Backend, &helpers::FileDiagnosticContext, &str, &str, &mut Vec<Diagnostic>);

struct SlowCollector {
    /// The name the `analyse` CLI attributes the collector's time to: a
    /// diagnostic code the collector reports, or, when it reports several
    /// with no one of them standing for the rest, plain words with spaces
    /// that cannot be mistaken for a code.
    name: &'static str,
    collect: SlowCollectFn,
    /// The projects the collector runs in.
    runs_in: Framework,
    /// Whether a finding can depend on any function body in the file, so
    /// that an edit to one body can change a diagnostic outside it.  Such
    /// a collector reports under its own name as the diagnostic code, or
    /// one of `codes`, and a partial pass runs it over the whole file
    /// instead of the edited region (see
    /// [`Backend::collect_slow_diagnostics_reading_every_body`]).
    reads_every_body: bool,
    /// The diagnostic codes the collector reports under besides its name.
    codes: &'static [&'static str],
}

/// The projects a collector has anything to report in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Framework {
    Any,
    Laravel,
    /// Laravel, Symfony, Twig, or Yii, whose string keys share one check.
    StringKeys,
}

const fn always(name: &'static str, collect: SlowCollectFn) -> SlowCollector {
    SlowCollector {
        name,
        collect,
        runs_in: Framework::Any,
        reads_every_body: false,
        codes: &[],
    }
}

const fn laravel(name: &'static str, collect: SlowCollectFn) -> SlowCollector {
    SlowCollector {
        name,
        collect,
        runs_in: Framework::Laravel,
        reads_every_body: false,
        codes: &[],
    }
}

/// Every slow diagnostic collector, in the order they run.
static SLOW_COLLECTORS: &[SlowCollector] = &[
    always(
        "unknown_class",
        Backend::collect_unknown_class_diagnostics_with_context,
    ),
    always(
        "class_case_mismatch",
        Backend::collect_class_case_mismatch_diagnostics_with_context,
    ),
    // unresolved_member_access diagnostics are emitted inside
    // collect_unknown_member_diagnostics (in the Untyped arm) to avoid a
    // second full walk with duplicate type resolution.
    always(
        "unknown_member",
        Backend::collect_unknown_member_diagnostics_with_context,
    ),
    always(
        "unknown_function",
        Backend::collect_unknown_function_diagnostics_with_context,
    ),
    always(
        "requires_newer_php",
        Backend::collect_newer_builtin_diagnostics_with_context,
    ),
    always(
        "argument_count_mismatch",
        Backend::collect_argument_count_diagnostics_with_context,
    ),
    always(
        "discarded_return_value",
        Backend::collect_discarded_result_diagnostics_with_context,
    ),
    always(
        "used_void_result",
        Backend::collect_void_result_diagnostics_with_context,
    ),
    always(
        "type_mismatch_argument",
        Backend::collect_argument_type_diagnostics_with_context,
    ),
    always(
        "invalid_string_conversion",
        Backend::collect_string_conversion_diagnostics_with_context,
    ),
    always(
        "type_mismatch_return",
        Backend::collect_return_type_diagnostics_with_context,
    ),
    always(
        "missing_return",
        Backend::collect_missing_return_diagnostics,
    ),
    always(
        "type_mismatch_property",
        Backend::collect_property_type_diagnostics_with_context,
    ),
    always(
        "invalid_readonly_write",
        Backend::collect_readonly_write_diagnostics_with_context,
    ),
    // Whether a property is ever written can be decided by any method.
    SlowCollector {
        name: "uninitialized_property",
        collect: Backend::collect_uninitialized_property_diagnostics_with_context,
        runs_in: Framework::Any,
        reads_every_body: true,
        codes: &[super::uninitialized_reads::UNINITIALIZED_PROPERTY_READ_CODE],
    },
    // Whether a private member is used can be decided by any method.
    SlowCollector {
        name: "unused private members",
        collect: Backend::collect_unused_private_member_diagnostics,
        runs_in: Framework::Any,
        reads_every_body: true,
        codes: &[
            super::unused_private_members::UNUSED_PROPERTY_CODE,
            super::unused_private_members::UNWRITTEN_PROPERTY_CODE,
            super::unused_private_members::UNUSED_METHOD_CODE,
            super::unused_private_members::UNUSED_CONSTANT_CODE,
        ],
    },
    always(
        "unused_parameter",
        Backend::collect_unused_parameter_diagnostics_with_context,
    ),
    always(
        "missing_implementation",
        Backend::collect_implementation_error_diagnostics_with_context,
    ),
    always(
        "incompatible_trait_property",
        Backend::collect_trait_property_conflict_diagnostics_with_context,
    ),
    always(
        "unhandled_exception",
        Backend::collect_unhandled_exception_diagnostics,
    ),
    always("dead_catch", Backend::collect_dead_catch_diagnostics),
    always(
        "deprecated_usage",
        Backend::collect_deprecated_diagnostics_with_context,
    ),
    always(
        "unknown_variable",
        Backend::collect_undefined_variable_diagnostics_with_context,
    ),
    always(
        "match arms",
        Backend::collect_match_type_diagnostics_with_context,
    ),
    always(
        "unknown_offset",
        Backend::collect_destructuring_offset_diagnostics_with_context,
    ),
    always(
        "invalid_class_kind",
        Backend::collect_invalid_class_kind_diagnostics_with_context,
    ),
    always(
        "enums",
        Backend::collect_enum_error_diagnostics_with_context,
    ),
    always(
        "incompatible_override",
        Backend::collect_incompatible_override_diagnostics_with_context,
    ),
    always(
        "incompatible_method_tag",
        Backend::collect_incompatible_method_tag_diagnostics_with_context,
    ),
    always(
        "invalid_override_attribute",
        Backend::collect_override_attribute_diagnostics_with_context,
    ),
    always(
        "invalid_phpunit_data_provider",
        Backend::collect_data_provider_diagnostics_with_context,
    ),
    always(
        "missing_phpunit_parent_call",
        Backend::collect_parent_call_diagnostics_with_context,
    ),
    always(
        "invalid_member_name",
        Backend::collect_dynamic_member_name_diagnostics_with_context,
    ),
    always(
        "invalid_symfony_form_option",
        Backend::collect_form_option_diagnostics,
    ),
    always(
        "Yii definitions",
        Backend::collect_yii_definition_diagnostics,
    ),
    always(
        "invalid_yii_event_listener",
        |backend, _, uri, content, out| {
            backend.collect_yii_event_listener_diagnostics(uri, content, out)
        },
    ),
    always(
        "invalid_yii_relation",
        Backend::collect_yii_relation_diagnostics,
    ),
    laravel(
        "Eloquent query names",
        Backend::collect_eloquent_query_diagnostics,
    ),
    always("Yii queries", Backend::collect_yii_query_diagnostics),
    always(
        "Yii view parameters",
        Backend::collect_yii_view_parameter_diagnostics,
    ),
    always(
        "invalid_dql_syntax",
        Backend::collect_dql_syntax_diagnostics,
    ),
    always(
        "invalid_drupal_route_parameter",
        Backend::collect_drupal_route_parameter_diagnostics,
    ),
    always(
        "invalid_drupal_callback",
        Backend::collect_drupal_callback_diagnostics,
    ),
    always(
        "invalid_magento_plugin",
        Backend::collect_magento_plugin_diagnostics,
    ),
    always(
        "invalid_magento_webapi_docblock",
        Backend::collect_magento_webapi_docblock_diagnostics,
    ),
    always(
        "invalid_magento_module_folder",
        |backend, _, uri, content, out| {
            backend.collect_magento_registration_diagnostics(uri, content, out)
        },
    ),
    SlowCollector {
        name: "framework string keys",
        collect: Backend::collect_invalid_laravel_string_key_diagnostics,
        runs_in: Framework::StringKeys,
        reads_every_body: false,
        codes: &[],
    },
    SlowCollector {
        reads_every_body: true,
        ..laravel(
            "laravel_mass_assignment",
            Backend::collect_mass_assignment_diagnostics,
        )
    },
    laravel(
        "invalid_laravel_validation_rule",
        Backend::collect_validation_string_diagnostics,
    ),
    laravel(
        "invalid_laravel_command_parameter",
        Backend::collect_invalid_command_param_diagnostics,
    ),
    laravel(
        "Blade call sites",
        Backend::collect_blade_call_site_diagnostics,
    ),
    laravel("Blade signatures", |backend, ctx, uri, _, out| {
        backend.collect_blade_signature_diagnostics(ctx, uri, out)
    }),
    laravel("Blade directives", |backend, _, uri, _, out| {
        backend.collect_blade_directive_diagnostics(uri, out)
    }),
    laravel("Blade component tags", |backend, _, uri, _, out| {
        backend.collect_blade_component_tag_diagnostics(uri, out)
    }),
    laravel("Blade components", |backend, _, uri, _, out| {
        backend.collect_blade_unknown_component_diagnostics(uri, out)
    }),
    laravel("Livewire wire: attributes", |backend, _, uri, _, out| {
        backend.collect_blade_wire_diagnostics(uri, out)
    }),
    laravel("Blade sections", |backend, _, uri, _, out| {
        backend.collect_blade_section_diagnostics(uri, out)
    }),
];

/// Callback invoked after each Phase 2 collector in
/// [`Backend::collect_slow_diagnostics_observed`]: receives the
/// collector's name and how long it ran, and returns `false` to skip the
/// remaining collectors.
pub(crate) type SlowDiagnosticObserver<'a> =
    &'a mut dyn FnMut(&'static str, std::time::Duration) -> bool;

impl Backend {
    /// Returns `true` if the URI should be skipped for diagnostics: stub
    /// files (embedded or under a stub path), and resource documents (YAML,
    /// XML, and XLIFF files), which are not PHP.  A Twig template, a Symfony
    /// validation mapping, a Drupal file that reads library names, a Yii
    /// project's `composer.json`, and the Magento files that name classes
    /// are resource documents too, but what they hold is judged (see
    /// [`Self::collect_resource_diagnostics`]).  Vendor
    /// files are
    /// not skipped here: users
    /// working in monorepos or with `--prefer-source` packages
    /// legitimately edit vendor files, so the live per-file pass
    /// diagnoses them like any other open file.  The workspace-wide
    /// background pass excludes vendor files separately, via its own
    /// `vendor_uri_prefixes` filter.
    pub(super) fn should_skip_diagnostics(&self, uri_str: &str) -> bool {
        crate::stubs::is_stub_uri(uri_str)
            || self.is_external_stub_uri(uri_str)
            || (self.is_resource_uri(uri_str) && !self.has_resource_diagnostics(uri_str))
    }

    /// Whether the resource document at `uri` is one whose contents are
    /// judged: a Twig template, a Symfony validation mapping, a Drupal
    /// libraries or info file, a Yii project's `composer.json`, or a
    /// Magento file that names classes, modules, or ACL resources.
    pub(crate) fn has_resource_diagnostics(&self, uri: &str) -> bool {
        self.is_twig_template_uri(uri)
            || self.is_yii_config_plugin_uri(uri)
            || (self.is_symfony_project()
                && crate::symfony::validation::is_validation_mapping_uri(
                    &self.symfony_config_uri(uri),
                ))
            || self.reads_drupal_libraries(uri)
            || (self.is_magento_project()
                && (crate::magento::di::is_di_uri(uri)
                    || crate::magento::events::is_events_uri(uri)
                    || crate::magento::module_names::is_module_xml_uri(uri)
                    || crate::magento::acl::names_acl_resources(uri)
                    || crate::magento::runtime_checks::is_unknown_area_config_uri(uri)))
            || self.reads_magento_xml_names(uri)
    }

    /// Whether `uri` is a Drupal libraries file or info file, whose library
    /// names are judged.
    fn reads_drupal_libraries(&self, uri: &str) -> bool {
        matches!(
            self.drupal_declaration_file(uri),
            Some(crate::drupal::DeclarationFile::Libraries | crate::drupal::DeclarationFile::Info)
        )
    }

    /// Collect the diagnostics of a resource document that has them (see
    /// [`Self::has_resource_diagnostics`]).
    pub fn collect_resource_diagnostics(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if self.is_twig_template_uri(uri_str) {
            self.collect_template_diagnostics(uri_str, content, out);
        } else if self.is_yii_config_plugin_uri(uri_str) {
            self.collect_yii_config_plugin_diagnostics(uri_str, content, out);
        } else if self.reads_magento_xml_names(uri_str)
            || (self.is_magento_project()
                && (crate::magento::di::is_di_uri(uri_str)
                    || crate::magento::events::is_events_uri(uri_str)))
        {
            if crate::magento::di::is_di_uri(uri_str) {
                self.collect_magento_di_diagnostics(uri_str, content, out);
            } else if crate::magento::events::is_events_uri(uri_str) {
                self.collect_magento_events_diagnostics(uri_str, content, out);
            }
            self.collect_magento_xml_name_diagnostics(uri_str, content, out);
            self.collect_magento_runtime_diagnostics(uri_str, content, out);
            // A layout's template names and static files are string keys,
            // and so are the ACL resources `system.xml` and `webapi.xml`
            // name and the files and modules of the email templates.
            if crate::magento::xml_names::xml_kind(uri_str)
                == Some(crate::magento::xml_names::XmlKind::Layout)
                || crate::magento::acl::names_acl_resources(uri_str)
                || crate::magento::view_files::is_email_templates_uri(uri_str)
            {
                let ctx = helpers::FileDiagnosticContext::gather(self, uri_str);
                if ctx.symbol_map.matches_source(content) {
                    self.collect_invalid_laravel_string_key_diagnostics(
                        &ctx, uri_str, content, out,
                    );
                }
            }
        } else if self.reads_drupal_libraries(uri_str)
            || (self.is_magento_project()
                && (crate::magento::module_names::is_module_xml_uri(uri_str)
                    || crate::magento::acl::names_acl_resources(uri_str)
                    || crate::magento::runtime_checks::is_unknown_area_config_uri(uri_str)))
        {
            self.collect_magento_runtime_diagnostics(uri_str, content, out);
            let ctx = helpers::FileDiagnosticContext::gather(self, uri_str);
            if ctx.symbol_map.matches_source(content) {
                self.collect_invalid_laravel_string_key_diagnostics(&ctx, uri_str, content, out);
            }
        } else {
            self.collect_constraint_option_diagnostics(uri_str, content, out);
        }
    }

    /// Collect the diagnostics of a Twig template: the template, route,
    /// translation, and library names it holds that nothing declares.  A template
    /// is not PHP, so this is all that is judged there.
    pub fn collect_template_diagnostics(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_twig_project() {
            return;
        }
        let ctx = helpers::FileDiagnosticContext::gather(self, uri_str);
        // The spans index the text the map was scanned from, which an edit
        // whose scan has not landed yet has moved on from.
        if !ctx.symbol_map.matches_source(content) {
            return;
        }
        self.collect_invalid_laravel_string_key_diagnostics(&ctx, uri_str, content, out);
    }

    /// Collect Phase 1 (fast) diagnostics: syntax errors, unused
    /// imports/variables, namespace/class-name mismatches, and
    /// docblock/native type-hint contradictions.  These are cheap — no type
    /// resolution.
    pub fn collect_fast_diagnostics(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let _lines = crate::text_position::PassLineTable::new(content);
        // Four of these parse the file.  Without a shared cache each would
        // parse it again, on every keystroke; the guard makes them reuse one
        // AST.  A nested guard is a no-op, so the workspace and analyze paths
        // that already hold one are unaffected.
        let _parse_guard = crate::parser::with_parse_cache(content);

        self.collect_syntax_error_diagnostics(uri_str, content, out);
        self.collect_unused_import_diagnostics(uri_str, content, out);
        self.collect_unused_variable_diagnostics(uri_str, content, out);
        self.collect_namespace_mismatch_diagnostics(uri_str, content, out);
        self.collect_class_name_mismatch_diagnostics(uri_str, content, out);
        self.collect_docblock_native_mismatch_diagnostics(uri_str, content, out);
        self.collect_unreachable_code_diagnostics(uri_str, content, out);
        if self.is_yii_config_plugin_file(uri_str) {
            self.collect_yii_config_plugin_diagnostics(uri_str, content, out);
        }
    }

    /// Collect Phase 2 (slow) diagnostics: unknown class/member/function,
    /// argument count, implementation errors, deprecated usage, type
    /// mismatches, and (in Laravel projects) route/config/view/
    /// translation/command name checks.  These require type resolution
    /// and are expensive.  See the module docs for the full list.
    pub fn collect_slow_diagnostics(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        self.collect_slow_diagnostics_observed(uri_str, content, out, None);
    }

    /// [`Self::collect_slow_diagnostics`], with an optional per-collector
    /// observer.
    ///
    /// The observer receives each collector's name and how long it ran,
    /// and returns `false` to skip the remaining collectors.  The
    /// `analyse` CLI uses it to attribute a slow or hanging file to a
    /// single collector and to abandon a file that blows its deadline.
    /// Having it share this collector list is what keeps the CLI from
    /// silently missing a diagnostic kind the LSP reports.
    pub(crate) fn collect_slow_diagnostics_observed(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
        observe: Option<SlowDiagnosticObserver<'_>>,
    ) {
        self.collect_slow_diagnostics_scoped(uri_str, content, out, observe, None);
    }

    /// [`Self::collect_slow_diagnostics`] for the functions and methods
    /// spanning `spans` only, whose bodies open at `targets`.
    ///
    /// Collectors skip the sites outside `spans` (see
    /// [`incremental::region`]), and the forward walk visits only the
    /// bodies holding `targets`.  A collector may still report outside
    /// `spans`; the caller drops those.
    pub(crate) fn collect_slow_diagnostics_in_region(
        &self,
        uri_str: &str,
        content: &str,
        spans: &[(u32, u32)],
        targets: &[u32],
        out: &mut Vec<Diagnostic>,
    ) {
        let _region = incremental::region::restrict_to(spans.to_vec());
        self.collect_slow_diagnostics_scoped(uri_str, content, out, None, Some(targets));
    }

    /// Run the collectors whose findings can depend on any function body
    /// over the whole file.  A partial pass skips them in the edited
    /// region and calls this instead, after dropping what they reported
    /// last time (see [`reads_every_body`]).
    pub(crate) fn collect_slow_diagnostics_reading_every_body(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let _parse_guard = crate::parser::with_parse_cache(content);
        let ctx = helpers::FileDiagnosticContext::gather(self, uri_str);
        let is_laravel = self.resolved_class_cache.read().laravel().is_enabled();
        for collector in SLOW_COLLECTORS {
            if collector.reads_every_body
                && (collector.runs_in == Framework::Any
                    || (is_laravel && collector.runs_in == Framework::Laravel))
            {
                (collector.collect)(self, &ctx, uri_str, content, out);
            }
        }
    }

    /// The slow pass behind [`Self::collect_slow_diagnostics_observed`] and
    /// [`Self::collect_slow_diagnostics_in_region`]: the whole file when
    /// `targets` is `None`, otherwise only the bodies holding `targets`.
    fn collect_slow_diagnostics_scoped(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
        observe: Option<SlowDiagnosticObserver<'_>>,
        targets: Option<&[u32]>,
    ) {
        // Where this pass's own diagnostics start, so the reachability
        // filter below only judges what the collectors add and leaves any
        // fast diagnostics the caller already collected.
        let slow_start = out.len();
        let _lines = crate::text_position::PassLineTable::new(content);
        // The collectors and the forward walk all parse the file; share one
        // AST between them, as the fast pass does.
        let _parse_guard = crate::parser::with_parse_cache(content);

        // ── Phase 2: forward-walked diagnostic scope cache ──────
        // Walk every function/method body in the file once with the
        // forward walker, recording scope snapshots at each statement
        // boundary.  All subsequent `resolve_variable_types` calls
        // from diagnostic collectors hit the cache (O(log N) lookup)
        // instead of doing a full backward scan per member-access
        // span.  This eliminates the O(N × depth × file_size) cost
        // that caused multi-minute analysis times on large files.
        //
        // Held here rather than around the collectors alone: the same
        // walk records which branches cannot run, and the filter below
        // reads those ranges once the collectors are done.
        let _scope_guard =
            crate::type_engine::variable::forward_walk::with_diagnostic_scope_cache();

        self.run_slow_collectors(uri_str, content, out, observe, targets);

        // ── Drop what a branch that cannot run reported ──────────────
        // The collectors each walk spans of their own with no notion of
        // control flow, so they judge a branch a decidable guard rules
        // out exactly as readily as live code.  The walk that built the
        // scope cache recorded those branches; nothing inside one is a
        // finding.  The collectors' ranges are already mapped back into a
        // template's own coordinates, so the dead ranges must be too.
        let unreachable = crate::type_engine::variable::forward_walk::scope_unreachable_ranges();
        if !unreachable.is_empty() {
            let dead: Vec<Range> = unreachable
                .iter()
                .filter_map(|&(start, end)| {
                    self.offset_range_to_lsp_range(uri_str, content, start as usize, end as usize)
                })
                .collect();
            let mut index = 0;
            out.retain(|diagnostic| {
                let keep = index < slow_start || {
                    let start = diagnostic.range.start;
                    !dead
                        .iter()
                        .any(|range| start >= range.start && start < range.end)
                };
                index += 1;
                keep
            });
        }
    }

    /// Run every slow collector for `uri_str`, in order.
    ///
    /// Split out from [`Self::collect_slow_diagnostics_observed`] so the
    /// observer's "stop here" can return from the collector list while
    /// the reachability filter still runs on what was collected.
    fn run_slow_collectors(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
        mut observe: Option<SlowDiagnosticObserver<'_>>,
        targets: Option<&[u32]>,
    ) {
        // Activate the chain resolution cache so that all slow
        // diagnostic collectors share cached intermediate chain
        // prefix results (e.g. `$model->where(...)` resolved once
        // and reused by `$model->where(...)->whereNotNull(...)`).
        // This eliminates O(depth²) re-resolution of shared chain
        // prefixes across unknown_member, argument_count, type_error,
        // and deprecated collectors.
        let _chain_guard = crate::type_engine::resolver::with_chain_resolution_cache();

        // Activate the type-engine resolvers.  This also brings up the
        // callable target cache, so the same method on the same class is
        // resolved at most once across all diagnostic collectors: for
        // example `Builder::where` is looked up once and reused for
        // every `$q->where(...)`, `$query->where(...)`, and
        // `Product::query()->where(...)` call site in the file.
        let _resolver_guard = crate::type_engine::call_resolution::activate_type_engine_caches();

        // ── Shared per-file snapshot for every collector ────────────
        // Built once and reused by the forward-walker warm-up below and by
        // every collector, so a single diagnostic pass reads the file's
        // state and `uri_classes_index` once instead of once per
        // collector, and all of them observe the same snapshot even if a
        // concurrent parse publishes a new one mid-pass.
        let ctx = helpers::FileDiagnosticContext::gather(self, uri_str);

        // The collectors resolve call sites and member-access subjects from
        // slices of the file and of the symbol map's texts, all of which
        // outlive the pass.  Holding them lets a call of a long chain find
        // its receiver by where its text lies instead of re-reading every
        // link before it.
        let _held: Vec<_> = std::iter::once(content)
            .chain(ctx.symbol_map.text_arenas())
            .map(crate::type_engine::resolver::HeldText::new)
            .collect();

        let class_loaders = self.resolved_class_loaders(&ctx.file);
        let source_class_loaders = self.class_loaders(&ctx.file);
        let owned_loaders = self.diagnostic_loaders(&ctx.file);
        match targets {
            None => crate::type_engine::variable::forward_walk::build_diagnostic_scopes(
                content,
                &ctx.file.classes,
                &class_loaders.as_dyn_resolved(),
                &source_class_loaders.as_dyn(),
                &ctx.file.block_imports(),
                Some(self),
                Some(uri_str),
                owned_loaders.loaders(),
                Some(&self.resolved_class_cache),
            ),
            Some(targets) => {
                crate::type_engine::variable::forward_walk::build_diagnostic_scopes_for_offsets(
                    content,
                    &ctx.file.classes,
                    &class_loaders.as_dyn_resolved(),
                    &source_class_loaders.as_dyn(),
                    &ctx.file.block_imports(),
                    Some(self),
                    Some(uri_str),
                    owned_loaders.loaders(),
                    Some(&self.resolved_class_cache),
                    targets,
                )
            }
        }

        let is_laravel = self.resolved_class_cache.read().laravel().is_enabled();
        let has_string_keys = is_laravel
            || self.reads_service_container()
            || self.is_twig_project()
            || self.is_yii_project()
            || self.is_magento_project();
        for collector in SLOW_COLLECTORS {
            let runs = match collector.runs_in {
                Framework::Any => true,
                Framework::Laravel => is_laravel,
                Framework::StringKeys => has_string_keys,
            };
            // A partial pass runs these over the whole file separately.
            if !runs || (collector.reads_every_body && targets.is_some()) {
                continue;
            }
            match observe.as_mut() {
                Some(observe) => {
                    let t0 = std::time::Instant::now();
                    (collector.collect)(self, &ctx, uri_str, content, out);
                    // The observer's "stop here" ends the collector list;
                    // the caller still filters what was collected.
                    if !observe(collector.name, t0.elapsed()) {
                        return;
                    }
                }
                None => (collector.collect)(self, &ctx, uri_str, content, out),
            }
        }
    }
}

/// Whether `diagnostic` came from a collector that reads every function
/// body in the file.
pub(crate) fn reads_every_body(diagnostic: &Diagnostic) -> bool {
    let Some(Code::String(code)) = &diagnostic.code else {
        return false;
    };
    SLOW_COLLECTORS.iter().any(|collector| {
        collector.reads_every_body
            && (collector.name == code || collector.codes.contains(&code.as_str()))
    })
}

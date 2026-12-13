//! Validation of `view()` call sites against a template's declared
//! contract.
//!
//! This is the diagnostics counterpart of [`crate::blade::signature`]'s
//! declaration chain, and the editor half of the rule Bladestan (the
//! PHPStan extension for Blade) enforces in CI: one annotation, the same
//! errors in both places.
//!
//! A template that declares a contract is treated exactly like a function
//! signature. Every `view('name', […])`, `View::make()`, `Route::view()`,
//! and `@include('name', […])` that names it is checked against the merged
//! contract of the template and the layouts it `@extends`:
//!
//! * a declared variable the call does not pass is **missing**;
//! * a passed variable whose type the declaration does not accept is a
//!   **mismatch**;
//! * a passed variable nothing in the template (or in anything it renders
//!   from the same data) reads is **unknown**.
//!
//! A template that declares nothing produces no call-site diagnostics at
//! all, which is what keeps this opt-in. Every check also stands down as
//! soon as the data involved stops being readable: a data argument built
//! from a variable, a template that reads its scope wholesale, or a view
//! name no view root holds each leave a hole through which a name could
//! legitimately arrive.

use std::collections::{HashMap, HashSet};

use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity};

use crate::Backend;
use crate::blade::contract::{AcceptedNames, TemplateContract};
use crate::symbol_map::{StringKeyKind, SymbolKind};

use crate::diagnostics::helpers::make_diagnostic;
use crate::diagnostics::type_errors::is_type_compatible;

/// A declared variable the call site does not pass.
const MISSING_CODE: &str = "missing_blade_variable";
/// A passed variable the template has no use for.
const UNUSED_CODE: &str = "unused_blade_variable";
/// A passed variable whose type the declaration does not accept.
const TYPE_MISMATCH_CODE: &str = "type_mismatch_blade_variable";

impl Backend {
    /// Check every view render in `uri` against the contract the template
    /// it names declares.
    ///
    /// `content` is the file's effective source — the virtual PHP for a
    /// Blade template — so the spans line up with the symbol map and the
    /// ranges translate back through the source map.
    pub(crate) fn collect_blade_call_site_diagnostics(
        &self,
        ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        // The view name each recorded key sits at, so a call site found by
        // offset can be traced back to the template it names.
        let symbol_map = &ctx.symbol_map;
        let extra = self.typed_receiver_spans_for(uri, symbol_map);
        let keys: HashMap<u32, String> = symbol_map
            .spans
            .iter()
            .chain(extra.iter())
            .filter(|span| crate::diagnostics::incremental::reports_site(span.start))
            .filter_map(|span| match &span.kind {
                SymbolKind::StringKey {
                    kind: StringKeyKind::View,
                    key,
                    is_write: false,
                    ..
                } => Some((span.start, key.clone())),
                _ => None,
            })
            .collect();
        if keys.is_empty() {
            return;
        }

        let offsets: Vec<u32> = keys.keys().copied().collect();
        let sites = self.extract_call_site_vars(uri, content, &offsets);
        if sites.is_empty() {
            return;
        }

        // A template renders its includes from its own scope, so what is
        // already in scope here decides whether an `@include` is short of
        // anything.  A plain PHP call site passes what it lists, plus the
        // variables in scope at the call when it forwards
        // `get_defined_vars()`, which are read where the call is.
        let is_blade = self.is_blade_file(uri);
        let inherited = if is_blade {
            self.blade_rendering_scope(uri)
        } else {
            Some(HashSet::new())
        };
        // What a render that forwards nothing inherits, so a site can stand
        // in for the file-wide answer without cloning it.
        let no_inherited = HashSet::new();
        // What this template's own renders hand it beyond what it reads off
        // itself. Finding them means reading other files, so it waits until
        // a name is short of everything the template holds on its own.
        let mut inbound: Option<Option<HashSet<String>>> = None;
        // The layouts this template extends and the names its own signature
        // declares. The signature check already holds each declaration to
        // the layouts' (`blade_signature`), so the scope an `@extends` hands
        // its layout is not checked again under those names.
        let (extends, own_signature) =
            match is_blade.then(|| self.get_file_content_arc(uri)).flatten() {
                Some(source) => (
                    crate::blade::signature::extract_extends(&source),
                    crate::blade::signature::extract(&source),
                ),
                None => (Vec::new(), Default::default()),
            };

        let file_ctx = &ctx.file;
        let class_loader = self.resolved_class_loader(file_ctx);

        let mut contracts: HashMap<String, Option<TemplateContract>> = HashMap::new();
        let mut accepted: HashMap<String, AcceptedNames> = HashMap::new();
        let mut component_scopes: HashMap<usize, HashSet<String>> = HashMap::new();

        for site in sites {
            let Some(view_name) = keys.get(&site.name_range.0) else {
                continue;
            };
            let contract = contracts
                .entry(view_name.clone())
                .or_insert_with(|| self.blade_template_contract(view_name));
            let Some(contract) = contract.as_ref() else {
                continue;
            };

            // ── Types ────────────────────────────────────────────────
            // Judged per name, so a call site that builds part of its data
            // dynamically is still checked on the part it writes out.
            for var in &site.vars {
                if crate::blade::contract::is_framework_var(&var.name) {
                    continue;
                }
                let Some(declared) = contract.declared(&var.name) else {
                    continue;
                };
                if is_type_compatible(&var.ty, declared, &class_loader, true) {
                    continue;
                }
                let Some(range) = self.offset_range_to_lsp_range(
                    uri,
                    content,
                    var.value_range.0 as usize,
                    var.value_range.1 as usize,
                ) else {
                    continue;
                };
                out.push(make_diagnostic(
                    range,
                    DiagnosticSeverity::Error,
                    TYPE_MISMATCH_CODE,
                    format!(
                        "View '{}' expects ${} of type {}, got {}",
                        view_name,
                        var.name,
                        crate::diagnostics::helpers::shown_type(
                            &declared.conditionals_as_branch_unions()
                        ),
                        crate::diagnostics::helpers::shown_type(&var.ty),
                    ),
                ));
            }

            // Everything below asks what the call site did *not* pass,
            // which only means something when what it does pass is fully
            // readable.
            if !site.complete {
                continue;
            }

            // ── Missing ──────────────────────────────────────────────
            // An `@each` partial sees only the item and the key, and a
            // `@component` view only the data it is passed, so what the
            // surrounding template holds does not reach either.
            let site_inherited = match site.forwards_scope {
                true => inherited.as_ref(),
                false => Some(&no_inherited),
            };
            let reads_php_scope = site.forwards_scope && !is_blade;
            if let Some(inherited) = site_inherited {
                // A component's `render()` hands its template every public
                // member of the class, so those are not the call's to pass.
                let from_class =
                    self.component_render_scope(file_ctx, site.name_range.0, &mut component_scopes);
                for (name, ty) in &contract.vars {
                    if contract.supplied.contains(name)
                        || from_class.contains(name)
                        || site.vars.iter().any(|var| &var.name == name)
                    {
                        continue;
                    }
                    // A name the render does not pass but the surrounding
                    // scope holds arrives from there, so what the template
                    // holds under it is judged against the declaration the
                    // same way a passed value is.
                    if inherited.contains(name) {
                        if extends.contains(view_name) && own_signature.declares(name) {
                            continue;
                        }
                        self.check_inherited_var(
                            uri,
                            content,
                            file_ctx,
                            (view_name, site.name_range),
                            (name, ty),
                            out,
                        );
                        continue;
                    }
                    if reads_php_scope
                        && self.check_inherited_var(
                            uri,
                            content,
                            file_ctx,
                            (view_name, site.name_range),
                            (name, ty),
                            out,
                        )
                    {
                        continue;
                    }
                    // A signature is only what this template's callers have
                    // to pass, so a name it leaves out may still reach it,
                    // and through it the include, from every one of them.
                    if is_blade && site.forwards_scope {
                        let inbound = inbound.get_or_insert_with(|| self.blade_inbound_scope(uri));
                        if inbound.as_ref().is_none_or(|names| names.contains(name)) {
                            continue;
                        }
                    }
                    let Some(range) = self.offset_range_to_lsp_range(
                        uri,
                        content,
                        site.name_range.0 as usize,
                        site.name_range.1 as usize,
                    ) else {
                        continue;
                    };
                    out.push(make_diagnostic(
                        range,
                        DiagnosticSeverity::Error,
                        MISSING_CODE,
                        format!(
                            "View '{}' expects ${} of type {}, which is not passed",
                            view_name,
                            name,
                            crate::diagnostics::helpers::shown_type(ty),
                        ),
                    ));
                }
            }

            // ── Unused ───────────────────────────────────────────────
            let accepted = accepted
                .entry(view_name.clone())
                .or_insert_with(|| self.blade_accepted_names(view_name));
            if !accepted.closed {
                continue;
            }
            for var in &site.vars {
                if accepted.names.contains(&var.name) || var.framework_bound {
                    continue;
                }
                let Some(range) = self.offset_range_to_lsp_range(
                    uri,
                    content,
                    var.key_range.0 as usize,
                    var.key_range.1 as usize,
                ) else {
                    continue;
                };
                out.push(make_diagnostic(
                    range,
                    DiagnosticSeverity::Warning,
                    UNUSED_CODE,
                    format!("View '{}' has no variable ${}", view_name, var.name),
                ));
            }
        }
    }

    /// Report the variable a scope-forwarding render inherits when the
    /// surrounding template holds a type the rendered one does not accept.
    ///
    /// Blade hands an `@include` the scope it is written in, so a declared
    /// name the directive does not pass still arrives — with whatever the
    /// including template holds under it at that point. Nothing at the call
    /// site names the variable, so the report points at the view name, the
    /// way a missing one does.
    ///
    /// Returns whether the scope holds the name at all.
    fn check_inherited_var(
        &self,
        uri: &str,
        content: &str,
        file_ctx: &crate::types::FileContext,
        (view_name, name_range): (&str, (u32, u32)),
        (name, declared): (&str, &crate::php_type::PhpType),
        out: &mut Vec<Diagnostic>,
    ) -> bool {
        // Blade builds these itself in every template, so what a partial
        // inherits under one of them is the framework's object, not a value
        // the including template decided.
        if crate::blade::contract::is_framework_scope_var(name) {
            return true;
        }
        let Some(actual) = self.blade_scope_var_type(file_ctx, content, name_range.0, name) else {
            return false;
        };
        if is_type_compatible(
            &actual,
            declared,
            &self.resolved_class_loader(file_ctx),
            true,
        ) {
            return true;
        }
        let Some(range) = self.offset_range_to_lsp_range(
            uri,
            content,
            name_range.0 as usize,
            name_range.1 as usize,
        ) else {
            return true;
        };
        out.push(make_diagnostic(
            range,
            DiagnosticSeverity::Error,
            TYPE_MISMATCH_CODE,
            format!(
                "View '{}' expects ${} of type {}, got {} from the surrounding scope",
                view_name,
                name,
                crate::diagnostics::helpers::shown_type(&declared.conditionals_as_branch_unions()),
                crate::diagnostics::helpers::shown_type(&actual),
            ),
        ));
        true
    }

    /// The names the class enclosing the call at `offset` puts in the
    /// rendered template's scope.
    ///
    /// Empty for a plain controller, whose properties never reach a view,
    /// and for a component that exposes nothing — the two are the same
    /// answer as far as a call site is concerned.
    ///
    /// Cached per enclosing class for the file's whole pass: resolving a
    /// class fully to read its public members is far too much work to
    /// repeat per call site in a component with several renders.
    fn component_render_scope<'a>(
        &self,
        file_ctx: &crate::types::FileContext,
        offset: u32,
        cache: &'a mut HashMap<usize, HashSet<String>>,
    ) -> &'a HashSet<String> {
        let key = crate::class_lookup::find_class_at_offset(&file_ctx.classes, offset)
            .map_or(0, |class| std::ptr::from_ref(class) as usize);
        cache.entry(key).or_insert_with(|| {
            crate::class_lookup::find_class_at_offset(&file_ctx.classes, offset)
                .and_then(|class| self.component_render_scope_names(class))
                .map(|names| names.into_iter().collect())
                .unwrap_or_default()
        })
    }
}

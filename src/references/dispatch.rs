//! Find-references entry points and symbol-kind dispatch.
//!
//! [`Backend::find_references`] and its rename-specific sibling look up
//! the symbol under the cursor and route it to the appropriate
//! per-symbol-kind finder (variables, classes, members, functions).

use super::*;

use tower_lsp_server::gen_lsp_types::{Location, Position};

use crate::laravel;
use crate::references::push_location;
use crate::symbol_map::{DocblockMemberRef, SelfStaticParentKind, SymbolKind, SymbolSpan};
use crate::text_position::offset_to_position;
use crate::util::build_fqn;

impl Backend {
    /// Entry point for `textDocument/references`.
    ///
    /// Returns all locations where the symbol under the cursor is
    /// referenced.  When `include_declaration` is true the declaration
    /// site itself is included in the results.
    ///
    /// Waits for the initial workspace index but does not refresh it.  A
    /// user command that should also discover files created without a
    /// watcher event runs [`Self::ensure_workspace_indexed_for_request`]
    /// itself, *before* it reads `content`: a refresh that parses new files
    /// re-infers Blade templates, which can rewrite their virtual PHP, so a
    /// template's `content` and `position` read ahead of it would no longer
    /// be the text its symbol map describes.
    pub fn find_references(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        include_declaration: bool,
    ) -> Option<Vec<Location>> {
        let position = self
            .documented_drupal_hook_position(uri, content, position)
            .unwrap_or(position);
        self.find_declared_symbol_references(uri, content, position, include_declaration)
    }

    /// Like [`Self::find_references`], but a function declared at `position`
    /// is always searched for as the function, even when it documents a
    /// Drupal hook: what a code lens counts and a call hierarchy follows.
    pub(crate) fn find_declared_symbol_references(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        include_declaration: bool,
    ) -> Option<Vec<Location>> {
        self.ensure_workspace_index_ready_for_request();
        self.find_references_inner(
            uri,
            content,
            position,
            include_declaration,
            ReferenceSearchMode::References,
        )
    }

    /// Where the hook is named in the `hook_*()` documentation function whose
    /// name `position` is on.  The symbol map gives only the part after
    /// `hook_` the hook's span, but the whole name means the hook.
    fn documented_drupal_hook_position(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<Position> {
        if !self.is_drupal_project() {
            return None;
        }
        let symbol = self.lookup_symbol_at_position(uri, content, position)?;
        if !matches!(
            symbol.kind,
            SymbolKind::FunctionCall {
                is_definition: true,
                ..
            }
        ) {
            return None;
        }
        let map = self.symbol_map_for(uri)?;
        let hook = self.drupal_hook_of_function(&map, &symbol)?;
        // Any other hook span is a procedural implementation's, whose
        // extension prefix stays the function's own.
        matches!(hook.kind, SymbolKind::StringKey { is_write: true, .. })
            .then(|| offset_to_position(content, hook.start as usize))
    }

    /// Like [`find_references`], but kept separate for rename-specific call
    /// sites that need the same precise member filtering.
    pub(crate) fn find_references_for_rename(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        include_declaration: bool,
    ) -> Option<Vec<Location>> {
        self.ensure_workspace_index_ready_for_request();
        let mut locations = self.find_references_inner(
            uri,
            content,
            position,
            include_declaration,
            ReferenceSearchMode::Rename,
        )?;
        // Drupal core and contributed extensions are references worth
        // finding but files a rename must not edit: Composer overwrites them.
        locations.retain(|location| !self.is_drupal_read_only_uri(location.uri.as_str()));
        Some(locations)
    }

    fn find_references_inner(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        include_declaration: bool,
        mode: ReferenceSearchMode,
    ) -> Option<Vec<Location>> {
        let start_total = std::time::Instant::now();
        tracing::info!(
            "Find References: starting at {} line {} char {}",
            uri,
            position.line,
            position.character
        );

        // Consult the precomputed symbol map for the current file
        // (retries one byte earlier for end-of-token edge cases).
        let symbol = self.lookup_symbol_at_position(uri, content, position);

        // When the cursor is on a symbol span, dispatch by kind.
        if let Some(ref sym) = symbol {
            tracing::info!(
                "Find References: found symbol kind {:?} at offset {}",
                sym.kind,
                sym.start
            );
            let mut locations =
                self.dispatch_symbol_references(sym, uri, content, include_declaration, mode);
            // An event string and the constant that holds it are one event,
            // a Magento plugin method is about the method it intercepts, an
            // extension attribute's accessor about the attribute, and a URL
            // path names the action class it reaches.
            if mode == ReferenceSearchMode::References {
                self.link_event_references(
                    sym,
                    uri,
                    content,
                    position,
                    include_declaration,
                    &mut locations,
                );
                self.link_magento_plugin_references(sym, uri, content, &mut locations);
                self.link_magento_extension_attribute_references(
                    sym,
                    uri,
                    content,
                    include_declaration,
                    &mut locations,
                );
                self.link_magento_route_references(sym, uri, &mut locations);
                // A class or a virtual type is also named by the strings
                // Magento's object manager is given.
                if self.is_magento_project()
                    && matches!(
                        sym.kind,
                        SymbolKind::ClassReference { .. } | SymbolKind::ClassDeclaration { .. }
                    )
                    && let Some(name) = self.magento_object_type_named(uri, sym)
                {
                    self.link_magento_object_type_references(
                        &name,
                        include_declaration,
                        &mut locations,
                    );
                }
            }
            // A YAML/XML occurrence of a class or namespace is a reference
            // the user can be shown, but not one a PHP-shaped edit can be
            // written over: its text may be the escaped `App\\Handler` form
            // the document's own quoting requires.  Rename rewrites those
            // through the framework resource index, which keeps each
            // occurrence's spelling, so they are left out here.  A member
            // occurrence (`Controller::action`) covers the bare member name,
            // which the PHP edit replaces as written, and so does a property a
            // validation mapping names, reached from the property's
            // declaration (a `Variable` span).  Magento's XML writes the
            // names renamed as string keys as PHP does.
            if mode == ReferenceSearchMode::Rename
                && !matches!(
                    sym.kind,
                    SymbolKind::MemberAccess { .. }
                        | SymbolKind::MemberDeclaration { .. }
                        | SymbolKind::Variable { .. }
                )
                && !matches!(
                    &sym.kind,
                    SymbolKind::StringKey { kind, .. }
                        if crate::magento::rename::is_renamed_as_key(*kind)
                )
            {
                locations.retain(|location| !self.is_resource_uri(location.uri.as_str()));
            }
            sort_locations_for_references(&mut locations);
            tracing::info!(
                "Find References: total time for {:?}: {:?}",
                sym.kind,
                start_total.elapsed()
            );
            if !locations.is_empty() {
                return Some(locations);
            }
        }

        // The code of a Magento extension attribute names its accessors.
        if mode == ReferenceSearchMode::References
            && let Some(mut locations) = self.magento_extension_attribute_code_references(
                uri,
                content,
                position,
                include_declaration,
            )
        {
            sort_locations_for_references(&mut locations);
            return Some(locations);
        }

        // Anywhere else in a Magento UI component's file, the layouts that
        // place the component.
        if mode == ReferenceSearchMode::References
            && let Some(mut locations) =
                self.magento_ui_component_file_references(uri, include_declaration)
        {
            sort_locations_for_references(&mut locations);
            return Some(locations);
        }

        if mode == ReferenceSearchMode::References
            && let Some(mut locations) = self.event_constant_initializer_references(
                uri,
                content,
                position,
                include_declaration,
            )
        {
            sort_locations_for_references(&mut locations);
            return Some(locations);
        }

        if self.resolved_class_cache.read().is_laravel_enabled()
            && let Some(locations) = laravel::find_json_trans_references(
                self,
                uri,
                content,
                position,
                include_declaration,
            )
        {
            return Some(locations);
        }

        // Fallback for declaration sites in config/*.php and routes/*.php
        let start_laravel = std::time::Instant::now();
        if self.resolved_class_cache.read().is_laravel_enabled()
            && let Some(mut locations) =
                laravel::find_config_references(self, uri, content, position, include_declaration)
                    .or_else(|| {
                        laravel::find_route_registration_references(
                            self,
                            uri,
                            content,
                            position,
                            include_declaration,
                        )
                    })
        {
            sort_locations_for_references(&mut locations);
            tracing::info!(
                "Find References: found Laravel declaration-site references in {:?}",
                start_laravel.elapsed()
            );
            tracing::info!(
                "Find References: total time (fallback path): {:?}",
                start_total.elapsed()
            );
            return Some(locations);
        }

        tracing::info!(
            "Find References: no references found in {:?}",
            start_total.elapsed()
        );
        None
    }

    /// Dispatch a symbol-map hit to the appropriate reference finder.
    pub(super) fn dispatch_symbol_references(
        &self,
        span: &SymbolSpan,
        uri: &str,
        content: &str,
        include_declaration: bool,
        mode: ReferenceSearchMode,
    ) -> Vec<Location> {
        let span_start = span.start;
        match &span.kind {
            SymbolKind::Variable { name } | SymbolKind::CompactVariable { name } => {
                // Property declarations use Variable spans (so GTD can
                // jump to the type hint), but Find References should
                // search for member accesses, not local variable uses.
                // Constructor-promoted properties are also Variable spans
                // (tagged VarDefKind::Parameter, since the token is also a
                // real parameter) but declare a property just the same.
                let is_property = matches!(
                    self.lookup_var_def_kind_at(uri, name, span_start),
                    Some(crate::symbol_map::VarDefKind::Property)
                ) || self.is_promoted_property_param(uri, span_start);
                if is_property {
                    // Properties are never static in the Variable span
                    // context ($this->prop).  Static properties use
                    // MemberAccess spans at their usage sites with
                    // is_static=true, but the declaration-site Variable
                    // span doesn't encode static-ness.  Check the
                    // uri_classes_index to determine the correct flag.
                    let is_static = self
                        .shared_classes_for_uri(uri)
                        .iter()
                        .flat_map(|classes| classes.iter())
                        .flat_map(|c| c.properties.iter())
                        .any(|p| {
                            let p_name = p.name.strip_prefix('$').unwrap_or(&p.name);
                            p_name == name && p.is_static
                        });

                    // Resolve the enclosing class to scope the search.
                    let (hierarchy, declaration_scope) = self
                        .resolve_member_declaration_scopes(
                            uri,
                            span_start,
                            name,
                            is_static,
                            MemberRefKind::Property,
                            mode,
                        )
                        .unzip();
                    return self.find_member_references(
                        name,
                        is_static,
                        MemberRefKind::Property,
                        include_declaration,
                        hierarchy.as_ref(),
                        declaration_scope.flatten().as_ref(),
                    );
                }
                let mut locations = self.find_variable_references(
                    uri,
                    content,
                    name,
                    span_start,
                    include_declaration,
                );
                // A parameter is named from outside its own scope as well:
                // every call that hands it a value by name writes its name as
                // a label, and those labels are part of what renaming the
                // parameter reaches.  A use of the parameter — including the
                // declaration itself — resolves back to the token the label
                // binds, so the search starts from there.
                let parameter_declaration = self.symbol_map_for(uri).and_then(|map| {
                    let def = map.enclosing_parameter_for_use(name.as_str(), span_start)?;
                    let source = map.source(content)?.text();
                    let function = identifier_at(source, map.named_function_of_parameter(def)?)?;
                    Some((def.token_range(), function.to_owned()))
                });
                if let Some((declaration_token, function)) = parameter_declaration {
                    locations.extend(self.find_parameter_label_references(
                        name.as_str(),
                        &function,
                        uri,
                        declaration_token,
                    ));
                }
                locations
            }
            SymbolKind::ServiceArgument {
                name,
                targets,
                native_type,
            } => {
                let mut locations = Vec::new();
                for declaration in
                    self.service_argument_declarations(uri, name, targets, *native_type)
                {
                    if let Some(location) = declaration.location(self)
                        && let Some(source) = self.reference_file_content_arc(&declaration.uri)
                        && let Some(references) = self.find_references_inner(
                            &declaration.uri,
                            &source,
                            location.range.start,
                            include_declaration,
                            mode,
                        )
                    {
                        locations.extend(references);
                    }
                }
                locations
            }
            SymbolKind::NamedArgument { .. } => {
                // A label stands for the parameter it binds, so asking for a
                // label's references asks for that parameter's: its
                // declaration, the labels that bind it elsewhere, and — when
                // the parameter promotes a property — every access to that
                // property.  Starting the search from the declaration is what
                // keeps the two answers identical.
                let Some(declaration) = self.named_argument_location(uri, content, span) else {
                    return Vec::new();
                };
                // A declaration the engine cannot show (an embedded stub) has
                // no parameter to search for, and no label of it to reach.
                let Some(name_token) = declaration.name_token else {
                    return Vec::new();
                };
                let Some(declaration_uri) = crate::util::parse_url(&declaration.uri) else {
                    return Vec::new();
                };
                let Some(declaration_content) = self.reference_file_content(&declaration.uri)
                else {
                    return Vec::new();
                };
                let position = offset_to_position(&declaration_content, name_token.0 as usize);
                let Some(declaration_span) = self.lookup_symbol_at_position(
                    declaration_uri.as_str(),
                    &declaration_content,
                    position,
                ) else {
                    return Vec::new();
                };
                self.dispatch_symbol_references(
                    &declaration_span,
                    declaration_uri.as_str(),
                    &declaration_content,
                    include_declaration,
                    mode,
                )
            }
            SymbolKind::ClassReference {
                name,
                is_fqn,
                context,
            } => {
                let discovered =
                    self.drupal_annotation_class_at(uri, name, *is_fqn, *context, span_start);
                let fqn = match discovered {
                    Some(fqn) => fqn,
                    None if *is_fqn => name.to_string(),
                    None => self.file_context(uri).resolve_name_at(name, span_start),
                };
                self.find_class_references(&fqn, include_declaration, mode)
            }
            SymbolKind::ClassDeclaration { name } => {
                let ctx = self.file_context(uri);
                let fqn = build_fqn(name, ctx.namespace_at(span_start).as_deref());
                self.find_class_references(&fqn, include_declaration, mode)
            }
            SymbolKind::MemberAccess {
                subject_text,
                member_name,
                is_static,
                is_method_call,
                docblock_ref,
                ..
            } => {
                let Some(source) = self.symbol_map_source(uri, content) else {
                    return Vec::new();
                };

                // Resolve the subject to determine the class hierarchy
                // so we only return references on related classes.
                let Some(accessed) = self.resolve_member_access_scopes(uri, content, span, mode)
                else {
                    return Vec::new();
                };
                let access_kind = accessed.kind;
                let (hierarchy, declaration_scope) = accessed.scopes.unzip();
                // A string passed to `allows()` on something that is not a
                // mock names no method, so there is nothing to search for;
                // the name-only search an unresolved receiver falls back to
                // would match every method of that name.  Likewise a field
                // helper's string given something other than a form model
                // names no property, nor does a form callback's `'::method'`
                // outside a form.
                if hierarchy.is_none()
                    && matches!(
                        docblock_ref,
                        DocblockMemberRef::MockedMethod
                            | DocblockMemberRef::EntityField
                            | DocblockMemberRef::YiiAttribute
                            | DocblockMemberRef::YiiProperty { form_model: true }
                            | DocblockMemberRef::FormCallback
                    )
                {
                    return Vec::new();
                }

                // Constructors are not invoked through member accesses
                // (`$obj->__construct()`); they are invoked through
                // `new ClassName(...)`.  An explicit `parent::__construct()`
                // call still lands here, so route to the constructor finder
                // seeded with the subject's resolved class(es).
                if is_constructor_name(member_name) {
                    let seeds = self
                        .reference_file_content(uri)
                        .map(|file_content| {
                            self.resolve_subject_to_fqns(
                                subject_text.as_str(source),
                                *is_static,
                                &self.file_context(uri),
                                span_start,
                                &file_content,
                            )
                        })
                        .unwrap_or_default();
                    return self.find_constructor_references(&seeds, include_declaration);
                }

                // A relationship is the same member whether it is called
                // (`$author->posts()`) or read (`$author->posts`).
                let target_kind = match &declaration_scope {
                    Some(scope) if self.is_eloquent_relationship_in(scope, member_name) => {
                        MemberRefKind::Either
                    }
                    _ => access_kind,
                };
                let mut locations = self.find_member_references(
                    member_name,
                    *is_static,
                    target_kind,
                    include_declaration,
                    hierarchy.as_ref(),
                    declaration_scope.as_ref(),
                );

                if *is_method_call && include_declaration {
                    let before_len = locations.len();
                    let call_position = offset_to_position(content, span_start as usize);
                    for def in self.resolve_definition(uri, content, call_position) {
                        let mut start = def.range.start;
                        let mut end = def.range.end;
                        if start == end {
                            let def_uri = def.uri.to_string();
                            if let Some(def_content) = self.get_file_content(&def_uri)
                                && let Some(def_span) =
                                    self.lookup_symbol_at_position(&def_uri, &def_content, start)
                            {
                                start = offset_to_position(&def_content, def_span.start as usize);
                                end = offset_to_position(&def_content, def_span.end as usize);
                            }
                        }
                        push_location(&mut locations, &def.uri, start, end);
                    }
                    self.append_laravel_macro_registration_locations(
                        &mut locations,
                        member_name,
                        declaration_scope.as_ref().or(hierarchy.as_ref()),
                    );
                    if locations.len() == before_len {
                        self.append_unique_laravel_macro_registration_location(
                            &mut locations,
                            member_name,
                        );
                    }
                }

                locations
            }
            SymbolKind::FunctionCall { name, .. } => {
                let ctx = self.file_context(uri);
                let fqn = ctx.resolve_name_at(name, span_start);
                // The span text is qualified at a `use function Foo\bar;`
                // import and at an FQN call site, and the short-name
                // fallback compares against a short name.
                self.find_function_references(
                    &fqn,
                    crate::util::short_name(name),
                    include_declaration,
                )
            }
            SymbolKind::ConstantReference { name, .. } => {
                let fqn = self.constant_fqn_at(uri, span_start, name);
                self.find_constant_references(
                    &fqn,
                    crate::util::short_name(name),
                    include_declaration,
                )
            }
            SymbolKind::MemberDeclaration {
                name,
                is_static,
                is_method,
            } => {
                // A constructor declaration's "references" are the
                // `new ClassName(...)` instantiation sites (and `#[...]`
                // attribute usages), not `->__construct()` member accesses
                // (which don't exist in normal PHP code).
                if is_constructor_name(name) {
                    let ctx = self.file_context(uri);
                    let seeds: Vec<String> =
                        crate::class_lookup::find_class_at_offset(&ctx.classes, span_start)
                            .map(|cc| vec![cc.fqn().to_string()])
                            .unwrap_or_default();
                    return self.find_constructor_references(&seeds, include_declaration);
                }

                // Resolve the enclosing class to scope the search.
                let kind = MemberRefKind::of_declaration(*is_static, *is_method);
                let (hierarchy, declaration_scope) = self
                    .resolve_member_declaration_scopes(
                        uri, span_start, name, *is_static, kind, mode,
                    )
                    .unzip();
                let mut locations = self.find_member_references(
                    name,
                    *is_static,
                    kind,
                    include_declaration,
                    hierarchy.as_ref(),
                    declaration_scope.flatten().as_ref(),
                );
                if let Some(magic) = self.eloquent_magic_member_at(uri, span_start, name) {
                    locations.extend(
                        self.eloquent_magic_references_batch(&[&magic], None)
                            .into_iter()
                            .flatten(),
                    );
                }
                locations
            }
            SymbolKind::SelfStaticParent(ssp_kind) => {
                // `$this` is a file-local variable, not a cross-file class search.
                if *ssp_kind == SelfStaticParentKind::This {
                    return self.find_this_references(uri, content, span_start);
                }

                // For real self/static/parent keywords, resolve to the class FQN.
                let ctx = self.file_context(uri);
                let current_class =
                    crate::class_lookup::find_class_at_offset(&ctx.classes, span_start);
                let keyword = match ssp_kind {
                    SelfStaticParentKind::Parent => "parent",
                    _ => "self",
                };
                if let Some(fqn) =
                    crate::class_lookup::resolve_class_keyword(keyword, current_class)
                {
                    self.find_class_references(&fqn, include_declaration, mode)
                } else {
                    Vec::new()
                }
            }

            SymbolKind::NamespaceDeclaration { .. } => Vec::new(),

            SymbolKind::StringKey { kind, key, .. } => {
                if !self.string_key_kind_enabled(*kind) {
                    return Vec::new();
                }
                if *kind == crate::symbol_map::StringKeyKind::TwigBlock {
                    return self.twig_block_references(uri, Some(span_start as usize), key);
                }
                if *kind == crate::symbol_map::StringKeyKind::TwigVariable
                    && self.is_twig_template_uri(uri)
                {
                    return self.twig_variable_references(uri, Some(span_start as usize), key);
                }
                if mode == ReferenceSearchMode::Rename
                    && let Some(locations) = self.magento_key_rename_locations(*kind, key)
                {
                    return locations;
                }
                if *kind == crate::symbol_map::StringKeyKind::WordPressHook {
                    return self.wordpress_hook_references(
                        key,
                        include_declaration,
                        mode == ReferenceSearchMode::Rename,
                    );
                }
                // Config resources and their generic config spelling share a
                // canonical index identity. Declaration lookup is independent
                // of this usage snapshot, so every request stays narrow.
                // A name some of the entity types a receiver may hold lack
                // is no field there.
                if *kind == crate::symbol_map::StringKeyKind::DrupalFieldName
                    && self.is_drupal_field_missing_somewhere(key)
                {
                    return Vec::new();
                }
                let reference_key = crate::reference_index::string_key_reference_key(*kind, key);
                let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
                let mut locations = crate::references::find_string_key_references(
                    self,
                    kind,
                    key,
                    uri,
                    &snapshot,
                    include_declaration,
                );
                // A Drupal field is read as a property of its entity too.
                if *kind == crate::symbol_map::StringKeyKind::DrupalFieldName
                    && let Some(scope) = self.drupal_field_scope(key)
                {
                    for location in self.find_member_references(
                        crate::drupal::fields::split_field_key(key).1,
                        false,
                        MemberRefKind::Property,
                        false,
                        Some(&scope),
                        None,
                    ) {
                        if !locations.contains(&location) {
                            locations.push(location);
                        }
                    }
                }
                locations
            }

            SymbolKind::LaravelMacroString { name } => {
                self.find_laravel_macro_references(uri, span_start, name, include_declaration)
            }

            SymbolKind::CommandOwnParam { .. }
            | SymbolKind::Keyword
            | SymbolKind::CastType
            | SymbolKind::Comment => Vec::new(),
        }
    }
}

/// The identifier that starts at `offset` in `content`.
fn identifier_at(content: &str, offset: u32) -> Option<&str> {
    let rest = content.get(offset as usize..)?;
    let len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80)
        .count();
    (len > 0).then(|| &rest[..len])
}

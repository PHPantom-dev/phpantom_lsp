//! Find-references for string-key spans.
//!
//! The usages of a key are the [`crate::symbol_map::SymbolKind::StringKey`]
//! spans the symbol maps already hold, so finding them is a walk over those
//! maps with no re-parse; the declarations come from
//! [`crate::definition::resolve_string_key`] or from the framework that
//! declares the kind.

use tower_lsp_server::gen_lsp_types::Location;

/// Unified find-references entry point for every string-key span.
///
/// Dispatches on [`crate::symbol_map::StringKeyKind`] — see
/// [`crate::definition::resolve_string_key`] for the same rationale.
pub(crate) fn find_string_key_references(
    backend: &crate::Backend,
    kind: &crate::symbol_map::StringKeyKind,
    key: &str,
    uri: &str,
    snapshot: &[(String, std::sync::Arc<crate::symbol_map::SymbolMap>)],
    include_declaration: bool,
) -> Vec<Location> {
    use crate::symbol_map::StringKeyKind;
    let mut locations = match kind {
        StringKeyKind::Config | StringKeyKind::ConfigResource(_) => {
            crate::laravel::find_all_config_references(
                backend,
                kind,
                key,
                snapshot,
                include_declaration,
            )
        }
        // Two unrelated pages that both fill `content` fill two different
        // sections, so the span index's project-wide answer is the wrong
        // one: only the templates that render each other share a name.
        StringKeyKind::Section => {
            return backend.blade_block_references(uri, crate::blade::BlockKind::Section, key);
        }
        StringKeyKind::Stack => {
            return backend.blade_block_references(uri, crate::blade::BlockKind::Stack, key);
        }
        StringKeyKind::TempestView { relative } => {
            return backend.tempest_view_references(
                uri,
                key,
                *relative,
                snapshot,
                include_declaration,
            );
        }
        StringKeyKind::View
        | StringKeyKind::Route
        | StringKeyKind::Trans
        | StringKeyKind::Command
        | StringKeyKind::MorphAlias
        | StringKeyKind::GateAbility
        | StringKeyKind::Middleware
        | StringKeyKind::RateLimiter
        | StringKeyKind::ContainerBinding
        | StringKeyKind::Env
        | StringKeyKind::Asset
        | StringKeyKind::MixAsset
        | StringKeyKind::ViteAsset
        | StringKeyKind::InertiaPage
        | StringKeyKind::LivewireComponent
        | StringKeyKind::YiiViewPath
        | StringKeyKind::YiiAssetFile
        | StringKeyKind::CssClass => find_string_key_usages(kind, key, backend, snapshot, true),
        StringKeyKind::QueueName => {
            return crate::laravel::queue_name_usages(backend, uri, key, snapshot);
        }
        // A Symfony declaration is a span in a configuration file's (or a
        // template's) map like any use, so the usages already hold it.
        StringKeyKind::ServiceId
        | StringKeyKind::ContainerParameter
        | StringKeyKind::SymfonyTranslation
        | StringKeyKind::TwigTemplate
        | StringKeyKind::TwigFilter
        | StringKeyKind::TwigFunction
        | StringKeyKind::SymfonyConfigKey
        | StringKeyKind::MessengerBus
        | StringKeyKind::SerializerGroup
        | StringKeyKind::YiiRoute
        | StringKeyKind::DrupalEntityType
        | StringKeyKind::DrupalRoute
        | StringKeyKind::DrupalRouteParameter
        | StringKeyKind::DrupalPermission
        | StringKeyKind::DrupalRenderElement
        | StringKeyKind::DrupalPlugin
        | StringKeyKind::DrupalLibrary => {
            return find_string_key_usages(kind, key, backend, snapshot, include_declaration);
        }
        // A subscription keyed by a class constant declares the name the
        // constant holds, which no span spells, and the modules in
        // `vendor/` declare Magento events and configuration paths in files
        // no workspace walk reads, so their declarations are added to the
        // ones the usages hold.
        StringKeyKind::SymfonyEvent
        | StringKeyKind::MagentoEvent
        | StringKeyKind::MagentoConfigPath => {
            let mut locations =
                find_string_key_usages(kind, key, backend, snapshot, include_declaration);
            if include_declaration {
                for location in backend.declaration_locations(*kind, key) {
                    if !locations.contains(&location) {
                        locations.push(location);
                    }
                }
            }
            return locations;
        }
        // A documented pattern stands for every hook that fills it in.
        StringKeyKind::DrupalHook => {
            return backend.drupal_hook_references(key, include_declaration);
        }
        // The catalogues named after a domain declare it, the paths of its
        // handler's routes a route argument, the paths of the routes it
        // names a URL argument, and a template's `@var` block
        // the parameters a render passes it, and are added below.  A
        // route's name may be put together by the imports that load it, or
        // declared by a bundle's routing file outside the workspace, so its
        // declarations are too, as are a theme hook's and its variables',
        // which `hook_theme()` arrays declare.
        StringKeyKind::TranslationDomain
        | StringKeyKind::YiiRouteArgument
        | StringKeyKind::YiiUrlArgument
        | StringKeyKind::YiiViewParameter
        | StringKeyKind::YiiDefinitionArgument
        | StringKeyKind::YiiParam
        | StringKeyKind::SymfonyRoute
        | StringKeyKind::DrupalConfigName
        | StringKeyKind::DrupalConfigKey
        | StringKeyKind::DrupalFieldName
        | StringKeyKind::DrupalThemeHook
        | StringKeyKind::DrupalThemeHookVariable => {
            find_string_key_usages(kind, key, backend, snapshot, false)
        }
        // A call that leaves its category to the translator and one that
        // names the default category name the same message.
        StringKeyKind::YiiTranslation => backend
            .yii_message_key_spellings(key)
            .iter()
            .flat_map(|key| find_string_key_usages(kind, key, backend, snapshot, false))
            .collect(),
        // The string that declares an alias is a span like any use, but
        // only the configuration says it declares one.
        StringKeyKind::YiiAlias => {
            let declared = backend.yii_alias_definitions(key);
            let mut locations = find_string_key_usages(kind, key, backend, snapshot, true);
            locations.retain(|location| !declared.contains(location));
            if include_declaration {
                locations.extend(declared);
            }
            return locations;
        }
        // The template files declare a template, and no span spells them.
        StringKeyKind::MagentoTemplate => {
            let mut locations =
                find_string_key_usages(kind, key, backend, snapshot, include_declaration);
            if include_declaration {
                locations.extend(backend.magento_template_locations(key));
            }
            return locations;
        }
        // So do a static file's, an email template's, and a data fixture's.
        StringKeyKind::MagentoAsset
        | StringKeyKind::MagentoEmailTemplate
        | StringKeyKind::MagentoDataFixture => {
            let mut locations =
                find_string_key_usages(kind, key, backend, snapshot, include_declaration);
            if include_declaration {
                locations.extend(match kind {
                    StringKeyKind::MagentoAsset => backend.magento_asset_locations(key),
                    StringKeyKind::MagentoDataFixture => {
                        backend.magento_data_fixture_locations(key)
                    }
                    _ => backend.magento_email_template_locations(key),
                });
            }
            return locations;
        }
        // Every spelling of a path that reaches the same actions is a
        // reference, and the actions declare it.
        StringKeyKind::MagentoUrlPath => {
            return backend.magento_url_path_key_references(key, include_declaration);
        }
        // The layouts of the modules in `vendor/` declare names in files no
        // workspace walk reads, and a block's name is the alias of an
        // element written without `as`.
        StringKeyKind::MagentoBlock
        | StringKeyKind::MagentoBlockAlias
        | StringKeyKind::MagentoLayoutHandle => {
            return backend.magento_layout_name_references(*kind, key, include_declaration);
        }
        // A module in `vendor/` is registered by a file no workspace walk
        // reads.
        StringKeyKind::MagentoModule => {
            return backend.magento_module_references(key, include_declaration);
        }
        // So is a resource a module in `vendor/` declares.
        StringKeyKind::MagentoAclResource => {
            return backend.magento_acl_resource_references(key, include_declaration);
        }
        // And an admin menu item.
        StringKeyKind::MagentoMenuItem => {
            return backend.magento_menu_item_references(key, include_declaration);
        }
        // And a table or a column a module in `vendor/` declares.
        StringKeyKind::MagentoTable | StringKeyKind::MagentoTableColumn => {
            return backend.magento_db_name_references(*kind, key, include_declaration);
        }
        // And the layouts in `vendor/` that place a component.
        StringKeyKind::MagentoUiComponent => {
            return backend.magento_ui_component_references(key, include_declaration);
        }
        // Every declaration of a plugin's or an observer's name is one,
        // those in `vendor/` included.
        StringKeyKind::MagentoPlugin | StringKeyKind::MagentoObserver => {
            return backend.magento_name_references(*kind, key);
        }
        // A class or a virtual type is referred to as a class is, by name.
        StringKeyKind::MagentoObjectType => {
            return backend.magento_object_type_references(key, include_declaration);
        }
        // Two spellings of one view share no key, so the renders are found
        // by the file they name rather than in the key's snapshot.
        StringKeyKind::YiiView => {
            return backend.find_yii_view_references(key, include_declaration);
        }
        // Like a Blade section, a block is shared only by the templates
        // that extend each other.
        StringKeyKind::TwigBlock => {
            return backend.twig_block_references(uri, None, key);
        }
        // A template's variable is its own, but a global is every
        // template's.
        StringKeyKind::TwigVariable if backend.is_twig_template_uri(uri) => {
            return backend.twig_variable_references(uri, None, key);
        }
        StringKeyKind::TwigVariable => {
            return find_string_key_usages(kind, key, backend, snapshot, include_declaration);
        }
        // A pattern only names a hook by matching it, so the places that
        // fire or use it are found by matching too.
        StringKeyKind::WordPressHook => {
            return backend.wordpress_hook_references(key, include_declaration, false);
        }
    };

    if include_declaration && !kind.is_config_backed() {
        for decl in crate::definition::resolve_string_key(backend, kind, key, uri) {
            // A declaration is in its file's own coordinates, as
            // go-to-definition reports it, but every other location here
            // indexes a template's virtual PHP, and the `references` handler
            // translates the whole list back as though it all did.
            let decl_uri = decl.uri.as_str();
            let range = if backend.is_blade_file(decl_uri) {
                backend.translate_template_range_to_php(decl_uri, decl.range)
            } else {
                decl.range
            };
            crate::references::push_location(&mut locations, &decl.uri, range.start, range.end);
        }
    }

    locations
}

/// Scan pre-built [`crate::symbol_map::SymbolMap`] spans for all call sites
/// matching `kind` + `key` — zero file re-parses, O(total spans) memory walk.
///
/// `include_writes` set to `false` leaves out the spans that declare the key.
pub(crate) fn find_string_key_usages<'a>(
    kind: &crate::symbol_map::StringKeyKind,
    key: &str,
    backend: &crate::Backend,
    snapshot: impl IntoIterator<Item = &'a (String, std::sync::Arc<crate::symbol_map::SymbolMap>)>,
    include_writes: bool,
) -> Vec<Location> {
    use crate::references::push_location;
    use crate::symbol_map::SymbolKind;
    use crate::text_position::LineIndex;

    let mut locations = Vec::new();
    for (file_uri, symbol_map) in snapshot {
        // A call whose receiver only a type settles is not in the map, so
        // ask for the file's confirmed extras — but only when a candidate
        // names this very key, so the type resolution is paid for the
        // handful of files that could contribute a hit.
        let has_candidate = symbol_map
            .typed_receiver_sites
            .iter()
            .any(|site| site.may_name(*kind, key));
        let extra = if has_candidate {
            backend.typed_receiver_spans_for(file_uri, symbol_map)
        } else {
            std::sync::Arc::new(Vec::new())
        };
        let morph_columns = (*kind == crate::symbol_map::StringKeyKind::MorphAlias
            && symbol_map
                .morph_column_sites
                .iter()
                .any(|site| site.key == key))
        .then(|| backend.morph_column_spans_for(file_uri, symbol_map));

        // First pass: check if this file even has ANY StringKey matches.
        // This avoids reading file content from disk for thousands of unrelated files.
        let spans = || {
            symbol_map
                .spans
                .iter()
                .chain(extra.iter())
                .chain(morph_columns.iter().flat_map(|spans| spans.iter()))
        };
        let matches = |span: &crate::symbol_map::SymbolSpan| {
            matches!(
                &span.kind,
                SymbolKind::StringKey {
                    kind: span_kind,
                    key: span_key,
                    is_write,
                    ..
                } if span_kind == kind
                    && (span_key == key
                        || *kind == crate::symbol_map::StringKeyKind::DrupalFieldName
                            && backend.drupal_field_keys_match(span_key, key))
                    && (include_writes || !is_write)
            )
        };
        let has_match = spans().any(matches);

        if !has_match {
            continue;
        }

        let Some(parsed_uri) = crate::util::parse_url(file_uri) else {
            continue;
        };
        // A template's spans index the virtual PHP it lowers to, which the
        // `references` handler translates back into the template afterwards.
        let Some(content) = backend.reference_file_content_arc(file_uri) else {
            continue;
        };
        let lines = LineIndex::new(&content);
        for span in spans().filter(|span| matches(span)) {
            let start = lines.position(span.start as usize);
            let end = lines.position(span.end as usize);
            push_location(&mut locations, &parsed_uri, start, end);
        }
    }
    locations
}

/// Add the locations `found` that `locations` does not hold yet.
#[cfg(feature = "magento")]
pub(crate) fn extend_unique(
    locations: &mut Vec<Location>,
    found: impl IntoIterator<Item = Location>,
) {
    for location in found {
        if !locations.contains(&location) {
            locations.push(location);
        }
    }
}

#[cfg(feature = "magento")]
impl crate::Backend {
    /// [`find_string_key_usages`] over the workspace files the reference
    /// index lists for the key.
    pub(crate) fn string_key_usages(
        &self,
        kind: crate::symbol_map::StringKeyKind,
        key: &str,
        include_writes: bool,
    ) -> Vec<Location> {
        let reference_key = crate::reference_index::string_key_reference_key(kind, key);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        find_string_key_usages(&kind, key, self, &snapshot, include_writes)
    }

    /// The places in the workspace that name `key`, and what `declarations`
    /// finds when `include_declaration` holds, for a kind whose
    /// declarations may be in files no workspace walk reads.
    pub(crate) fn string_key_references_with(
        &self,
        kind: crate::symbol_map::StringKeyKind,
        key: &str,
        include_declaration: bool,
        declarations: impl FnOnce() -> Vec<Location>,
    ) -> Vec<Location> {
        let mut locations = self.string_key_usages(kind, key, include_declaration);
        if include_declaration {
            extend_unique(&mut locations, declarations());
        }
        locations
    }
}

//! Laravel string key completion.
//!
//! Offers autocompletion for the keys a Laravel call site names, inside
//! whichever helper, facade method, or attribute names them:
//!
//! - `route('|')` / `URL::signedRoute('|')` / `Route::is('|')` → route names
//! - `config('|')` / `Config::get('|')` → config keys
//! - `view('|')` / `View::make('|')` → view names
//! - `__('|')` / `trans('|')` / `Lang::get('|')` → translation keys
//! - `env('|')` / `Env::get('|')` → environment variables
//! - `asset('|')` / `@vite('|')` → files, a directory at a time
//! - `mix('|')` → Mix manifest entries
//! - `Inertia::render('|')` / `inertia('|')` → Inertia pages

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::completion::source::code_context::CodeContext;
use crate::symbol_map::{LaravelConfigResource, StringKeyKind};
use crate::types::FileContext;

mod connections;
mod context;
mod enumerate;
mod inertia;
#[cfg(test)]
mod tests;

use context::*;
pub(crate) use context::{ArgumentSlot, attribute_class_start, scalar_argument_at};

/// The icon an editor shows beside a completed string key: whatever the key
/// names is what it should look like.
pub(crate) fn string_key_item_kind(kind: &StringKeyKind) -> CompletionItemKind {
    match kind {
        StringKeyKind::Config | StringKeyKind::ConfigResource(_) | StringKeyKind::YiiParam => {
            CompletionItemKind::Property
        }
        StringKeyKind::View
        | StringKeyKind::TempestView { .. }
        | StringKeyKind::TwigTemplate
        | StringKeyKind::YiiView
        | StringKeyKind::MagentoTemplate
        | StringKeyKind::MagentoUiComponent
        | StringKeyKind::MagentoAsset
        | StringKeyKind::MagentoEmailTemplate
        | StringKeyKind::MagentoDataFixture
        | StringKeyKind::YiiAssetFile
        | StringKeyKind::Asset
        | StringKeyKind::MixAsset
        | StringKeyKind::ViteAsset
        | StringKeyKind::InertiaPage => CompletionItemKind::File,
        StringKeyKind::Trans
        | StringKeyKind::SymfonyTranslation
        | StringKeyKind::YiiTranslation => CompletionItemKind::Text,
        StringKeyKind::DrupalPermission
        | StringKeyKind::MagentoAclResource
        | StringKeyKind::MagentoMenuItem => CompletionItemKind::Constant,
        StringKeyKind::DrupalConfigName => CompletionItemKind::File,
        StringKeyKind::DrupalConfigKey
        | StringKeyKind::DrupalFieldName
        | StringKeyKind::MagentoTableColumn => CompletionItemKind::Field,
        StringKeyKind::MagentoTable => CompletionItemKind::Struct,
        StringKeyKind::MagentoPlugin | StringKeyKind::MagentoObserver => {
            CompletionItemKind::Reference
        }
        StringKeyKind::TranslationDomain | StringKeyKind::MagentoModule => {
            CompletionItemKind::Module
        }
        StringKeyKind::MorphAlias => CompletionItemKind::EnumMember,
        StringKeyKind::Middleware
        | StringKeyKind::MagentoObjectType
        | StringKeyKind::LivewireComponent => CompletionItemKind::Class,
        StringKeyKind::GateAbility => CompletionItemKind::Method,
        StringKeyKind::RateLimiter | StringKeyKind::QueueName => CompletionItemKind::Value,
        StringKeyKind::Env => CompletionItemKind::Constant,
        StringKeyKind::ServiceId => CompletionItemKind::Reference,
        StringKeyKind::DrupalEntityType
        | StringKeyKind::DrupalRenderElement
        | StringKeyKind::DrupalPlugin => CompletionItemKind::Class,
        StringKeyKind::ContainerParameter => CompletionItemKind::Property,
        StringKeyKind::SymfonyConfigKey | StringKeyKind::MagentoConfigPath => {
            CompletionItemKind::Field
        }
        StringKeyKind::MagentoUrlPath
        | StringKeyKind::MagentoBlock
        | StringKeyKind::MagentoBlockAlias => CompletionItemKind::Reference,
        StringKeyKind::MagentoLayoutHandle => CompletionItemKind::File,
        StringKeyKind::SymfonyEvent
        | StringKeyKind::WordPressHook
        | StringKeyKind::DrupalHook
        | StringKeyKind::MagentoEvent => CompletionItemKind::Event,
        StringKeyKind::MessengerBus => CompletionItemKind::Reference,
        StringKeyKind::SerializerGroup => CompletionItemKind::EnumMember,
        StringKeyKind::YiiRouteArgument
        | StringKeyKind::YiiUrlArgument
        | StringKeyKind::YiiViewParameter
        | StringKeyKind::DrupalRouteParameter
        | StringKeyKind::DrupalThemeHookVariable => CompletionItemKind::Field,
        StringKeyKind::YiiDefinitionArgument => CompletionItemKind::Variable,
        StringKeyKind::TwigFilter | StringKeyKind::TwigFunction => CompletionItemKind::Function,
        StringKeyKind::TwigVariable => CompletionItemKind::Variable,
        StringKeyKind::Route
        | StringKeyKind::SymfonyRoute
        | StringKeyKind::YiiRoute
        | StringKeyKind::YiiAlias
        | StringKeyKind::DrupalRoute
        | StringKeyKind::DrupalThemeHook
        | StringKeyKind::DrupalLibrary
        | StringKeyKind::Command
        | StringKeyKind::Section
        | StringKeyKind::Stack
        | StringKeyKind::TwigBlock
        | StringKeyKind::ContainerBinding => CompletionItemKind::Value,
        StringKeyKind::YiiViewPath => CompletionItemKind::Folder,
        StringKeyKind::CssClass => CompletionItemKind::Constant,
    }
}

impl Backend {
    /// Complete aliases in confirmed morph-column comparisons using the same
    /// model and column evidence as hover, navigation, and diagnostics.
    pub(crate) fn try_morph_column_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let offset = crate::text_position::position_to_offset(content, position);
        let map = self.symbol_map_for(uri)?;
        if !map.matches_source(content)
            || !map
                .morph_column_sites
                .iter()
                .any(|site| site.start <= offset && offset <= site.end)
        {
            return None;
        }
        let spans = self.morph_column_spans_for(uri, &map);
        let span = spans
            .iter()
            .find(|span| span.start <= offset && offset <= span.end)?;
        let prefix = content.get(span.start as usize..offset as usize)?;
        let range = Range::new(
            crate::text_position::offset_to_position(content, span.start as usize),
            crate::text_position::offset_to_position(content, span.end as usize),
        );
        let items = self
            .string_key_candidates(&StringKeyKind::MorphAlias, prefix)
            .iter()
            .filter(|alias| alias.starts_with(prefix))
            .map(|alias| CompletionItem {
                label: alias.clone(),
                kind: Some(CompletionItemKind::EnumMember),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: alias.clone(),
                })),
                ..Default::default()
            })
            .collect();
        Some(CompletionResponse::CompletionItemList(items))
    }

    /// Every name a string key of `kind` could be, unfiltered.
    ///
    /// A public or Vite asset path is completed a directory at a time
    /// instead, and four more kinds have no list to offer. A Blade section or stack name is
    /// completed from the raw template instead
    /// (`crate::completion::handler::blade_block_name`): what a name may be
    /// depends on the layouts above the file, and the edit has to land in
    /// Blade coordinates rather than in the virtual PHP this detection reads.
    /// A container binding key is written where a class name is equally
    /// valid, which ordinary class completion already offers, and the set of
    /// keys is open besides — a list of them would read as the whole answer
    /// when it is not.  A Yii view is completed a directory at a time from
    /// the files under the view path (`crate::completion::yii_views`).
    fn string_key_candidates(&self, kind: &StringKeyKind, typed_prefix: &str) -> Arc<[String]> {
        match kind {
            StringKeyKind::Route => self.cached_route_names(),
            StringKeyKind::Config => self.cached_config_keys(),
            StringKeyKind::ConfigResource(resource) => {
                // `#[Database('mysql')]` completes the keys under
                // `database.connections.` with that prefix stripped.
                let prefix =
                    crate::symbol_map::laravel_resources::descriptor(*resource).config_prefix;
                // Runtime writes can contain the half-typed name under the
                // cursor, so offer only names declared by config files.
                let keys = self.cached_config_keys();
                let first = keys.partition_point(|key| key.as_str() < prefix);
                let mut names: Vec<String> = keys[first..]
                    .iter()
                    .take_while(|key| key.starts_with(prefix))
                    .filter_map(|key| {
                        let name = key.strip_prefix(prefix)?;
                        (!name.contains('.')).then(|| name.to_string())
                    })
                    .collect();
                if crate::symbol_map::laravel_resources::is_implicit_resource_name(
                    *resource, "null",
                ) && let Err(index) = names.binary_search_by(|name| name.as_str().cmp("null"))
                {
                    names.insert(index, "null".to_string());
                }
                if *resource == LaravelConfigResource::DatabaseConnection
                    && typed_prefix.contains("::")
                {
                    let mut variants = Vec::with_capacity(
                        names.len()
                            * crate::symbol_map::laravel_resources::DATABASE_ROLE_SUFFIXES.len(),
                    );
                    for name in names {
                        for suffix in crate::symbol_map::laravel_resources::DATABASE_ROLE_SUFFIXES {
                            let mut variant = String::with_capacity(name.len() + suffix.len());
                            variant.push_str(&name);
                            variant.push_str(suffix);
                            variants.push(variant);
                        }
                    }
                    variants.into()
                } else {
                    names.into()
                }
            }
            StringKeyKind::View => self.cached_view_names(),
            StringKeyKind::Trans => self.cached_trans_keys(),
            StringKeyKind::Command => self.laravel.commands.read().all_names().into(),
            StringKeyKind::MorphAlias => {
                let mut aliases = self.laravel.morph_map.read().all_aliases();
                aliases.sort();
                aliases.into()
            }
            StringKeyKind::GateAbility => self.cached_gate_abilities(),
            StringKeyKind::Middleware => self.laravel.middleware.read().all_names().into(),
            StringKeyKind::RateLimiter => Arc::clone(&self.cached_rate_limiters().names),
            StringKeyKind::Env => crate::virtual_members::laravel::enumerate_env_keys(self).into(),
            StringKeyKind::MixAsset => self.mix_manifest_keys(typed_prefix).into(),
            StringKeyKind::InertiaPage => self.inertia_pages().page_names().into(),
            StringKeyKind::LivewireComponent => self.livewire_component_names().into(),
            StringKeyKind::ServiceId
            | StringKeyKind::ContainerParameter
            | StringKeyKind::SymfonyRoute
            | StringKeyKind::TranslationDomain
            | StringKeyKind::TwigTemplate
            | StringKeyKind::SymfonyEvent
            | StringKeyKind::MessengerBus
            | StringKeyKind::SerializerGroup
            | StringKeyKind::YiiRoute
            | StringKeyKind::DrupalEntityType
            | StringKeyKind::DrupalRoute
            | StringKeyKind::DrupalPermission
            | StringKeyKind::DrupalConfigName
            | StringKeyKind::DrupalRenderElement
            | StringKeyKind::DrupalLibrary
            | StringKeyKind::MagentoEvent
            | StringKeyKind::MagentoConfigPath
            | StringKeyKind::MagentoUrlPath
            | StringKeyKind::MagentoBlock
            | StringKeyKind::MagentoBlockAlias
            | StringKeyKind::MagentoLayoutHandle
            | StringKeyKind::MagentoModule
            | StringKeyKind::MagentoAclResource
            | StringKeyKind::MagentoMenuItem
            | StringKeyKind::MagentoTable
            | StringKeyKind::MagentoUiComponent => self.symfony_declared_names(*kind).into(),
            StringKeyKind::TwigFilter | StringKeyKind::TwigFunction => {
                self.twig_callable_names(*kind).into()
            }
            // Only the documentation, not the invocations the type engine
            // would have to confirm in every file that fires a hook.
            StringKeyKind::DrupalHook => self.drupal_documented_hooks().into(),
            StringKeyKind::DrupalThemeHook => self.drupal_theme_hook_names().into(),
            // A translation key is completed in the domain or the category it
            // is looked up in, a configuration key under the key it is nested in, which
            // only the Symfony completion knows, and a route argument from
            // the routes of the handler it is written in, and a Yii URL
            // argument or a Drupal route parameter from the route its call
            // names (`crate::completion::yii_route_params`), and a theme hook's
            // variable from the `#theme` of its render array, and a DI
            // definition's argument from the method it is passed to, and a
            // plugin ID from the manager its receiver is, and a Yii view's
            // parameter from the template its render names
            // (`crate::completion::yii_views`), and a field name from the
            // entity types its receiver may hold.  A hook name is
            // completed with its patterns as snippets, which only the
            // WordPress completion builds.
            // A plugin's or an observer's name is a declaration's own
            // choice, and no place reads one to complete it.
            StringKeyKind::SymfonyTranslation
            | StringKeyKind::MagentoPlugin
            | StringKeyKind::MagentoObserver
            | StringKeyKind::YiiTranslation
            | StringKeyKind::WordPressHook
            | StringKeyKind::SymfonyConfigKey
            | StringKeyKind::YiiRouteArgument
            | StringKeyKind::YiiUrlArgument
            | StringKeyKind::YiiViewParameter
            | StringKeyKind::QueueName
            | StringKeyKind::YiiDefinitionArgument
            | StringKeyKind::DrupalRouteParameter
            | StringKeyKind::DrupalConfigKey
            | StringKeyKind::DrupalThemeHookVariable
            | StringKeyKind::DrupalPlugin
            | StringKeyKind::DrupalFieldName
            | StringKeyKind::Section
            | StringKeyKind::Stack
            | StringKeyKind::TwigBlock
            | StringKeyKind::TwigVariable
            | StringKeyKind::ContainerBinding
            | StringKeyKind::YiiView
            | StringKeyKind::YiiViewPath
            | StringKeyKind::TempestView { .. } => Arc::new([]),
            // A template name without its module is the module's of the
            // block it is written in, which only the Magento completion
            // knows (`crate::magento::template_names`).
            StringKeyKind::MagentoTemplate => Arc::new([]),
            // A static file, an email template, or a data fixture is
            // completed a folder at a time from the files on disk
            // (`crate::magento::view_files`, `crate::magento::data_fixtures`).
            StringKeyKind::MagentoAsset
            | StringKeyKind::MagentoEmailTemplate
            | StringKeyKind::MagentoDataFixture => Arc::new([]),
            // A column is one of the table's the call names first, which
            // only the Magento completion reads (`crate::magento::db_schema`).
            StringKeyKind::MagentoTableColumn => Arc::new([]),
            // What the object manager builds is completed by the Magento
            // completion (`symfony_declared_names`).
            StringKeyKind::MagentoObjectType => Arc::new([]),
            // Any string can start with an alias, so the names are offered
            // wherever one is typed (`crate::completion::yii_aliases`).
            StringKeyKind::YiiAlias => Arc::new([]),
            // A string holds several class names, and only the one being
            // typed is replaced (`crate::completion::css_classes`).
            StringKeyKind::CssClass => Arc::new([]),
            // The keys of a params read are offered a level at a time, under
            // the keys read before it (`crate::completion::yii_params`).
            StringKeyKind::YiiParam => Arc::new([]),
            // A path is completed a directory at a time from the files on
            // disk (see `laravel_string_key_response`).
            StringKeyKind::Asset | StringKeyKind::ViteAsset => Arc::new([]),
            // So is a file an asset bundle lists, from the directory the
            // bundle names (`crate::completion::yii_assets`).
            StringKeyKind::YiiAssetFile => Arc::new([]),
        }
    }

    /// Try Laravel string key completion.
    ///
    /// Detects the cursor inside a supported string argument of `route()`,
    /// `config()`, `Storage::forgetDisk()`, etc. and offers matching names.
    #[cfg(test)]
    pub(crate) fn try_laravel_string_key_completion(
        &self,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let ctx = detect_laravel_string_key_context(content, position)?;
        self.laravel_string_key_response(content, position, ctx)
    }

    /// Live-request form of Laravel string-key completion. Resolved names
    /// distinguish imported facade aliases from namespace-local homonyms.
    pub(crate) fn try_laravel_string_key_completion_in_file(
        &self,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
        file_ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let indexed_function_exists = |name: &str| self.has_indexed_function(name);
        let indexed_class_exists = |name: &str| self.has_indexed_class(name);
        let receiver_is = |operator: &crate::completion::source::code_context::Operator,
                           receiver| {
            crate::completion::eloquent_string::extract_receiver_subject(content, operator)
                .and_then(|subject| {
                    let cursor =
                        crate::text_position::position_to_offset(content, position) as usize;
                    self.typed_laravel_subject_kind(&subject, receiver, content, cursor, file_ctx)
                })
                .is_some()
        };
        detect_laravel_string_key_context_inner(
            content,
            position,
            code,
            file_ctx.resolved_names.as_deref(),
            Some(&indexed_function_exists),
            Some(&indexed_class_exists),
            &receiver_is,
        )
        .and_then(|ctx| self.laravel_string_key_response(content, position, ctx))
        .or_else(|| self.inertia_prop_completion(content, position, code, file_ctx))
        .or_else(|| self.try_laravel_selection_completion(content, position, code, file_ctx))
    }

    fn typed_laravel_subject_kind(
        &self,
        subject: &str,
        receiver: crate::symbol_map::ReceiverClass,
        content: &str,
        cursor: usize,
        ctx: &FileContext,
    ) -> Option<StringKeyKind> {
        let loaders = self.file_loaders(ctx);
        let rctx = loaders.resolution_ctx_at(content, cursor as u32);
        let ty = Self::resolve_arg_text_to_type(subject, &rctx)?;
        self.typed_receiver_key_kind(&ty, "", 0, receiver, loaders.resolved_class_loader())
    }

    fn laravel_string_key_response(
        &self,
        content: &str,
        position: Position,
        ctx: LaravelStringKeyContext<'_>,
    ) -> Option<CompletionResponse> {
        // `public/` and the project root hold far too much to list whole, so
        // a path is offered one directory at a time, like a path helper's.
        if let Some(base) = self.asset_completion_base(ctx.kind) {
            return crate::completion::laravel_paths::directory_entry_completion(
                &base,
                ctx.prefix,
                ctx.content_start_offset,
                content,
                position,
            );
        }

        // The candidate lists are shared with every other consumer, so only
        // the names the typed prefix keeps are copied out of them.
        let candidates = self.string_key_candidates(&ctx.kind, ctx.prefix);
        let prefix = ctx.prefix.as_bytes();
        let names: Vec<String> = candidates
            .iter()
            .filter(|name| {
                name.as_bytes()
                    .get(..prefix.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            })
            .cloned()
            .collect();

        string_key_response(
            names,
            string_key_item_kind(&ctx.kind),
            content,
            ctx.content_start_offset,
            position,
        )
    }

    /// Try view-name completion inside a `view-string` argument.
    ///
    /// The Laravel PHPStan extensions let a parameter ask for a template
    /// name rather than any string, which the call's own spelling does not
    /// reveal — only the callee's signature does. So where
    /// [`try_laravel_string_key_completion`](Self::try_laravel_string_key_completion)
    /// recognises `view('…')` by name, this offers the project's templates
    /// whenever the parameter the cursor sits in is declared `view-string`.
    pub(crate) fn view_string_completion(
        &self,
        sc: &crate::completion::eloquent_string::StringCallContext,
        param_type: &crate::php_type::PhpType,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !param_type.is_view_string() {
            return None;
        }

        let prefix_lower = sc.partial.to_lowercase();
        let names: Vec<String> = self
            .cached_view_names()
            .iter()
            .filter(|name| name.to_lowercase().starts_with(&prefix_lower))
            .cloned()
            .collect();

        string_key_response(
            names,
            CompletionItemKind::File,
            content,
            sc.string_content_start,
            position,
        )
    }
}

/// Offer `names` as replacements for the string the cursor is typing.
///
/// Each item replaces the whole literal from `content_start` to the cursor
/// rather than inserting at it, so a dotted name is not mangled by the
/// editor's word-based filtering (which treats `.` as a boundary and would
/// otherwise leave `users.users.profile` behind).
pub(crate) fn string_key_response(
    names: Vec<String>,
    kind: CompletionItemKind,
    content: &str,
    content_start: usize,
    position: Position,
) -> Option<CompletionResponse> {
    if names.is_empty() {
        return None;
    }
    let edit_range = Range {
        start: crate::text_position::offset_to_position(content, content_start),
        end: position,
    };
    let items: Vec<CompletionItem> = names
        .into_iter()
        .enumerate()
        .map(|(i, name)| CompletionItem {
            label: name.clone(),
            kind: Some(kind),
            sort_text: Some(format!("{:05}", i)),
            filter_text: Some(name.clone()),
            text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                range: edit_range,
                new_text: name,
            })),
            ..Default::default()
        })
        .collect();
    Some(CompletionResponse::CompletionItemList(items))
}

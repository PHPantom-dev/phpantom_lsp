//! Go-to-definition for string-key spans.
//!
//! Frameworks encode several kinds of navigable references as plain string
//! literals: Laravel's `config('app.name')` and `route('users.index')`,
//! Symfony's `$container->get('app.mailer')`, Drupal's routes and hooks,
//! Magento's layout handles.  The symbol map records these as
//! [`crate::symbol_map::SymbolKind::StringKey`] spans; this module turns a
//! span (kind + key) into the locations that declare it.

use tower_lsp_server::gen_lsp_types::Location;

/// Unified go-to-definition entry point for every string-key span.
///
/// Dispatches on [`crate::symbol_map::StringKeyKind`] so callers only need
/// one call site.  Adding a new navigation feature only requires a new match
/// arm here.
///
/// `uri` is the file the key was written in.  Most kinds name something the
/// project holds exactly one of and ignore it; a Blade section or stack name
/// only means anything relative to the template that wrote it, since its
/// other half is in whatever renders that template.
pub(crate) fn resolve_string_key(
    backend: &crate::Backend,
    kind: &crate::symbol_map::StringKeyKind,
    key: &str,
    uri: &str,
) -> Vec<Location> {
    use crate::symbol_map::StringKeyKind;
    match kind {
        StringKeyKind::TempestView { relative } => backend
            .tempest_view_definition(uri, key, *relative)
            .into_iter()
            .collect(),
        StringKeyKind::Section => {
            backend.blade_block_definitions(uri, crate::blade::blocks::BlockKind::Section, key)
        }
        StringKeyKind::Stack => {
            backend.blade_block_definitions(uri, crate::blade::blocks::BlockKind::Stack, key)
        }
        StringKeyKind::Config
        | StringKeyKind::ConfigResource(_)
        | StringKeyKind::View
        | StringKeyKind::Route
        | StringKeyKind::Trans
        | StringKeyKind::Command
        | StringKeyKind::MorphAlias
        | StringKeyKind::GateAbility
        | StringKeyKind::QueueName
        | StringKeyKind::Middleware
        | StringKeyKind::ContainerBinding
        | StringKeyKind::Asset
        | StringKeyKind::MixAsset
        | StringKeyKind::ViteAsset
        | StringKeyKind::InertiaPage => {
            crate::virtual_members::laravel::resolve_laravel_string_key(backend, kind, key, uri)
        }
        StringKeyKind::RateLimiter => backend
            .cached_rate_limiters()
            .location(key)
            .cloned()
            .into_iter()
            .collect(),
        StringKeyKind::Env => crate::dotenv::resolve_env_definitions(backend, key),
        StringKeyKind::LivewireComponent => backend
            .livewire_component_location(key)
            .into_iter()
            .collect(),
        StringKeyKind::ServiceId
        | StringKeyKind::ContainerParameter
        | StringKeyKind::SymfonyRoute
        | StringKeyKind::SymfonyTranslation
        | StringKeyKind::TranslationDomain
        | StringKeyKind::TwigTemplate
        | StringKeyKind::SymfonyConfigKey
        | StringKeyKind::MessengerBus
        | StringKeyKind::SerializerGroup
        | StringKeyKind::YiiRoute
        | StringKeyKind::DrupalEntityType
        | StringKeyKind::DrupalRoute
        | StringKeyKind::DrupalRouteParameter
        | StringKeyKind::DrupalPermission
        | StringKeyKind::DrupalLibrary
        | StringKeyKind::MagentoEvent
        | StringKeyKind::MagentoConfigPath => backend.symfony_declaration_locations(*kind, key),
        // A constant a subscriber keys its map by defines the event name it
        // holds, ahead of the subscriptions.
        StringKeyKind::SymfonyEvent => {
            let mut locations: Vec<Location> = backend
                .symfony_event_constants_named(key)
                .constants
                .into_iter()
                .map(|constant| constant.declaration)
                .collect();
            locations.extend(backend.symfony_declaration_locations(*kind, key));
            locations
        }
        StringKeyKind::DrupalHook => backend.drupal_hook_documentation(key),
        StringKeyKind::DrupalConfigName => backend.drupal_config_locations(key),
        StringKeyKind::DrupalConfigKey => backend.drupal_config_key_locations(key),
        StringKeyKind::DrupalFieldName => backend.drupal_field_name_locations(key),
        StringKeyKind::DrupalRenderElement => backend.drupal_render_element_definitions(key),
        StringKeyKind::DrupalPlugin => backend.drupal_plugin_definitions(key),
        StringKeyKind::DrupalThemeHook => backend.drupal_theme_hook_definitions(key),
        StringKeyKind::DrupalThemeHookVariable => backend.drupal_theme_variable_definitions(key),
        StringKeyKind::YiiView => backend.resolve_yii_view_definitions(key),
        StringKeyKind::MagentoTemplate => backend.magento_template_locations(key),
        StringKeyKind::MagentoUrlPath => backend.magento_url_path_locations(key),
        StringKeyKind::MagentoBlock
        | StringKeyKind::MagentoBlockAlias
        | StringKeyKind::MagentoLayoutHandle => {
            backend.magento_layout_name_definitions(*kind, key, uri)
        }
        StringKeyKind::MagentoModule => backend.magento_module_locations(key),
        StringKeyKind::MagentoAclResource => backend.magento_acl_resource_locations(key),
        StringKeyKind::MagentoMenuItem => backend.magento_menu_item_locations(key),
        StringKeyKind::MagentoTable | StringKeyKind::MagentoTableColumn => {
            backend.magento_db_name_locations(*kind, key)
        }
        StringKeyKind::MagentoUiComponent => backend.magento_ui_component_definitions(key, uri),
        StringKeyKind::MagentoAsset => backend.magento_asset_locations(key),
        StringKeyKind::MagentoEmailTemplate => backend.magento_email_template_locations(key),
        StringKeyKind::MagentoDataFixture => backend.magento_data_fixture_locations(key),
        StringKeyKind::MagentoObjectType => backend.magento_object_type_locations(key),
        StringKeyKind::MagentoPlugin | StringKeyKind::MagentoObserver => {
            backend.magento_name_locations(*kind, key)
        }
        // A directory is no place an editor can open.
        StringKeyKind::YiiViewPath => Vec::new(),
        StringKeyKind::YiiAssetFile => backend.resolve_yii_asset_definitions(key),
        StringKeyKind::YiiAlias => backend.yii_alias_definitions(key),
        StringKeyKind::CssClass => backend.css_class_definitions(key),
        StringKeyKind::YiiParam => backend.yii_param_definitions(key),
        StringKeyKind::YiiTranslation => backend.yii_message_definitions(key),
        StringKeyKind::TwigBlock => backend.twig_block_definitions(uri, None, key),
        StringKeyKind::TwigVariable => backend.twig_variable_definitions(uri, None, key),
        StringKeyKind::TwigFilter | StringKeyKind::TwigFunction => {
            backend.twig_callable_definitions(*kind, key)
        }
        StringKeyKind::YiiRouteArgument => backend.yii_route_argument_locations(key),
        StringKeyKind::YiiUrlArgument => backend.yii_url_argument_locations(key),
        StringKeyKind::YiiViewParameter => backend.yii_view_parameter_locations(key),
        StringKeyKind::YiiDefinitionArgument => backend.yii_definition_argument_locations(key),
        StringKeyKind::WordPressHook => backend.wordpress_hook_definitions(key),
    }
}

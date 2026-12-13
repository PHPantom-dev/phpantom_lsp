//! Hover on a string that names something a framework declares: a route,
//! a config key, a view, a translation, a service, a hook, …

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::hover::formatting::{function_markdown, inline_code, make_hover};

impl Backend {
    /// Build hover content for the string key `key` of `kind`: what it
    /// names, and where that is declared.
    pub(crate) fn hover_string_key(
        &self,
        kind: &crate::symbol_map::StringKeyKind,
        key: &str,
        uri: &str,
        offset: u32,
    ) -> Option<Hover> {
        use crate::symbol_map::StringKeyKind;

        // A translation key is shown as the message it looks up.
        let mut shown = key;
        // A Yii view is keyed by the path it names, which reads best from
        // the workspace root.
        let view_path;
        let (label, detail) = match kind {
            StringKeyKind::Section
            | StringKeyKind::Stack
            | StringKeyKind::Config
            | StringKeyKind::ConfigResource(_)
            | StringKeyKind::Asset
            | StringKeyKind::MixAsset
            | StringKeyKind::ViteAsset
            | StringKeyKind::InertiaPage
            | StringKeyKind::LivewireComponent
            | StringKeyKind::Trans
            | StringKeyKind::Command
            | StringKeyKind::MorphAlias
            | StringKeyKind::GateAbility
            | StringKeyKind::Middleware
            | StringKeyKind::RateLimiter
            | StringKeyKind::ContainerBinding => self.laravel_string_key_hover(kind, key, uri)?,
            StringKeyKind::DrupalPermission => ("Permission", self.drupal_permission_detail(key)),
            StringKeyKind::DrupalConfigName => ("Configuration", self.drupal_config_detail(key)),
            StringKeyKind::DrupalConfigKey => {
                shown = crate::drupal::config_keys::split_config_key(key).1;
                ("Configuration key", self.drupal_config_key_detail(key))
            }
            StringKeyKind::DrupalFieldName => {
                shown = crate::drupal::fields::split_field_key(key).1;
                ("Field", self.drupal_field_name_detail(key))
            }
            StringKeyKind::TwigBlock => (
                "Block",
                self.twig_block_detail(uri, Some(offset as usize), key),
            ),
            StringKeyKind::TwigFilter => ("Twig filter", self.twig_callable_detail(*kind, key)),
            StringKeyKind::TwigFunction => ("Twig function", self.twig_callable_detail(*kind, key)),
            StringKeyKind::TwigVariable => (
                "Twig variable",
                self.twig_variable_detail(uri, Some(offset as usize), key),
            ),
            StringKeyKind::Route => {
                let locations = crate::definition::resolve_string_key(self, kind, key, uri);
                let detail = if let Some(loc) = locations.first() {
                    let path = loc.uri.path();
                    // A conventional route file lives under `routes/`, so
                    // that segment onward is the useful part; a Folio page
                    // lives anywhere under the view roots, so it falls back
                    // to a workspace-relative path the same way View does.
                    let short_path = path.rsplit_once("/routes/").map_or_else(
                        || {
                            self.workspace_relative_path(loc.uri.as_str())
                                .unwrap_or_else(|| path.to_string())
                        },
                        |(_, rest)| format!("routes/{}", rest),
                    );
                    format!("Defined in `{}`", short_path)
                } else {
                    "Route name".to_string()
                };
                ("Route", detail)
            }
            StringKeyKind::View | StringKeyKind::TempestView { .. } => {
                let locations = crate::definition::resolve_string_key(self, kind, key, uri);
                let detail = if let Some(loc) = locations.first() {
                    // Show the path relative to the workspace root so
                    // custom view directories (from `config/view.php`)
                    // display cleanly rather than as absolute paths.
                    let short_path = self
                        .workspace_relative_path(loc.uri.as_str())
                        .unwrap_or_else(|| loc.uri.path().to_string());
                    format!("`{}`", short_path)
                } else {
                    "View template".to_string()
                };
                ("View", detail)
            }
            StringKeyKind::TwigTemplate => {
                let detail = self
                    .symfony_declaration_locations(*kind, key)
                    .first()
                    .and_then(|location| self.workspace_relative_path(location.uri.as_str()))
                    .map_or_else(
                        || "Not one of the project's templates".to_string(),
                        |path| format!("`{}`", path),
                    );
                ("Template", detail)
            }
            StringKeyKind::QueueName => ("Queue", String::new()),
            StringKeyKind::Env => {
                // The value is shown like every sibling hover shows what its
                // key resolves to, except for names that read as naming a
                // credential: those are the ones worth not putting on screen
                // during a screen share.
                let detail = match crate::dotenv::env_declaration(self, key) {
                    Some(decl) => {
                        let value = if crate::dotenv::env_name_is_sensitive(key) {
                            "Value hidden".to_string()
                        } else if decl.value.is_empty() {
                            "Set to an empty value".to_string()
                        } else {
                            inline_code(&decl.value)
                        };
                        format!("{}\n\nDeclared in `{}`", value, decl.file)
                    }
                    None => "Not declared in `.env`".to_string(),
                };
                ("Env", detail)
            }
            StringKeyKind::ServiceId
            | StringKeyKind::ContainerParameter
            | StringKeyKind::SymfonyRoute
            | StringKeyKind::SymfonyTranslation
            | StringKeyKind::TranslationDomain
            | StringKeyKind::DrupalEntityType
            | StringKeyKind::DrupalRoute
            | StringKeyKind::DrupalHook => {
                let label = match kind {
                    StringKeyKind::ServiceId => "Service",
                    StringKeyKind::DrupalEntityType => "Entity type",
                    StringKeyKind::DrupalHook => "Hook",
                    StringKeyKind::ContainerParameter => "Parameter",
                    StringKeyKind::SymfonyRoute | StringKeyKind::DrupalRoute => "Route",
                    StringKeyKind::SymfonyTranslation => "Translation",
                    _ => "Translation domain",
                };
                let declared = if *kind == StringKeyKind::DrupalHook {
                    self.drupal_hook_documentation(key)
                } else {
                    self.symfony_declaration_locations(*kind, key)
                };
                let mut detail = match declared
                    .first()
                    .and_then(|location| self.workspace_relative_path(location.uri.as_str()))
                {
                    Some(path) => format!("Declared in `{}`", path),
                    None if kind.is_symfony_translation() => {
                        "Not declared in the project's catalogues".to_string()
                    }
                    None => "Not declared in the project's configuration".to_string(),
                };
                if *kind == StringKeyKind::SymfonyTranslation {
                    let (domain, message) =
                        crate::symfony::translations::split_translation_key(key);
                    shown = message;
                    detail = format!("Domain `{}`\n\n{}", domain, detail);
                }
                // A hook reads as the `hook_*()` function that documents
                // it: its parameters and what it returns are what an
                // implementation has to match.
                if *kind == StringKeyKind::DrupalHook
                    && let Some(function) = self.drupal_hook_documented_function(key)
                {
                    detail = format!(
                        "{}\n\n{}",
                        function_markdown(&function, None, None, false),
                        detail
                    );
                }
                (label, detail)
            }
            StringKeyKind::SymfonyEvent => {
                let listeners = self.symfony_event_listener_count(key);
                let detail = match listeners {
                    0 => "No listener in the project subscribes to it".to_string(),
                    1 => "1 listener in the project".to_string(),
                    count => format!("{count} listeners in the project"),
                };
                ("Event", detail)
            }
            StringKeyKind::MagentoEvent => ("Event", self.magento_event_detail(key)),
            StringKeyKind::MagentoTemplate => ("Template", self.magento_template_detail(key)),
            StringKeyKind::MagentoConfigPath => {
                ("Configuration path", self.magento_config_path_detail(key))
            }
            // A path written where the URL is built in one area is shown
            // without the area its key is limited to.
            StringKeyKind::MagentoUrlPath => {
                shown = crate::magento::routes::split_area(key).1;
                ("URL path", self.magento_url_path_detail(key))
            }
            StringKeyKind::MagentoBlock => ("Block", self.magento_layout_name_detail(*kind, key)),
            StringKeyKind::MagentoBlockAlias => {
                ("Block alias", self.magento_layout_name_detail(*kind, key))
            }
            StringKeyKind::MagentoLayoutHandle => {
                ("Layout handle", self.magento_layout_name_detail(*kind, key))
            }
            StringKeyKind::MagentoModule => ("Module", self.magento_module_detail(key)),
            StringKeyKind::MagentoAclResource => {
                ("ACL resource", self.magento_acl_resource_detail(key))
            }
            StringKeyKind::MagentoMenuItem => ("Menu item", self.magento_menu_item_detail(key)),
            // A plugin or an observer is shown by its name, under what it is
            // on.
            StringKeyKind::MagentoPlugin | StringKeyKind::MagentoObserver => {
                use crate::magento::declaration_names::{NamedKind, split_name_key};
                if let Some((_, name)) = split_name_key(key) {
                    shown = name;
                }
                let named = NamedKind::of_string_key(*kind).expect("a plugin or an observer");
                let label = match named {
                    NamedKind::Plugin => "Plugin",
                    NamedKind::Observer => "Observer",
                };
                (label, self.magento_name_detail(named, key))
            }
            StringKeyKind::MagentoTable => ("Table", self.magento_table_detail(key)),
            StringKeyKind::MagentoTableColumn => ("Column", self.magento_table_column_detail(key)),
            StringKeyKind::MagentoUiComponent => {
                ("UI component", self.magento_ui_component_detail(key))
            }
            StringKeyKind::MagentoAsset => ("Static file", self.magento_asset_detail(key)),
            StringKeyKind::MagentoDataFixture => {
                ("Data fixture", self.magento_data_fixture_detail(key))
            }
            // An email template is shown as the file its tag writes.
            StringKeyKind::MagentoEmailTemplate => {
                if let Some((_, _, file)) =
                    crate::magento::view_files::split_email_template_key(key)
                {
                    shown = file;
                }
                ("Email template", self.magento_email_template_detail(key))
            }
            StringKeyKind::MagentoObjectType => match self.magento_virtual_type_class(key) {
                Some(class) => ("Virtual type", format!("Magento builds `\\{class}` for it")),
                None => ("Class", "Built by Magento's object manager".to_string()),
            },
            // Every member a group holds declares it.
            StringKeyKind::SerializerGroup => {
                let members = self.symfony_declaration_locations(*kind, key).len();
                let detail = match members {
                    0 => "Nothing in the project is in the group".to_string(),
                    1 => "1 declaration in the project".to_string(),
                    count => format!("{count} declarations in the project"),
                };
                ("Serializer group", detail)
            }
            StringKeyKind::MessengerBus => {
                let detail = self
                    .symfony_declaration_locations(*kind, key)
                    .first()
                    .and_then(|location| self.workspace_relative_path(location.uri.as_str()))
                    .map_or_else(
                        || "Not declared in the project's configuration".to_string(),
                        |path| format!("Declared in `{}`", path),
                    );
                ("Messenger bus", detail)
            }
            StringKeyKind::YiiRoute => {
                let declared = self.symfony_declaration_locations(*kind, key);
                let mut detail = declared
                    .first()
                    .and_then(|location| self.workspace_relative_path(location.uri.as_str()))
                    .map_or_else(
                        || "Not declared in the project's routes".to_string(),
                        |path| format!("Declared in `{}`", path),
                    );
                for path in self.yii_route_paths(key) {
                    detail.push_str(&format!("\n\nPath `{}`", path));
                }
                ("Route", detail)
            }
            // A parameter is shown by its name, with the type the template
            // declares it with.
            StringKeyKind::YiiViewParameter => {
                let (view, name) = crate::yii::view_parameters::split_parameter_key(key);
                shown = name;
                let detail = match self.yii_view_parameter_type(key) {
                    Some(ty) => format!(
                        "`{}` in `{}`",
                        crate::diagnostics::helpers::shown_type(&ty),
                        self.yii_view_display(view)
                    ),
                    None if view.is_empty() => "Shared by every view".to_string(),
                    None => format!("Not declared by `{}`", self.yii_view_display(view)),
                };
                ("View parameter", detail)
            }
            // An argument is shown by its name, under the paths that
            // declare it.
            StringKeyKind::YiiRouteArgument => {
                let (handler, name) = crate::yii::routes::split_route_argument_key(key);
                shown = name;
                let paths = self.yii_handler_paths(handler);
                let detail = if paths.is_empty() {
                    "No route the project declares dispatches here".to_string()
                } else {
                    paths
                        .iter()
                        .map(|path| format!("Path `{}`", path))
                        .collect::<Vec<_>>()
                        .join("\n\n")
                };
                ("Route argument", detail)
            }
            // An argument is shown by its name, under the paths of the
            // routes it names.
            StringKeyKind::YiiUrlArgument => {
                let (route, name) = crate::yii::routes::split_url_argument_key(key);
                shown = name;
                let mut detail = format!("Route `{}`", route);
                let paths = self.yii_route_paths(route);
                if paths.is_empty() {
                    detail.push_str("\n\nNot declared in the project's routes");
                }
                for path in paths {
                    detail.push_str(&format!("\n\nPath `{}`", path));
                }
                ("Route argument", detail)
            }
            // An argument is shown by its name, as the parameter it fills.
            StringKeyKind::YiiDefinitionArgument => {
                let (class, method, name) =
                    crate::yii::definitions::split_definition_argument_key(key);
                shown = name;
                (
                    "Argument",
                    self.yii_definition_argument_detail(class, method, name),
                )
            }
            // A parameter is shown by its name, under the paths of its
            // route.
            StringKeyKind::DrupalRouteParameter => {
                let (route, name) = crate::drupal::routing::split_route_parameter_key(key);
                shown = name;
                let mut detail = format!("Route `{}`", route);
                let paths = self.drupal_route_paths(route);
                if paths.is_empty() {
                    detail.push_str("\n\nNot declared in the project's routing files");
                }
                for path in paths {
                    detail.push_str(&format!("\n\nPath `{}`", path));
                }
                ("Route parameter", detail)
            }
            StringKeyKind::DrupalLibrary => ("Library", self.drupal_library_detail(key)),
            // An installed bundle's schema is not read, so a key no schema
            // of the project's declares is only not one of its own.
            StringKeyKind::SymfonyConfigKey => {
                let detail = self
                    .symfony_declaration_locations(*kind, key)
                    .first()
                    .and_then(|location| self.workspace_relative_path(location.uri.as_str()))
                    .map_or_else(
                        || "Not declared by the project's own bundles".to_string(),
                        |path| format!("Declared in `{}`", path),
                    );
                ("Configuration key", detail)
            }
            StringKeyKind::YiiView => {
                view_path = self.yii_view_display(key);
                shown = &view_path;
                let detail = self
                    .yii_view_file(key)
                    .map(|file| self.yii_view_display(&file.to_string_lossy()))
                    .map_or_else(
                        || "No template is there".to_string(),
                        |path| format!("`{}`", path),
                    );
                ("View", detail)
            }
            StringKeyKind::YiiViewPath => {
                view_path = self.yii_view_display(key);
                shown = &view_path;
                let detail = if self.yii_view_dir_exists(key) == Some(true) {
                    "Views are named relative to this directory"
                } else {
                    "No directory is there"
                };
                ("View directory", detail.to_string())
            }
            StringKeyKind::YiiAssetFile => {
                view_path = self.yii_asset_display(key);
                shown = &view_path;
                let detail = if self.yii_asset_file(key).is_some() {
                    "A file of the asset bundle"
                } else {
                    "No file is there"
                };
                ("Asset file", detail.to_string())
            }
            // Strings start with an `@` for many reasons besides an alias,
            // so only a declared one is shown.
            StringKeyKind::YiiAlias => ("Alias", self.yii_alias_detail(key)?),
            StringKeyKind::CssClass => ("CSS class", self.css_class_detail(key)),
            // A params key is keyed by the whole path the read names.
            StringKeyKind::YiiParam => {
                view_path = crate::yii::params::param_key_display(key);
                shown = &view_path;
                let detail = self
                    .yii_param_detail(key)
                    .unwrap_or_else(|| "No params file declares it".to_string());
                ("Param", detail)
            }
            // Shown by its ID, under the category it is looked up in.
            StringKeyKind::YiiTranslation => {
                shown = crate::yii::translations::split_message_key(key).1;
                let found = self.yii_message_detail(key);
                let mut detail = format!("Category {}", inline_code(&found.category));
                if let Some((locale, text)) = &found.text {
                    detail.push_str(&format!(
                        "\n\n{}: {}",
                        inline_code(locale),
                        inline_code(text)
                    ));
                }
                if found.locales.is_empty() {
                    detail.push_str("\n\nNo message file of the category declares it");
                } else {
                    let locales: Vec<String> = found
                        .locales
                        .iter()
                        .map(|locale| inline_code(locale))
                        .collect();
                    detail.push_str(&format!("\n\nDeclared for {}", locales.join(", ")));
                }
                ("Translation", detail)
            }
            StringKeyKind::WordPressHook => ("Hook", self.wordpress_hook_detail(key)),
            StringKeyKind::DrupalRenderElement => {
                ("Render element", self.drupal_render_element_detail(key))
            }
            StringKeyKind::DrupalThemeHook => ("Theme hook", self.drupal_theme_hook_detail(key)),
            // Shown by its ID, under the manager it belongs to.
            StringKeyKind::DrupalPlugin => {
                shown = crate::drupal::plugins::split_plugin_key(key).1;
                ("Plugin", self.drupal_plugin_detail(key))
            }
            // A variable is shown by its key, under the hook it belongs to;
            // any other `#` key of the array is a property of the render API.
            StringKeyKind::DrupalThemeHookVariable => {
                let (hook, name) = crate::drupal::theme_hooks::split_theme_variable_key(key);
                if self.drupal_theme_variable_definitions(key).is_empty() {
                    return None;
                }
                shown = name;
                ("Theme hook variable", format!("Theme hook `{hook}`"))
            }
        };

        Some(make_hover(format!(
            "**{}** `{}`\n\n{}",
            label, shown, detail
        )))
    }
}

//! The check that judges a string key against what the project declares.
//!
//! It reads the spans the symbol map recorded for a file, resolves each name
//! against what the project actually registers (Symfony service IDs,
//! container parameters, routes, translation keys and Twig templates, Yii
//! views, routes, the route arguments a handler reads, params keys, and
//! message IDs, Drupal and Magento names, and, through the Laravel support,
//! Laravel's), and reports the ones nothing declares.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::diagnostics::helpers;

/// The [`crate::symbol_map::StringKeyKind`]s
/// [`Backend::collect_invalid_string_key_diagnostics`] can judge.
///
/// The kinds it cannot are dropped when the spans are gathered rather than
/// carried to the check and skipped there, so the reason each one is left
/// alone is written once: a Blade section or stack name is judged by the
/// Blade pass, which knows the templates around the one it is written in,
/// and a container binding key is judged by nothing at all, since anything
/// can be bound at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckedStringKind {
    ServiceId,
    ContainerParameter,
    SymfonyRoute,
    SymfonyTranslation,
    TwigTemplate,
    TwigFilter,
    TwigFunction,
    MessengerBus,
    YiiView,
    YiiViewPath,
    YiiAssetFile,
    YiiRoute,
    YiiRouteArgument,
    YiiDefinitionArgument,
    YiiParam,
    YiiTranslation,
    DrupalRoute,
    DrupalRenderElement,
    DrupalLibrary,
    DrupalPlugin,
    MagentoTemplate,
    MagentoModule,
    MagentoAclResource,
    MagentoUiComponent,
    MagentoAsset,
    MagentoEmailTemplate,
    MagentoDataFixture,
    /// A key of a Laravel kind, judged by the Laravel support.
    Laravel(crate::symbol_map::StringKeyKind),
}

impl CheckedStringKind {
    /// The kind to judge a key of `kind` as, or `None` for the kinds this
    /// pass leaves alone.
    fn of(kind: &crate::symbol_map::StringKeyKind) -> Option<Self> {
        use crate::symbol_map::StringKeyKind;

        Some(match kind {
            StringKeyKind::Route
            | StringKeyKind::Config
            | StringKeyKind::ConfigResource(_)
            | StringKeyKind::View
            | StringKeyKind::Trans
            | StringKeyKind::Command
            | StringKeyKind::MorphAlias
            | StringKeyKind::GateAbility
            | StringKeyKind::Middleware
            | StringKeyKind::RateLimiter
            | StringKeyKind::Asset
            | StringKeyKind::MixAsset
            | StringKeyKind::ViteAsset
            | StringKeyKind::InertiaPage
            | StringKeyKind::LivewireComponent => Self::Laravel(*kind),
            // Tempest path navigation is available without a complete
            // catalogue of the renderer's configured discovery locations.
            StringKeyKind::TempestView { .. } => return None,
            // A literal may introduce a queue at its first use.
            StringKeyKind::QueueName => return None,
            StringKeyKind::ServiceId => Self::ServiceId,
            StringKeyKind::ContainerParameter => Self::ContainerParameter,
            StringKeyKind::SymfonyRoute => Self::SymfonyRoute,
            StringKeyKind::SymfonyTranslation => Self::SymfonyTranslation,
            StringKeyKind::TwigTemplate => Self::TwigTemplate,
            StringKeyKind::TwigFilter => Self::TwigFilter,
            StringKeyKind::TwigFunction => Self::TwigFunction,
            StringKeyKind::MessengerBus => Self::MessengerBus,
            StringKeyKind::YiiView => Self::YiiView,
            StringKeyKind::YiiViewPath => Self::YiiViewPath,
            StringKeyKind::YiiAssetFile => Self::YiiAssetFile,
            StringKeyKind::YiiRoute => Self::YiiRoute,
            StringKeyKind::YiiRouteArgument => Self::YiiRouteArgument,
            StringKeyKind::YiiDefinitionArgument => Self::YiiDefinitionArgument,
            StringKeyKind::YiiParam => Self::YiiParam,
            StringKeyKind::YiiTranslation => Self::YiiTranslation,
            StringKeyKind::DrupalRoute => Self::DrupalRoute,
            StringKeyKind::DrupalRenderElement => Self::DrupalRenderElement,
            StringKeyKind::DrupalLibrary => Self::DrupalLibrary,
            StringKeyKind::DrupalPlugin => Self::DrupalPlugin,
            StringKeyKind::MagentoTemplate => Self::MagentoTemplate,
            StringKeyKind::MagentoModule => Self::MagentoModule,
            StringKeyKind::MagentoAclResource => Self::MagentoAclResource,
            StringKeyKind::MagentoUiComponent => Self::MagentoUiComponent,
            StringKeyKind::MagentoAsset => Self::MagentoAsset,
            StringKeyKind::MagentoEmailTemplate => Self::MagentoEmailTemplate,
            StringKeyKind::MagentoDataFixture => Self::MagentoDataFixture,
            // A section or stack name is judged against the templates that
            // render the one it is written in, which the Blade pass has and
            // this one does not.  And anything at all can be bound at
            // runtime, so an unrecognised container key proves nothing —
            // nor does an environment variable absent from `.env`, since
            // the environment a process runs with is not on disk.  A
            // configuration key is only declared by the
            // project's own schemas so far, which say nothing about what
            // a key under an open node or an installed bundle may be.  An
            // event is declared by the listeners that subscribe to it, and
            // dispatching one nobody listens to is no mistake, in Symfony
            // as in Magento.  Nor is reading a Magento configuration path
            // no admin field or default declares, which a value set
            // another way (`config:set`, a data patch) holds, or a URL path
            // no route reaches an action by, which a CMS page or a URL
            // rewrite may answer, or a layout's block name, alias, or handle
            // no layout declares, which a theme may have removed or PHP add.
            // Nor is
            // listening to a WordPress hook nothing in the project fires,
            // since another plugin or a later core may fire it.  A block
            // name that nothing above defines starts a new block.  A
            // template variable no render was found to pass may be passed
            // by one that builds its context at runtime.  A module can add
            // an entity type in PHP, through `hook_entity_type_build()`,
            // and fields, through `hook_entity_base_field_info()`.  A Magento
            // table may be created by an install script rather than a
            // `db_schema.xml`.
            // Drupal sends a route parameter no path declares as the query
            // string, and so does a Yii URL generator a route argument.  A serializer group nothing puts a member in selects
            // nothing, which is no error either.  A module can declare
            // permissions in PHP, through a permissions file's
            // `permission_callbacks`.  Configuration is created at runtime
            // too, by the configuration a site exports and by code.  Views
            // and other modules declare theme hooks in loops, which are not
            // read, and a render array may pass anything besides a hook's
            // variables.  A Yii alias can be set at runtime with
            // `Aliases::set()`, and an `@` starts plenty of strings that
            // name no path.  A Yii view's parameters are judged with their
            // values, which the view parameter pass reads.  A CSS class may come from a stylesheet the
            // page loads from elsewhere, or only be there for a script.
            // What the object manager builds may be a class Magento
            // generates, which a class-name check has to know about.  An
            // admin menu item no `menu.xml` adds is not judged yet.
            StringKeyKind::YiiAlias
            | StringKeyKind::YiiViewParameter
            | StringKeyKind::CssClass
            | StringKeyKind::WordPressHook
            | StringKeyKind::DrupalEntityType
            | StringKeyKind::DrupalRouteParameter
            | StringKeyKind::YiiUrlArgument
            | StringKeyKind::DrupalHook
            | StringKeyKind::DrupalPermission
            | StringKeyKind::DrupalConfigName
            | StringKeyKind::DrupalConfigKey
            | StringKeyKind::DrupalFieldName
            | StringKeyKind::DrupalThemeHook
            | StringKeyKind::DrupalThemeHookVariable
            | StringKeyKind::TranslationDomain
            | StringKeyKind::Section
            | StringKeyKind::Stack
            | StringKeyKind::TwigBlock
            | StringKeyKind::TwigVariable
            | StringKeyKind::ContainerBinding
            | StringKeyKind::Env
            | StringKeyKind::SymfonyConfigKey
            | StringKeyKind::SymfonyEvent
            | StringKeyKind::MagentoEvent
            | StringKeyKind::MagentoConfigPath
            | StringKeyKind::MagentoUrlPath
            | StringKeyKind::MagentoBlock
            | StringKeyKind::MagentoBlockAlias
            | StringKeyKind::MagentoLayoutHandle
            | StringKeyKind::MagentoTable
            | StringKeyKind::MagentoTableColumn
            | StringKeyKind::MagentoObjectType
            | StringKeyKind::MagentoMenuItem
            | StringKeyKind::MagentoPlugin
            | StringKeyKind::MagentoObserver
            | StringKeyKind::SerializerGroup => return None,
        })
    }
}

/// A key the pass judges: its kind, the key, and its byte range.
type CheckedKeySpan<'a> = (CheckedStringKind, &'a str, u32, u32);

/// What a key check concluded: `None` when the key cannot be judged, else
/// whether the project declares it, with the label and diagnostic code an
/// undeclared one is reported under.
pub(crate) type Verdict = Option<(bool, &'static str, &'static str)>;

/// What the project declares for the kinds of key one file names, read
/// once per pass and only for those kinds.  The enumerations are shared
/// with every other consumer, so they are read in place rather than copied
/// into a set per pass.  A kind that cannot be judged gets an empty (or
/// `None`) answer, which every check below reads as "skip".
struct DeclaredKeys<'a> {
    backend: &'a Backend,
    /// The service IDs the project's configuration declares, sorted.
    services: Vec<String>,
    /// The service IDs a Drupal site's services files declare, and those
    /// its PHP code may define.
    drupal_services: Option<crate::drupal::services::DrupalServiceIds>,
    /// The plugin types and their plugins, and the plugin IDs PHP code may
    /// add definitions for.
    drupal_plugins: Option<(
        Arc<crate::drupal::plugins::PluginIndex>,
        Arc<crate::drupal::services::PhpServiceIds>,
    )>,
    /// The container parameters the project's configuration declares,
    /// sorted.
    parameters: Vec<String>,
    /// The Symfony route names the project declares, sorted.
    symfony_routes: Vec<String>,
    /// What the Symfony routes were read from, which tells which names can
    /// be judged.
    symfony_route_world: Option<crate::symfony::route_world::RouteWorld>,
    /// The Symfony translation keys the project's catalogues declare, each
    /// with its domain, sorted.
    symfony_translations: Vec<String>,
    /// The translation domains a key nothing declares can be judged in,
    /// sorted.
    judged_translation_domains: Arc<[String]>,
    /// The Twig templates the project holds, sorted.
    twig_templates: Vec<String>,
    /// The Twig filters and functions the project and its packages declare.
    twig_callables: Option<Arc<crate::twig::callables::TwigCallables>>,
    /// The Messenger buses the project's configuration declares, sorted.
    messenger_buses: Vec<String>,
    /// The Yii route names the project declares, sorted.
    yii_routes: Vec<String>,
    /// The Drupal route names the project declares, sorted.
    drupal_routes: Vec<String>,
    /// The shapes of the route names Drupal's route builders give the
    /// routes they build from parts (`search.view_*`).
    drupal_route_patterns: Vec<String>,
    /// The `Class::method` and `Class` names Drupal gives attribute routes,
    /// sorted.
    drupal_route_aliases: Vec<String>,
    /// The Drupal render element names the project declares, sorted.
    drupal_render_elements: Vec<String>,
    /// The Drupal library names the project's libraries files declare,
    /// sorted.
    drupal_libraries: Vec<String>,
    /// The extensions that build libraries in code, sorted.
    drupal_library_builders: Vec<String>,
    /// What the project declares for the Laravel kinds the file names.
    laravel: crate::laravel::LaravelDeclaredKeys<'a>,
}

impl<'a> DeclaredKeys<'a> {
    /// Enumerate what the project declares for the kinds in `spans`.
    ///
    /// Must not run under the file-state read lock: the enumerations
    /// call `user_file_symbol_maps()` → `ensure_workspace_indexed()` →
    /// `parse_files_parallel()` → `update_ast()`, which acquires a WRITE
    /// lock on `Backend::files`.
    ///
    /// `in_drupal_site` tells whether the file is a Drupal site's, whose
    /// service IDs are judged as Drupal's.
    fn enumerate(backend: &'a Backend, spans: &[CheckedKeySpan], in_drupal_site: bool) -> Self {
        let names = |wanted: fn(CheckedStringKind) -> bool| spans.iter().any(|span| wanted(span.0));
        let has_service = names(|kind| kind == CheckedStringKind::ServiceId);
        let has_parameter = names(|kind| kind == CheckedStringKind::ContainerParameter);
        let has_symfony_route = names(|kind| kind == CheckedStringKind::SymfonyRoute);
        let has_symfony_translation = names(|kind| kind == CheckedStringKind::SymfonyTranslation);
        let has_twig_template = names(|kind| kind == CheckedStringKind::TwigTemplate);
        let has_twig_callable = names(|kind| {
            matches!(
                kind,
                CheckedStringKind::TwigFilter | CheckedStringKind::TwigFunction
            )
        });
        let has_messenger_bus = names(|kind| kind == CheckedStringKind::MessengerBus);
        let has_yii_route = names(|kind| kind == CheckedStringKind::YiiRoute);
        let has_drupal_route = names(|kind| kind == CheckedStringKind::DrupalRoute);
        let has_drupal_render_element =
            names(|kind| kind == CheckedStringKind::DrupalRenderElement);
        let has_drupal_library = names(|kind| kind == CheckedStringKind::DrupalLibrary);
        let services = if has_service && !in_drupal_site {
            backend.symfony_project_declared_names(crate::symbol_map::StringKeyKind::ServiceId)
        } else {
            Vec::new()
        };
        let drupal_services = (has_service && in_drupal_site).then(|| backend.drupal_service_ids());
        // Core's and contributed modules' plugins are only read once the
        // workspace index has walked them.
        let drupal_plugins = names(|kind| kind == CheckedStringKind::DrupalPlugin).then(|| {
            backend.ensure_workspace_index_ready_for_request();
            (
                backend.drupal_plugin_index(),
                backend.drupal_php_service_ids(),
            )
        });
        let parameters = if has_parameter {
            backend.symfony_project_declared_names(
                crate::symbol_map::StringKeyKind::ContainerParameter,
            )
        } else {
            Vec::new()
        };
        let (symfony_routes, symfony_route_world) = if has_symfony_route {
            let (names, world) = backend.symfony_routes();
            (names, Some(world))
        } else {
            (Vec::new(), None)
        };
        let judged_translation_domains = if has_symfony_translation {
            backend.symfony_judged_translation_domains()
        } else {
            Arc::default()
        };
        let symfony_translations = if judged_translation_domains.is_empty() {
            Vec::new()
        } else {
            backend.symfony_declared_names(crate::symbol_map::StringKeyKind::SymfonyTranslation)
        };
        // A loader of the project's own can serve any name, so none is
        // missing.
        let twig_templates = if has_twig_template && !backend.declares_twig_loader() {
            backend.symfony_declared_names(crate::symbol_map::StringKeyKind::TwigTemplate)
        } else {
            Vec::new()
        };
        let twig_callables = has_twig_callable.then(|| backend.twig_callables());

        let messenger_buses = if has_messenger_bus {
            backend.symfony_declared_names(crate::symbol_map::StringKeyKind::MessengerBus)
        } else {
            Vec::new()
        };

        let yii_routes = if has_yii_route {
            backend.symfony_declared_names(crate::symbol_map::StringKeyKind::YiiRoute)
        } else {
            Vec::new()
        };

        let (drupal_routes, drupal_route_patterns, drupal_route_aliases) = if has_drupal_route {
            (
                backend.symfony_declared_names(crate::symbol_map::StringKeyKind::DrupalRoute),
                backend.drupal_route_patterns(),
                backend.drupal_route_aliases(),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

        // Core's and contributed modules' elements are only known once
        // the workspace index has read the folders `.gitignore` leaves out.
        let drupal_render_elements = if has_drupal_render_element {
            backend.ensure_workspace_index_ready_for_request();
            backend.symfony_declared_names(crate::symbol_map::StringKeyKind::DrupalRenderElement)
        } else {
            Vec::new()
        };

        // Core's and contributed modules' libraries files are only read
        // once the workspace index has walked the folders `.gitignore`
        // leaves out.
        let (drupal_libraries, drupal_library_builders) = if has_drupal_library {
            backend.ensure_workspace_index_ready_for_request();
            (
                backend.symfony_declared_names(crate::symbol_map::StringKeyKind::DrupalLibrary),
                backend.drupal_library_builders(),
            )
        } else {
            (Vec::new(), Vec::new())
        };

        let laravel = crate::laravel::LaravelDeclaredKeys::enumerate(backend, |wanted| {
            spans
                .iter()
                .any(|span| matches!(span.0, CheckedStringKind::Laravel(kind) if wanted(kind)))
        });

        Self {
            backend,
            services,
            drupal_services,
            drupal_plugins,
            parameters,
            symfony_routes,
            symfony_route_world,
            symfony_translations,
            judged_translation_domains,
            twig_templates,
            twig_callables,
            messenger_buses,
            yii_routes,
            drupal_routes,
            drupal_route_patterns,
            drupal_route_aliases,
            drupal_render_elements,
            drupal_libraries,
            drupal_library_builders,
            laravel,
        }
    }

    fn judge(&self, kind: CheckedStringKind, key: &str) -> Verdict {
        match kind {
            CheckedStringKind::Laravel(kind) => self.laravel.judge(kind, key),
            CheckedStringKind::ServiceId if self.drupal_services.is_some() => {
                self.judge_drupal_service(key)
            }
            CheckedStringKind::ServiceId => self.judge_service(key),
            CheckedStringKind::DrupalPlugin => self.judge_drupal_plugin(key),
            CheckedStringKind::ContainerParameter => self.judge_parameter(key),
            CheckedStringKind::SymfonyRoute => self.judge_symfony_route(key),
            CheckedStringKind::SymfonyTranslation => self.judge_symfony_translation(key),
            CheckedStringKind::YiiTranslation => self.judge_yii_translation(key),
            CheckedStringKind::TwigTemplate => self.judge_twig_template(key),
            CheckedStringKind::TwigFilter => self
                .twig_callables
                .as_ref()?
                .declares(crate::symbol_map::StringKeyKind::TwigFilter, key)
                .map(|valid| (valid, "Twig filter", "invalid_twig_filter")),
            CheckedStringKind::TwigFunction => self
                .twig_callables
                .as_ref()?
                .declares(crate::symbol_map::StringKeyKind::TwigFunction, key)
                .map(|valid| (valid, "Twig function", "invalid_twig_function")),
            CheckedStringKind::MessengerBus => self.judge_messenger_bus(key),
            // A view whose alias the project does not declare cannot be
            // told missing.
            CheckedStringKind::YiiView => self
                .backend
                .yii_view_exists(key)
                .map(|exists| (exists, "view", "invalid_yii_view")),
            CheckedStringKind::YiiViewPath => self
                .backend
                .yii_view_dir_exists(key)
                .map(|exists| (exists, "view directory", "invalid_yii_view_path")),
            CheckedStringKind::YiiAssetFile => self
                .backend
                .yii_asset_file_exists(key)
                .map(|exists| (exists, "asset file", "invalid_yii_asset")),
            CheckedStringKind::YiiRoute => self.judge_yii_route(key),
            CheckedStringKind::YiiRouteArgument => self.judge_yii_route_argument(key),
            CheckedStringKind::YiiDefinitionArgument => self.judge_yii_definition_argument(key),
            CheckedStringKind::YiiParam => self
                .backend
                .yii_params()
                .declares(key)
                .map(|declared| (declared, "params key", "invalid_yii_param")),
            CheckedStringKind::DrupalRoute => self.judge_drupal_route(key),
            CheckedStringKind::DrupalRenderElement => self.judge_drupal_render_element(key),
            CheckedStringKind::DrupalLibrary => crate::drupal::libraries::judge_library(
                &self.drupal_libraries,
                &self.drupal_library_builders,
                key,
            )
            .map(|valid| (valid, "library", "invalid_drupal_library")),
            // A template of a module the project lacks is not known to be
            // missing.
            CheckedStringKind::MagentoTemplate => self
                .backend
                .magento_template_exists(key)
                .map(|exists| (exists, "template", "invalid_magento_template")),
            // A module of a vendor the project has no module of is not
            // known to be missing.
            CheckedStringKind::MagentoModule => self
                .backend
                .magento_module_exists(key)
                .map(|exists| (exists, "module", "invalid_magento_module")),
            // A resource of a module no `acl.xml` declares one of is not
            // known to be missing.
            CheckedStringKind::MagentoAclResource => self
                .backend
                .magento_acl_resource_exists(key)
                .map(|exists| (exists, "ACL resource", "invalid_magento_acl_resource")),
            // Magento fails to render a page that places a component no
            // module or theme has a file for.
            CheckedStringKind::MagentoUiComponent => self
                .backend
                .magento_ui_component_exists(key)
                .map(|exists| (exists, "UI component", "invalid_magento_ui_component")),
            // Magento cannot deploy or serve a module's static file that is
            // nowhere; one without a module may be a theme's the project
            // does not have.
            CheckedStringKind::MagentoAsset => self
                .backend
                .magento_asset_exists(key)
                .map(|exists| (exists, "static file", "invalid_magento_asset")),
            // Magento throws when it sends an email whose template file is
            // nowhere.
            CheckedStringKind::MagentoEmailTemplate => self
                .backend
                .magento_email_template_exists(key)
                .map(|exists| (exists, "email template", "invalid_magento_email_template")),
            // Magento fails the test when it cannot `require` the fixture.
            CheckedStringKind::MagentoDataFixture => self
                .backend
                .magento_data_fixture_exists(key)
                .map(|exists| (exists, "data fixture", "invalid_magento_data_fixture")),
        }
    }

    /// Routes are a closed world the project's routing configuration spells
    /// out, bundles' included, apart from the names under a loader whose
    /// routes cannot be read.
    fn judge_symfony_route(&self, key: &str) -> Verdict {
        let world = self.symfony_route_world.as_ref()?;
        if !world.can_judge(key) {
            return None;
        }
        let valid = self
            .symfony_routes
            .binary_search_by(|name| name.as_str().cmp(key))
            .is_ok();
        Some((valid, "route", "invalid_symfony_route"))
    }

    /// A key no catalogue declares is still translated when an installed
    /// package's catalogue declares it, and a message that is its own
    /// translation (`trans('Save')`) needs no catalogue at all.  So a key is
    /// only judged in a domain whose every catalogue is read (see
    /// [`Backend::symfony_judged_translation_domains`]), and only when it is
    /// spelled like a key.
    fn judge_symfony_translation(&self, key: &str) -> Verdict {
        let (domain, message) = crate::symfony::translations::split_translation_key(key);
        if !crate::symfony::translations::is_dotted_key(message)
            || self
                .judged_translation_domains
                .binary_search_by(|judged| judged.as_str().cmp(domain))
                .is_err()
        {
            return None;
        }
        let valid = self
            .symfony_translations
            .binary_search_by(|declared| declared.as_str().cmp(key))
            .is_ok();
        Some((valid, "translation key", "invalid_symfony_translation"))
    }

    /// A message ID that is its own message (`translate('Save')`) needs no
    /// message file, so, as a Symfony key is, an ID is only judged when it
    /// is spelled like a key, and only in a category whose every message
    /// file is read (see [`crate::yii::translations::Messages::declares`]).
    fn judge_yii_translation(&self, key: &str) -> Verdict {
        let (category, id) = crate::yii::translations::split_message_key(key);
        if !crate::symfony::translations::is_dotted_key(id) {
            return None;
        }
        let declared = self.backend.yii_messages().declares(category, id)?;
        Some((declared, "message ID", "invalid_yii_translation"))
    }

    /// A Drupal route is declared by a routing file, a route attribute, or
    /// a route builder that writes its name out.  Those a route builder
    /// builds from parts, as core's entity route providers build
    /// `entity.<type>.canonical`, and those Views builds for a display
    /// (`view.<view_id>.<display_id>`) cannot be told missing, and a project
    /// whose routing files were not read declares none at all.
    /// A `Class::method` or `Class` name is one of the aliases attribute
    /// route discovery gives a controller's routes.
    fn judge_drupal_route(&self, key: &str) -> Verdict {
        const VERDICT: (&str, &str) = ("route", "invalid_drupal_route");
        if self.drupal_routes.is_empty() || crate::drupal::is_views_route_name(key) {
            return None;
        }
        let declares = |names: &[String]| {
            names
                .binary_search_by(|name| name.as_str().cmp(key))
                .is_ok()
        };
        if declares(&self.drupal_routes) || declares(&self.drupal_route_aliases) {
            return Some((true, VERDICT.0, VERDICT.1));
        }
        if self
            .drupal_route_patterns
            .iter()
            .any(|pattern| crate::drupal::matches_route_pattern(pattern, key))
        {
            return None;
        }
        Some((false, VERDICT.0, VERDICT.1))
    }

    /// A Drupal service is declared by a services file, or may be defined
    /// by PHP code (see [`crate::drupal::services`]).  A service named after
    /// its class, as an autowired one or a hook class is, is declared by a
    /// key the services files' class reference stands for rather than by a
    /// service ID, so only a class that does not exist is told missing.  A
    /// site whose services files were not read declares none at all.
    fn judge_drupal_service(&self, key: &str) -> Verdict {
        let valid = self.drupal_services.as_ref()?.may_declare(key)?
            || (key.contains('\\')
                && self
                    .backend
                    .find_or_load_class(key.trim_start_matches('\\'))
                    .is_some());
        Some((valid, "service", "invalid_drupal_service"))
    }

    /// A Drupal plugin is declared by a plugin class of its manager's type,
    /// a test module's included, or may be added by PHP code; see
    /// [`crate::drupal::plugins::PluginIndex::declares`].  A manager the
    /// project declares no plugin type for cannot be judged.
    fn judge_drupal_plugin(&self, key: &str) -> Verdict {
        let (index, php) = self.drupal_plugins.as_ref()?;
        let (manager, id) = crate::drupal::plugins::split_plugin_key(key);
        let valid = index.declares(manager, id)? || php.declares_plugin(id);
        Some((valid, "plugin", "invalid_drupal_plugin"))
    }

    /// Every render element is a class with an element attribute or
    /// annotation, so the names they declare are all of them.  A project
    /// that declares none was not read at all.
    fn judge_drupal_render_element(&self, key: &str) -> Verdict {
        if self.drupal_render_elements.is_empty() {
            return None;
        }
        let valid = self
            .drupal_render_elements
            .binary_search_by(|name| name.as_str().cmp(key))
            .is_ok();
        Some((valid, "render element", "invalid_drupal_render_element"))
    }

    /// No package Yii installs declares routes of its own, so the
    /// project's routes are all of them.  A project that declares none was
    /// not read at all.
    fn judge_yii_route(&self, key: &str) -> Verdict {
        if self.yii_routes.is_empty() {
            return None;
        }
        let valid = self
            .yii_routes
            .binary_search_by(|name| name.as_str().cmp(key))
            .is_ok();
        Some((valid, "route", "invalid_yii_route"))
    }

    /// A route argument is judged against the paths of the routes that
    /// dispatch to its handler, when the project declares one that does and
    /// its path is written out.
    fn judge_yii_route_argument(&self, key: &str) -> Verdict {
        let (handler, name) = crate::yii::routes::split_route_argument_key(key);
        let declared = self.backend.yii_handler_arguments(handler)?;
        Some((
            declared.iter().any(|declared| declared == name),
            "route argument",
            "invalid_yii_route_argument",
        ))
    }

    /// A DI definition passes an argument by name to the parameter of that
    /// name, and the container throws for a name the method does not
    /// take.  Nothing can be said of a method whose parameters are not all
    /// known, or that collects any name.
    fn judge_yii_definition_argument(&self, key: &str) -> Verdict {
        let (class, method, name) = crate::yii::definitions::split_definition_argument_key(key);
        let declared = self.backend.yii_definition_parameters(class, method)?;
        Some((
            declared.iter().any(|declared| declared == name),
            "argument",
            "invalid_yii_definition_argument",
        ))
    }

    /// A bus is only ever declared by the application's own Messenger
    /// configuration, so a name it does not declare is wrong.  A project
    /// that declares none was not read at all (its configuration may be
    /// PHP), and its one bus is the default one besides.
    fn judge_messenger_bus(&self, key: &str) -> Verdict {
        if self.messenger_buses.is_empty() {
            return None;
        }
        let valid = self
            .messenger_buses
            .binary_search_by(|name| name.as_str().cmp(key))
            .is_ok();
        Some((valid, "Messenger bus", "invalid_symfony_messenger_bus"))
    }

    /// A template under a Twig namespace (`@Acme/…`) is a bundle's, whose
    /// own templates are not read, so only the project's own templates are
    /// judged.  A project with none was not read at all.
    /// A name under a Twig namespace is registered at runtime, and a name
    /// can only be told unknown once some root is known, and when it ends
    /// in an extension the project's templates use.
    /// A kernel that keeps its configuration where it cannot be read can
    /// configure Twig to load templates from anywhere.
    fn judge_twig_template(&self, key: &str) -> Verdict {
        if key.starts_with('@')
            || self.twig_templates.is_empty()
            || self.backend.symfony_config_unread()
        {
            return None;
        }
        let roots = self.backend.twig_roots();
        if roots.is_empty() || !roots.is_template_name(key) {
            return None;
        }
        let valid = self
            .twig_templates
            .binary_search_by(|name| name.as_str().cmp(key))
            .is_ok();
        Some((valid, "template", "invalid_twig_template"))
    }

    /// A service ID spelled as a class name is that class, which an
    /// autowired service needs no declaration to be: it is wrong only when
    /// no such class exists.  Any other is declared by the configuration,
    /// which a kernel can keep where it cannot be read.
    fn judge_service(&self, key: &str) -> Verdict {
        let valid = if key.contains('\\') {
            self.services
                .binary_search_by(|name| name.as_str().cmp(key))
                .is_ok()
                || self.backend.find_or_load_class(key).is_some()
        } else if self.backend.symfony_config_unread() {
            return None;
        } else {
            Self::judge_application_key(&self.services, "app.", key)?
        };
        Some((valid, "service", "invalid_symfony_service"))
    }

    /// A parameter set under a name built at runtime is declared as the
    /// pattern its literal start makes (`app.*`), under which no name can be
    /// told missing, and none can in configuration a kernel keeps where it
    /// cannot be read.
    fn judge_parameter(&self, key: &str) -> Verdict {
        if self.backend.symfony_config_unread()
            || self.parameters.iter().any(|declared| {
                declared
                    .strip_suffix('*')
                    .is_some_and(|prefix| key.starts_with(prefix))
            })
        {
            return None;
        }
        Self::judge_application_key(&self.parameters, "app.", key)
            .map(|valid| (valid, "container parameter", "invalid_symfony_parameter"))
    }

    /// Whether `key`, a service ID or parameter, is among the `declared`
    /// ones, when that can be told at all.
    ///
    /// The installed bundles' declarations are read too, but a bundle names
    /// many of its services from the configuration it is given (a cache
    /// pool, a Messenger bus), and a compiler pass adds more, so what they
    /// declare is never the whole of it.  Symfony names an application's
    /// own under the `app.` prefix, which no bundle uses, so only those can
    /// be judged, against the project's own declarations.  A project that
    /// declares none was not read at all.
    fn judge_application_key(declared: &[String], prefix: &str, key: &str) -> Option<bool> {
        if !key.starts_with(prefix) || declared.is_empty() {
            return None;
        }
        Some(
            declared
                .binary_search_by(|name| name.as_str().cmp(key))
                .is_ok(),
        )
    }
}

impl Backend {
    /// Emit a warning for each `StringKey` span whose key does
    /// not resolve to any declaration (typo in route name, config key,
    /// view name, or translation key).
    ///
    /// Only the kinds this pass can judge reach the check itself; see
    /// [`CheckedStringKind`].
    pub(crate) fn collect_invalid_string_key_diagnostics(
        &self,
        ctx: &helpers::FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        use crate::symbol_map::SymbolKind;

        // The pass holds the map by `Arc`, not under the file-state read
        // lock, so enumerating declarations below can take the write lock
        // (see `DeclaredKeys::enumerate`) without deadlocking.
        let symbol_map = &ctx.symbol_map;
        let extra = self.typed_receiver_spans_for(uri, symbol_map);
        let morph_columns = self.morph_column_spans_for(uri, symbol_map);
        let is_drupal_test_code = self.is_drupal_example_or_test_code(uri);
        let drupal = self.is_in_drupal_web_root(uri);
        // A Drupal file that names the exception a missing service throws
        // may catch it, and an ID it checks with `has()` may be missing.
        let catches_missing_service = drupal
            && (content.contains("ServiceNotFoundException")
                || content.contains("NotFoundExceptionInterface"));
        // So may a plugin ID it checks with `hasDefinition()`.
        let checked_ids: Vec<&str> = if drupal {
            symbol_map
                .spans
                .iter()
                .chain(extra.iter())
                .filter_map(|span| match &span.kind {
                    SymbolKind::StringKey {
                        kind:
                            crate::symbol_map::StringKeyKind::ServiceId
                            | crate::symbol_map::StringKeyKind::DrupalPlugin,
                        key,
                        is_optional: true,
                        ..
                    } => Some(key.as_str()),
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        };
        // Code that runs only when a module the site lacks is installed
        // may look up the services that module declares.
        let absent_module_code: Vec<(u32, u32)> = if drupal {
            symbol_map
                .drupal_module_guards
                .iter()
                .filter(|guard| !self.has_drupal_module(&guard.module))
                .map(|guard| (guard.start, guard.end))
                .collect()
        } else {
            Vec::new()
        };
        let key_spans: Vec<CheckedKeySpan> = symbol_map
            .spans
            .iter()
            .chain(extra.iter())
            .chain(morph_columns.iter())
            .filter(|span| crate::diagnostics::incremental::reports_site(span.start))
            .filter_map(|span| {
                let SymbolKind::StringKey {
                    kind,
                    key,
                    is_write,
                    is_optional,
                } = &span.kind
                else {
                    return None;
                };
                // A write declares the key it names, so there is nothing
                // to check it against, and an optional key is one the call
                // is written to do without: an `@includeFirst` candidate
                // that names nothing is why the directive takes a list at
                // all.
                if *is_write || *is_optional || !self.string_key_kind_enabled(*kind) {
                    return None;
                }
                // Only Symfony's naming tells an application's own
                // parameters from the ones its bundles register; Drupal
                // reads the same names with no such rule to judge them by.
                // Its services are a closed world, but for what PHP code
                // may add (see `crate::drupal::services`).
                if kind.framework() == crate::symbol_map::KeyFramework::ServiceContainer
                    && !self.is_symfony_project()
                    && !(drupal && *kind == crate::symbol_map::StringKeyKind::ServiceId)
                {
                    return None;
                }
                if *kind == crate::symbol_map::StringKeyKind::ServiceId
                    && (catches_missing_service
                        || checked_ids.contains(&key.as_str())
                        || absent_module_code
                            .iter()
                            .any(|(start, end)| (*start..*end).contains(&span.start)))
                {
                    return None;
                }
                if *kind == crate::symbol_map::StringKeyKind::DrupalPlugin
                    && checked_ids.contains(&key.as_str())
                {
                    return None;
                }
                // Test code passes invented route names and services to
                // mocks and uses its test modules' elements and libraries,
                // and an `*.api.php` file's examples name invented ones too.
                if matches!(
                    kind,
                    crate::symbol_map::StringKeyKind::ServiceId
                        | crate::symbol_map::StringKeyKind::DrupalPlugin
                        | crate::symbol_map::StringKeyKind::DrupalRoute
                        | crate::symbol_map::StringKeyKind::DrupalRenderElement
                        | crate::symbol_map::StringKeyKind::DrupalLibrary
                ) && is_drupal_test_code
                {
                    return None;
                }
                Some((
                    CheckedStringKind::of(kind)?,
                    key.as_str(),
                    span.start,
                    span.end,
                ))
            })
            .collect();
        if key_spans.is_empty() {
            return;
        }

        let declared = DeclaredKeys::enumerate(self, &key_spans, drupal);
        let range = |start: u32, end: u32| {
            self.offset_range_to_lsp_range(uri, content, start as usize, end as usize)
        };
        for &(kind, key, start, end) in &key_spans {
            // An ability is judged against the model the check names, so
            // it reports which model rather than the shared
            // "Unknown <kind> '<key>'" message the others share.
            if kind == CheckedStringKind::Laravel(crate::symbol_map::StringKeyKind::GateAbility) {
                if let Some(message) = declared
                    .laravel
                    .gate_ability_problem(ctx, uri, content, key, start)
                    && let Some(range) = range(start, end)
                {
                    out.push(helpers::make_diagnostic(
                        range,
                        DiagnosticSeverity::Warning,
                        "invalid_laravel_ability",
                        message,
                    ));
                }
                continue;
            }
            if let Some((false, label, code)) = declared.judge(kind, key)
                && let Some(range) = range(start, end)
            {
                // A Yii view is keyed by the whole path it names, which
                // reads best from the workspace root, a route argument's
                // key names its handler too, and a translation key its
                // domain.
                let message = match kind {
                    CheckedStringKind::YiiView | CheckedStringKind::YiiViewPath => {
                        format!("Unknown {} '{}'", label, self.yii_view_display(key))
                    }
                    CheckedStringKind::YiiAssetFile => {
                        format!("Unknown {} '{}'", label, self.yii_asset_display(key))
                    }
                    CheckedStringKind::YiiRouteArgument => format!(
                        "Unknown {} '{}'",
                        label,
                        crate::yii::routes::split_route_argument_key(key).1
                    ),
                    CheckedStringKind::YiiDefinitionArgument => {
                        let (class, method, name) =
                            crate::yii::definitions::split_definition_argument_key(key);
                        let method = self
                            .yii_defined_class(class)
                            .and_then(|class| {
                                class.get_method_ci(method).map(|m| m.name.to_string())
                            })
                            .unwrap_or_else(|| method.to_string());
                        format!(
                            "Method {}::{method}() has no parameter ${name}",
                            class.trim_start_matches('\\')
                        )
                    }
                    CheckedStringKind::YiiParam => format!(
                        "Unknown {} {}",
                        label,
                        crate::yii::params::param_key_display(key)
                    ),
                    CheckedStringKind::DrupalPlugin => {
                        let (manager, id) = crate::drupal::plugins::split_plugin_key(key);
                        let manager = manager.rsplit('\\').next().unwrap_or(manager);
                        format!("Unknown {label} '{id}' of {manager}")
                    }
                    CheckedStringKind::SymfonyTranslation => {
                        let (domain, message) =
                            crate::symfony::translations::split_translation_key(key);
                        format!("Unknown {label} '{message}' in domain '{domain}'")
                    }
                    CheckedStringKind::YiiTranslation => {
                        let (category, id) = crate::yii::translations::split_message_key(key);
                        let messages = self.yii_messages();
                        let category = category.unwrap_or_else(|| messages.default_category());
                        format!("Unknown {label} '{id}' in category '{category}'")
                    }
                    CheckedStringKind::MagentoEmailTemplate => {
                        match crate::magento::view_files::split_email_template_key(key) {
                            Some((area, module, file)) => format!(
                                "Unknown {label} '{file}' of {module} in the {} area",
                                area.folder()
                            ),
                            None => format!("Unknown {label} '{key}'"),
                        }
                    }
                    _ => format!("Unknown {label} '{key}'"),
                };
                out.push(helpers::make_diagnostic(
                    range,
                    DiagnosticSeverity::Warning,
                    code,
                    message,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn string_key_diagnostics_ignore_an_unindexed_uri() {
        let backend = crate::Backend::new_test();
        let mut out = Vec::new();

        let uri = "file:///closed.php";
        backend.collect_invalid_string_key_diagnostics(
            &crate::diagnostics::helpers::FileDiagnosticContext::gather(&backend, uri),
            uri,
            "<?php config('app.name');",
            &mut out,
        );

        assert!(out.is_empty());
    }

    /// Regression test: `collect_invalid_string_key_diagnostics`
    /// must not hold the file-state read lock while calling enumeration
    /// functions that reach `ensure_workspace_indexed()` →
    /// `parse_files_parallel()` → `update_ast()` → `files.write()`.
    ///
    /// Before the fix, this deadlocked because the read lock was held
    /// for the entire function body.  The fix extracts the needed spans
    /// into an owned `Vec` and drops the lock before enumerating keys.
    ///
    /// To trigger the deadlock path, we create a workspace with an
    /// unindexed PHP file so `ensure_workspace_indexed` must parse it
    /// (acquiring a write lock).  A 5-second timeout catches the
    /// deadlock as a test failure instead of an infinite hang.
    #[test]
    fn string_key_diagnostics_no_deadlock() {
        // Set up a temp workspace with an unindexed PHP file so that
        // ensure_workspace_indexed() will call parse_files_parallel()
        // which needs a write lock on symbol_maps.
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let tmp = dir.path().to_path_buf();
        let unindexed_file = tmp.join("Unindexed.php");
        std::fs::write(&unindexed_file, "<?php\nclass Unindexed {}\n").unwrap();

        let backend = crate::Backend::new_test_with_workspace(tmp.clone(), vec![]);

        // Register the unindexed file in fqn_uri_index so
        // ensure_workspace_indexed Phase 1 will try to parse it.
        let unindexed_uri = crate::util::path_to_uri(&unindexed_file);
        backend
            .symbols
            .fqn_uri_index
            .write()
            .insert("Unindexed".to_string(), unindexed_uri);

        // Parse a file with Laravel string key spans.
        let uri = "file:///app/Http/test.php";
        let php = "<?php\nconfig('app.name');\nroute('home');\n";
        backend.update_ast(uri, php);

        // Run the diagnostics in a thread with a timeout so a deadlock
        // is caught as a failure rather than an infinite hang.
        let (tx, rx) = std::sync::mpsc::channel();
        let backend = std::sync::Arc::new(backend);
        let bc = std::sync::Arc::clone(&backend);
        std::thread::spawn(move || {
            let mut out = Vec::new();
            bc.collect_slow_diagnostics(uri, php, &mut out);
            let _ = tx.send(out);
        });

        match rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(_diags) => { /* success — no deadlock */ }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!(
                    "collect_slow_diagnostics deadlocked: the file-state read lock \
                     was likely held while enumeration functions tried to write"
                );
            }
            Err(e) => panic!("collect_slow_diagnostics failed: {:?}", e),
        }
    }
}

//! The Laravel half of the string-key check, and the command-signature
//! check that shares its shape.
//!
//! The core check (see [`crate::diagnostics::string_keys`]) hands the keys of
//! Laravel's kinds here: routes, config keys, views, translation keys,
//! console commands, morph aliases, middleware, gate abilities, rate
//! limiters, asset paths, Inertia pages, and Livewire components.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::diagnostics::helpers;
use crate::diagnostics::string_keys::Verdict;
use crate::symbol_map::StringKeyKind;

/// What the project declares for the Laravel kinds of key one file names,
/// read once per pass and only for those kinds.  A kind that cannot be
/// judged gets an empty (or `None`) answer, which every check below reads
/// as "skip".
pub(crate) struct LaravelDeclaredKeys<'a> {
    backend: &'a Backend,

    /// `None` unless the project registers routes of its own.
    routes: Option<Arc<crate::laravel::virtual_members::RouteDiscovery>>,
    config_keys: Arc<[String]>,
    /// Config namespaces a provider registers but whose file we could not
    /// read: their keys are real, and none of them can be judged.
    unread_config_namespaces: Vec<String>,
    /// A provider registered config under a namespace we could not name.
    open_config_namespace: bool,
    /// The config resources (guards, disks, …) whose subtree the declared
    /// config keys cover.
    config_resource_mask: u8,
    view_names: Arc<[String]>,
    /// Livewire 4's config names a view directory this cannot read, so any
    /// view name may be one.
    views_open: bool,
    trans_keys: Arc<[String]>,
    commands_indexed: bool,
    morph_map_enforced: bool,
    gate_abilities: Arc<[String]>,
    /// Whether the middleware aliases and groups the project registers
    /// are all known.
    middleware_known: bool,
    /// Provider-defined rate limiters, only read when the file names one.
    rate_limiters: Option<Arc<crate::laravel::virtual_members::rate_limiters::RateLimiterCatalog>>,
    /// What the filesystem holds for the asset paths and Inertia pages the
    /// file names.
    assets: crate::laravel::virtual_members::AssetWorld,
    /// The components the project ships, only read when the file names a
    /// Livewire component.
    livewire: Option<crate::blade::unknown_components::ComponentIndex>,
}

impl<'a> LaravelDeclaredKeys<'a> {
    /// Enumerate what the project declares for the kinds the file names,
    /// which `names` answers for any test of a kind.
    ///
    /// Must not run under the file-state read lock, for the reason the core
    /// check gives.
    pub(crate) fn enumerate(
        backend: &'a Backend,
        names: impl Fn(&dyn Fn(StringKeyKind) -> bool) -> bool,
    ) -> Self {
        let has = |wanted: StringKeyKind| names(&|kind| kind == wanted);
        let has_route = has(StringKeyKind::Route);
        let has_config_resource = names(&|kind| matches!(kind, StringKeyKind::ConfigResource(_)));
        let has_config = has_config_resource || has(StringKeyKind::Config);
        let has_view = has(StringKeyKind::View);
        let has_trans = has(StringKeyKind::Trans);
        let has_command = has(StringKeyKind::Command);
        let has_morph_alias = has(StringKeyKind::MorphAlias);
        let has_gate_ability = has(StringKeyKind::GateAbility);
        let has_middleware = has(StringKeyKind::Middleware);
        let rate_limiters = has(StringKeyKind::RateLimiter).then(|| backend.cached_rate_limiters());
        let livewire = has(StringKeyKind::LivewireComponent).then(|| backend.component_index(true));
        let assets = backend.asset_world(has);

        // A package with no routes of its own, whose names are registered
        // by the host application, cannot be judged: the valid set is
        // unknown, not empty.  Installed packages register routes of their
        // own, so the question is whether *this project* contributed any,
        // not whether the set is empty.
        let routes = has_route
            .then(|| backend.cached_routes())
            .filter(|discovery| discovery.routes.iter().any(|route| !route.from_vendor));

        // A library is installed into an application that declares the
        // configuration it reads, and that application is a file we never
        // see, so none of its keys can be judged.  Only an application owns
        // the whole of its configuration.
        let has_config = has_config && backend.is_application_project();
        if has_config {
            // Runtime writes can live in unopened files. Index them before
            // judging reads, outside the config-enumeration build locks. A
            // completed index is reused as is: watched-file notifications
            // keep it current, and a refresh walk per diagnostic pass would
            // put a workspace scan on every keystroke.
            backend.ensure_workspace_index_ready_for_request();
        }
        let config_keys: Arc<[String]> = if has_config {
            backend.cached_config_keys()
        } else {
            Arc::default()
        };
        let (unread_config_namespaces, open_config_namespace) = if has_config {
            let resources = backend.laravel.provider_resources.read();
            let unread = resources
                .config_files
                .iter()
                .filter(|file| !file.path.is_file())
                .map(|file| file.namespace.clone())
                .chain(resources.unread_config_namespaces.iter().cloned())
                .collect();
            (unread, resources.open_config_namespace)
        } else {
            (Vec::new(), false)
        };
        let config_resource_mask = if has_config_resource {
            config_keys.iter().fold(0, |mask, key| {
                crate::laravel::symbol_map::resources::resource_from_config_key(key)
                    .map_or(mask, |(resource, _)| mask | resource.bit())
            })
        } else {
            0
        };

        let view_names: Arc<[String]> = if has_view {
            backend.cached_view_names()
        } else {
            Arc::default()
        };
        let views_open = has_view && backend.livewire_views().open;

        // An application whose strings live in a database still has `vendor/`'s
        // own `lang/` files on disk, so the enumerated set is non-empty while
        // covering none of the application's own keys.  Once a provider has
        // rebound the translator away from Laravel's file loader, what is valid
        // is unknowable.
        let trans_keys: Arc<[String]> = if has_trans
            && !backend
                .laravel
                .provider_resources
                .read()
                .custom_translation_loader
        {
            backend.cached_trans_keys()
        } else {
            Arc::default()
        };

        // When no commands were indexed at all, skip command diagnostics
        // entirely.  The scan is heuristic (it relies on the `*Command`
        // naming convention), so an empty index likely means discovery
        // failed rather than that every referenced command is invalid.
        let commands_indexed = has_command && !backend.laravel.commands.read().is_empty();

        // A morph alias is only checkable when the project calls
        // `Relation::enforceMorphMap()` / `requireMorphMap()`.  Without that,
        // an unmapped model still morphs under its class name, so the set of
        // valid `*_type` values is open and an unknown alias proves nothing.
        let morph_map_enforced = has_morph_alias && backend.laravel.morph_map.read().is_enforced();

        // Abilities are only checkable when the project defines some: an
        // empty set means gate discovery found nothing (a project that
        // authorizes entirely through runtime-registered callbacks, or one
        // that is not really using Laravel's gate), not that every ability
        // referenced is wrong.
        //
        // A `Gate::before()` callback, or a package that answers checks from a
        // permission table, grants abilities that appear nowhere in source.  A
        // single unrelated `Gate::define()` call is enough to make the
        // enumerated set non-empty, so emptiness alone does not catch this: the
        // ability space is open and the whole check has to stand down —
        // including the walk of every policy class that would enumerate it.
        let gate_abilities: Arc<[String]> =
            if has_gate_ability && !backend.laravel.gates.read().ability_space_is_open() {
                backend.cached_gate_abilities()
            } else {
                Arc::default()
            };

        // An empty table means not even the framework's defaults were
        // found (no `vendor/`), and an incomplete one that something
        // registers a name the scan could not read.  Either way an unknown
        // name proves nothing.
        let middleware_known = has_middleware && {
            let index = backend.laravel.middleware.read();
            !index.is_empty() && !index.is_incomplete()
        };

        Self {
            backend,
            routes,
            config_keys,
            unread_config_namespaces,
            open_config_namespace,
            config_resource_mask,
            view_names,
            views_open,
            trans_keys,
            commands_indexed,
            morph_map_enforced,
            gate_abilities,
            middleware_known,
            rate_limiters,
            assets,
            livewire,
        }
    }

    /// Judge `key`, a key of the Laravel `kind`.
    pub(crate) fn judge(&self, kind: StringKeyKind, key: &str) -> Verdict {
        match kind {
            StringKeyKind::Route => self.judge_route(key),
            StringKeyKind::Config => self.judge_config_key(key),
            StringKeyKind::ConfigResource(resource) => self.judge_config_resource(resource, key),
            StringKeyKind::View if self.views_open => None,
            StringKeyKind::View => Some((
                self.view_names
                    .binary_search_by(|name| name.as_str().cmp(key))
                    .is_ok(),
                "view",
                "invalid_laravel_view",
            )),
            StringKeyKind::Trans => {
                // When no translation files are found at all, skip trans
                // diagnostics entirely.  This avoids false positives in
                // non-Laravel projects (WordPress, GetText) that also use
                // `__()` or `trans()` as function names.
                if self.trans_keys.is_empty() {
                    return None;
                }
                Some((
                    names_key_or_group(&self.trans_keys, key),
                    "translation key",
                    "invalid_laravel_translation",
                ))
            }
            StringKeyKind::Command => self.commands_indexed.then(|| {
                (
                    self.backend.laravel.commands.read().contains_name(key),
                    "command",
                    "invalid_laravel_command",
                )
            }),
            StringKeyKind::MorphAlias => self.morph_map_enforced.then(|| {
                (
                    self.backend.laravel.morph_map.read().has_alias(key),
                    "morph type",
                    "invalid_laravel_morph_alias",
                )
            }),
            // An ability is reported with its own message, see
            // `Backend::gate_ability_problem`.
            StringKeyKind::GateAbility => None,
            // A name the router knows neither as an alias nor as a group
            // is instantiated as a class, so a class name is valid too.
            StringKeyKind::Middleware => self.middleware_known.then(|| {
                (
                    self.backend.laravel.middleware.read().contains(key)
                        || self.backend.find_or_load_class(key).is_some(),
                    "middleware",
                    "invalid_laravel_middleware",
                )
            }),
            StringKeyKind::RateLimiter => {
                let catalog = self.rate_limiters.as_ref()?;
                catalog.complete.then(|| {
                    (
                        catalog.location(key).is_some(),
                        "rate limiter",
                        "invalid_laravel_rate_limiter",
                    )
                })
            }
            StringKeyKind::Asset => self
                .assets
                .judge(StringKeyKind::Asset, key)
                .map(|valid| (valid, "asset", "invalid_laravel_asset")),
            StringKeyKind::MixAsset => self
                .assets
                .judge(StringKeyKind::MixAsset, key)
                .map(|valid| (valid, "Mix asset", "invalid_laravel_mix_asset")),
            StringKeyKind::ViteAsset => self
                .assets
                .judge(StringKeyKind::ViteAsset, key)
                .map(|valid| (valid, "Vite asset", "invalid_laravel_vite_asset")),
            StringKeyKind::InertiaPage => self
                .assets
                .judge(StringKeyKind::InertiaPage, key)
                .map(|valid| (valid, "Inertia page", "invalid_inertia_page")),
            // The same judgement a `<livewire:…>` tag gets, which stands
            // down wherever the set of components cannot be enumerated.
            StringKeyKind::LivewireComponent => self.livewire.as_ref().map(|index| {
                (
                    !index.is_unknown(
                        self.backend,
                        crate::blade::component_tags::TagKind::Livewire,
                        key,
                    ),
                    "Livewire component",
                    crate::blade::diagnostics::component_tags::UNKNOWN_LIVEWIRE_CODE,
                )
            }),
            _ => None,
        }
    }

    fn judge_route(&self, key: &str) -> Verdict {
        let discovery = self.routes.as_ref()?;
        // A group whose `->name()` argument was not a string literal
        // (e.g. Filament's `Route::name($panelId . '.')` has children we
        // cannot enumerate statically.  Any route that falls under such a
        // prefix is unjudgeable, and so is any route ending in one of the
        // names such a group registers, even when it recorded no known
        // prefix at all (e.g. a group with no enclosing literal group whose
        // own name is entirely a variable).
        if discovery
            .open_prefixes
            .iter()
            .any(|prefix| key.starts_with(prefix))
            || discovery
                .open_suffixes
                .iter()
                .any(|suffix| key.ends_with(suffix))
        {
            return None;
        }
        // A `Route::is('admin.*')` check names a pattern rather than one
        // route, and matches whatever the project has under it.
        let valid = if key.contains('*') {
            discovery
                .names
                .iter()
                .any(|name| crate::laravel::virtual_members::route_name_matches(key, name))
        } else {
            discovery
                .names
                .binary_search_by(|name| name.as_str().cmp(key))
                .is_ok()
        };
        Some((valid, "route", "invalid_laravel_route"))
    }

    fn judge_config_key(&self, key: &str) -> Verdict {
        // An application owns its whole configuration: its own `config/`
        // files, the framework's defaults, and the files its providers
        // merge.  A key under a root none of them declares is as wrong as a
        // typo inside one of them, unless a provider registers config the
        // enumeration could not read.  A root that only runtime writes
        // establish is not judged either: the keys one file writes say
        // nothing about what the rest of that namespace holds, least of all
        // when the writes that established it were spelled dynamically.
        if self.config_keys.is_empty()
            || self
                .unread_config_namespaces
                .iter()
                .any(|namespace| is_key_or_under(key, namespace))
        {
            return None;
        }
        let root = key.split('.').next().unwrap_or(key);
        if !names_key_or_group(&self.config_keys, root)
            && (self.open_config_namespace || self.backend.runtime_config_key_covers(root))
        {
            return None;
        }
        // Config keys may be partial prefixes (e.g. `config('app')`) which
        // are valid even without a direct match.  A key that
        // `Config::set()` or the array form of the `config()` helper
        // establishes is as real as one a `config/` file declares; a test
        // that configures a disk in `setUp()` before exercising it is the
        // common shape.
        let valid = names_key_or_group(&self.config_keys, key)
            || self.backend.runtime_config_key_covers(key);
        Some((valid, "config key", "invalid_laravel_config"))
    }

    fn judge_config_resource(
        &self,
        resource: crate::symbol_map::LaravelConfigResource,
        key: &str,
    ) -> Verdict {
        if crate::laravel::symbol_map::resources::is_implicit_resource_name(resource, key) {
            return None;
        }
        // An undiscovered subtree is an unknown vocabulary, not proof that
        // every runtime-provided name is invalid.
        if self.config_resource_mask & resource.bit() == 0 {
            return None;
        }
        let descriptor = crate::laravel::symbol_map::resources::descriptor(resource);
        let config_key = crate::laravel::symbol_map::resources::config_key(resource, key);
        let valid = self.config_keys.binary_search(&config_key).is_ok()
            || self.backend.runtime_config_key_covers(&config_key);
        Some((valid, descriptor.label, descriptor.diagnostic_code))
    }

    /// Judge one authorization ability, returning the diagnostic message
    /// when it is wrong.  Abilities are only judged when the project
    /// defines some, see [`Self::enumerate`].
    pub(crate) fn gate_ability_problem(
        &self,
        ctx: &helpers::FileDiagnosticContext,
        uri: &str,
        content: &str,
        ability: &str,
        span_start: u32,
    ) -> Option<String> {
        if self.gate_abilities.is_empty() {
            return None;
        }
        self.backend.gate_ability_problem(
            ctx,
            uri,
            content,
            ability,
            span_start,
            &self.gate_abilities,
        )
    }
}

impl Backend {
    /// Emit a warning for each `$this->argument('x')` / `$this->option('x')`
    /// whose name is not a parameter of the enclosing command's `$signature`.
    pub(crate) fn collect_invalid_command_param_diagnostics(
        &self,
        ctx: &helpers::FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        use crate::symbol_map::SymbolKind;

        // (name, is_option, start, end) for each own-param span.
        let spans: Vec<(String, bool, u32, u32)> = ctx
            .symbol_map
            .spans
            .iter()
            .filter(|span| crate::diagnostics::incremental::reports_site(span.start))
            .filter_map(|span| {
                if let SymbolKind::CommandOwnParam {
                    name,
                    is_option,
                    probe: false,
                } = &span.kind
                {
                    Some((name.clone(), *is_option, span.start, span.end))
                } else {
                    None
                }
            })
            .collect();
        if spans.is_empty() {
            return;
        }

        // The spans of one command class all share its signature, so it is
        // resolved on the first of them and reused until a span falls outside
        // that class' body.
        let mut enclosing: Option<crate::laravel::virtual_members::EnclosingCommand> = None;

        for (name, is_option, start, end) in &spans {
            if !enclosing
                .as_ref()
                .is_some_and(|command| command.body.contains(start))
            {
                enclosing = crate::laravel::virtual_members::command_enclosing_signature(
                    content,
                    *start as usize,
                );
            }
            // A class that declares no `$signature` (e.g. a `$name`-only or
            // dynamically-built command) has nothing to validate against.
            let Some(signature) = enclosing.as_ref().and_then(|c| c.signature.as_ref()) else {
                continue;
            };
            let known = if *is_option {
                signature.option(name).is_some() || APPLICATION_OPTIONS.contains(&name.as_str())
            } else {
                signature.argument(name).is_some()
            };
            if !known
                && let Some(range) =
                    self.offset_range_to_lsp_range(uri, content, *start as usize, *end as usize)
            {
                let label = if *is_option { "option" } else { "argument" };
                out.push(helpers::make_diagnostic(
                    range,
                    DiagnosticSeverity::Warning,
                    "invalid_laravel_command_parameter",
                    format!("Unknown command {label} '{name}'"),
                ));
            }
        }
    }

    /// Judge one authorization ability, returning the diagnostic message when
    /// it is wrong and `None` when it checks out.
    ///
    /// A check that names a model (`$user->can('update', $post)`,
    /// `Gate::allows('update', Post::class)`) is judged against *that model's*
    /// policy, so a real ability used on the wrong model is caught and named
    /// as such.  A `Gate::define()` registration applies to any subject, so it
    /// satisfies a model-bound check too.  When the model cannot be resolved —
    /// or the call names none — the ability only has to exist somewhere.
    fn gate_ability_problem(
        &self,
        ctx: &helpers::FileDiagnosticContext,
        uri: &str,
        content: &str,
        ability: &str,
        span_start: u32,
        known_abilities: &[String],
    ) -> Option<String> {
        let is_defined = self.laravel.gates.read().definition(ability).is_some();
        if is_defined {
            return None;
        }

        if let Some(model_fqn) = self.gate_subject_model(ctx, uri, content, span_start)
            && let Some((policy, abilities)) =
                crate::laravel::virtual_members::model_policy_abilities(self, &model_fqn)
        {
            if abilities
                .iter()
                .any(|name| name.eq_ignore_ascii_case(ability))
            {
                return None;
            }
            return Some(format!(
                "Ability '{}' is not defined for {} by policy {}",
                ability,
                model_fqn.trim_start_matches('\\'),
                policy.fqn()
            ));
        }

        if known_abilities
            .binary_search_by(|known| known.as_str().cmp(ability))
            .is_ok()
        {
            return None;
        }
        Some(format!("Unknown ability '{ability}'"))
    }

    /// The FQN of the model a gate check named, when the symbol map recorded
    /// one and it resolves to a class.
    fn gate_subject_model(
        &self,
        pass: &helpers::FileDiagnosticContext,
        uri: &str,
        content: &str,
        span_start: u32,
    ) -> Option<String> {
        // A Blade file's symbol map is built from the preprocessed virtual
        // PHP, so every offset in it — including the subject's — indexes that
        // text rather than the template the caller handed us.
        let virtual_php = self.template_virtual_php_arc(uri);
        let content = virtual_php.as_ref().map_or(content, |php| php.as_str());

        let (subject_text, is_static) = {
            let map = &pass.symbol_map;
            // The subject is stored as a range into the text the map was
            // built from, so a map built from older text would slice the
            // wrong bytes (or none at all).
            let source = map.source(content)?;
            let subject = map.gate_subject(span_start)?;
            (
                subject.subject_text.as_str(source).to_string(),
                subject.is_static,
            )
        };

        // A file with several `namespace` blocks resolves the subject in
        // the one it is written in.
        let narrowed;
        let ctx = if pass.file.namespace_spans.is_some() {
            narrowed = pass.file.at(span_start);
            &narrowed
        } else {
            &pass.file
        };
        let class_loader = self.class_loader(ctx);
        let resolved_class_loader = self.resolved_class_loader(ctx);
        let function_loader = self.function_loader(ctx);
        let resolution_ctx = crate::type_engine::subject_resolution::SubjectResolutionCtx {
            local_classes: &ctx.classes,
            use_map: &ctx.use_map,
            namespace: &ctx.namespace,
            content,
            class_loader: &resolved_class_loader,
            source_class_loader: &class_loader,
            backend: Some(self),
            function_loader: &function_loader,
        };
        let name = crate::type_engine::subject_resolution::resolve_subject_type(
            &subject_text,
            is_static,
            span_start,
            &resolution_ctx,
        )?
        .top_level_class_names()
        .into_iter()
        .next()?;
        Some(resolved_class_loader(Fqn::new(&name))?.fqn().to_string())
    }

    /// Whether `literal` names no template this project ships, as a
    /// `view-string` argument demands it does.
    ///
    /// `false` covers "no" and "cannot tell" alike, because only a name
    /// we can prove wrong is worth reporting:
    ///
    /// * An empty literal is a string being typed, not a claim.
    /// * A project the view scan found no templates in tells us nothing
    ///   about any name — it may not be a Laravel project at all, or its
    ///   roots may be somewhere the scan does not reach.
    /// * A `package::name` view lives in a directory a provider
    ///   registers. When no provider registered that namespace, the
    ///   package's templates are simply not enumerable here, so the name
    ///   is unjudgeable rather than wrong.
    /// * A project whose Livewire 4 config names its view directories in a
    ///   way this cannot read may keep a view in any of them.
    pub(crate) fn view_string_literal_is_unknown(&self, literal: &str) -> bool {
        if literal.is_empty() {
            return false;
        }
        let known = self.cached_view_names();
        if known.is_empty() {
            return false;
        }
        let livewire = self.livewire_views();
        if livewire.open {
            return false;
        }
        let name = crate::laravel::virtual_members::canonical_view_name(literal);
        if let Some((namespace, _)) = name.split_once("::")
            && !self
                .laravel
                .provider_resources
                .read()
                .view_dirs
                .iter()
                .any(|dir| dir.namespace == namespace)
            && !livewire.namespaces.iter().any(|(ns, _)| ns == namespace)
        {
            return false;
        }
        known.binary_search_by(|k| k.as_str().cmp(&name)).is_err()
    }
}

/// Whether `key` is `group` itself or a key nested under it.
fn is_key_or_under(key: &str, group: &str) -> bool {
    key.strip_prefix(group)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Whether the sorted `keys` hold `key` itself or a key nested under it
/// (`app` for `app.name`), which is what makes a partial prefix such as
/// `config('app')` valid.
fn names_key_or_group(keys: &[String], key: &str) -> bool {
    if keys.binary_search_by(|k| k.as_str().cmp(key)).is_ok() {
        return true;
    }
    let group = format!("{key}.");
    let first_under = keys.partition_point(|k| k.as_str() < group.as_str());
    keys.get(first_under).is_some_and(|k| k.starts_with(&group))
}

/// The options Artisan gives every command, on top of the ones its
/// signature declares.
const APPLICATION_OPTIONS: &[&str] = &[
    "help",
    "silent",
    "quiet",
    "verbose",
    "version",
    "ansi",
    "no-ansi",
    "no-interaction",
    "env",
];

use super::*;
use tower_lsp_server::gen_lsp_types::Position;

fn detect_at_end<'a>(content: &'a str, value: &str) -> Option<LaravelStringKeyContext<'a>> {
    let cursor = content.rfind(value)? + value.len();
    detect_laravel_string_key_context(
        content,
        crate::text_position::offset_to_position(content, cursor),
    )
}

fn storage_source(expression: &str) -> String {
    format!("<?php\nuse Illuminate\\Support\\Facades\\Storage;\n{expression};\n")
}

fn completion_response_items(response: CompletionResponse) -> Vec<CompletionItem> {
    match response {
        CompletionResponse::CompletionItemList(items) => items,
        CompletionResponse::CompletionList(list) => list.items,
    }
}

/// Three kinds are recorded as spans but completed from somewhere else,
/// or not at all, so they must offer nothing here rather than an empty
/// list dressed up as the answer.
#[test]
fn the_kinds_completed_elsewhere_offer_no_candidates() {
    let backend = crate::test_fixtures::make_backend();
    for kind in [
        StringKeyKind::Section,
        StringKeyKind::Stack,
        StringKeyKind::ContainerBinding,
    ] {
        assert!(
            backend.string_key_candidates(&kind, "").is_empty(),
            "{kind:?} should offer no candidates"
        );
    }
}

#[test]
fn configured_resource_candidates_include_database_roles_and_null_drivers() {
    let backend = crate::test_fixtures::make_backend();
    backend.laravel.string_key_cache.write().config_keys =
        crate::laravel::backend::KeyTable::built(Arc::from([
            "cache.stores.redis".to_string(),
            "database.connections.mysql".to_string(),
            "queue.connections.sync".to_string(),
        ]));

    assert_eq!(
        backend
            .string_key_candidates(&StringKeyKind::Config, "")
            .as_ref(),
        [
            "cache.stores.redis",
            "database.connections.mysql",
            "queue.connections.sync",
        ]
    );
    assert_eq!(
        backend
            .string_key_candidates(
                &StringKeyKind::ConfigResource(LaravelConfigResource::DatabaseConnection,),
                "mysql::",
            )
            .as_ref(),
        ["mysql::read", "mysql::write", "mysql::direct"]
    );
    for (resource, expected) in [
        (LaravelConfigResource::CacheStore, vec!["null", "redis"]),
        (LaravelConfigResource::QueueConnection, vec!["null", "sync"]),
    ] {
        assert_eq!(
            backend
                .string_key_candidates(&StringKeyKind::ConfigResource(resource), "")
                .as_ref(),
            expected,
        );
    }
}

/// Whatever a key names decides the icon beside it.
#[test]
fn a_string_key_is_iconed_by_what_it_names() {
    use tower_lsp_server::gen_lsp_types::CompletionItemKind;
    for (kind, expected) in [
        (StringKeyKind::Config, CompletionItemKind::Property),
        (
            StringKeyKind::ConfigResource(LaravelConfigResource::CacheStore),
            CompletionItemKind::Property,
        ),
        (StringKeyKind::View, CompletionItemKind::File),
        (StringKeyKind::Trans, CompletionItemKind::Text),
        (StringKeyKind::MorphAlias, CompletionItemKind::EnumMember),
        (StringKeyKind::GateAbility, CompletionItemKind::Method),
        (StringKeyKind::Route, CompletionItemKind::Value),
        (StringKeyKind::Command, CompletionItemKind::Value),
        (StringKeyKind::Section, CompletionItemKind::Value),
        (StringKeyKind::Stack, CompletionItemKind::Value),
        (StringKeyKind::ContainerBinding, CompletionItemKind::Value),
    ] {
        assert_eq!(string_key_item_kind(&kind), expected, "for {kind:?}");
    }
}

#[test]
fn detects_route_call() {
    let content = "<?php\nroute('user.');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("user.").unwrap() as u32 + 5;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect route() context");
    assert!(matches!(ctx.kind, StringKeyKind::Route));
    assert_eq!(ctx.prefix, "user.");
}

#[test]
fn detects_instance_route_call() {
    let content = "<?php\nredirect()->route('user.');\n";
    let ctx = detect_at_end(content, "user.").expect("should detect ->route() context");
    assert!(matches!(ctx.kind, StringKeyKind::Route));
    assert_eq!(ctx.prefix, "user.");
}

/// `->route()` names a route only on the URL builders the symbol map
/// recognises: on a request it reads a route parameter.
#[test]
fn rejects_route_on_an_unrelated_receiver() {
    for call in ["$request->route('id", "$this->redirect()->route('id"] {
        let content = format!("<?php\n{call}");
        assert!(
            detect_at_end(&content, "id").is_none(),
            "`{call}` does not name a route"
        );
    }
}

/// A string past the first argument is classified by its position, the way
/// the symbol map reads the finished call.
#[test]
fn later_arguments_complete_what_their_position_names() {
    for (call, expected) in [
        ("View::renderWhen($ok, 'emails.", StringKeyKind::View),
        ("View::renderEach('emails.", StringKeyKind::View),
        ("view()->renderUnless($ok, 'emails.", StringKeyKind::View),
        ("Route::view('/about', 'emails.", StringKeyKind::View),
        (
            "$this->authorizeForUser($user, 'emails.",
            StringKeyKind::GateAbility,
        ),
        (
            "$query->whereHasMorph('commentable', ['emails.",
            StringKeyKind::MorphAlias,
        ),
        (
            "Comment::whereHasMorph('commentable', 'emails.",
            StringKeyKind::MorphAlias,
        ),
        (
            "$request->routeIs('admin.*', 'emails.",
            StringKeyKind::Route,
        ),
        ("Gate::any(['update', 'emails.", StringKeyKind::GateAbility),
        ("config()->get('emails.", StringKeyKind::Config),
        ("$this->app['config']->get('emails.", StringKeyKind::Config),
        ("$app[\"config\"]->set('emails.", StringKeyKind::Config),
        ("app()['config']->get('emails.", StringKeyKind::Config),
        ("app('config')->get('emails.", StringKeyKind::Config),
        ("\\resolve( 'config' )->get('emails.", StringKeyKind::Config),
        (
            "$this->app->make('config')->get('emails.",
            StringKeyKind::Config,
        ),
    ] {
        let content = format!("<?php\n{call}");
        let ctx =
            detect_at_end(&content, "emails.").unwrap_or_else(|| panic!("should detect `{call}`"));
        assert_eq!(ctx.kind, expected, "for `{call}`");
        assert_eq!(ctx.prefix, "emails.", "for `{call}`");
    }
    for call in [
        "View::make($view, 'emails.",
        "Route::view('emails.",
        "$this->authorize($user, 'emails.",
        "Config::getMany(['app.name' => 'emails.",
        "$app['cache']->get('emails.",
        "$other['config']->get('emails.",
        "$this->resolve('config')->get('emails.",
        "$factory->make('config')->get('emails.",
    ] {
        assert!(
            detect_at_end(&format!("<?php\n{call}"), "emails.").is_none(),
            "`{call}` names nothing there"
        );
    }
}

#[test]
fn detects_to_route_call() {
    let content = "<?php\nto_route('home');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("home").unwrap() as u32 + 2;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect to_route() context");
    assert!(matches!(ctx.kind, StringKeyKind::Route));
    assert_eq!(ctx.prefix, "ho");
}

/// Every call that names a route completes route names, whichever of
/// the URL-building helpers it hangs off.
#[test]
fn detects_the_route_helpers_beyond_the_route_function() {
    for call in [
        "URL::signedRoute('orders.",
        "Redirect::temporarySignedRoute('orders.",
        "Response::redirectToRoute('orders.",
        "Route::is('orders.",
        "redirect()->route('orders.",
        "$request->routeIs('orders.",
    ] {
        let content = format!("<?php\n{call}");
        let col = content.lines().nth(1).unwrap().len() as u32;
        let ctx = detect_laravel_string_key_context(&content, Position::new(1, col))
            .unwrap_or_else(|| panic!("should detect `{call}` as a route context"));
        assert!(matches!(ctx.kind, StringKeyKind::Route), "for `{call}`");
        assert_eq!(ctx.prefix, "orders.", "for `{call}`");
    }
}

/// A `getMany()` key is the first entry of an array literal rather than
/// the first argument, and `Env::get()` names an environment variable.
#[test]
fn detects_the_list_and_environment_call_shapes() {
    let content = "<?php\nConfig::getMany(['app.";
    let col = content.lines().nth(1).unwrap().len() as u32;
    let ctx = detect_laravel_string_key_context(content, Position::new(1, col))
        .expect("should detect getMany() as a config context");
    assert!(matches!(ctx.kind, StringKeyKind::Config));
    assert_eq!(ctx.prefix, "app.");

    for call in ["Env::get('APP_", "env('APP_"] {
        let content = format!("<?php\n{call}");
        let col = content.lines().nth(1).unwrap().len() as u32;
        let ctx = detect_laravel_string_key_context(&content, Position::new(1, col))
            .unwrap_or_else(|| panic!("should detect `{call}` as an environment context"));
        assert!(matches!(ctx.kind, StringKeyKind::Env), "for `{call}`");
        assert_eq!(ctx.prefix, "APP_", "for `{call}`");
    }
}

/// A static call completes the names the symbol map recognises in the
/// finished call, keyed on the class as written.
#[test]
fn static_calls_complete_what_the_symbol_map_recognises() {
    for (call, expected) in [
        ("View::first(['emails.", StringKeyKind::View),
        ("Response::view('emails.", StringKeyKind::View),
        (
            "\\Illuminate\\Support\\Facades\\View::make('emails.",
            StringKeyKind::View,
        ),
        (
            "\\Illuminate\\Support\\Env::get('emails.",
            StringKeyKind::Env,
        ),
        (
            "Post::getActualClassNameForMorph('emails.",
            StringKeyKind::MorphAlias,
        ),
    ] {
        let content = format!("<?php\n{call}");
        let ctx =
            detect_at_end(&content, "emails.").unwrap_or_else(|| panic!("should detect `{call}`"));
        assert_eq!(ctx.kind, expected, "for `{call}`");
        assert_eq!(ctx.prefix, "emails.", "for `{call}`");
    }
    for call in ["Acme\\View::make('emails.", "Facades\\Lang::get('emails."] {
        assert!(
            detect_at_end(&format!("<?php\n{call}"), "emails.").is_none(),
            "`{call}` is not a Laravel facade"
        );
    }
}

/// `#[RedirectToRoute]` names a route rather than a config key, but only
/// where the file imports Laravel's attribute.
#[test]
fn detects_the_redirect_to_route_attribute() {
    let content = "<?php\nuse Illuminate\\Foundation\\Http\\Attributes\\RedirectToRoute;\n\
                   #[RedirectToRoute('lo";
    let col = content.lines().nth(2).unwrap().len() as u32;
    let ctx = detect_laravel_string_key_context(content, Position::new(2, col))
        .expect("should detect the attribute as a route context");
    assert!(matches!(ctx.kind, StringKeyKind::Route));
    assert_eq!(ctx.prefix, "lo");

    let unimported = "<?php\n#[RedirectToRoute('lo";
    let col = unimported.lines().nth(1).unwrap().len() as u32;
    assert!(
        detect_laravel_string_key_context(unimported, Position::new(1, col)).is_none(),
        "an attribute of the same name from elsewhere names no route"
    );
}

/// The preprocessor compiles Blade's render directives into marker
/// calls, so completion inside `@include('` and `@each('` reaches the
/// view index through those names.
#[test]
fn detects_the_blade_render_directive_markers() {
    for marker in [
        "blade_view_directive",
        "blade_component_directive",
        "blade_each_directive",
    ] {
        let content = format!("<?php\n{marker} ('partials.');\n");
        let line_text = content.lines().nth(1).unwrap();
        let col = line_text.find("partials.").unwrap() as u32 + 9;
        let ctx = detect_laravel_string_key_context(&content, Position::new(1, col));
        let ctx = ctx.unwrap_or_else(|| panic!("should detect {marker} context"));
        assert!(matches!(ctx.kind, StringKeyKind::View));
        assert_eq!(ctx.prefix, "partials.");
    }
}

/// `@includeFirst`, `@componentFirst`, `@extendsFirst` and `@canany`
/// name their candidates inside an array literal, so the marker calls
/// they compile to have to complete there and not only for a plain
/// first argument.
#[test]
fn detects_the_blade_markers_that_list_their_names_in_an_array() {
    for (marker, value, kind) in [
        ("blade_view_directive", "partials.", StringKeyKind::View),
        (
            "blade_component_directive",
            "partials.",
            StringKeyKind::View,
        ),
        ("blade_can_directive", "upd", StringKeyKind::GateAbility),
    ] {
        let content = format!("<?php\n{marker}(['{value}']);\n");
        let cursor = content.find(value).unwrap() + value.len();
        let ctx = detect_laravel_string_key_context(
            &content,
            crate::text_position::offset_to_position(&content, cursor),
        )
        .unwrap_or_else(|| panic!("should detect {marker} array context"));
        assert_eq!(ctx.kind, kind);
        assert_eq!(ctx.prefix, value);
    }
}

#[test]
fn detects_artisan_call_command() {
    let content = "<?php\nArtisan::call('app:');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("app:").unwrap() as u32 + 4;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect Artisan::call() context");
    assert!(matches!(ctx.kind, StringKeyKind::Command));
}

#[test]
fn detects_this_call_command() {
    let content = "<?php\n$this->call('app:');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("app:").unwrap() as u32 + 4;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect $this->call() context");
    assert!(matches!(ctx.kind, StringKeyKind::Command));
}

#[test]
fn rejects_non_this_call() {
    // `->call()` on an arbitrary object is not a command reference.
    let content = "<?php\n$service->call('doSomething');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("doSomething").unwrap() as u32 + 2;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    assert!(
        ctx.is_none(),
        "->call() on a non-$this receiver should not match"
    );
}

#[test]
fn detects_gate_facade_ability() {
    let content = "<?php\nGate::allows('upd');\n";
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("upd").unwrap() as u32 + 3;
    let ctx = detect_laravel_string_key_context(content, Position::new(1, col))
        .expect("should detect Gate::allows() context");
    assert!(matches!(ctx.kind, StringKeyKind::GateAbility));
    assert_eq!(ctx.prefix, "upd");
}

/// Every entry point that names an ability completes from the same set.
#[test]
fn detects_every_ability_call_shape() {
    for call in [
        // The facade's own API, including the registration itself.
        "Gate::allows('upd'",
        "Gate::denies('upd'",
        "Gate::check('upd'",
        "Gate::any('upd'",
        "Gate::none('upd'",
        "Gate::authorize('upd'",
        "Gate::inspect('upd'",
        "Gate::has('upd'",
        "Gate::define('upd'",
        // A chain rooted at the facade.
        "Gate::forUser($user)->allows('upd'",
        "Gate::forUser($user)->authorize('upd'",
        "Gate::forUser($user)->has('upd'",
        "Gate::forUser($user)->inspect('upd'",
        // A controller's own helper.
        "$this->authorize('upd'",
        // The user the check is about.
        "$user->can('upd'",
        "$user->cannot('upd'",
        "$user->canAny('upd'",
        // A route registration.
        "Route::get('/p', $a)->can('upd'",
        // The Blade `@can` directive, after preprocessing.
        "blade_can_directive('upd'",
    ] {
        let content = format!("<?php\n{call});\n");
        let line_text = content.lines().nth(1).unwrap();
        let col = line_text.rfind("upd").unwrap() as u32 + 3;
        let ctx = detect_laravel_string_key_context(&content, Position::new(1, col))
            .unwrap_or_else(|| panic!("`{call}` should offer abilities"));
        assert!(
            matches!(ctx.kind, StringKeyKind::GateAbility),
            "`{call}` should offer abilities, got {:?}",
            ctx.kind
        );
        assert_eq!(ctx.prefix, "upd", "for `{call}`");
    }
}

#[test]
fn detects_user_can_ability() {
    let content = "<?php\n$user->can('upd', $post);\n";
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("upd").unwrap() as u32 + 3;
    let ctx = detect_laravel_string_key_context(content, Position::new(1, col))
        .expect("should detect $user->can() context");
    assert!(matches!(ctx.kind, StringKeyKind::GateAbility));
}

#[test]
fn rejects_can_on_an_unrelated_receiver() {
    let content = "<?php\n$rules->can('read');\n";
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("read").unwrap() as u32 + 4;
    assert!(
        detect_laravel_string_key_context(content, Position::new(1, col)).is_none(),
        "->can() on a receiver that is not a user must not match"
    );
}

/// A `Gate::` call earlier in the file must not turn an unrelated
/// `->has()` several statements later into an ability check.
#[test]
fn a_gate_call_in_an_earlier_statement_does_not_leak() {
    let content = "<?php\nGate::allows('update');\n$bag->has('key');\n";
    let line_text = content.lines().nth(2).unwrap();
    let col = line_text.find("key").unwrap() as u32 + 3;
    assert!(
        detect_laravel_string_key_context(content, Position::new(2, col)).is_none(),
        "an earlier Gate:: statement must not reach a later chain"
    );
}

#[test]
fn detects_config_call() {
    let content = "<?php\nconfig('app.');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("app.").unwrap() as u32 + 4;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect config() context");
    assert!(matches!(ctx.kind, StringKeyKind::Config));
    assert_eq!(ctx.prefix, "app.");
}

#[test]
fn detects_config_static_get() {
    let content = "<?php\nConfig::get('app.name');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("app.").unwrap() as u32 + 4;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect Config::get() context");
    assert!(matches!(ctx.kind, StringKeyKind::Config));
    assert_eq!(ctx.prefix, "app.");
}

#[test]
fn detects_static_config_typed_getters() {
    for method in [
        "string",
        "integer",
        "float",
        "boolean",
        "array",
        "collection",
    ] {
        let content = format!("<?php\nConfig::{method}('app.name');\n");
        let ctx = detect_at_end(&content, "app.name")
            .unwrap_or_else(|| panic!("should detect Config::{method}() context"));
        assert_eq!(ctx.kind, StringKeyKind::Config);
    }
}

#[test]
fn detects_static_config_mutators_and_translation_queries() {
    for method in ["prepend", "push"] {
        let content = format!("<?php\nConfig::{method}('app.providers');\n");
        let ctx = detect_at_end(&content, "app.providers")
            .unwrap_or_else(|| panic!("should detect Config::{method}() context"));
        assert_eq!(ctx.kind, StringKeyKind::Config);
    }

    for method in ["get", "string", "has", "hasForLocale", "choice"] {
        let content = format!("<?php\nLang::{method}('messages.saved');\n");
        let ctx = detect_at_end(&content, "messages.saved")
            .unwrap_or_else(|| panic!("should detect Lang::{method}() context"));
        assert_eq!(ctx.kind, StringKeyKind::Trans);
    }

    let content = "<?php\nLang::string(locale: 'en', key: 'messages.saved');\n";
    let ctx = detect_at_end(content, "messages.saved").expect("should detect a named key");
    assert_eq!(ctx.kind, StringKeyKind::Trans);
    assert!(detect_at_end(content, "'en").is_none());
}

#[test]
fn storage_argument_scanning_preserves_existing_static_contexts() {
    for (expression, value, expected_kind) in [
        (
            "DB::connection('primary')",
            "primary",
            StringKeyKind::ConfigResource(LaravelConfigResource::DatabaseConnection),
        ),
        (
            "Model::getActualClassNameForMorph('post')",
            "post",
            StringKeyKind::MorphAlias,
        ),
    ] {
        let content = format!("<?php\n{expression};\n");
        let ctx = detect_at_end(&content, value)
            .unwrap_or_else(|| panic!("should preserve `{expression}` completion"));
        assert_eq!(ctx.kind, expected_kind);
    }
}

#[test]
fn detects_storage_disk_scalar_methods_and_named_arguments() {
    for expression in [
        "Storage::disk('arch')",
        "Storage::disk(name: 'arch')",
        "Storage::fake('arch')",
        "Storage::fake(disk: 'arch')",
        "Storage::persistentFake('arch')",
        "Storage::persistentFake(disk: 'arch')",
        "Storage::forgetDisk('arch')",
        "Storage::forgetDisk(disk: 'arch')",
    ] {
        let content = storage_source(expression);
        let ctx = detect_at_end(&content, "arch")
            .unwrap_or_else(|| panic!("should detect `{expression}` as a disk context"));
        assert!(matches!(
            ctx.kind,
            StringKeyKind::ConfigResource(LaravelConfigResource::StorageDisk)
        ));
        assert_eq!(ctx.prefix, "arch", "prefix for `{expression}`");
    }

    for expression in [
        "\\Illuminate\\Support\\Facades\\Storage::disk(name: 'arch')",
        "#[\\Illuminate\\Container\\Attributes\\Storage(disk: 'arch')] class Consumer {}",
    ] {
        let content = format!("<?php\n{expression};\n");
        let ctx = detect_at_end(&content, "arch")
            .unwrap_or_else(|| panic!("should detect `{expression}` as a disk context"));
        assert!(matches!(
            ctx.kind,
            StringKeyKind::ConfigResource(LaravelConfigResource::StorageDisk)
        ));
    }
}

#[test]
fn detects_each_direct_config_resource_family() {
    for (expression, expected) in [
        ("auth('name')", LaravelConfigResource::AuthGuard),
        ("Auth::guard('name')", LaravelConfigResource::AuthGuard),
        ("Cache::store('name')", LaravelConfigResource::CacheStore),
        ("Log::channel('name')", LaravelConfigResource::LogChannel),
        ("Log::stack(['name'])", LaravelConfigResource::LogChannel),
        (
            "DB::connection('name')",
            LaravelConfigResource::DatabaseConnection,
        ),
        (
            "Queue::connection('name')",
            LaravelConfigResource::QueueConnection,
        ),
        ("Mail::mailer('name')", LaravelConfigResource::Mailer),
        (
            "Broadcast::connection('name')",
            LaravelConfigResource::BroadcastConnection,
        ),
    ] {
        let content = format!("<?php\n{expression};\n");
        let ctx = detect_at_end(&content, "name")
            .unwrap_or_else(|| panic!("should detect `{expression}`"));
        assert_eq!(ctx.kind, StringKeyKind::ConfigResource(expected));
    }
}

#[test]
fn auth_middleware_completion_replaces_only_the_current_guard() {
    let content = "<?php\nRoute::middleware('auth:web, admin');\n";
    let ctx = detect_at_end(content, "admin").expect("auth middleware guard context");
    assert_eq!(
        ctx.kind,
        StringKeyKind::ConfigResource(LaravelConfigResource::AuthGuard)
    );
    assert_eq!(ctx.prefix, "admin");
    assert_eq!(
        &content[ctx.content_start_offset..content.find("admin").unwrap() + 5],
        " admin"
    );

    for literal in ["signed:admin", "AUTH:admin"] {
        let content = format!("<?php\nRoute::middleware('{literal}');\n");
        assert!(detect_at_end(&content, literal).is_none(), "`{literal}`");
    }
}

#[test]
fn middleware_completion_types_the_alias_before_any_colon() {
    let content = "<?php\nRoute::middleware(['web', 'au']);\n";
    let ctx = detect_at_end(content, "'au").expect("middleware alias context");
    assert_eq!(ctx.kind, StringKeyKind::Middleware);
    assert_eq!(ctx.prefix, "au");

    let content = "<?php\nRoute::middleware('App\\Http\\Middleware\\Ensure');\n";
    assert!(detect_at_end(content, "Ensure").is_none());
}

#[test]
fn facade_chain_detection_follows_the_receiver_spine_only() {
    for chain in [
        "Route::get('/', fn () => null)->",
        "  Route \n ::get('/', fn () => null)->",
    ] {
        let content = format!("<?php {chain}");
        assert!(chain_starts_at_laravel_facade(
            &content, chain, 6, None, "Route", None,
        ));
    }

    for chain in [
        "factory(Route::class)->",
        "Route::class && factory()->",
        "Acme\\Route::get()->",
        "Factory::get()->Route::get()->",
        "::get()->",
        "Route->get()->",
    ] {
        let content = format!("<?php {chain}");
        assert!(!chain_starts_at_laravel_facade(
            &content, chain, 6, None, "Route", None,
        ));
    }
}

#[test]
fn attribute_groups_select_only_a_top_level_attribute_class() {
    for callable in [
        "#[ Cache",
        "#[Deprecated, Cache",
        "#[Deprecated(']'), Cache",
        "#[Deprecated('#['), Cache",
        "#[Deprecated(values: ['x, y']), Cache",
        "#[Deprecated(new class {}), Cache",
        "$value = \"#[ignored]\";\n#[ Cache",
        "# #[ignored]\n#[ Cache",
    ] {
        let start = callable.rfind("Cache").unwrap();
        assert_eq!(attribute_class_start(callable, start), Some(start));
    }
    for callable in [
        "#[Deprecated(Cache",
        "#[Deprecated([Cache",
        "#[Deprecated], Cache",
        "#[Deprecated] function example() { Cache",
        "// #[\nCache",
        "/* #[ */ Cache",
        "Cache",
    ] {
        let start = callable.rfind("Cache").unwrap();
        assert_eq!(attribute_class_start(callable, start), None);
    }
}

#[test]
fn receiver_chain_boundaries_ignore_nested_statements_and_newlines() {
    for prefix in [
        "<?php\nRoute::get('/')\n ->name('x')\n ->",
        "<?php\nRoute::get('/', function () { return 1; })->",
        "<?php\nRoute::get('/', /* ) ] } */ fn () => null) // keep chaining\n ->",
        "<?= $rendered ?><?php Route::get('/')->",
    ] {
        let start = receiver_chain_start(prefix);
        assert_eq!(prefix[start..].trim_start().get(..5), Some("Route"));
    }
    let prefix = "<?php\nif ($ready) {}\nunrelated()->";
    let start = receiver_chain_start(prefix);
    assert_eq!(prefix[start..].trim_start(), "unrelated()->");

    let prefix = "<?php\n\"ignored; }\";\n# ignored }\n;\nRoute::get('/')->";
    let start = receiver_chain_start(prefix);
    assert_eq!(prefix[start..].trim_start(), "Route::get('/')->");
}

#[test]
fn receiver_spine_suffix_accepts_nested_and_legacy_chain_shapes() {
    for suffix in [
        "get([fn () => ['value']])[0]::next()?->tail",
        "get([\"close ) ] }\"])->tail",
        "get(){0}->tail",
        "get(function () { return ['}']; })->tail",
        "get('/', /* ) ] } */ fn () => null) // continue\n ->tail",
        "get() # continue\n ->tail",
    ] {
        assert!(is_method_chain_suffix(suffix), "suffix: {suffix}");
    }
    for suffix in [
        "get() + unrelated()",
        "get('unterminated)",
        "get()->'invalid'",
        "get()->\"invalid\"",
        "get([missing)",
        "get()->a()->b()->c()->d()->target",
        "get()?->a()?->b()?->c()?->d()?->target",
    ] {
        assert!(!is_method_chain_suffix(suffix), "suffix: {suffix}");
    }
}

#[test]
fn storage_facade_resolution_accepts_imports_and_rejects_homonyms() {
    for content in [
        "<?php\nStorage::disk('arch');\n",
        "<?php\nIlluminate\\Support\\Facades\\Storage::disk('arch');\n",
        "<?php\nnamespace App;\n\\Illuminate\\Support\\Facades\\Storage::disk('arch');\n",
        "<?php\nuse Vendor\\Unrelated;\nStorage::disk('arch');\n",
        "<?php\nuse Illuminate\\Support\\Facades\\Storage as Disks;\nDisks::disk('arch');\n",
        "<?php\nuse Illuminate\\Support\\Facades\\{Storage as Disks, Cache};\nDisks::disk('arch');\n",
        "<?php\nuse Vendor\\Package\\{Cache};\nuse Illuminate\\Support\\Facades\\Storage as Disks;\nDisks::disk('arch');\n",
        "<?php\nnamespace App;\nuse Vendor\\Storage;\n\\Storage::disk('arch');\n",
    ] {
        assert!(
            detect_at_end(content, "arch").is_some(),
            "source: {content}"
        );
    }

    for content in [
        "<?php\nVendor\\Storage::disk('arch');\n",
        "<?php\n\\Acme\\Storage::disk('arch');\n",
        "<?php\nnamespace App;\nStorage::disk('arch');\n",
        "<?php\nuse Vendor\\Storage;\nStorage::disk('arch');\n",
        "<?php\nnamespace App;\nuse Vendor\\{Storage as Disks};\nDisks::disk('arch');\n",
        "<?php\nnamespace App;\nuse Illuminate\\Support\\Facades\\{Storage;\nStorage::disk('arch');\n",
        "<?php\nnamespace App;\nclass Storage {}\nStorage::disk('arch');\n",
    ] {
        assert!(
            detect_at_end(content, "arch").is_none(),
            "source: {content}"
        );
    }

    assert_eq!(
        imported_item_target(
            "Storage nope",
            None,
            "Illuminate\\Support\\Facades",
            &["Storage"],
            "Storage",
        ),
        None
    );
    assert_eq!(
        imported_item_target(
            "Storage as Disks trailing",
            None,
            "Illuminate\\Support\\Facades",
            &["Storage"],
            "Disks",
        ),
        None
    );
}

#[test]
fn storage_facade_completion_respects_import_bindings_in_namespaces() {
    for (import, local_name) in [
        ("use Illuminate\\Support\\Facades\\Storage;", "Storage"),
        ("use Illuminate\\Support\\Facades\\{Storage};", "Storage"),
        (
            "use Illuminate\\Support\\Facades\\{Cache, Storage};",
            "Storage",
        ),
        (
            "use Illuminate\\Support\\Facades\\{\n    Cache,\n    Storage,\n};",
            "Storage",
        ),
        (
            "use Illuminate\\Support\\Facades\\Storage as Disks;",
            "Disks",
        ),
        (
            "use Illuminate\\Support\\Facades\\{Storage as Disks, Cache};",
            "Disks",
        ),
    ] {
        for class_name in ["Storage", "Disks"] {
            let content = format!("<?php\nnamespace App;\n{import}\n{class_name}::disk('arch');\n");
            let expected = (class_name == local_name).then_some(StringKeyKind::ConfigResource(
                LaravelConfigResource::StorageDisk,
            ));
            assert_eq!(
                detect_at_end(&content, "arch").map(|context| context.kind),
                expected,
                "source: {content}"
            );
        }
    }
}

#[test]
fn storage_facade_completion_rejects_unrelated_and_malformed_imports() {
    for import in [
        "use Vendor\\Storage;",
        "use Vendor\\Package\\{Storage};",
        "use Illuminate\\Support\\Facades\\Storage nope;",
        "use Illuminate\\Support\\Facades\\Storage as;",
        "use Illuminate\\Support\\Facades\\Storage as Disks trailing;",
        "use Illuminate\\Support\\Facades\\{Storage;",
        "use function Illuminate\\Support\\Facades\\Storage;",
    ] {
        for class_name in ["Storage", "Disks"] {
            let content = format!("<?php\nnamespace App;\n{import}\n{class_name}::disk('arch');\n");
            assert!(
                detect_at_end(&content, "arch").is_none(),
                "source: {content}"
            );
        }
    }
}

#[test]
fn authoritative_short_attribute_name_is_not_assumed_to_be_framework_class() {
    let reference = ResolvedClassReference {
        written: "Cache",
        semantic: "Cache",
        semantic_is_authoritative: true,
    };
    assert_eq!(
        resolve_known_class_reference(
            "<?php #[Cache('redis')]",
            reference,
            "Illuminate\\Container\\Attributes",
            &["Cache"],
            false,
            None,
        ),
        None
    );
}

#[test]
fn detects_every_forget_disk_array_value_and_spelling() {
    for expression in [
        "Storage::forgetDisk(['archive', 'backup'])",
        "Storage::forgetDisk(array('archive', 'backup'))",
        "Storage::forgetDisk(disk: ['archive', 'backup'])",
        "Storage::forgetDisk(disk: array('archive', 'backup'))",
        "Storage::forgetDisk([$fn => 'archive', Keys::fn() => 'backup'])",
        "Storage::forgetDisk([$caféfn => 'archive', fnclé => 'backup'])",
    ] {
        let content = storage_source(expression);
        for value in ["archive", "backup"] {
            let cursor = content.find(value).unwrap() + value.len();
            let ctx = detect_laravel_string_key_context(
                &content,
                crate::text_position::offset_to_position(&content, cursor),
            )
            .unwrap_or_else(|| panic!("should detect `{value}` in `{expression}`"));
            assert!(matches!(
                ctx.kind,
                StringKeyKind::ConfigResource(LaravelConfigResource::StorageDisk)
            ));
            assert_eq!(ctx.prefix, value);
        }
    }
}

#[test]
fn forget_disk_array_completion_filters_and_edits_the_current_value() {
    let backend = crate::Backend::new_test();
    backend.laravel.string_key_cache.write().config_keys = crate::laravel::backend::KeyTable::built(
        vec![
            "cache.stores.archive".to_string(),
            "filesystems.disks.archive".to_string(),
            "filesystems.disks.archive.driver".to_string(),
            "filesystems.disks.backup".to_string(),
        ]
        .into(),
    );

    let content = "<?php\nuse Illuminate\\Support\\Facades\\Storage;\nStorage::forgetDisk(['backup', 'ar']);\n";
    let cursor = content.rfind("ar").unwrap() + 2;
    let position = crate::text_position::offset_to_position(content, cursor);
    let response = backend
        .try_laravel_string_key_completion(content, position)
        .expect("the array value should offer disk names");
    let items = completion_response_items(response);
    assert_eq!(
        items
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
        vec!["archive"]
    );
    assert_eq!(
        items[0].text_edit,
        Some(CompletionItemTextEdit::TextEdit(TextEdit {
            range: Range::new(
                crate::text_position::offset_to_position(content, cursor - 2),
                position,
            ),
            new_text: "archive".to_string(),
        }))
    );
}

#[test]
fn completion_response_item_helper_accepts_list_responses() {
    let items = completion_response_items(CompletionResponse::CompletionList(CompletionList {
        is_incomplete: false,
        items: vec![CompletionItem::default()],
        apply_kind: None,
        item_defaults: None,
    }));
    assert_eq!(items.len(), 1);
}

#[test]
fn forget_disk_arrays_complete_values_but_not_associative_keys() {
    let content = "<?php\nuse Illuminate\\Support\\Facades\\Storage;\nStorage::forgetDisk(['alias' => 'archive']);\n";
    let key_cursor = content.find("alias").unwrap() + "alias".len();
    assert!(
        detect_laravel_string_key_context(
            content,
            crate::text_position::offset_to_position(content, key_cursor),
        )
        .is_none(),
        "an associative key is not a disk name"
    );

    let value = detect_at_end(content, "archive").expect("the array value is a disk name");
    assert!(matches!(
        value.kind,
        StringKeyKind::ConfigResource(LaravelConfigResource::StorageDisk)
    ));
    assert_eq!(value.prefix, "archive");
}

#[test]
fn rejects_invalid_resource_argument_names_and_shapes() {
    for expression in [
        "auth(['archive'])",
        "Storage::disk(['archive'])",
        "Storage::fake(['archive'])",
        "Storage::persistentFake(['archive'])",
        "Storage::forgetDisk([['archive']])",
        "Storage::disk(disk: 'archive')",
        "Storage::disk(NAME: 'archive')",
        "Storage::fake(name: 'archive')",
        "Storage::persistentFake(name: 'archive')",
        "Storage::forgetDisk(name: 'archive')",
        "#[\\Illuminate\\Container\\Attributes\\Storage(name: 'archive')] class C {}",
        "#[\\Illuminate\\Container\\Attributes\\Storage(disk: ['archive'])] class C {}",
        "Storage::extend('archive', fn () => null)",
        "Config::get(['archive'])",
        "route(name: 'archive')",
    ] {
        let content = storage_source(expression);
        assert!(
            detect_at_end(&content, "archive").is_none(),
            "`{expression}` must not offer disk completion"
        );
    }
}

/// The call a string literal opened at the end of `before_literal` is
/// passed to, and where among its arguments it sits.
fn scalar_argument_of(before_literal: &str) -> Option<(&str, ArgumentSlot<'_>)> {
    let code = crate::completion::source::code_context::code_context_at(
        before_literal,
        before_literal.len(),
    )?;
    scalar_argument_at(before_literal, &code)
}

#[test]
fn storage_argument_scanners_handle_nested_and_malformed_php() {
    let before_named = r#"Storage::fake(config: ['message' => 'it\'s', 'factory' => wrap(fn () => new class {})], disk: '"#;
    assert_eq!(
        scalar_argument_of(before_named),
        Some(("Storage::fake", ArgumentSlot::Named("disk")))
    );

    let nested = r#"<?php
use Illuminate\Support\Facades\Storage;
Storage::forgetDisk([['nested'], wrap(fn () => new class {}), 'it\'s', 'archive']);"#;
    let ctx = detect_at_end(nested, "archive")
        .expect("balanced nested expressions must not hide the outer array");
    assert!(matches!(
        ctx.kind,
        StringKeyKind::ConfigResource(LaravelConfigResource::StorageDisk)
    ));

    assert!(scalar_argument_of("Storage::disk(: '").is_none());
    assert!(scalar_argument_of("Storage::disk(name: value '").is_none());
    assert!(scalar_argument_of("orphan name: '").is_none());
    assert_eq!(
        scalar_argument_of("foo(prénom: '"),
        Some(("foo", ArgumentSlot::Named("prénom"))),
        "a non-ASCII argument name is read whole, not sliced mid-character"
    );
    assert!(scalar_argument_of("completed(); orphan, '").is_none());
    assert_eq!(
        scalar_argument_of("foo(/* ( */ 'a', // 'b', (\n '"),
        Some(("foo", ArgumentSlot::Positional(1))),
        "brackets, quotes and commas inside comments are not code"
    );
    for source in [
        "factory('archive",
        "{ 'archive",
        "broken; 'archive",
        "Storage::disk(fn () { 'archive",
    ] {
        assert!(
            detect_at_end(source, "archive").is_none(),
            "`{source}` has no call argument the literal belongs to"
        );
    }

    let escaped_key = r#"'key\'part' => 'archive'"#;
    assert!(string_literal_is_array_key(
        escaped_key,
        "'key".len(),
        b'\''
    ));
    assert!(!string_literal_is_array_key("'key\n", "'key".len(), b'\''));
    assert!(!string_literal_is_array_key("'key", "'key".len(), b'\''));
    assert!(string_literal_is_array_key(
        "'key\npart'\n => 'archive'",
        "'key".len(),
        b'\'',
    ));
    assert!(string_literal_is_array_key(
        "'key' /* why */\n // still a key\n # also trivia\n => 'archive'",
        "'key".len(),
        b'\'',
    ));
    assert!(!string_literal_is_array_key(
        "'value' /* unterminated",
        "'value".len(),
        b'\'',
    ));
}

#[test]
fn morph_and_config_arrays_complete_while_unfinished() {
    for (source, expected) in [
        ("Relation::morphMap(['po", StringKeyKind::MorphAlias),
        (
            "Relation::morphMap(array(/* key */ 'po",
            StringKeyKind::MorphAlias,
        ),
        (
            "$query->whereHasMorph(wrap('a,b', [1, 2]), ['po",
            StringKeyKind::MorphAlias,
        ),
        (
            "Config::set(['po' /* note */ => true])",
            StringKeyKind::Config,
        ),
        ("config(['po", StringKeyKind::Config),
        ("config(array('first' => true, 'po", StringKeyKind::Config),
        (
            "$query->whereHasMorph('commentable', ['video', /* '[( */ 'po",
            StringKeyKind::MorphAlias,
        ),
        (
            "$query->whereHasMorph(/* ; */ 'commentable', // it's ['\n ['po",
            StringKeyKind::MorphAlias,
        ),
    ] {
        let ctx = detect_at_end(source, "po").unwrap_or_else(|| panic!("{source}"));
        assert_eq!(ctx.kind, expected, "{source}");
        assert_eq!(ctx.prefix, "po");
    }
}

#[test]
fn array_context_does_not_leak_into_other_parameters_or_expressions() {
    for source in [
        "Relation::morphMap(['post' => 'po'])",
        "Relation::morphMap(['prefix' . 'po' => Post::class])",
        "Relation::morphMap([['po' => Post::class]])",
        "Relation::morphMap(array(array('po' => Post::class)))",
        "$query->whereHasMorph('commentable', ['po' => 'video'])",
        "$query->whereHasMorph('commentable', ['post'], ['po'])",
        "$query->whereHasMorph('commentable', [TYPES['po']])",
        "Config::set(['app.name' => 'po'])",
        "Config::set('app.name', ['po'])",
        "Config::set(['outer' => ['po' => true]])",
        "config(['app.name' => 'po'])",
        "config('app.name', ['po'])",
        "route('home', ['po' => true])",
        "view('home', ['po' => true])",
        "Storage::forgetDisk(['po' => 'local'])",
        "Storage::forgetDisk('local', ['po'])",
        "$query->whereHasMorph('commentable', [fn () => 'po'])",
        "$query->whereHasMorph('commentable', ['x' => fn () => 'po'])",
        "Storage::fake('local', 'po')",
        "Route::middleware(['po' => 'auth:web'])",
        "#[\\Illuminate\\Container\\Attributes\\Config('app.name', 'po')] class C {}",
    ] {
        assert!(detect_at_end(source, "po").is_none(), "{source}");
    }
}

#[test]
fn detects_view_call() {
    let content = "<?php\nview('users.');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("users.").unwrap() as u32 + 6;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect view() context");
    assert!(matches!(ctx.kind, StringKeyKind::View));
}

#[test]
fn detects_trans_double_underscore() {
    let content = "<?php\n__('messages.');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("messages.").unwrap() as u32 + 9;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect __() context");
    assert!(matches!(ctx.kind, StringKeyKind::Trans));
}

#[test]
fn detects_empty_prefix() {
    let content = "<?php\nroute('');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("''").unwrap() as u32 + 1;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect empty prefix");
    assert!(matches!(ctx.kind, StringKeyKind::Route));
    assert_eq!(ctx.prefix, "");
}

#[test]
fn rejects_second_arg() {
    let content = "<?php\nroute('name', 'param');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("param").unwrap() as u32 + 2;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    assert!(ctx.is_none(), "Second argument should not match");
}

#[test]
fn rejects_non_laravel_function() {
    let content = "<?php\nfoo('bar');\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("bar").unwrap() as u32 + 1;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    assert!(ctx.is_none(), "Non-Laravel function should not match");
}

#[test]
fn detects_config_attribute_with_import() {
    let content =
        "<?php\nuse Illuminate\\Container\\Attributes\\Config;\n#[Config('app.timezone')]\n";
    let line = 2;
    let line_text = content.lines().nth(2).unwrap();
    let col = line_text.find("app.timezone").unwrap() as u32 + 12;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect #[Config()] with verified import");
    assert!(matches!(ctx.kind, StringKeyKind::Config));
    assert_eq!(ctx.prefix, "app.timezone");
}

#[test]
fn rejects_config_attribute_without_import() {
    let content = "<?php\n#[Config('app.timezone')]\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("app.timezone").unwrap() as u32 + 12;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    assert!(
        ctx.is_none(),
        "Should reject #[Config()] without verified import"
    );
}

#[test]
fn unrelated_attribute_does_not_break_detection() {
    let content = "<?php\nclass Foo {\n    #[Override]\n    public function bar(): void {\n        route('');\n    }\n}\n";
    let line = 4;
    let line_text = content.lines().nth(line).unwrap();
    let col = line_text.find("''").unwrap() as u32 + 1;
    let ctx = detect_laravel_string_key_context(content, Position::new(line as u32, col));
    assert!(
        ctx.is_some(),
        "route('') must be detected even when #[Override] exists earlier in the file"
    );
    assert!(matches!(ctx.unwrap().kind, StringKeyKind::Route));
}

#[test]
fn detects_fqn_config_attribute() {
    let content = "<?php\n#[\\Illuminate\\Container\\Attributes\\Config('app.')]\n";
    let line = 1;
    let line_text = content.lines().nth(1).unwrap();
    let col = line_text.find("app.").unwrap() as u32 + 4;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    let ctx = ctx.expect("should detect FQN #[Config()] attribute");
    assert!(matches!(ctx.kind, StringKeyKind::Config));
    assert_eq!(ctx.prefix, "app.");
}

#[test]
fn detects_route_in_module_controller() {
    let content = "<?php\n\
\n\
namespace Acme\\User\\Http\\Controllers;\n\
\n\
use App\\Http\\Controllers\\Abstracts\\BaseController;\n\
use Illuminate\\Http\\RedirectResponse;\n\
use Illuminate\\Http\\Request;\n\
\n\
final class UserPermissionController extends BaseController\n\
{\n\
public function copy(Request $request): RedirectResponse\n\
{\n\
    route('');\n\
\n\
    return to_route('admin::user.permissions.edit', 1);\n\
}\n\
}\n";
    // route('') is on line 12 (0-indexed), cursor at character 15 (between quotes)
    let line = content
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("route('')"))
        .map(|(i, _)| i as u32)
        .expect("should find route('') line");
    let line_text = content.lines().nth(line as usize).unwrap();
    let col = line_text.find("''").unwrap() as u32 + 1;
    let ctx = detect_laravel_string_key_context(content, Position::new(line, col));
    assert!(
        ctx.is_some(),
        "should detect route('') context in module controller at line {}, col {}",
        line,
        col,
    );
    let ctx = ctx.unwrap();
    assert!(matches!(ctx.kind, StringKeyKind::Route));
}

#[test]
fn route_completion_end_to_end() {
    let backend = crate::Backend::new_test();

    let route_uri = "file:///app/routes/web.php";
    let route_content = "<?php\n\
        use Illuminate\\Support\\Facades\\Route;\n\
        Route::get('/home', fn() => 'home')->name('home');\n\
        Route::get('/about', fn() => 'about')->name('about');\n";
    backend.open_files.write().insert(
        route_uri.to_string(),
        std::sync::Arc::new(route_content.to_string()),
    );
    backend.update_ast(route_uri, route_content);

    let test_content = "<?php\nroute('');\n";
    backend.update_ast("file:///app/Http/Controllers/Test.php", test_content);

    let names = backend.cached_route_names();
    assert!(
        names.contains(&"home".to_string()),
        "cached_route_names should contain 'home', got: {:?}",
        names
    );

    let response = backend.try_laravel_string_key_completion(test_content, Position::new(1, 7));
    assert!(
        response.is_some(),
        "try_laravel_string_key_completion should return Some for route('')"
    );
    if let Some(CompletionResponse::CompletionItemList(items)) = response {
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(
            labels.contains(&"home"),
            "completion should include 'home', got: {:?}",
            labels
        );
        assert!(
            labels.contains(&"about"),
            "completion should include 'about', got: {:?}",
            labels
        );
    }
}

/// Concurrent first callers must share one build, not run one each:
/// every enumeration behind these accessors walks the workspace from
/// disk, and the diagnostic pass hits them from all N workers at once.
#[test]
fn concurrent_first_callers_build_the_enumeration_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let backend = crate::Backend::new_test();
    let builds = AtomicUsize::new(0);
    let build_lock = parking_lot::Mutex::new(());

    let results: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..16)
            .map(|_| {
                let backend = &backend;
                let builds = &builds;
                let build_lock = &build_lock;
                scope.spawn(move || {
                    backend.cached_laravel_enumeration(
                        build_lock,
                        |cache| &cache.view_names,
                        |cache| &mut cache.view_names,
                        |_, _| {},
                        || {
                            builds.fetch_add(1, Ordering::SeqCst);
                            // Long enough that an unguarded
                            // check-then-fill has every thread miss.
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            vec!["home".to_string()].into()
                        },
                    )
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    assert_eq!(
        builds.load(Ordering::SeqCst),
        1,
        "the enumeration must be built once and shared, not once per caller"
    );
    for names in &results {
        assert_eq!(&names[..], &["home".to_string()]);
    }
}

/// When the tables read from the route files are kept, and when they are
/// read again.
mod route_tables {
    use std::path::Path;
    use std::sync::Arc;

    use tower_lsp_server::gen_lsp_types::{
        DidChangeWatchedFilesParams, FileChangeType, FileEvent, Uri,
    };

    use crate::Backend;
    use crate::laravel::virtual_members::enumerate_all_routes;
    use crate::test_fixtures::write_file;

    const HOME: &str = "app/Home.php";
    const WEB: &str = "routes/web.php";
    const API: &str = "routes/api.php";
    const PANEL: &str = "Route::get('/panel', fn () => 1)->name('panel.show');";
    const LIST: &str = "Route::get('/list', fn () => 1)->name('api.list');";
    const UPLOADS: &str = "RateLimiter::for('uploads', fn () => null);";

    fn write_routes(root: &Path, path: &str, body: &str) {
        let source = format!(
            "<?php\nuse Illuminate\\Support\\Facades\\RateLimiter;\n\
             use Illuminate\\Support\\Facades\\Route;\n{body}\n"
        );
        write_file(&root.join(path), &source);
    }

    fn unread(files: &[(&str, &str)]) -> (tempfile::TempDir, Backend) {
        let dir = tempfile::tempdir().unwrap();
        for (path, body) in files {
            write_routes(dir.path(), path, body);
        }
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        backend.set_laravel_project(true);
        (dir, backend)
    }

    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Backend) {
        let (dir, backend) = unread(files);
        backend.ensure_workspace_indexed();
        (dir, backend)
    }

    fn uri(root: &Path, path: &str) -> String {
        crate::util::path_to_uri(&root.join(path))
    }

    fn open(backend: &Backend, root: &Path, path: &str, source: &str) {
        let uri = uri(root, path);
        let buffer = Arc::new(source.to_string());
        backend.open_files.write().insert(uri.clone(), buffer);
        backend.update_ast(&uri, source);
    }

    #[test]
    fn a_table_asked_for_while_a_route_file_is_read_again_is_not_kept() {
        let limited = format!("{LIST}\n{UPLOADS}");
        let (dir, backend) = project(&[(WEB, PANEL), (API, &limited)]);
        let api = uri(dir.path(), API);
        backend.clear_file_maps(&api);
        backend.cached_route_names();
        backend.cached_rate_limiters();
        backend.parse_paths_parallel_with_progress(&[(api, dir.path().join(API))], None);
        assert_eq!(backend.cached_route_names()[..], ["api.list", "panel.show"]);
        assert_eq!(backend.cached_rate_limiters().names[..], ["uploads"]);
    }

    /// The build under way has listed the files without the one being read
    /// again, and waits for the provider registrations while it comes back.
    #[test]
    fn a_table_under_way_when_a_route_file_comes_back_is_not_kept() {
        let limited = format!("{LIST}\n{UPLOADS}");
        let (dir, backend) = project(&[(WEB, PANEL), (API, &limited)]);
        let api = uri(dir.path(), API);
        backend.clear_file_maps(&api);
        std::thread::scope(|scope| {
            let registrations = backend.laravel.provider_resources.write();
            scope.spawn(|| backend.cached_rate_limiters());
            while !backend.laravel.string_key_build_locks.routes.is_locked() {
                std::thread::yield_now();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            backend.parse_paths_parallel_with_progress(&[(api, dir.path().join(API))], None);
            drop(registrations);
        });
        assert_eq!(backend.cached_route_names()[..], ["api.list", "panel.show"]);
        assert_eq!(backend.cached_rate_limiters().names[..], ["uploads"]);
    }

    #[test]
    fn a_rate_limiter_of_a_route_file_created_on_disk_is_found() {
        let (dir, backend) = project(&[(WEB, UPLOADS)]);
        assert_eq!(backend.cached_rate_limiters().names[..], ["uploads"]);
        let limit = "RateLimiter::for('downloads', fn () => null);";
        write_routes(dir.path(), API, limit);
        let created = FileEvent {
            uri: Uri::from_file_path(dir.path().join(API)).unwrap(),
            kind: FileChangeType::Created,
        };
        backend.apply_watched_file_changes(
            &DidChangeWatchedFilesParams {
                changes: vec![created],
            },
            dir.path(),
        );
        assert_eq!(
            backend.cached_rate_limiters().names[..],
            ["downloads", "uploads"]
        );
    }

    /// Whether a table read from the route files is kept when `change`
    /// happens while it is being built.
    fn kept_through(backend: &Backend, change: impl FnOnce()) -> bool {
        backend.laravel.string_key_cache.write().forget_routes();
        backend.cached_routes_built_by(|| {
            let routes = Arc::new(enumerate_all_routes(backend));
            change();
            routes
        });
        let cache = backend.laravel.string_key_cache.read();
        cache.routes.get().is_some()
    }

    #[test]
    fn a_table_is_not_kept_when_what_it_reads_changes_under_it() {
        let (dir, backend) = project(&[(WEB, PANEL), ("shop.php", LIST)]);
        let edit = |path: &str, source: &str| open(&backend, dir.path(), path, source);
        let provider = |loaded: &str| {
            format!(
                "<?php\nnamespace App;\nclass Provider\n{{\n    public function boot(): void\n    \
                 {{\n        $this->loadRoutesFrom(__DIR__ . '/../{loaded}.php');\n    }}\n}}\n"
            )
        };
        write_file(&dir.path().join("app/Provider.php"), &provider("shop"));
        let list = "<?php\nreturn [App\\Provider::class];\n";
        write_file(&dir.path().join("bootstrap/providers.php"), list);
        edit("app/Provider.php", &provider("shop"));
        backend.build_laravel_provider_indexes();

        assert!(kept_through(&backend, || edit(HOME, "<?php\n")));
        // Outside `routes/`, but loaded by the provider.
        assert!(!kept_through(&backend, || edit("shop.php", "<?php\n")));
        assert!(!kept_through(&backend, || {
            backend.refresh_all_published_laravel_candidates();
        }));
        let facade = "<?php\nclass Route {}\n";
        assert!(!kept_through(&backend, || edit("app/Route.php", facade)));
        let moved = provider("stock");
        assert!(!kept_through(&backend, || edit("app/Provider.php", &moved)));
        let bare = "<?php\nnamespace App;\nclass Provider {}\n";
        assert!(!kept_through(&backend, || edit("app/Provider.php", bare)));
    }

    /// The rate limiters are read from the route table, so a table that is
    /// not kept takes the limiters built from it along.
    #[test]
    fn rate_limiters_of_a_table_that_is_not_kept_are_not_kept() {
        let (_dir, backend) = project(&[(WEB, UPLOADS)]);
        backend.cached_indexed_enumeration(
            &backend.laravel.string_key_build_locks.rate_limiters,
            |cache| &cache.rate_limiters,
            |cache| &mut cache.rate_limiters,
            |_, _| {},
            || {
                assert!(!kept_through_edit_of_web(&backend));
                Arc::default()
            },
        );
        let cache = backend.laravel.string_key_cache.read();
        assert!(cache.rate_limiters.get().is_none());
    }

    /// [`kept_through`] an edit that only the table's own list of files
    /// ties to it.
    fn kept_through_edit_of_web(backend: &Backend) -> bool {
        kept_through(backend, || {
            let mut cache = backend.laravel.string_key_cache.write();
            let web = crate::util::path_to_uri(&backend.laravel_root().unwrap().join(WEB));
            cache.routes.note_edit(&web);
        })
    }

    /// A package's route files are read by path, so parsing one while a
    /// class of the package is looked up leaves the table alone.
    #[test]
    fn a_table_is_kept_when_a_package_route_file_is_parsed() {
        let (dir, backend) = project(&[(WEB, PANEL)]);
        let vendor = dir.path().join("vendor");
        let prefix = crate::util::dir_uri_prefix(&vendor);
        backend.workspace.vendor_uri_prefixes.lock().push(prefix);
        let routes = backend.cached_routes();
        let file = "vendor/acme/shop/routes/web.php";
        write_routes(dir.path(), file, LIST);
        let parse = |path: &str| {
            let item = (uri(dir.path(), path), dir.path().join(path));
            backend.parse_paths_parallel_with_progress(&[item], None);
        };
        parse(file);
        assert!(Arc::ptr_eq(&routes, &backend.cached_routes()));
        parse(WEB);
        assert!(!Arc::ptr_eq(&routes, &backend.cached_routes()));
    }

    #[test]
    fn a_table_that_waited_for_the_index_is_kept() {
        let (_dir, backend) = unread(&[(WEB, PANEL)]);
        let routes = backend.cached_routes();
        assert!(Arc::ptr_eq(&routes, &backend.cached_routes()));
        let (_dir, backend) = unread(&[(WEB, PANEL)]);
        let limiters = backend.cached_rate_limiters();
        assert!(Arc::ptr_eq(&limiters, &backend.cached_rate_limiters()));
    }

    #[test]
    fn the_tables_are_kept_while_no_route_file_changes() {
        let (dir, backend) = project(&[(WEB, PANEL), (API, LIST)]);
        let routes = backend.cached_routes();
        let limiters = backend.cached_rate_limiters();
        open(&backend, dir.path(), HOME, "<?php\nroute('api.list');\n");
        assert!(Arc::ptr_eq(&routes, &backend.cached_routes()));
        assert!(Arc::ptr_eq(&limiters, &backend.cached_rate_limiters()));
    }
}

/// What becomes of a table when a file changes after its build read it and
/// before the result is stored.
mod tables_under_way {
    use std::sync::Arc;

    use crate::Backend;
    use crate::test_fixtures::write_file;

    struct Project {
        dir: tempfile::TempDir,
        backend: Backend,
    }

    fn project(files: &[(&str, &str)]) -> Project {
        let dir = tempfile::tempdir().unwrap();
        for (path, source) in files {
            write_file(&dir.path().join(path), source);
        }
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        backend.set_laravel_project(true);
        backend.ensure_workspace_indexed();
        Project { dir, backend }
    }

    /// Ask for a table that is not built, with `path` edited to `source`
    /// before the first build to end is stored.
    fn edited_under<T>(
        Project { dir, backend }: &Project,
        (path, source): (&str, &str),
        table: impl Fn(&Backend) -> T,
    ) -> T {
        let path = dir.path().join(path);
        let source = source.to_string();
        let before_store = &backend.laravel.string_key_build_locks.before_store;
        *before_store.lock() = Some(Box::new(move |backend: &Backend| {
            write_file(&path, &source);
            let uri = crate::util::path_to_uri(&path);
            let buffer = Arc::new(source.clone());
            backend.open_files.write().insert(uri.clone(), buffer);
            backend.update_ast(&uri, &source);
        }));
        let built = table(backend);
        assert!(before_store.lock().is_none(), "nothing was built");
        built
    }

    #[test]
    fn config_keys_edited_under_the_build_are_read_again() {
        let project = project(&[("config/shop.php", "<?php return ['old' => 1];")]);
        project.backend.cached_config_trees();
        let edit = "<?php return ['new' => 1];";
        edited_under(&project, ("config/shop.php", edit), |b| {
            b.cached_config_keys()
        });
        let keys = project.backend.cached_config_keys();
        assert!(keys.contains(&"shop.new".to_string()), "{keys:?}");
        assert!(!keys.contains(&"shop.old".to_string()), "{keys:?}");
    }

    #[test]
    fn translations_edited_under_the_build_are_read_again() {
        let project = project(&[("lang/en/shop.php", "<?php return ['old' => 'a'];")]);
        let edit = "<?php return ['new' => 'a'];";
        edited_under(&project, ("lang/en/shop.php", edit), |b| {
            b.cached_trans_keys()
        });
        assert_eq!(project.backend.cached_trans_keys()[..], ["shop.new"]);
    }

    #[test]
    fn an_ability_defined_under_the_build_is_found() {
        let path = "app/Policies/PostPolicy.php";
        let policy = |method: &str| {
            format!(
                "<?php\nnamespace App\\Policies;\nclass PostPolicy {{ \
                 public function {method}($user) {{ return true; }} }}\n"
            )
        };
        let project = project(&[(path, &policy("publish"))]);
        edited_under(&project, (path, &policy("archive")), |b| {
            b.cached_gate_abilities()
        });
        assert_eq!(project.backend.cached_gate_abilities()[..], ["archive"]);
    }

    #[test]
    fn a_validation_rule_registered_under_the_build_is_found() {
        let path = "app/Rules.php";
        let project = project(&[(path, "<?php\n")]);
        let edit = "<?php\nuse Illuminate\\Support\\Facades\\Validator;\n\
                    Validator::extend('sku', fn () => true);\n";
        let before = edited_under(&project, (path, edit), |b| b.cached_validation_rules());
        assert!(!Arc::ptr_eq(
            &before,
            &project.backend.cached_validation_rules()
        ));
    }

    /// Neither a route file nor one the catalog read, so only its content
    /// says that it matters.
    #[test]
    fn a_new_file_registering_a_limiter_under_the_build_drops_the_limiters() {
        let project = project(&[("routes/web.php", "<?php\n")]);
        let edit = "<?php\nuse Illuminate\\Support\\Facades\\RateLimiter;\n\
                    RateLimiter::for('uploads', fn () => null);\n";
        project.backend.cached_routes();
        let before = edited_under(&project, ("app/Limits.php", edit), |b| {
            b.cached_rate_limiters()
        });
        assert!(!Arc::ptr_eq(
            &before,
            &project.backend.cached_rate_limiters()
        ));
    }

    #[test]
    fn view_roots_configured_under_the_build_are_read_again() {
        let config = |dir: &str| format!("<?php return ['paths' => [base_path('{dir}')]];");
        let project = project(&[
            ("config/view.php", &config("old")),
            ("old/a.blade.php", ""),
            ("new/b.blade.php", ""),
        ]);
        // Indexing the templates has read them.
        project
            .backend
            .laravel
            .string_key_cache
            .write()
            .view_roots
            .forget();
        edited_under(&project, ("config/view.php", &config("new")), |b| {
            b.laravel_view_roots()
        });
        let roots = project.backend.laravel_view_roots();
        assert_eq!(roots.len(), 1);
        assert!(roots[0].path.ends_with("new"), "{:?}", roots[0].path);
    }

    const PAGE: &str = "resources/views/page.blade.php";

    #[test]
    fn a_template_created_under_the_build_is_found() {
        let project = project(&[(PAGE, "")]);
        project.backend.laravel_view_roots();
        let added = "resources/views/added.blade.php";
        // The first build to end is the discovery the other two read.
        edited_under(&project, (added, ""), |b| b.blade_block_index());
        assert_eq!(project.backend.cached_view_names()[..], ["added", "page"]);
        let uri = crate::util::path_to_uri(&project.dir.path().join(added));
        assert!(project.backend.blade_block_index().knows(&uri));
    }

    #[test]
    fn a_known_template_edited_under_the_build_keeps_the_discovery() {
        let project = project(&[(PAGE, "")]);
        project.backend.laravel_view_roots();
        let discovery = edited_under(&project, (PAGE, "<p></p>"), |b| b.blade_discovery());
        assert!(Arc::ptr_eq(&discovery, &project.backend.blade_discovery()));
    }

    #[test]
    fn blocks_of_a_template_edited_under_the_build_are_rescanned_in_place() {
        let project = project(&[(PAGE, "@extends('old')")]);
        project.backend.blade_discovery();
        let index = edited_under(&project, (PAGE, "@extends('new')"), |b| {
            b.blade_block_index()
        });
        assert!(Arc::ptr_eq(&index, &project.backend.blade_block_index()));
        let uri = crate::util::path_to_uri(&project.dir.path().join(PAGE));
        assert_eq!(index.extends_of(&uri), ["new"]);
    }

    #[test]
    fn an_unrelated_edit_under_the_build_keeps_the_table() {
        fn kept<T: ?Sized>(project: &Project, table: impl Fn(&Backend) -> Arc<T>) -> bool {
            let edit = ("app/Home.php", "<?php\nroute('home');\n");
            let built = edited_under(project, edit, &table);
            Arc::ptr_eq(&built, &table(&project.backend))
        }
        let project = project(&[(PAGE, ""), ("lang/en/shop.php", "<?php return [];")]);
        project
            .backend
            .laravel
            .string_key_cache
            .write()
            .view_roots
            .forget();
        assert!(kept(&project, |b| b.cached_translations()));
        assert!(kept(&project, |b| b.laravel_view_roots()));
        assert!(kept(&project, |b| b.blade_discovery()));
        assert!(kept(&project, |b| b.blade_block_index()));
        assert!(kept(&project, |b| b.cached_validation_rules()));
        assert!(kept(&project, |b| b.cached_gate_abilities()));
        assert!(kept(&project, |b| b.cached_config_trees()));
    }

    /// Ask for `table` after `path` was edited to `source` and before its
    /// new parse is published, and return it with what is answered once the
    /// parse is.
    fn read_before_the_parse<T>(
        Project { dir, backend }: &Project,
        (path, source): (&str, &str),
        table: impl Fn(&Backend) -> T,
    ) -> (T, T) {
        let path = dir.path().join(path);
        write_file(&path, source);
        let uri = crate::util::path_to_uri(&path);
        backend.refresh_laravel_before_parse(&uri, source);
        let before = table(backend);
        backend.parse_paths_parallel_with_progress(&[(uri, path)], None);
        (before, table(backend))
    }

    fn policy(name: &str, body: &str) -> String {
        format!("<?php\nnamespace App\\Policies;\nclass {name} {{ {body} }}\n")
    }

    const POLICY: &str = "app/Policies/PostPolicy.php";
    const PUBLISH: &str = "public function publish($user) { return true; }";
    const ARCHIVE: &str = "public function archive($user) { return true; }";

    #[test]
    fn abilities_read_before_the_parse_of_a_policy_are_read_again() {
        let project = project(&[(POLICY, &policy("PostPolicy", PUBLISH))]);
        let edit = policy("PostPolicy", ARCHIVE);
        let (before, after) =
            read_before_the_parse(&project, (POLICY, &edit), |b| b.cached_gate_abilities());
        assert_eq!(before[..], ["publish"]);
        assert_eq!(after[..], ["archive"]);
    }

    #[test]
    fn abilities_a_policy_inherits_follow_an_edit_to_the_trait() {
        let path = "app/Policies/Publishes.php";
        let source = |body: &str| policy("x", body).replace("class x", "trait Publishes");
        let project = project(&[
            (POLICY, &policy("PostPolicy", "use Publishes;")),
            (path, &source(PUBLISH)),
        ]);
        let (before, after) = read_before_the_parse(&project, (path, &source(ARCHIVE)), |b| {
            b.cached_gate_abilities()
        });
        assert_eq!(before[..], ["publish"]);
        assert_eq!(after[..], ["archive"]);
    }

    #[test]
    fn abilities_read_before_the_gate_index_is_refreshed_are_read_again() {
        let Project { dir, backend } = project(&[]);
        let uri = crate::util::path_to_uri(&dir.path().join("app/AuthProvider.php"));
        let source = "<?php\nuse Illuminate\\Support\\Facades\\Gate;\n\
                      Gate::define('ship', fn () => true);\n";
        backend.refresh_laravel_before_parse(&uri, source);
        assert!(backend.cached_gate_abilities().is_empty());
        backend.refresh_laravel_after_parse(&uri, source);
        assert_eq!(backend.cached_gate_abilities()[..], ["ship"]);
    }

    const LISTENER: &str = "app/Listeners/Notify.php";

    fn listener(event: &str) -> String {
        format!(
            "<?php\nnamespace App\\Listeners;\nclass Notify {{ \
             public function handle(\\App\\Events\\{event} $event): void {{}} }}\n"
        )
    }

    #[test]
    fn listeners_read_before_the_parse_are_read_again() {
        let project = project(&[(LISTENER, &listener("Placed"))]);
        let edit = listener("Shipped");
        let (before, after) = read_before_the_parse(&project, (LISTENER, &edit), |b| {
            b.cached_discovered_listeners()
        });
        assert!(!Arc::ptr_eq(&before, &after));
    }

    #[test]
    fn components_read_before_the_parse_of_a_renamed_class_are_read_again() {
        let path = "app/View/Components/Alert.php";
        let source =
            |name: &str| format!("<?php\nnamespace App\\View\\Components;\nclass {name} {{}}\n");
        let project = project(&[(path, &source("Alert"))]);
        let (before, after) = read_before_the_parse(&project, (path, &source("Banner")), |b| {
            b.blade_component_fqn("banner")
        });
        assert_eq!(before, None);
        assert_eq!(after.as_deref(), Some("App\\View\\Components\\Banner"));
    }

    const RULE: &str = "<?php\nnamespace App\\Rules;\nclass Sku implements \
                        \\Illuminate\\Contracts\\Validation\\ValidationRule {}\n";

    #[test]
    fn rules_read_before_the_first_parse_of_a_rule_class_are_read_again() {
        let project = project(&[]);
        let (before, after) = read_before_the_parse(&project, ("app/Rules/Sku.php", RULE), |b| {
            b.cached_validation_rules()
        });
        assert!(!Arc::ptr_eq(&before, &after));
    }

    /// Reading a table can wake a dormant file, which publishes the classes
    /// it already had.
    #[test]
    fn publishing_unchanged_classes_keeps_the_tables() {
        let policy = policy("PostPolicy", PUBLISH);
        let listener = listener("Placed");
        let rule = "app/Rules/Sku.php";
        let project = project(&[(POLICY, &policy), (LISTENER, &listener), (rule, RULE)]);
        let backend = &project.backend;
        let abilities = backend.cached_gate_abilities();
        let listeners = backend.cached_discovered_listeners();
        let rules = backend.cached_validation_rules();
        let discovery = backend.blade_discovery();
        let files = [POLICY, LISTENER, rule].map(|path| {
            let path = project.dir.path().join(path);
            (crate::util::path_to_uri(&path), path)
        });
        backend.parse_paths_parallel_with_progress(&files, None);
        assert!(Arc::ptr_eq(&abilities, &backend.cached_gate_abilities()));
        assert!(Arc::ptr_eq(
            &listeners,
            &backend.cached_discovered_listeners()
        ));
        assert!(Arc::ptr_eq(&rules, &backend.cached_validation_rules()));
        assert!(Arc::ptr_eq(&discovery, &backend.blade_discovery()));
    }

    #[test]
    fn a_component_created_or_deleted_on_disk_changes_the_discovery() {
        use tower_lsp_server::gen_lsp_types::FileChangeType;

        let Project { dir, backend } = project(&[]);
        assert_eq!(backend.blade_component_fqn("alert"), None);
        let path = dir.path().join("app/View/Components/Alert.php");
        write_file(
            &path,
            "<?php\nnamespace App\\View\\Components;\nclass Alert {}\n",
        );
        let uri = crate::util::path_to_uri(&path);
        let change = |kind| [(uri.clone(), path.clone(), kind)];
        backend.reindex_files_batch(&change(FileChangeType::Created));
        assert!(backend.blade_component_fqn("alert").is_some());
        std::fs::remove_file(&path).unwrap();
        backend.reindex_files_batch(&change(FileChangeType::Deleted));
        assert_eq!(backend.blade_component_fqn("alert"), None);
    }
}

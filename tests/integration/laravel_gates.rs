//! Tests for Laravel authorization gate and policy strings.
//!
//! An ability registered with `Gate::define()` in a service provider, or
//! declared as a public method of a model's policy, is surfaced wherever the
//! ability appears as a string literal: completion offers it, hover names
//! where it comes from, go-to-definition jumps to the declaration, and an
//! ability that exists nowhere — or that exists but not for the model the
//! check names — is flagged.

use crate::common::message_text;
use crate::common::{
    LARAVEL_SRC_COMPOSER, complete_labels_at_opened, create_initialized_psr4_workspace,
    create_psr4_workspace, definition_locations, goto_definition_at, hover_text_at,
    open_initialized_php, open_php_str, position_after,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const PROVIDERS_PHP: &str = "\
<?php
return [
    App\\Providers\\AuthServiceProvider::class,
];
";

const AUTH_PROVIDER_PHP: &str = "\
<?php
namespace App\\Providers;
use App\\Models\\Video;
use App\\Policies\\LegacyVideoPolicy;
use Illuminate\\Support\\Facades\\Gate;
use Illuminate\\Support\\ServiceProvider;
class AuthServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        Gate::policy(Video::class, LegacyVideoPolicy::class);

        Gate::define('manage-billing', function (User $user, string $plan) {
            return $user->isOwner();
        });
    }
}
";

const POST_PHP: &str = "\
<?php
namespace App\\Models;
use Illuminate\\Database\\Eloquent\\Model;
class Post extends Model {}
";

const VIDEO_PHP: &str = "\
<?php
namespace App\\Models;
use Illuminate\\Database\\Eloquent\\Model;
class Video extends Model {}
";

/// Found by the discovery convention (`App\Models\Post` →
/// `App\Policies\PostPolicy`), with no registration of its own.
const POST_POLICY_PHP: &str = "\
<?php
namespace App\\Policies;
use App\\Models\\Post;
class PostPolicy
{
    public function before($user, $ability) { return null; }
    public function viewAny($user): bool { return true; }
    public function update($user, Post $post): bool { return true; }
    protected function helper(): bool { return true; }
}
";

/// Bound to `App\Models\Video` by an explicit `Gate::policy()` call, so the
/// convention name (`App\Policies\VideoPolicy`) is never consulted.
const VIDEO_POLICY_PHP: &str = "\
<?php
namespace App\\Policies;
class LegacyVideoPolicy
{
    public function publish($user, $video): bool { return true; }
}
";

/// Build a workspace with the provider, both models, both policies, and
/// `src/Consumer.php`.
async fn workspace(consumer: &str) -> (phpantom_lsp::Backend, tempfile::TempDir, String) {
    let (backend, dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", POST_PHP),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let uri = uri.to_string();
    (backend, dir, uri)
}

async fn definition_uris(
    backend: &phpantom_lsp::Backend,
    uri: &str,
    position: Position,
) -> Vec<String> {
    let uri = Uri::parse(uri).unwrap();
    let response = goto_definition_at(backend, &uri, position.line, position.character).await;
    definition_locations(response)
        .into_iter()
        .map(|location| location.uri.to_string())
        .collect()
}

fn ability_diagnostics(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
    diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_ability"))
        .collect()
}

// ─── Completion ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn gate_allows_completes_defined_and_policy_abilities() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let position = position_after(consumer, "allows('");
    let labels = complete_labels_at_opened(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    assert!(
        labels.contains(&"manage-billing".to_string()),
        "should offer the Gate::define() ability, got {labels:?}"
    );
    assert!(
        labels.contains(&"update".to_string()),
        "should offer a policy method, got {labels:?}"
    );
    assert!(
        labels.contains(&"publish".to_string()),
        "should offer the registered policy's method, got {labels:?}"
    );
    assert!(
        !labels.contains(&"before".to_string()),
        "the before() hook is not an ability, got {labels:?}"
    );
    assert!(
        !labels.contains(&"helper".to_string()),
        "a protected policy method is not an ability, got {labels:?}"
    );
}

#[tokio::test]
async fn user_can_and_this_authorize_complete_abilities() {
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('', $post);
        $this->authorize('', $post);
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let position = position_after(consumer, "can('");
    let can_labels = complete_labels_at_opened(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    assert!(
        can_labels.contains(&"update".to_string()),
        "$user->can() should complete abilities, got {can_labels:?}"
    );

    let position = position_after(consumer, "authorize('");
    let authorize_labels = complete_labels_at_opened(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    assert!(
        authorize_labels.contains(&"update".to_string()),
        "$this->authorize() should complete abilities, got {authorize_labels:?}"
    );
}

#[tokio::test]
async fn can_on_an_unrelated_receiver_offers_nothing() {
    // `can()` is far too ordinary a method name to treat every call as an
    // authorization check.
    let consumer = "\
<?php
namespace App;
class Consumer {
    public function go($permissionSet): void {
        $permissionSet->can('');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let position = position_after(consumer, "can('");
    let labels = complete_labels_at_opened(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    assert!(
        !labels.contains(&"manage-billing".to_string()),
        "an unrelated ->can() must not complete abilities, got {labels:?}"
    );
}

// ─── Hover ───────────────────────────────────────────────────────────────────

#[tokio::test]
async fn hover_on_a_defined_ability_shows_its_registration_and_signature() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('manage-billing', 'pro');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let position = position_after(consumer, "allows('mana");
    let hover = hover_text_at(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await
    .expect("an ability should hover");
    assert!(
        hover.contains("Gate::define()"),
        "hover should name the registration, got: {hover}"
    );
    assert!(
        hover.contains("AuthServiceProvider.php"),
        "hover should name the registering file, got: {hover}"
    );
    assert!(
        hover.contains("string $plan"),
        "hover should show the callback signature, got: {hover}"
    );
}

#[tokio::test]
async fn hover_on_a_policy_ability_lists_the_policy_methods() {
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('update', $post);
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let position = position_after(consumer, "can('upd");
    let hover = hover_text_at(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await
    .expect("an ability should hover");
    assert!(
        hover.contains("App\\Policies\\PostPolicy::update"),
        "hover should name the policy method, got: {hover}"
    );
}

// ─── Go to definition ────────────────────────────────────────────────────────

#[tokio::test]
async fn a_defined_ability_resolves_to_its_registration() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('manage-billing', 'pro');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let targets = definition_uris(&backend, &uri, position_after(consumer, "allows('mana")).await;
    assert!(
        targets
            .iter()
            .any(|t| t.ends_with("/Providers/AuthServiceProvider.php")),
        "should offer the Gate::define() site, got {targets:?}"
    );
}

/// A gate whose callback names a class method rather than a closure leads on
/// to that method, in each spelling `Gate::define()` accepts.
#[tokio::test]
async fn a_gate_defined_by_a_policy_method_resolves_to_that_method() {
    for callback in [
        "[PostPolicy::class, 'update']",
        "'App\\\\Policies\\\\PostPolicy@update'",
    ] {
        let provider = format!(
            "\
<?php
namespace App\\Providers;
use App\\Policies\\PostPolicy;
use Illuminate\\Support\\Facades\\Gate;
use Illuminate\\Support\\ServiceProvider;
class AuthServiceProvider extends ServiceProvider
{{
    public function boot(): void
    {{
        Gate::define('edit-post', {callback});
    }}
}}
"
        );
        let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('edit-post');
    }
}
";
        let (backend, _dir, uri) = create_initialized_psr4_workspace(
            LARAVEL_SRC_COMPOSER,
            &[
                ("bootstrap/providers.php", PROVIDERS_PHP),
                ("src/Providers/AuthServiceProvider.php", &provider),
                ("src/Models/Post.php", POST_PHP),
                ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
                ("src/Consumer.php", consumer),
            ],
            "src/Consumer.php",
        )
        .await;

        let position = position_after(consumer, "allows('edi");
        let response = goto_definition_at(&backend, &uri, position.line, position.character).await;
        let locations = definition_locations(response);
        let policy = locations
            .iter()
            .find(|l| l.uri.as_str().ends_with("/Policies/PostPolicy.php"))
            .unwrap_or_else(|| panic!("`{callback}` should lead to the policy, got {locations:?}"));
        let update_line = POST_POLICY_PHP
            .lines()
            .position(|line| line.contains("function update"))
            .unwrap() as u32;
        assert_eq!(
            policy.range.start.line, update_line,
            "`{callback}` should land on the update() method"
        );
        assert!(
            locations.iter().any(|l| l
                .uri
                .as_str()
                .ends_with("/Providers/AuthServiceProvider.php")),
            "the Gate::define() site is still offered, got {locations:?}"
        );

        let hover = hover_text_at(&backend, &uri, position.line, position.character)
            .await
            .expect("an ability should hover");
        assert!(
            hover.contains("Handled by `App\\Policies\\PostPolicy::update("),
            "hover should name the handling method for `{callback}`, got: {hover}"
        );
    }
}

#[tokio::test]
async fn a_policy_ability_resolves_to_the_policy_method() {
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('update', $post);
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let targets = definition_uris(&backend, &uri, position_after(consumer, "can('upd")).await;
    assert!(
        targets
            .iter()
            .any(|t| t.ends_with("/Policies/PostPolicy.php")),
        "should offer the policy method, got {targets:?}"
    );
}

#[tokio::test]
async fn an_ability_inherited_from_a_base_policy_counts() {
    // A policy extending a shared base inherits its abilities, and the
    // inherited method's own offset points into the *base* file — so the jump
    // must land on the base policy, not at that offset in the subclass.
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('restore', $post);
    }
}
";
    let base_policy = "\
<?php
namespace App\\Policies;
class BasePolicy
{
    public function restore($user, $model): bool { return true; }
}
";
    let post_policy = "\
<?php
namespace App\\Policies;
use App\\Models\\Post;
class PostPolicy extends BasePolicy
{
    public function update($user, Post $post): bool { return true; }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", POST_PHP),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Policies/BasePolicy.php", base_policy),
            ("src/Policies/PostPolicy.php", post_policy),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "an inherited ability must not be flagged, got {:?}",
        ability_diagnostics(&diags)
    );

    let targets = definition_uris(&backend, &uri, position_after(consumer, "can('res")).await;
    assert!(
        targets
            .iter()
            .any(|t| t.ends_with("/Policies/BasePolicy.php")),
        "should offer the declaring base policy, got {targets:?}"
    );
    assert!(
        !targets
            .iter()
            .any(|t| t.ends_with("/Policies/PostPolicy.php")),
        "must not point at an offset inside the subclass, got {targets:?}"
    );
}

/// A policy may document an ability with an `@method` tag instead of writing
/// it out.  The tag carries no offset of its own, so the jump lands on the
/// policy's declaration rather than nowhere.
#[tokio::test]
async fn a_documented_ability_resolves_to_its_policy() {
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('archive', $post);
    }
}
";
    let documented_policy = "\
<?php
namespace App\\Policies;
use App\\Models\\Post;
/**
 * @method bool archive($user, Post $post)
 */
class PostPolicy
{
    public function update($user, Post $post): bool { return true; }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", POST_PHP),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Policies/PostPolicy.php", documented_policy),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "a documented ability is still an ability, got {:?}",
        ability_diagnostics(&diags)
    );

    let targets = definition_uris(&backend, &uri, position_after(consumer, "can('arc")).await;
    assert!(
        targets
            .iter()
            .any(|t| t.ends_with("/Policies/PostPolicy.php")),
        "should offer the policy that documents it, got {targets:?}"
    );
}

// ─── Diagnostics ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_unknown_ability_is_flagged() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('manage-billing', 'pro');
        Gate::allows('manage-billling', 'pro');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the typo should be flagged, got {flagged:?}"
    );
    assert!(
        message_text(&flagged[0].message).contains("manage-billling"),
        "message should name the bad ability, got {:?}",
        flagged[0].message
    );
}

#[tokio::test]
async fn an_ability_checked_through_a_nullsafe_call_is_checked_too() {
    // `auth()->user()` is `null` for a guest, so `?->can()` is the usual
    // spelling of the check.
    let consumer = "\
<?php
namespace App;
class Consumer {
    public function go(): void {
        auth()->user()?->can('manage-billing', 'pro');
        auth()->user()?->can('manage-billling', 'pro');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the typo should be flagged, got {flagged:?}"
    );
    assert!(
        message_text(&flagged[0].message).contains("manage-billling"),
        "message should name the bad ability, got {:?}",
        flagged[0].message
    );

    let targets = definition_uris(&backend, &uri, position_after(consumer, "can('mana")).await;
    assert!(
        targets
            .iter()
            .any(|t| t.ends_with("/Providers/AuthServiceProvider.php")),
        "should offer the Gate::define() site, got {targets:?}"
    );
}

#[tokio::test]
async fn an_ability_of_another_model_is_flagged_for_the_model_checked() {
    // `publish` is a real ability — but of `Video`, not `Post`.
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('update', $post);
        $user->can('publish', $post);
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the wrong-model ability should be flagged, got {flagged:?}"
    );
    assert!(
        message_text(&flagged[0].message).contains("publish")
            && message_text(&flagged[0].message).contains("App\\Models\\Post")
            && message_text(&flagged[0].message).contains("PostPolicy"),
        "message should name the ability, the model, and its policy, got {:?}",
        flagged[0].message
    );
}

#[tokio::test]
async fn a_model_class_literal_selects_the_registered_policy() {
    // `Gate::policy()` binds `Video` to `LegacyVideoPolicy`, so `publish` is
    // valid there while `update` (a `Post` ability) is not.
    let consumer = "\
<?php
namespace App;
use App\\Models\\Video;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('publish', Video::class);
        Gate::allows('update', Video::class);
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the ability the video policy lacks should be flagged, got {flagged:?}"
    );
    assert!(
        message_text(&flagged[0].message).contains("update")
            && message_text(&flagged[0].message).contains("LegacyVideoPolicy"),
        "message should name the registered policy, got {:?}",
        flagged[0].message
    );
}

/// Laravel falls back to the policy registered for a parent class, so a
/// subclass of `Video` is checked against `LegacyVideoPolicy`.
#[tokio::test]
async fn a_policy_registered_for_a_model_applies_to_its_subclass() {
    let short_video = "\
<?php
namespace App\\Models;
class ShortVideo extends Video {}
";
    let consumer = "\
<?php
namespace App;
use App\\Models\\ShortVideo;
class Consumer {
    public function go($user, ShortVideo $video): void {
        $user->can('publish', $video);
        $user->can('update', $video);
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", POST_PHP),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Models/ShortVideo.php", short_video),
            ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(flagged.len(), 1, "{flagged:?}");
    let message = message_text(&flagged[0].message);
    assert!(
        message.contains("update") && message.contains("LegacyVideoPolicy"),
        "the parent's policy should judge the subclass, got {message:?}"
    );
}

#[tokio::test]
async fn a_gate_definition_satisfies_a_model_bound_check() {
    // `Gate::define()` abilities are not tied to a model, so checking one
    // against a model is fine.
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('manage-billing', $post);
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "a defined ability must not be flagged, got {:?}",
        ability_diagnostics(&diags)
    );
}

#[tokio::test]
async fn the_gate_define_registration_itself_is_never_flagged() {
    let provider_uri = |dir: &tempfile::TempDir| {
        Uri::from_file_path(dir.path().join("src/Providers/AuthServiceProvider.php"))
            .unwrap()
            .to_string()
    };
    let consumer = "<?php\nnamespace App;\nclass Consumer {}\n";
    let (backend, dir, _uri) = workspace(consumer).await;

    let uri = provider_uri(&dir);
    open_php_str(&backend, &uri, AUTH_PROVIDER_PHP).await;
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, AUTH_PROVIDER_PHP, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "the declaration site declares the ability, got {:?}",
        ability_diagnostics(&diags)
    );
}

/// `Gate::has()` asks whether an ability is registered, so a name it does
/// not find is the answer rather than a mistake.  The string is still a
/// recognised ability span (completion, hover, and go-to-definition all work
/// inside it); it is only left out of the diagnostic.
#[tokio::test]
async fn gate_has_does_not_flag_an_unregistered_ability() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('manage-billling', 'pro');
        Gate::has('manage-billling');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the `allows()` check should be flagged, got {flagged:?}"
    );
    let line = flagged[0].range.start.line;
    assert_eq!(
        line, 5,
        "the flagged line should be the `allows()` call, got line {line}"
    );
}

#[tokio::test]
async fn a_use_policy_attribute_overrides_the_convention() {
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('publish', $post);
    }
}
";
    let post_with_attribute = "\
<?php
namespace App\\Models;
use App\\Policies\\LegacyVideoPolicy;
use Illuminate\\Database\\Eloquent\\Attributes\\UsePolicy;
use Illuminate\\Database\\Eloquent\\Model;
#[UsePolicy(LegacyVideoPolicy::class)]
class Post extends Model {}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", post_with_attribute),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "the attribute binds Post to LegacyVideoPolicy, which declares publish(), got {:?}",
        ability_diagnostics(&diags)
    );
}

#[tokio::test]
async fn the_can_middleware_parameter_is_checked() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Route;
class Consumer {
    public function go(): void {
        Route::middleware('can:update,post');
        Route::middleware('can:updatte,post');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the typo should be flagged, got {flagged:?}"
    );
    assert!(
        message_text(&flagged[0].message).contains("updatte"),
        "message should name the bad ability, got {:?}",
        flagged[0].message
    );
    // The span covers only the ability, not the whole middleware string.
    let line = consumer
        .lines()
        .nth(flagged[0].range.start.line as usize)
        .unwrap();
    assert_eq!(
        &line[flagged[0].range.start.character as usize..flagged[0].range.end.character as usize],
        "updatte"
    );
}

/// The symbol map is rebuilt on a background task, so a diagnostic pass can
/// be handed newer text than the map was built from.  The recorded model is a
/// range into the older text, so it is not read against the newer buffer — the
/// ability falls back to the project-wide check rather than slicing at an
/// offset that now means something else.
#[tokio::test]
async fn a_stale_symbol_map_does_not_resolve_the_checked_model() {
    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
class Consumer {
    public function go($user, Post $post): void {
        $user->can('publish', $post);
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    // `publish` is a Video ability, so against `Post` it is normally flagged.
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert_eq!(ability_diagnostics(&diags).len(), 1);

    // Diagnosing longer text than the map was built from must not read the
    // recorded range, and `publish` does exist somewhere.
    let edited = consumer.replace("public function go", "public function golf");
    assert_ne!(edited.len(), consumer.len());
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, &edited, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "a stale map must not be read against newer text, got {:?}",
        ability_diagnostics(&diags)
    );
}

#[tokio::test]
async fn a_project_with_no_abilities_is_left_alone() {
    // Without any gate registration or policy class the valid set is unknown,
    // not empty, so nothing may be flagged.
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('anything-at-all');
    }
}
";
    let (backend, _dir) =
        create_psr4_workspace(LARAVEL_SRC_COMPOSER, &[("src/Consumer.php", consumer)]);
    let uri = open_initialized_php(&backend, "src/Consumer.php")
        .await
        .to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "an empty ability set means unknown, not invalid, got {:?}",
        ability_diagnostics(&diags)
    );
}

/// A permission package resolves any ability name against rows in the
/// database, so nothing in source names the abilities the application checks.
/// The one hand-written `Gate::define()` and the policy classes still make the
/// enumerated set non-empty, which is exactly why emptiness cannot be the test.
#[tokio::test]
async fn a_permission_package_dependency_leaves_abilities_alone() {
    const PERMISSION_COMPOSER_JSON: &str = r#"{
    "require": { "laravel/framework": "^11.0", "spatie/laravel-permission": "^6.0" },
    "autoload": { "psr-4": { "App\\": "src/" } }
}"#;

    let consumer = "\
<?php
namespace App;
use App\\Models\\Post;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go($user, Post $post): void {
        Gate::allows('dashboard.index');
        $user->can('orders.index');
        $user->can('publish', $post);
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        PERMISSION_COMPOSER_JSON,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", POST_PHP),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "a database-backed permission table makes the ability space open, got {:?}",
        ability_diagnostics(&diags)
    );
}

/// The same reasoning without the package: a project that registers its own
/// `Gate::before()` callback authorizes by rules of its own, so an ability the
/// scan does not recognise proves nothing.
#[tokio::test]
async fn a_gate_before_callback_leaves_abilities_alone() {
    let provider = "\
<?php
namespace App\\Providers;
use Illuminate\\Support\\Facades\\Gate;
use Illuminate\\Support\\ServiceProvider;
class AuthServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        Gate::define('manage-billing', fn ($user) => true);

        Gate::before(function ($user, string $ability) {
            return $user->hasPermissionTo($ability) ?: null;
        });
    }
}
";
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('anything-the-table-grants');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", provider),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    assert!(
        ability_diagnostics(&diags).is_empty(),
        "a Gate::before() callback makes the ability space open, got {:?}",
        ability_diagnostics(&diags)
    );
}

/// The registered-provider list is written by hand, so it may name a class
/// that no longer exists, and two providers may share a file.  Neither may
/// derail the scan or scan the same file twice.
#[tokio::test]
async fn an_odd_provider_list_still_yields_the_abilities() {
    // Both providers live in one file, so the second resolves to a URI the
    // scan has already read.
    let providers = "\
<?php
return [
    App\\Providers\\MissingProvider::class,
    App\\Providers\\AuthServiceProvider::class,
    App\\Providers\\SecondProvider::class,
];
";
    let two_in_one_file = "\
<?php
namespace App\\Providers;
use Illuminate\\Support\\Facades\\Gate;
class AuthServiceProvider
{
    public function boot(): void
    {
        Gate::define('manage-billing', fn ($user) => true);
    }
}
class SecondProvider
{
    public function boot(): void
    {
        Gate::define('manage-tenancy', fn ($user) => true);
    }
}
";
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('manage-billing');
        Gate::allows('manage-tenancy');
        Gate::allows('manage-billling');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", providers),
            ("src/Providers/AuthServiceProvider.php", two_in_one_file),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let uri = uri.to_string();

    // Both files' abilities are indexed, and the file shared by two providers
    // contributed each of its registrations once.
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the typo should be flagged, got {flagged:?}"
    );
    assert!(message_text(&flagged[0].message).contains("manage-billling"));
}

/// A provider file can disappear between being indexed and being scanned — a
/// branch switch mid-session does exactly that.  The class index still names
/// it, so the scan has to cope with the file no longer being readable.
#[tokio::test]
async fn a_provider_deleted_after_indexing_does_not_derail_the_scan() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('manage-billing');
    }
}
";
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", POST_PHP),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
    );
    backend.initialized(InitializedParams {}).await;

    std::fs::remove_file(dir.path().join("src/Providers/AuthServiceProvider.php"))
        .expect("the provider file should be removable");

    // Re-running discovery finds the provider still named by the class index
    // but no longer readable.  The policies remain, so abilities still
    // resolve — the run simply loses the file's own registrations.
    let uri = open_initialized_php(&backend, "src/Consumer.php")
        .await
        .to_string();
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    // Whether `manage-billing` survived the deletion is not the point; that
    // the scan completed and the ability set is still usable is.
    assert!(
        ability_diagnostics(&diags).len() <= 1,
        "the scan should complete rather than derail, got {:?}",
        ability_diagnostics(&diags)
    );
}

/// Analyse `consumer` on its own inside a gate-bearing workspace, and return
/// the process exit code (`0` clean, `1` diagnostics found).
///
/// A `Gate` stub keeps the file free of unrelated diagnostics, and the path
/// filter keeps the provider's own out of the result, so the exit code speaks
/// only to the abilities the consumer checks.
async fn analyse_consumer(consumer: &str) -> i32 {
    let gate_stub = "\
<?php
namespace Illuminate\\Support\\Facades;
class Gate {
    public static function allows($ability, $arguments = []): bool { return true; }
}
";
    let (_backend, dir) = create_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("src/Providers/AuthServiceProvider.php", AUTH_PROVIDER_PHP),
            ("src/Models/Post.php", POST_PHP),
            ("src/Models/Video.php", VIDEO_PHP),
            ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
            ("src/Policies/LegacyVideoPolicy.php", VIDEO_POLICY_PHP),
            ("stubs/Gate.php", gate_stub),
            ("src/Consumer.php", consumer),
        ],
    );

    phpantom_lsp::analyse::run(phpantom_lsp::analyse::AnalyseOptions {
        workspace_root: dir.path().to_path_buf(),
        path_filters: vec![dir.path().join("src/Consumer.php")],
        severity_filter: phpantom_lsp::analyse::SeverityFilter::All,
        code_filter: phpantom_lsp::analyse::CodeFilter::default(),
        use_colour: false,
        output_format: phpantom_lsp::analyse::OutputFormat::Json,
        // Suppresses the progress bar, which has no terminal to draw on here.
        debug: true,
        verbosity: 0,
        // Never the machine's own; the test asserts on the project alone.
        global_config: None,
    })
    .await
}

/// The `analyze` CLI builds the gate index itself rather than inheriting the
/// LSP's, so a project that checks its abilities has to be judged the same way
/// on the command line as it is in the editor.
#[tokio::test]
async fn the_analyze_command_judges_abilities_too() {
    let clean = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go(): void {
        Gate::allows('manage-billing', 'pro');
        Gate::allows('update', 'post');
    }
}
";
    assert_eq!(
        analyse_consumer(clean).await,
        0,
        "a defined ability and a policy method are both valid"
    );

    // The same file with one letter changed is the only difference, so the
    // exit code can only be coming from the ability check.
    let typo = clean.replace("'update'", "'updatte'");
    assert_eq!(
        analyse_consumer(&typo).await,
        1,
        "the typo'd ability should be reported"
    );
}

// ─── Blade ───────────────────────────────────────────────────────────────────

#[tokio::test]
async fn the_can_blade_directive_checks_its_ability() {
    let consumer = "<?php\nnamespace App;\nclass Consumer {}\n";
    let (backend, dir, _uri) = workspace(consumer).await;

    let template = "@can('update', $post)\n  ok\n@endcan\n@can('updatte', $post)\n  no\n@endcan\n";
    let path = dir.path().join("resources/views/post.blade.php");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, template).unwrap();
    let uri = Uri::from_file_path(&path).unwrap().to_string();
    open_php_str(&backend, &uri, template).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, template, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(
        flagged.len(),
        1,
        "only the typo should be flagged, got {flagged:?}"
    );
    assert!(
        message_text(&flagged[0].message).contains("updatte"),
        "message should name the bad ability, got {:?}",
        flagged[0].message
    );
    // The synthetic call the directive lowers to must not leak out as an
    // unknown function.
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("blade_can_directive")),
        "the lowered call must not surface in diagnostics, got {diags:?}"
    );
}

// ─── References ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn find_references_links_every_ability_usage() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Gate;
class Consumer {
    public function go($user): void {
        Gate::allows('manage-billing', 'pro');
        $user->cannot('manage-billing', 'pro');
    }
}
";
    let (backend, _dir, uri) = workspace(consumer).await;

    let references = backend
        .references(ReferenceParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: Uri::parse(&uri).unwrap(),
                },
                position: position_after(consumer, "allows('mana"),
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        })
        .await
        .unwrap()
        .unwrap_or_default();

    let in_consumer = references
        .iter()
        .filter(|location| location.uri.to_string() == uri)
        .count();
    assert_eq!(
        in_consumer, 2,
        "both usages should be found, got {references:?}"
    );
    assert!(
        references
            .iter()
            .any(|location| location.uri.as_str().ends_with("AuthServiceProvider.php")),
        "the Gate::define() declaration should be included, got {references:?}"
    );
}

#[tokio::test]
async fn typed_authorization_checks_follow_the_actor_and_the_policy_subject() {
    let consumer = r#"<?php
namespace App;
use App\Models\Post;
use Illuminate\Contracts\Auth\Access\Authorizable as Actor;
class Customer implements Actor {}
class Other { public function can($abilities, $arguments = []) {} }
class Consumer {
    public function go(?Customer $customer, Actor $member, Other $other, Post $post): void {
        $customer?->can('update', $post);
        $member->canAny(arguments: $post, abilities: array('update', 'publish'));
        $member->cannot('unknown-ability');
        $other->can('update', $post);
        $other->can('unrelated');
        $member->can(arguments: 'wrong-slot');
        $member->canAny(['key' => 'value']);
    }
}
"#;
    let (backend, _dir, uri) = workspace(consumer).await;
    let doc = Uri::parse(&uri).unwrap();

    for (site, expected) in [
        ("$customer?->can('up", true),
        ("abilities: array('up", true),
        ("$member->cannot('", true),
        ("$other->can('up", false),
        ("arguments: '", false),
        ("canAny(['k", false),
        ("'key' => '", false),
    ] {
        let pos = position_after(consumer, site);
        let labels = complete_labels_at_opened(&backend, &doc, pos.line, pos.character).await;
        assert_eq!(
            labels.iter().any(|label| label == "update"),
            expected,
            "{site}: {labels:?}"
        );
    }

    let update = position_after(consumer, "$customer?->can('up");
    let locations = definition_uris(&backend, &uri, update).await;
    assert!(
        locations
            .iter()
            .any(|uri| uri.ends_with("/Policies/PostPolicy.php")),
        "{locations:?}"
    );
    let hover = hover_text_at(&backend, &doc, update.line, update.character)
        .await
        .unwrap();
    assert!(hover.contains("PostPolicy"), "{hover}");
    let other = position_after(consumer, "$other->can('up");
    assert!(definition_uris(&backend, &uri, other).await.is_empty());

    let uses = crate::common::find_references(&backend, &doc, update, false).await;
    let lines: Vec<_> = uses
        .iter()
        .filter(|loc| loc.uri == doc)
        .map(|loc| loc.range.start.line)
        .collect();
    assert_eq!(lines.len(), 2, "{uses:?}");
    assert!(lines.contains(&update.line));
    assert!(lines.contains(&position_after(consumer, "abilities: array('up").line));

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);
    let flagged = ability_diagnostics(&diags);
    assert_eq!(flagged.len(), 2, "{flagged:?}");
    assert!(
        flagged
            .iter()
            .any(|d| message_text(&d.message).contains("unknown-ability"))
    );
    assert!(
        flagged
            .iter()
            .any(|d| message_text(&d.message).contains("publish")
                && message_text(&d.message).contains("PostPolicy"))
    );
}

#[tokio::test]
async fn typed_authorization_rechecks_configured_models_after_an_auth_config_edit() {
    let consumer = r#"<?php
namespace App;
class Member { public function can($abilities) {} }
class Account extends Member {}
class Consumer {
    public function go(Account $actor, Account|Consumer $either, \App\Guest\Member $guest): void {
        $actor->can('typo');
        $either->can('unrelated');
        $guest->can('same-short-name');
    }
}
"#;
    let config = r#"<?php use App\Member as Client;
return ['providers' => ['staff' => ['model' => env('STAFF_MODEL', Client::class)]]];
"#;
    let (backend, dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("config/auth.php", config),
            ("src/Guest/Member.php", r"<?php namespace App\Guest; class Member implements \Illuminate\Contracts\Auth\Authenticatable { public function can($abilities) {} }"),
            ("src/Models/Post.php", POST_PHP),
            ("src/Policies/PostPolicy.php", POST_POLICY_PHP),
            ("src/Consumer.php", consumer),
        ],
        "src/Consumer.php",
    )
    .await;
    let flagged = || {
        let mut diagnostics = Vec::new();
        backend.collect_slow_diagnostics(uri.as_str(), consumer, &mut diagnostics);
        ability_diagnostics(&diagnostics)
            .iter()
            .map(|d| d.range.start.line)
            .collect::<Vec<_>>()
    };
    // A union is an actor when any of its members is.
    assert_eq!(
        flagged(),
        [
            position_after(consumer, "can('typo").line,
            position_after(consumer, "can('unrelated").line
        ]
    );
    let auth_uri = Uri::from_file_path(dir.path().join("config/auth.php")).unwrap();
    open_php_str(&backend, auth_uri.as_str(), "<?php return [];").await;
    assert!(flagged().is_empty());
}

#[tokio::test]
async fn typed_authorization_completes_an_unfinished_ability_list() {
    let source = r"<?php function run(\Illuminate\Contracts\Auth\Access\Authorizable $actor) {
        $actor->canAny(['viewAny', 'upd";
    let (backend, _dir, uri) = workspace(source).await;
    let pos = position_after(source, "'upd");
    let labels = complete_labels_at_opened(
        &backend,
        &Uri::parse(&uri).unwrap(),
        pos.line,
        pos.character,
    )
    .await;
    assert_eq!(labels, ["update"]);
}

#[tokio::test]
async fn a_can_call_outside_laravel_keeps_its_ordinary_string_argument() {
    let source = "<?php namespace App; class Consumer { function run(Consumer $customer) { $customer->can('update'); } }";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        crate::common::APP_PSR4_COMPOSER,
        &[
            ("app/Consumer.php", source),
            ("app/Policies/PostPolicy.php", POST_POLICY_PHP),
        ],
        "app/Consumer.php",
    )
    .await;
    let pos = position_after(source, "can('up");
    assert!(
        definition_uris(&backend, uri.as_str(), pos)
            .await
            .is_empty()
    );
}

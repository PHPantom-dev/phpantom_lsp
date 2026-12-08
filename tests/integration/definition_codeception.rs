//! Go-to-definition on the methods Codeception test metadata names by
//! string.
//!
//! Covers data providers (`#[DataProvider]`), test dependencies
//! (`#[Depends]`, and `@depends` written as a test signature), and the
//! methods a Cest runs around a test or prepares it with (`#[Before]`,
//! `#[After]`, `#[Prepare]`, `@before`, `@after`, `@prepare`), and the
//! actor actions `codecept build` generates into a git-ignored trait.

use crate::common::{
    assert_location, complete_labels_at, create_psr4_workspace, create_test_backend,
    goto_definition_at, line_char_of, open_php,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// Go to definition on the first occurrence of `needle` in `source`,
/// `offset` characters into it.
async fn definition_of(
    backend: &phpantom_lsp::Backend,
    uri: &Uri,
    source: &str,
    needle: &str,
    offset: u32,
) -> Option<DefinitionResponse> {
    let (line, character) = line_char_of(source, needle);
    goto_definition_at(backend, uri, line, character + offset).await
}

const LOGIN_CEST: &str = r#"<?php

declare(strict_types=1);

namespace Tests\Acceptance;

use Codeception\Attribute\After;
use Codeception\Attribute\Before;
use Codeception\Attribute\DataProvider;
use Codeception\Attribute\Depends;
use Codeception\Attribute\Prepare;

final class LoginCest
{
    protected function clearSession($I): void
    {
    }

    #[Before('clearSession')]
    #[DataProvider('invalidCredentialsProvider')]
    public function testInvalidLogin($I, $example): void
    {
    }

    #[Depends('testInvalidLogin')]
    #[After('clearSession', 'logOut')]
    #[Prepare('stubMailer')]
    public function testAccountLockout($I): void
    {
    }

    protected function invalidCredentialsProvider(): array
    {
        return [['user' => 'wrong_user']];
    }

    private function logOut($I): void
    {
    }

    protected function stubMailer(): void
    {
    }
}
"#;

#[tokio::test]
async fn cest_attributes_jump_to_the_methods_they_name() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///LoginCest.php").unwrap();
    open_php(&backend, &uri, LOGIN_CEST).await;

    for (needle, line) in [
        ("#[Before('clearSession')]", 14),
        ("'invalidCredentialsProvider'", 31),
        ("'testInvalidLogin'", 20),
        ("#[After('clearSession'", 14),
        ("'logOut'", 36),
        ("'stubMailer'", 40),
    ] {
        let offset = needle.find('\'').unwrap() as u32 + 2;
        let response = definition_of(&backend, &uri, LOGIN_CEST, needle, offset).await;
        assert_location(
            response.unwrap_or_else(|| panic!("expected a definition for {needle}")),
            &uri,
            line,
        );
    }
}

#[tokio::test]
async fn fully_qualified_cest_attribute_jumps_to_the_method() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///SignupCest.php").unwrap();
    let source = r#"<?php
final class SignupCest
{
    #[\Codeception\Attribute\Before('openForm')]
    public function signUp($I): void {}

    protected function openForm($I): void {}
}
"#;
    open_php(&backend, &uri, source).await;

    let response = definition_of(&backend, &uri, source, "'openForm'", 2).await;
    assert_location(response.expect("expected a definition"), &uri, 6);
}

/// A same-named attribute of the project's own, or PHPUnit's, is not
/// Codeception's.
#[tokio::test]
async fn unrelated_before_attribute_is_left_alone() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///OwnAttributeCest.php").unwrap();
    let source = r#"<?php
use App\Attributes\Before;

final class OwnAttributeCest
{
    #[Before('openForm')]
    public function signUp($I): void {}

    protected function openForm($I): void {}
}
"#;
    open_php(&backend, &uri, source).await;

    let response = definition_of(&backend, &uri, source, "'openForm'", 2).await;
    assert!(
        response.is_none(),
        "expected no definition, got {response:?}"
    );
}

#[tokio::test]
async fn data_provider_in_another_class_jumps_to_that_class() {
    let composer = r#"{"autoload-dev":{"psr-4":{"Tests\\":"tests/"}}}"#;
    let provider = r#"<?php
namespace Tests\Support\Data;

final class Credentials
{
    public static function invalid(): array
    {
        return [['user' => 'wrong_user']];
    }
}
"#;
    let (backend, dir) = create_psr4_workspace(
        composer,
        &[("tests/Support/Data/Credentials.php", provider)],
    );
    let provider_uri =
        Uri::from_file_path(dir.path().join("tests/Support/Data/Credentials.php")).unwrap();
    let uri = Uri::from_file_path(dir.path().join("tests/Acceptance/LoginCest.php")).unwrap();
    let source = r#"<?php
namespace Tests\Acceptance;

use Codeception\Attribute\DataProvider;
use Tests\Support\Data\Credentials;

final class LoginCest
{
    #[DataProvider('Tests\Support\Data\Credentials::invalid')]
    public function invalidLogin($I, $example): void {}

    #[DataProvider(Credentials::class . '::invalid')]
    public function invalidLoginAgain($I, $example): void {}
}
"#;
    open_php(&backend, &uri, source).await;

    // The string spelling names the class by its fully-qualified name, which
    // must not be read relative to the test's own namespace.
    let response = definition_of(&backend, &uri, source, "::invalid')]", 2).await;
    assert_location(response.expect("expected a definition"), &provider_uri, 5);
    let response = definition_of(&backend, &uri, source, "Credentials::invalid')]", 0).await;
    match response.expect("expected a definition of the class") {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, provider_uri);
        }
        other => panic!("expected a single location, got: {other:?}"),
    }

    let response = definition_of(&backend, &uri, source, "'::invalid'", 3).await;
    assert_location(response.expect("expected a definition"), &provider_uri, 5);
}

#[tokio::test]
async fn data_provider_inherited_from_a_base_cest() {
    let composer = r#"{"autoload-dev":{"psr-4":{"Tests\\":"tests/"}}}"#;
    let base = r#"<?php
namespace Tests\Acceptance;

abstract class BaseCest
{
    protected function sharedRows(): array
    {
        return [[1]];
    }
}
"#;
    let (backend, dir) =
        create_psr4_workspace(composer, &[("tests/Acceptance/BaseCest.php", base)]);
    let base_uri = Uri::from_file_path(dir.path().join("tests/Acceptance/BaseCest.php")).unwrap();
    let uri = Uri::from_file_path(dir.path().join("tests/Acceptance/ChildCest.php")).unwrap();
    let source = r#"<?php
namespace Tests\Acceptance;

use Codeception\Attribute\DataProvider;

final class ChildCest extends BaseCest
{
    #[DataProvider('sharedRows')]
    public function rows($I, $example): void {}
}
"#;
    open_php(&backend, &uri, source).await;

    let response = definition_of(&backend, &uri, source, "'sharedRows'", 3).await;
    assert_location(response.expect("expected a definition"), &base_uri, 5);
}

/// Another Cest's test is named by its signature, `Class:test`, written out
/// or built from `Class::class`.
#[tokio::test]
async fn depends_on_another_cest_jumps_to_its_test() {
    let composer = r#"{"autoload-dev":{"psr-4":{"Tests\\":"tests/"}}}"#;
    let signup = r#"<?php
namespace Tests\Acceptance;

final class SignupCest
{
    public function signUp($I): void
    {
    }
}
"#;
    let (backend, dir) =
        create_psr4_workspace(composer, &[("tests/Acceptance/SignupCest.php", signup)]);
    let signup_uri =
        Uri::from_file_path(dir.path().join("tests/Acceptance/SignupCest.php")).unwrap();
    let uri = Uri::from_file_path(dir.path().join("tests/Acceptance/LoginCest.php")).unwrap();
    let source = r#"<?php
namespace Tests\Acceptance;

use Codeception\Attribute\Depends;

final class LoginCest
{
    #[Depends(SignupCest::class . ':signUp')]
    public function logIn($I): void {}

    #[Depends('Tests\Acceptance\SignupCest:signUp')]
    public function logInAgain($I): void {}

    /**
     * @depends Tests\Acceptance\SignupCest:signUp
     */
    public function logInOnceMore($I): void {}
}
"#;
    open_php(&backend, &uri, source).await;

    let response = definition_of(&backend, &uri, source, "':signUp'", 2).await;
    assert_location(response.expect("expected a definition"), &signup_uri, 5);

    let response = definition_of(&backend, &uri, source, "SignupCest:signUp')]", 12).await;
    assert_location(response.expect("expected a definition"), &signup_uri, 5);

    let needle = "@depends Tests\\Acceptance\\SignupCest:signUp";
    let offset = needle.find(':').unwrap() as u32 + 2;
    let response = definition_of(&backend, &uri, source, needle, offset).await;
    assert_location(response.expect("expected a definition"), &signup_uri, 5);
}

#[tokio::test]
async fn hook_annotations_jump_to_the_methods_they_name() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///AnnotatedCest.php").unwrap();
    let source = r#"<?php
final class AnnotatedCest
{
    /**
     * @before openForm
     * @after closeForm
     * @prepare stubMailer
     */
    public function signUp($I): void {}

    protected function openForm($I): void {}

    protected function closeForm($I): void {}

    protected function stubMailer(): void {}
}
"#;
    open_php(&backend, &uri, source).await;

    for (needle, line) in [
        ("@before openForm", 10),
        ("@after closeForm", 12),
        ("@prepare stubMailer", 14),
    ] {
        let offset = needle.find(' ').unwrap() as u32 + 2;
        let response = definition_of(&backend, &uri, source, needle, offset).await;
        assert_location(
            response.unwrap_or_else(|| panic!("expected a definition for {needle}")),
            &uri,
            line,
        );
    }
}

/// PHPUnit's `@before` and `@after` mark the hook they are written on and
/// name nothing, so the line after one must not be read as a method name.
#[tokio::test]
async fn phpunit_hook_annotations_name_nothing() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///HookTest.php").unwrap();
    let source = r#"<?php
final class HookTest
{
    /**
     * @before
     * setUpDatabase is the hook
     */
    public function setUpDatabase(): void {}
}
"#;
    open_php(&backend, &uri, source).await;

    let response = definition_of(&backend, &uri, source, "setUpDatabase is", 2).await;
    assert!(
        response.is_none(),
        "expected no definition, got {response:?}"
    );
}

// ─── Generated actor actions ────────────────────────────────────────────────

/// What `codecept bootstrap --namespace Tests` writes.
const BOOTSTRAP_CONFIG: &str = "namespace: Tests
support_namespace: Support
paths:
    tests: tests
    output: tests/_output
    data: tests/Support/Data
    support: tests/Support
    envs: tests/_envs
actor_suffix: Tester
";

const ACCEPTANCE_TESTER: &str = r#"<?php

declare(strict_types=1);

namespace Tests\Support;

class AcceptanceTester
{
    use _generated\AcceptanceTesterActions;
}
"#;

/// The trait `codecept build` generates, trimmed to one action.
const ACCEPTANCE_TESTER_ACTIONS: &str = r#"<?php  //[STAMP] 0123456789abcdef0123456789abcdef
// phpcs:ignoreFile
namespace Tests\Support\_generated;

trait AcceptanceTesterActions
{
    /**
     * Opens the page for the given relative URI.
     */
    public function amOnPage(string $page): void
    {
    }
}
"#;

const SIGNUP_CEST: &str = r#"<?php

declare(strict_types=1);

namespace Tests\Acceptance;

use Tests\Support\AcceptanceTester;

final class SignupCest
{
    public function signUp(AcceptanceTester $I): void
    {
        $I->amOnPage('/signup');
    }
}
"#;

/// A Codeception 5 project laid out the way `codecept bootstrap` and
/// `codecept build` leave it, with `config` as its `codeception.yml`: the
/// support classes are left to Codeception's own autoloader rather than
/// Composer's, and the actor's actions are in a trait git ignores.
/// Returns the backend, the project and the URI of the open Cest.
async fn codeception_project(
    config: Option<&str>,
) -> (phpantom_lsp::Backend, tempfile::TempDir, Uri) {
    use std::fs;

    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let root = dir.path();
    // `ignore` only honours `.gitignore` inside a git repository.
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(
        root.join("composer.json"),
        r#"{"require-dev":{"codeception/codeception":"^5.0"}}"#,
    )
    .unwrap();
    if let Some(config) = config {
        fs::write(root.join("codeception.yml"), config).unwrap();
    }
    let support = root.join("tests/Support");
    fs::create_dir_all(support.join("_generated")).unwrap();
    fs::write(support.join("_generated/.gitignore"), "*\n!.gitignore\n").unwrap();
    fs::write(
        support.join("_generated/AcceptanceTesterActions.php"),
        ACCEPTANCE_TESTER_ACTIONS,
    )
    .unwrap();
    fs::write(support.join("AcceptanceTester.php"), ACCEPTANCE_TESTER).unwrap();
    let cest = root.join("tests/Acceptance/SignupCest.php");
    fs::create_dir_all(cest.parent().unwrap()).unwrap();
    fs::write(&cest, SIGNUP_CEST).unwrap();

    let backend = phpantom_lsp::Backend::new_test_with_workspace(root.to_path_buf(), Vec::new());
    backend.initialized(InitializedParams {}).await;
    let uri = Uri::from_file_path(&cest).unwrap();
    open_php(&backend, &uri, SIGNUP_CEST).await;
    (backend, dir, uri)
}

#[tokio::test]
async fn generated_actor_actions_resolve_without_composer_autoloading_them() {
    let (backend, dir, uri) = codeception_project(Some(BOOTSTRAP_CONFIG)).await;
    let actions_uri = Uri::from_file_path(
        dir.path()
            .join("tests/Support/_generated/AcceptanceTesterActions.php"),
    )
    .unwrap();

    let response = definition_of(&backend, &uri, SIGNUP_CEST, "amOnPage", 0).await;
    assert_location(
        response.expect("expected a definition of the generated action"),
        &actions_uri,
        9,
    );

    let (line, character) = line_char_of(SIGNUP_CEST, "amOnPage");
    let labels = complete_labels_at(&backend, &uri, SIGNUP_CEST, line, character).await;
    assert!(
        labels.iter().any(|label| label.starts_with("amOnPage")),
        "the generated action should complete, got: {labels:?}"
    );
}

/// Without the configuration nothing says where the support classes are,
/// so the git-ignored trait stays unknown: this pins that the fixture
/// above really hides it from the workspace walk.
#[tokio::test]
async fn generated_actor_actions_need_the_codeception_configuration() {
    let (backend, _dir, uri) = codeception_project(None).await;

    let response = definition_of(&backend, &uri, SIGNUP_CEST, "amOnPage", 0).await;
    assert!(
        response.is_none(),
        "the git-ignored trait should not be indexed, got: {response:?}"
    );
}

/// `codecept build` rewrites the trait when a suite's modules change, and
/// the editor reports the file changed: the actions it declares now are
/// the ones that resolve.
#[tokio::test]
async fn rebuilt_actor_actions_are_read_again() {
    let (backend, dir, uri) = codeception_project(Some(BOOTSTRAP_CONFIG)).await;
    let actions = dir
        .path()
        .join("tests/Support/_generated/AcceptanceTesterActions.php");
    let actions_uri = Uri::from_file_path(&actions).unwrap();
    // Resolved before the rebuild, so the old trait is what was loaded.
    let response = definition_of(&backend, &uri, SIGNUP_CEST, "amOnPage", 0).await;
    assert_location(response.expect("expected a definition"), &actions_uri, 9);

    std::fs::write(
        &actions,
        ACCEPTANCE_TESTER_ACTIONS.replace("amOnPage", "amOnUrl"),
    )
    .unwrap();
    backend
        .did_change_watched_files(DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: actions_uri.clone(),
                kind: FileChangeType::Changed,
            }],
        })
        .await;

    let source = SIGNUP_CEST.replace("amOnPage", "amOnUrl");
    open_php(&backend, &uri, &source).await;
    let response = definition_of(&backend, &uri, &source, "amOnUrl", 0).await;
    assert_location(
        response.expect("expected a definition of the rebuilt action"),
        &actions_uri,
        9,
    );
}

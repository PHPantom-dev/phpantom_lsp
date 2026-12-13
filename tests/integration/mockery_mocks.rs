//! The type of a Mockery mock: the classes its factory's arguments name,
//! whether or not the installed Mockery declares a template for them.

use crate::common::{create_psr4_workspace, hover_on, message_text, open_php};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER_JSON: &str = r#"{
    "autoload": {
        "psr-4": {
            "App\\": "src/",
            "": "stubs/"
        }
    }
}"#;

const LEGACY_MOCK_INTERFACE_PHP: &str = r#"<?php
namespace Mockery;
interface LegacyMockInterface
{
    public function shouldReceive(...$methodNames);
    /** @return static */
    public function makePartial();
}
"#;

const MOCK_INTERFACE_PHP: &str = r#"<?php
namespace Mockery;
interface MockInterface extends LegacyMockInterface
{
    /**
     * @return ($something is string ? Expectation : ($something is list{} ? HigherOrderMessage : self))
     */
    public function allows($something = []);
}
"#;

const HIGHER_ORDER_MESSAGE_PHP: &str = r#"<?php
namespace Mockery;
class HigherOrderMessage
{
    public function __call($method, $args) {}
}
"#;

/// Mockery 1.6.13 on, which declares no template on its factories.
const MOCKERY_PHP: &str = r#"<?php
class Mockery
{
    /**
     * @param  mixed         ...$args
     * @return \Mockery\MockInterface
     */
    public static function mock(...$args) {}

    /**
     * @param  mixed         ...$args
     * @return \Mockery\MockInterface
     */
    public static function spy(...$args) {}

    /**
     * @param  mixed         ...$args
     * @return \Mockery\MockInterface
     */
    public static function namedMock(...$args) {}
}
"#;

/// Mockery 1.5 to 1.6.12, which bind a template from a class-string.
const TEMPLATED_MOCKERY_PHP: &str = r#"<?php
use Mockery\LegacyMockInterface;
use Mockery\MockInterface;
class Mockery
{
    /**
     * @template TMock of object
     * @param array<class-string<TMock>|TMock|Closure(LegacyMockInterface&MockInterface&TMock):LegacyMockInterface&MockInterface&TMock|array<TMock>> $args
     * @return LegacyMockInterface&MockInterface&TMock
     */
    public static function mock(...$args) {}

    /**
     * @template TMock of object
     * @param array<class-string<TMock>|TMock|Closure(LegacyMockInterface&MockInterface&TMock):LegacyMockInterface&MockInterface&TMock|array<TMock>> $args
     * @return LegacyMockInterface&MockInterface&TMock
     */
    public static function spy(...$args) {}

    /**
     * @template TNamedMock
     * @param array<class-string<TNamedMock>|TNamedMock|array<mixed>> $args
     * @return LegacyMockInterface&MockInterface&TNamedMock
     */
    public static function namedMock(...$args) {}
}
"#;

const CONTAINER_PHP: &str = r#"<?php
namespace Mockery;
class Container
{
    /**
     * @param  mixed         ...$args
     * @return MockInterface
     */
    public function mock(...$args) {}
}
"#;

const HELPERS_PHP: &str = r#"<?php
use Mockery\MockInterface;

if (! \function_exists('mock')) {
    /**
     * @param  mixed         ...$args
     * @return MockInterface
     */
    function mock(...$args)
    {
        return Mockery::mock(...$args);
    }
}
"#;

const ORDER_REPOSITORY_PHP: &str = r#"<?php
namespace App;
class OrderRepository
{
    public function findOpen(): array { return []; }
}
"#;

const MAILER_PHP: &str = r#"<?php
namespace App;
interface Mailer
{
    public function send(string $to): bool;
}
"#;

const ORDER_SERVICE_PHP: &str = r#"<?php
namespace App;
class OrderService
{
    public function __construct(OrderRepository $orders) {}
    public static function notify(Mailer $mailer): void {}
}
"#;

async fn workspace(mockery: &str) -> (Backend, tempfile::TempDir) {
    let (backend, dir) = create_psr4_workspace(
        COMPOSER_JSON,
        &[
            (
                "stubs/Mockery/LegacyMockInterface.php",
                LEGACY_MOCK_INTERFACE_PHP,
            ),
            ("stubs/Mockery/MockInterface.php", MOCK_INTERFACE_PHP),
            (
                "stubs/Mockery/HigherOrderMessage.php",
                HIGHER_ORDER_MESSAGE_PHP,
            ),
            ("stubs/Mockery/Container.php", CONTAINER_PHP),
            ("stubs/Mockery.php", mockery),
            ("stubs/helpers.php", HELPERS_PHP),
            ("src/OrderRepository.php", ORDER_REPOSITORY_PHP),
            ("src/Mailer.php", MAILER_PHP),
            ("src/OrderService.php", ORDER_SERVICE_PHP),
        ],
    );
    let helpers = Uri::from_file_path(dir.path().join("stubs/helpers.php")).unwrap();
    open_php(&backend, &helpers, HELPERS_PHP).await;
    (backend, dir)
}

/// A test method whose body is `body`.
fn test_source(body: &str) -> String {
    format!(
        r#"<?php
namespace App\Tests;

use App\Mailer;
use App\OrderRepository;
use App\OrderService;
use Mockery;

final class OrderTest
{{
    public function testIt(Mockery\Container $container): void
    {{
{body}
    }}
}}
"#
    )
}

async fn open_test(backend: &Backend, dir: &tempfile::TempDir, source: &str) -> Uri {
    let uri = Uri::from_file_path(dir.path().join("tests/OrderTest.php")).unwrap();
    open_php(backend, &uri, source).await;
    uri
}

/// The hover on `$mock` after `$mock = {factory_call};`, on either Mockery.
async fn mock_hovers(factory_call: &str) -> [String; 2] {
    let mut hovers = [String::new(), String::new()];
    for (hover, mockery) in hovers.iter_mut().zip([MOCKERY_PHP, TEMPLATED_MOCKERY_PHP]) {
        let (backend, dir) = workspace(mockery).await;
        let source = test_source(&format!(
            "        $mock = {factory_call};\n        $mock->shouldReceive('findOpen');"
        ));
        let uri = open_test(&backend, &dir, &source).await;
        *hover = hover_on(&backend, &uri, &source, "$mock->").await;
    }
    hovers
}

async fn assert_mock_type(factory_call: &str, expected: &str) {
    for hover in mock_hovers(factory_call).await {
        let shown = hover.lines().find_map(|line| line.strip_prefix("$mock = "));
        assert_eq!(shown, Some(expected), "{factory_call}, hover:\n{hover}");
    }
}

#[tokio::test]
async fn a_class_name() {
    assert_mock_type(
        "Mockery::mock(OrderRepository::class)",
        "MockInterface&OrderRepository",
    )
    .await;
}

#[tokio::test]
async fn several_class_names() {
    assert_mock_type(
        "Mockery::mock(OrderRepository::class, Mailer::class)",
        "MockInterface&OrderRepository&Mailer",
    )
    .await;
}

#[tokio::test]
async fn a_string_listing_several_classes() {
    assert_mock_type(
        "Mockery::mock(OrderRepository::class . ', ' . Mailer::class)",
        "MockInterface&OrderRepository&Mailer",
    )
    .await;
}

#[tokio::test]
async fn an_alias_or_overload_prefix() {
    assert_mock_type(
        "Mockery::mock('alias:' . OrderRepository::class)",
        "MockInterface&OrderRepository",
    )
    .await;
    assert_mock_type(
        "Mockery::mock('overload:App\\\\OrderRepository')",
        "MockInterface&OrderRepository",
    )
    .await;
}

#[tokio::test]
async fn a_partial_method_list() {
    assert_mock_type(
        "Mockery::mock(OrderRepository::class . '[findOpen]')",
        "MockInterface&OrderRepository",
    )
    .await;
}

/// An array is the constructor arguments or the expectations, and ends
/// the classes.
#[tokio::test]
async fn names_after_an_array_are_not_classes() {
    assert_mock_type(
        "Mockery::mock(OrderRepository::class, [true], Mailer::class)",
        "MockInterface&OrderRepository",
    )
    .await;
}

#[tokio::test]
async fn a_named_mock_skips_its_name() {
    assert_mock_type(
        "Mockery::namedMock('App\\\\FakeMailer', OrderRepository::class)",
        "MockInterface&OrderRepository",
    )
    .await;
}

#[tokio::test]
async fn a_spy() {
    assert_mock_type(
        "Mockery::spy(OrderRepository::class)",
        "MockInterface&OrderRepository",
    )
    .await;
}

#[tokio::test]
async fn the_mock_helper() {
    assert_mock_type(
        "mock(OrderRepository::class)",
        "MockInterface&OrderRepository",
    )
    .await;
}

#[tokio::test]
async fn a_container_mock() {
    assert_mock_type(
        "$container->mock(OrderRepository::class)",
        "MockInterface&OrderRepository",
    )
    .await;
}

#[tokio::test]
async fn no_class_is_a_bare_mock() {
    assert_mock_type("Mockery::mock()", "MockInterface").await;
}

/// The mock stands in for the class, and the class's methods are checked.
#[tokio::test]
async fn the_mock_is_the_mocked_class() {
    for mockery in [MOCKERY_PHP, TEMPLATED_MOCKERY_PHP] {
        let (backend, dir) = workspace(mockery).await;
        let source = test_source(
            "        $repo = Mockery::mock(OrderRepository::class);\n        new OrderService($repo);\n        $repo->findOpen();\n        $repo->findOpne();\n        $repo->shouldReceive('findOpne');\n        $repo->makePartial()->findOpen();\n        $repo->allows()->findOpen();\n        $both = Mockery::mock(OrderRepository::class . ', ' . Mailer::class);\n        OrderService::notify($both);",
        );
        let uri = open_test(&backend, &dir, &source).await;
        let mut out = Vec::new();
        backend.collect_unknown_member_diagnostics(uri.as_str(), &source, &mut out);
        backend.collect_argument_type_diagnostics(uri.as_str(), &source, &mut out);
        let messages: Vec<String> = out
            .iter()
            .map(|d| message_text(&d.message).to_string())
            .collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(
            messages.iter().all(|m| m.contains("findOpne")),
            "{messages:?}"
        );
    }
}

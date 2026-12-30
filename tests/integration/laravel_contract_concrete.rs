//! Tests for the core Illuminate contract to concrete-class binding.
//!
//! Several Laravel contracts (`Illuminate\Contracts\*` interfaces) are
//! type-hinted throughout application code, but the object bound at runtime
//! is a concrete class that uses the `Macroable` trait (and therefore has a
//! `__call` magic method).  Because the contract declares no `__call`,
//! member access on a contract-typed value used to raise a false
//! "method not found" for anything the concrete resolves dynamically.
//!
//! Injecting the default concrete as a `@mixin` on the contract merges the
//! concrete's members (including `__call`) into the contract, so completion
//! surfaces them and unknown-member diagnostics are suppressed.

use crate::common::create_psr4_workspace;
use crate::common::message_text;
use crate::common::{completion_response, goto_definition_at, open_php};
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER_JSON: &str = r#"{
    "require": { "laravel/framework": "^11.0" },
    "autoload": {
        "psr-4": {
            "App\\": "src/",
            "Illuminate\\Contracts\\View\\": "vendor/illuminate/contracts/View/",
            "Illuminate\\View\\": "vendor/illuminate/view/"
        }
    }
}"#;

/// The `View` contract: no `extends()`, no `__call`.
const CONTRACT_VIEW: &str = "\
<?php
namespace Illuminate\\Contracts\\View;
interface View {
    public function name(): string;
}
";

/// The default concrete `View`: has a `render()` method and the `__call`
/// magic method that `Macroable` provides at runtime.
const CONCRETE_VIEW: &str = "\
<?php
namespace Illuminate\\View;
class View {
    public function render(): string { return ''; }
    public function __call(string $method, array $parameters): mixed { return null; }
}
";

#[tokio::test]
async fn contract_concrete_mixin_merges_members_for_completion() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Contracts\\View\\View;
class Renderer {
    public function handle(View $view): void {
        $view->
    }
}
";
    let (backend, _dir) = create_psr4_workspace(
        COMPOSER_JSON,
        &[
            ("vendor/illuminate/contracts/View/View.php", CONTRACT_VIEW),
            ("vendor/illuminate/view/View.php", CONCRETE_VIEW),
            ("src/Renderer.php", consumer),
        ],
    );

    let uri = Uri::parse("file:///src/Renderer.php").unwrap();
    open_php(&backend, &uri, consumer).await;

    let result = completion_response(&backend, &uri, 5, 15, None).await;

    let items = match result.expect("completion should return results") {
        CompletionResponse::CompletionItemList(items) => items,
        CompletionResponse::CompletionList(list) => list.items,
    };
    let names: Vec<&str> = items
        .iter()
        .filter_map(|i| i.filter_text.as_deref())
        .collect();

    assert!(
        names.contains(&"name"),
        "contract's own method should be present, got: {names:?}"
    );
    assert!(
        names.contains(&"render"),
        "concrete's method should be merged via the contract mixin, got: {names:?}"
    );
}

#[tokio::test]
async fn contract_concrete_mixin_suppresses_unknown_method() {
    // `extends()` is registered as a macro on the concrete at runtime and is
    // dispatched through `__call`.  With the concrete bound as a mixin, the
    // contract inherits `__call`, so calling `extends()` on a contract-typed
    // value must not raise an unknown-member diagnostic.
    let consumer = "\
<?php
namespace App;
use Illuminate\\Contracts\\View\\View;
class Renderer {
    public function handle(View $view): string {
        $view->extends('layouts.default');
        return $view->render();
    }
}
";
    let (backend, _dir) = create_psr4_workspace(
        COMPOSER_JSON,
        &[
            ("vendor/illuminate/contracts/View/View.php", CONTRACT_VIEW),
            ("vendor/illuminate/view/View.php", CONCRETE_VIEW),
            ("src/Renderer.php", consumer),
        ],
    );

    let uri = "file:///src/Renderer.php";
    backend.update_ast(uri, consumer);
    let mut diagnostics = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, consumer, &mut diagnostics);

    let members: Vec<&str> = diagnostics
        .iter()
        .filter(|d| {
            d.code.as_ref().is_some_and(
                |c| matches!(c, Code::String(s) if s == "unknown_member" || s == "unknown_class"),
            )
        })
        .map(|d| message_text(&d.message))
        .collect();

    assert!(
        members.is_empty(),
        "contract-typed value should not raise unknown-member diagnostics once the concrete mixin is bound, got: {members:?}"
    );
}

const CACHE_COMPOSER_JSON: &str = r#"{
    "require": { "laravel/framework": "^11.0" },
    "autoload": {
        "psr-4": {
            "App\\": "src/",
            "Illuminate\\Contracts\\Cache\\": "vendor/illuminate/contracts/Cache/",
            "Illuminate\\Cache\\": "vendor/illuminate/cache/",
            "Illuminate\\Support\\Facades\\": "vendor/illuminate/support/Facades/"
        }
    }
}"#;

const CACHE_CONTRACT: &str = "\
<?php
namespace Illuminate\\Contracts\\Cache;
interface Repository {
    public function pull(string $key): mixed;
}
";

const CACHE_CONCRETE: &str = "\
<?php
namespace Illuminate\\Cache;
class Repository implements \\Illuminate\\Contracts\\Cache\\Repository {
    public function pull(string $key): mixed { return null; }
    public function supportsTags(): bool { return true; }
    public function __call(string $method, array $parameters): mixed { return null; }
}
";

const LOCK_PROVIDER: &str = "\
<?php
namespace Illuminate\\Contracts\\Cache;
interface LockProvider {
    /** @return \\Illuminate\\Contracts\\Cache\\Lock */
    public function lock($name, $seconds = 0, $owner = null);
}
";

const LOCK: &str = "\
<?php
namespace Illuminate\\Contracts\\Cache;
interface Lock {
    public function get(?callable $callback = null): mixed;
}
";

const CACHE_FACADE: &str = "\
<?php
namespace Illuminate\\Support\\Facades;
/**
 * @method static \\Illuminate\\Contracts\\Cache\\Repository store(string|null $name = null)
 */
class Cache {}
";

fn cache_workspace(consumer: &str) -> (phpantom_lsp::Backend, tempfile::TempDir) {
    create_psr4_workspace(
        CACHE_COMPOSER_JSON,
        &[
            (
                "vendor/illuminate/contracts/Cache/Repository.php",
                CACHE_CONTRACT,
            ),
            (
                "vendor/illuminate/contracts/Cache/LockProvider.php",
                LOCK_PROVIDER,
            ),
            ("vendor/illuminate/contracts/Cache/Lock.php", LOCK),
            ("vendor/illuminate/cache/Repository.php", CACHE_CONCRETE),
            ("vendor/illuminate/support/Facades/Cache.php", CACHE_FACADE),
            ("src/Importer.php", consumer),
        ],
    )
}

fn unknown_member_messages(consumer: &str) -> Vec<String> {
    let (backend, _dir) = cache_workspace(consumer);
    let uri = "file:///src/Importer.php";
    backend.update_ast(uri, consumer);
    let mut diagnostics = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, consumer, &mut diagnostics);
    diagnostics
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

/// `Cache::store('redis')` is declared to return the contract, which has no
/// `lock()`: the concrete repository forwards it to the store. The call is a
/// `Lock`, so a method the lock lacks is still reported.
#[test]
fn the_cache_repository_contract_forwards_lock_to_the_store() {
    let messages = unknown_member_messages(
        "\
<?php
namespace App;
use Illuminate\\Contracts\\Cache\\Repository;
use Illuminate\\Support\\Facades\\Cache;
class Importer {
    public function handle(Repository $cache, \\Illuminate\\Cache\\Repository $concrete): void {
        Cache::store('redis')->lock('import', 10)->get();
        $cache->lock('import', 10)->get();
        $cache->pull('import');
        Cache::store('redis')->lock('import', 10)->viaFacade();
        $cache->lock('import', 10)->viaContract();
        $concrete->lock('import', 10)->viaConcrete();
    }
}
",
    );
    assert_eq!(messages.len(), 3, "got: {messages:?}");
    for (message, method) in messages
        .iter()
        .zip(["viaFacade", "viaContract", "viaConcrete"])
    {
        assert!(
            message.contains("Lock") && message.contains(method),
            "expected {method}() to be missing on the lock, got: {messages:?}"
        );
    }
}

/// A project's own implementation of the contract is not the framework's
/// repository, so it has neither its extra methods nor its `__call`.
#[test]
fn an_implementation_of_the_contract_does_not_gain_the_concretes_members() {
    let messages = unknown_member_messages(
        "\
<?php
namespace App;
use Illuminate\\Contracts\\Cache\\Repository;
class ArrayRepository implements Repository {
    public function pull(string $key): mixed { return null; }
}
class Importer {
    public function handle(ArrayRepository $cache): void {
        $cache->pull('import');
        $cache->supportsTags();
        $cache->misspelled();
    }
}
",
    );
    assert_eq!(messages.len(), 2, "got: {messages:?}");
    assert!(messages[0].contains("supportsTags"), "got: {messages:?}");
    assert!(messages[1].contains("misspelled"), "got: {messages:?}");
}

/// Go-to-definition on the forwarded call lands on the lock contract.
#[tokio::test]
async fn definition_of_a_forwarded_lock_is_the_lock_provider() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Contracts\\Cache\\Repository;
class Importer {
    public function handle(Repository $cache): void {
        $cache->lock('import', 10);
    }
}
";
    let (backend, dir) = cache_workspace(consumer);
    let uri = Uri::from_file_path(dir.path().join("src/Importer.php")).unwrap();
    open_php(&backend, &uri, consumer).await;
    let result = goto_definition_at(&backend, &uri, 5, 17).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected one location, got: {result:?}");
    };
    assert!(
        location.uri.as_str().ends_with("Cache/LockProvider.php"),
        "got: {location:?}"
    );
}

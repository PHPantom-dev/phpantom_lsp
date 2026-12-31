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
use crate::common::{
    completion_response, goto_definition_at, line_char_of, open_php, reference_lines,
};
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

const CACHE_CALLER: &str = "\
<?php
namespace App;
use Illuminate\\Contracts\\Cache\\Repository;
class ArrayRepository implements Repository {
    public function pull(string $key): mixed { return null; }
}
class Importer {
    public function handle(Repository $cache, \\Illuminate\\Cache\\Repository $concrete, ArrayRepository $own): void {
        $cache->lock('import');
        $concrete->lock('import');
        $own->lock('import');
        $cache->supportsTags();
        $concrete->supportsTags();
        $own->supportsTags();
        $cache->flash();
        $concrete->flash();
        $own->flash();
    }
}
\\Illuminate\\Cache\\Repository::macro('flash', function (): bool { return true; });
";

/// The lines of the caller a search from the first `needle` in `file` finds.
async fn cache_caller_lines(file: &str, text: &str, needle: &str) -> Vec<u32> {
    let (backend, dir) = cache_workspace(CACHE_CALLER);
    let uri_of = |path: &str| Uri::from_file_path(dir.path().join(path)).unwrap();
    let caller = uri_of("src/Importer.php");
    open_php(&backend, &caller, CACHE_CALLER).await;
    let uri = uri_of(file);
    if uri != caller {
        open_php(&backend, &uri, text).await;
    }
    let (line, character) = line_char_of(text, needle);
    reference_lines(&backend, &uri, Position { line, character })
        .await
        .into_iter()
        .filter(|(found, _)| *found == caller)
        .map(|(_, line)| line)
        .collect()
}

/// A member only the concrete class has is referenced by the calls on the
/// contract, but not by those on another implementation of it.
#[tokio::test]
async fn references_of_a_concretes_member_include_calls_on_the_contract() {
    let provider = "vendor/illuminate/contracts/Cache/LockProvider.php";
    assert_eq!(
        cache_caller_lines(provider, LOCK_PROVIDER, "lock(").await,
        [8, 9]
    );
    let concrete = "vendor/illuminate/cache/Repository.php";
    assert_eq!(
        cache_caller_lines(concrete, CACHE_CONCRETE, "supportsTags").await,
        [11, 12]
    );
}

/// The same search started from a call on the contract finds the same calls.
#[tokio::test]
async fn references_from_a_call_on_the_contract_are_those_of_the_concrete() {
    for (needle, lines) in [("lock(", [8, 9]), ("supportsTags", [11, 12])] {
        assert_eq!(
            cache_caller_lines("src/Importer.php", CACHE_CALLER, needle).await,
            lines,
            "{needle}"
        );
    }
}

/// A macro registered on the concrete class is called on the contract too.
#[tokio::test]
async fn references_of_a_macro_on_the_concrete_include_calls_on_the_contract() {
    for needle in ["flash();", "flash', function"] {
        assert_eq!(
            cache_caller_lines("src/Importer.php", CACHE_CALLER, needle).await,
            [14, 15, 19],
            "{needle}"
        );
    }
}

/// A method the contract declares is the contract's own, so a call on the
/// contract is no use of what the concrete class inherits under that name.
#[tokio::test]
async fn references_leave_out_a_method_the_contract_declares_itself() {
    let base = "\
<?php
namespace Illuminate\\View;
class Base {
    public function name(): string { return ''; }
    public function extra(): string { return ''; }
}
";
    let consumer = "\
<?php
namespace App;
class Renderer {
    public function handle(\\Illuminate\\Contracts\\View\\View $view, \\Illuminate\\View\\View $concrete): void {
        $view->name();
        $concrete->name();
        $view->extra();
        $concrete->extra();
    }
}
";
    let (backend, dir) = create_psr4_workspace(
        COMPOSER_JSON,
        &[
            ("vendor/illuminate/contracts/View/View.php", CONTRACT_VIEW),
            (
                "vendor/illuminate/view/View.php",
                "<?php\nnamespace Illuminate\\View;\nclass View extends Base {}\n",
            ),
            ("vendor/illuminate/view/Base.php", base),
            ("src/Renderer.php", consumer),
        ],
    );
    let uri_of = |path: &str| Uri::from_file_path(dir.path().join(path)).unwrap();
    let caller = uri_of("src/Renderer.php");
    let base_uri = uri_of("vendor/illuminate/view/Base.php");
    open_php(&backend, &caller, consumer).await;
    open_php(&backend, &base_uri, base).await;

    for (needle, expected) in [("name()", vec![5]), ("extra()", vec![6, 7])] {
        let (line, character) = line_char_of(base, needle);
        let lines: Vec<u32> = reference_lines(&backend, &base_uri, Position { line, character })
            .await
            .into_iter()
            .filter(|(uri, _)| *uri == caller)
            .map(|(_, line)| line)
            .collect();
        assert_eq!(lines, expected, "{needle}");
    }
}

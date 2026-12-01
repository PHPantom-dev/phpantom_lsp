//! Integration tests for `@param-immediately-invoked-callable` and
//! `@param-later-invoked-callable`: whether a callback has run by the time
//! the call it was handed to returns, so a write after the call cannot
//! reach what it reads through a by-reference capture, read from the
//! callee wherever it is declared, and what the calls it makes change.

use crate::common::{create_test_backend, create_test_backend_with_full_stubs, hover_last};

/// A function declared in another file that keeps its callback for later
/// may run it after the enclosing function writes the capture again.
#[test]
fn a_later_invoked_function_in_another_file_sees_later_writes() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        r#"<?php
namespace Lib;

/** @param-later-invoked-callable $callback */
function on_shutdown(callable $callback): void {}
"#,
    );
    let content = r#"<?php
namespace App;

use function Lib\on_shutdown;

function run(): void {
    $foo = 1;
    on_shutdown(function () use (&$foo) {
        echo $foo;
    });
    $foo = 'later';
}
"#;
    let text = hover_last(&backend, content, "$foo;\n");
    assert!(
        text.contains("$foo = 1|'later'"),
        "the callback may not have run yet: {text}"
    );
}

/// A function that says nothing runs its callable arguments before it
/// returns, wherever it is declared.
#[test]
fn an_untagged_function_in_another_file_runs_the_callback_first() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        r#"<?php
namespace Lib;

function each_item(callable $callback): void {}
"#,
    );
    let content = r#"<?php
namespace App;

use function Lib\each_item;

function run(): void {
    $foo = 1;
    each_item(function () use (&$foo) {
        echo $foo;
    });
    $foo = 'later';
}
"#;
    let text = hover_last(&backend, content, "$foo;\n");
    assert!(
        text.contains("$foo = 1\n"),
        "the callback ran before the call returned: {text}"
    );
}

/// A method declared in another file that runs its callback before
/// returning has run it before the capture is written again.
#[test]
fn an_immediately_invoked_method_in_another_file_runs_the_callback_first() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        r#"<?php
namespace Lib;

class Db {
    /** @param-immediately-invoked-callable $callback */
    public function transaction(callable $callback): void {}

    /** @param-immediately-invoked-callable $callback */
    public static function locked(callable $callback): void {}
}
"#,
    );
    let content = r#"<?php
namespace App;

use Lib\Db;

function run(Db $db): void {
    $foo = 1;
    $db->transaction(function () use (&$foo) {
        echo $foo;
    });
    $foo = 'later';
}

function run_static(): void {
    $bar = 1;
    Db::locked(function () use (&$bar) {
        echo $bar;
    });
    $bar = 'later';
}
"#;
    let text = hover_last(&backend, content, "$foo;\n");
    assert!(
        text.contains("$foo = 1\n"),
        "an instance call runs the callback before returning: {text}"
    );
    let text = hover_last(&backend, content, "$bar;\n");
    assert!(
        text.contains("$bar = 1\n"),
        "a static call runs the callback before returning: {text}"
    );
}

/// A method `$this` inherits from a parent declared in another file is
/// read from the parent's declaration.
#[test]
fn an_inherited_immediately_invoked_method_runs_the_callback_first() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        r#"<?php
namespace Lib;

class Base {
    /** @param-immediately-invoked-callable $callback */
    public function run(callable $callback): void {}
}
"#,
    );
    let content = r#"<?php
namespace App;

class Service extends \Lib\Base {
    public function go(): void {
        $foo = 1;
        $this->run(function () use (&$foo) {
            echo $foo;
        });
        $foo = 'later';
    }
}
"#;
    let text = hover_last(&backend, content, "$foo;\n");
    assert!(
        text.contains("$foo = 1\n"),
        "the inherited method runs the callback before returning: {text}"
    );
}

/// An override that does not say when it runs the callable keeps the
/// promise of the interface method it implements, declared elsewhere.
#[test]
fn an_override_keeps_the_interface_methods_invocation_tag() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///contract.php",
        r#"<?php
namespace Lib;

interface Transactional {
    /** @param-immediately-invoked-callable $callback */
    public function transaction(callable $callback): void;
}
"#,
    );
    backend.update_ast(
        "file:///db.php",
        r#"<?php
namespace Lib;

class Db implements Transactional {
    public function transaction(callable $callback): void {
        $callback();
    }
}
"#,
    );
    let content = r#"<?php
namespace App;

function run(\Lib\Db $db): void {
    $foo = 1;
    $db->transaction(function () use (&$foo) {
        echo $foo;
    });
    $foo = 'later';
}
"#;
    let text = hover_last(&backend, content, "$foo;\n");
    assert!(
        text.contains("$foo = 1\n"),
        "the implementation runs the callback before returning: {text}"
    );
}

/// The receiver's class is the one the call reaches, not a class in the
/// calling file that happens to share its short name.
#[test]
fn a_same_named_class_in_the_calling_file_is_not_the_receiver() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        r#"<?php
namespace Lib;

class Runner {
    public function run(callable $callback): void {}
}
"#,
    );
    let content = r#"<?php
namespace App;

class Runner {
    /** @param-immediately-invoked-callable $callback */
    public function run(callable $callback): void {}
}

function go(\Lib\Runner $runner): void {
    $foo = 1;
    $runner->run(function () use (&$foo) {
        echo $foo;
    });
    $foo = 'later';
}
"#;
    let text = hover_last(&backend, content, "$foo;\n");
    assert!(
        text.contains("$foo = 1|'later'"),
        "Lib\\Runner::run keeps the callback for later: {text}"
    );
}

/// A `Db` whose methods run their callback before returning, which the
/// tests below reach through receivers other than a variable.
const DB_LIBRARY: &str = r#"<?php
namespace Lib;

class Db {
    /** @param-immediately-invoked-callable $callback */
    public function transaction(callable $callback): void {}

    /** @param-immediately-invoked-callable $callback */
    public static function locked(callable $callback): void {}
}

class Connection {
    public function db(): Db {
        return new Db();
    }
}
"#;

/// A method reached through a property, a chained call or a new object is
/// asked when it runs the callback, the same as one called on a variable.
#[test]
fn a_method_reached_through_any_receiver_runs_the_callback_first() {
    let backend = create_test_backend();
    backend.update_ast("file:///lib.php", DB_LIBRARY);
    let content = r#"<?php
namespace App;

use Lib\Connection;
use Lib\Db;

class Orders {
    public function __construct(private Db $db, private Connection $connection) {}

    public function viaProperty(): void {
        $a = 1;
        $this->db->transaction(function () use (&$a) {
            echo $a;
        });
        $a = 'later';
    }

    public function viaChainedCall(): void {
        $b = 1;
        $this->connection->db()->transaction(function () use (&$b) {
            echo $b;
        });
        $b = 'later';
    }

    public function viaNewObject(): void {
        $c = 1;
        (new Db())->transaction(function () use (&$c) {
            echo $c;
        });
        $c = 'later';
    }
}
"#;
    for (needle, expected, receiver) in [
        ("$a;\n", "$a = 1\n", "a property"),
        ("$b;\n", "$b = 1\n", "a chained call"),
        ("$c;\n", "$c = 1\n", "a new object"),
    ] {
        let text = hover_last(&backend, content, needle);
        assert!(
            text.contains(expected),
            "a method called on {receiver} runs the callback before returning: {text}"
        );
    }
}

/// `$db::locked()` and `$class::locked()` dispatch on the class the
/// value names, so that class is asked when it runs the callback.
#[test]
fn a_static_method_called_through_a_value_runs_the_callback_first() {
    let backend = create_test_backend();
    backend.update_ast("file:///lib.php", DB_LIBRARY);
    let content = r#"<?php
namespace App;

use Lib\Db;

function via_object(Db $db): void {
    $d = 1;
    $db::locked(function () use (&$d) {
        echo $d;
    });
    $d = 'later';
}

function via_class_name(): void {
    $class = Db::class;
    $e = 1;
    $class::locked(function () use (&$e) {
        echo $e;
    });
    $e = 'later';
}
"#;
    for (needle, expected, receiver) in [
        ("$d;\n", "$d = 1\n", "an object"),
        ("$e;\n", "$e = 1\n", "a class name"),
    ] {
        let text = hover_last(&backend, content, needle);
        assert!(
            text.contains(expected),
            "a static call through {receiver} runs the callback before returning: {text}"
        );
    }
}

/// A property's receiver is the class its declaration names, not a class
/// in the calling file that happens to share its short name.
#[test]
fn a_property_receiver_is_the_class_its_declaration_names() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        r#"<?php
namespace Lib;

class Runner {
    /** @param-immediately-invoked-callable $callback */
    public function run(callable $callback): void {}
}
"#,
    );
    let content = r#"<?php
namespace App;

class Runner {
    public function run(callable $callback): void {}
}

class Job {
    public function __construct(private \Lib\Runner $runner) {}

    public function go(): void {
        $foo = 1;
        $this->runner->run(function () use (&$foo) {
            echo $foo;
        });
        $foo = 'later';
    }
}
"#;
    let text = hover_last(&backend, content, "$foo;\n");
    assert!(
        text.contains("$foo = 1\n"),
        "Lib\\Runner::run runs the callback before returning: {text}"
    );
}

/// A callback a method reached through a property runs before returning
/// changes `$this` as if its body were written at the call, so what was
/// known about a property it resets is gone.
#[test]
fn a_callback_run_through_a_property_receiver_forgets_what_it_changes() {
    let backend = create_test_backend();
    backend.update_ast("file:///lib.php", DB_LIBRARY);
    let content = r#"<?php
namespace App;

use Lib\Db;

class Item {}

class Cart {
    private ?Item $item = null;

    public function __construct(private Db $db) {}

    public function checkout(): void {
        if ($this->item === null) {
            return;
        }
        $this->db->transaction(function () {
            $this->clear();
        });
        $item = $this->item;
        $item;
    }

    private function clear(): void {
        $this->item = null;
    }
}
"#;
    let text = hover_last(&backend, content, "$item;");
    assert!(
        text.contains("$item = ?Item\n"),
        "the callback may have cleared the item: {text}"
    );
}

/// A callback a method reached through a property runs before returning
/// has run by the time the enclosing function writes the capture again.
#[test]
fn a_callback_run_through_a_property_receiver_misses_later_writes() {
    let backend = create_test_backend();
    backend.update_ast("file:///lib.php", DB_LIBRARY);
    let content = r#"<?php
namespace App;

use Lib\Db;

class Orders {
    public function __construct(private Db $db) {}

    public function find(): void {
        $foo = 1;
        $this->db->transaction(function () use (&$foo) {
            echo $foo;
        });
        $foo = 'later';
    }
}
"#;
    let text = hover_last(&backend, content, "$foo;\n        });");
    assert!(
        text.contains("$foo = 1\n"),
        "the write after the call cannot reach the callback: {text}"
    );
}

/// Even a callee that runs its callback before returning may run it no
/// times at all, so the capture can still hold what it held before the
/// call.
#[test]
fn a_callback_run_before_returning_may_not_run_at_all() {
    let backend = create_test_backend_with_full_stubs();
    let content = r#"<?php
class Item {}

/** @param list<Item> $items */
function run(array $items): void {
    $last = null;
    array_walk($items, function (Item $item) use (&$last): void {
        $last = $item;
    });
    $last;
}
"#;
    let text = hover_last(&backend, content, "$last;");
    assert!(
        text.contains("$last = null|Item\n"),
        "the array may be empty: {text}"
    );
}

/// The builtins PHPStan's stubs tag `@param-later-invoked-callable` keep
/// their callback for later.
#[test]
fn set_error_handler_keeps_its_callback_for_later() {
    let backend = create_test_backend_with_full_stubs();
    let content = r#"<?php
function run(): void {
    $error = null;
    set_error_handler(function (int $errno) use (&$error) {
        $error = $errno;
        return true;
    });
    $error;
}
"#;
    let text = hover_last(&backend, content, "$error;");
    assert!(
        text.contains("$error = null|int"),
        "the handler only runs once an error is raised: {text}"
    );
}

/// Inside a callback the callee binds to another object
/// (`@param-closure-this`), a call on `$this` is that object's method, so a
/// `void` one forgets what the callback knew about the object's properties.
#[test]
fn a_call_on_a_rebound_this_is_the_bound_class_method() {
    let backend = create_test_backend();
    let content = r#"<?php
namespace App;

abstract class Model {
    public ?string $name = null;

    abstract public function refresh(): void;
}

class Runner {
    /** @param-closure-this Model $callback */
    public function with(\Closure $callback): void {}

    public function run(): void {
        $this->with(function () {
            if ($this->name === null) {
                return;
            }
            $this->refresh();
            $name = $this->name;
            $name;
        });
    }
}
"#;
    let text = hover_last(&backend, content, "$name;");
    assert!(
        text.contains("$name = ?string\n"),
        "`refresh()` may have changed the name: {text}"
    );
}

/// A callback bound to another object that hands a captured object to a
/// method of `$this` changes it the way the bound class's method does.
#[test]
fn a_callback_bound_to_another_object_forgets_what_its_methods_change() {
    let backend = create_test_backend();
    let content = r#"<?php
namespace App;

class Item {
    public ?string $label = null;
}

abstract class Editor {
    abstract public function edit(Item $item): void;
}

class Runner {
    /**
     * @param-closure-this Editor $callback
     * @param-immediately-invoked-callable $callback
     */
    public function with(\Closure $callback) {}

    public function run(Item $item): void {
        if ($item->label === null) {
            return;
        }
        $this->with(function () use ($item) {
            $this->edit($item);
        });
        $label = $item->label;
        $label;
    }
}
"#;
    let text = hover_last(&backend, content, "$label;");
    assert!(
        text.contains("$label = ?string\n"),
        "`Editor::edit()` may have changed the item: {text}"
    );
}

/// A callback the callee binds to the very object it was called on
/// (`@param-closure-this $this`) runs on the caller's own `$this`.  The
/// callee declares no return type, so the call alone changes nothing.
#[test]
fn a_callback_bound_to_the_callers_own_this_forgets_what_it_changes() {
    let backend = create_test_backend();
    let content = r#"<?php
namespace App;

class Cart {
    public ?string $coupon = null;

    /**
     * @param-closure-this $this $callback
     * @param-immediately-invoked-callable $callback
     */
    public function tap(\Closure $callback) {}

    public function clear(): void {
        $this->coupon = null;
    }

    public function checkout(): void {
        if ($this->coupon === null) {
            return;
        }
        $this->tap(function () {
            $this->clear();
        });
        $coupon = $this->coupon;
        $coupon;
    }
}
"#;
    let text = hover_last(&backend, content, "$coupon;");
    assert!(
        text.contains("$coupon = ?string\n"),
        "`clear()` ran on the cart itself: {text}"
    );
}

/// A callback held in a variable is bound by the callee the same way as one
/// written in the call, so its calls on `$this` do not reach the caller's.
/// The callees declare no return type, so the calls alone change nothing.
#[test]
fn a_stored_callback_bound_to_another_object_keeps_the_callers_this() {
    let backend = create_test_backend();
    let content = r#"<?php
namespace App;

class Model {
    public function refresh(): void {}
}

class Runner {
    public ?string $status = null;

    /**
     * @param-closure-this Model $callback
     * @param-immediately-invoked-callable $callback
     */
    public function with(\Closure $callback) {}

    /** @param-immediately-invoked-callable $callback */
    public function now(\Closure $callback) {}

    public function refresh(): void {}

    public function run(): void {
        if ($this->status === null) {
            return;
        }
        $callback = function () {
            $this->refresh();
        };
        $this->with($callback);
        $bound = $this->status;
        $bound;
        $this->now($callback);
        $unbound = $this->status;
        $unbound;
    }
}
"#;
    let text = hover_last(&backend, content, "$bound;");
    assert!(
        text.contains("$bound = string\n"),
        "the callback ran on a `Model`, not on the runner: {text}"
    );
    let text = hover_last(&backend, content, "$unbound;");
    assert!(
        text.contains("$unbound = ?string\n"),
        "unbound, the callback ran on the runner: {text}"
    );
}

/// A callback bound to another object still clears the stat cache it shares
/// with the caller, whatever it captures.
#[test]
fn a_callback_bound_to_another_object_clears_the_callers_stat_cache() {
    let backend = create_test_backend_with_full_stubs();
    let content = r#"<?php
namespace App;

class Model {}

class Runner {
    /**
     * @param-closure-this Model $callback
     * @param-immediately-invoked-callable $callback
     */
    public function with(\Closure $callback) {}

    public function run(string $path): void {
        if (!file_exists($path)) {
            return;
        }
        $before = file_exists($path);
        $before;
        $this->with(function () {
            unlink('/tmp/lock');
        });
        $after = file_exists($path);
        $after;
    }
}
"#;
    let text = hover_last(&backend, content, "$before;");
    assert!(
        text.contains("$before = true\n"),
        "the check is remembered until the cache is cleared: {text}"
    );
    let text = hover_last(&backend, content, "$after;");
    assert!(
        text.contains("$after = bool\n"),
        "`unlink()` cleared the stat cache: {text}"
    );
}

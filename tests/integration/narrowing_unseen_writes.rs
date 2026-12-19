//! Writes that happen away from the code holding a narrowed value: in a
//! closure body run by a call, through a by-reference capture, or through
//! another key of the same array.
//!
//! Each case is one where the walker used to keep the narrowing in place
//! after the write, so the type read afterwards was wrong rather than
//! loose. A kept narrowing hides an error the code really has, and a write
//! applied to a name that no longer reads it reports one it does not, so
//! the argument and return-type diagnostics are what these assert on.
use crate::common::message_text;

use crate::common::create_test_backend;
use tower_lsp_server::gen_lsp_types::*;

fn type_diagnostics(php: &str) -> Vec<String> {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri, php, &mut out);
    out.iter()
        .filter(|d| {
            d.code.as_ref().is_some_and(|c| {
                matches!(c, Code::String(s)
                    if s == "type_mismatch_argument" || s == "type_mismatch_return")
            })
        })
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

fn assert_no_type_errors(php: &str) {
    let messages = type_diagnostics(php);
    assert!(
        messages.is_empty(),
        "expected no type errors, got: {messages:?}"
    );
}

fn assert_type_error(php: &str) {
    let messages = type_diagnostics(php);
    assert_eq!(
        messages.len(),
        1,
        "expected exactly one type error, got: {messages:?}"
    );
}

// ─── Closures run later ─────────────────────────────────────────────────────

#[test]
fn a_by_reference_capture_of_this_writes_this() {
    assert_type_error(
        r#"<?php
class Foo {}
class Holder {
    public ?Foo $foo = null;
    public function take(Foo $foo): void {}
    public function run(): void {
        $this->foo = new Foo();
        $self = $this;
        $reset = static function () use (&$self): void {
            $self->foo = null;
        };
        $reset();
        $this->take($this->foo);
    }
}
"#,
    );
}

#[test]
fn a_closure_kept_for_later_reads_the_declared_property() {
    assert_type_error(
        r#"<?php
class Ident {}
class Expr {}
class Call { public Ident|Expr $name; }
function take(Ident $name): void {}
function run(Call $call): void {
    if ($call->name instanceof Ident) {
        $later = function () use ($call): void {
            take($call->name);
        };
    }
}
"#,
    );
}

#[test]
fn a_closure_kept_by_a_method_reads_the_declared_this_property() {
    assert_type_error(
        r#"<?php
class Foo {}
class Invoker {
    public function keep(callable $callback): void {}
}
class Test {
    private ?Foo $foo = null;
    private function take(Foo $foo): void {}
    public function setUp(Invoker $invoker): void {
        $this->foo = new Foo();
        $invoker->keep(function (): void {
            $this->take($this->foo);
        });
    }
}
"#,
    );
}

// ─── By-reference captures that no longer share a value ─────────────────────

#[test]
fn a_reference_rebinding_detaches_the_capture() {
    assert_no_type_errors(
        r#"<?php
function take(int $x): void {}
function run(): void {
    $x = 1;
    $y = 2;
    $c = function () use (&$x): void {
        $x = 'a';
    };
    $x = &$y;
    $c();
    take($x);
}
"#,
    );
}

#[test]
fn a_by_reference_foreach_detaches_the_capture() {
    assert_no_type_errors(
        r#"<?php
function take(int $x): void {}
/** @param non-empty-list<int> $list */
function run(array $list): void {
    $x = 1;
    $c = function () use (&$x): void {
        $x = 'a';
    };
    foreach ($list as &$x) {
    }
    $c();
    take($x);
}
"#,
    );
}

#[test]
fn a_by_reference_destructuring_detaches_the_capture() {
    assert_no_type_errors(
        r#"<?php
function take(int $x): void {}
/** @param array{int} $list */
function run(array $list): void {
    $x = 1;
    $c = function () use (&$x): void {
        $x = 'a';
    };
    [&$x] = $list;
    $c();
    take($x);
}
"#,
    );
}

#[test]
fn a_closure_passed_by_value_still_runs_when_called() {
    assert_no_type_errors(
        r#"<?php
function keep(callable $cb): void {}
function take(string $x): void {}
function run(): void {
    $x = 1;
    $c = function () use (&$x): void {
        $x = 'a';
    };
    keep($c);
    $x = 2;
    $c();
    take($x);
}
"#,
    );
}

#[test]
fn a_catch_sees_what_the_closure_wrote_before_it_threw() {
    assert_type_error(
        r#"<?php
class Before {}
class Partway {}
class After {}
function mayThrow(): void {
    if (rand(0, 1)) {
        throw new \Exception();
    }
}
function take(Before|After $x): void {}
function run(): void {
    $x = new Before();
    $c = function () use (&$x): void {
        $x = new Partway();
        mayThrow();
        $x = new After();
    };
    try {
        $c();
    } catch (\Exception $e) {
        take($x);
    }
}
"#,
    );
}

// ─── Writes through another key ─────────────────────────────────────────────

#[test]
fn a_write_through_a_key_that_may_be_the_same_reaches_the_offset() {
    assert_type_error(
        r#"<?php
function take(int|string $v): void {}
/**
 * @param array{foo: ?string, bar: int} $a
 * @param "foo"|"bar" $k
 */
function run(array $a, string $k): void {
    if ($a[$k] !== null) {
        $a["foo"] = null;
        take($a[$k]);
    }
}
"#,
    );
}

#[test]
fn an_array_literal_reference_keeps_the_capture_attached() {
    assert_no_type_errors(
        r#"<?php
function take(string $x): void {}
function run(): void {
    $x = 1;
    $c = function () use (&$x): void {
        $x = 'a';
    };
    $a = [&$x];
    $c();
    take($x);
}
"#,
    );
}

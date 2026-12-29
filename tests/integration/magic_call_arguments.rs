//! What a call answered by `__call()` / `__callStatic()` hands the handler:
//! the method name as written, then the call's arguments as one array.

use crate::common::{collect_diagnostics_with, create_test_backend, message_text};
use phpantom_lsp::Backend;

/// The type each `takesNothing()` argument in `php` is reported to have.
fn argument_types(php: &str) -> Vec<String> {
    let php = format!(
        "{php}\nfunction takesNothing(Unrelated $value): void {{}}\nclass Unrelated {{}}\n"
    );
    collect_diagnostics_with(
        &create_test_backend(),
        &php,
        Backend::collect_slow_diagnostics,
    )
    .into_iter()
    .filter_map(|d| {
        message_text(&d.message)
            .rsplit_once("got ")
            .map(|(_, ty)| ty.to_string())
    })
    .collect()
}

/// The declared condition reads the method name, not the first argument.
#[test]
fn a_condition_on_the_name_is_decided_by_the_method_called() {
    let php = r#"<?php
class Dynamic {
    /** @return ($name is 'a' ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
    /** @return ($name is 'a' ? int : string) */
    public static function __callStatic(string $name, array $args): mixed { return 1; }
}
function run(Dynamic $d): void {
    $first = $d->a('b');
    takesNothing($first);
    $second = $d->b('a');
    takesNothing($second);
    $bare = $d->a();
    takesNothing($bare);
    takesNothing($d->a('b'));
    takesNothing($d->b('a'));
    $static = Dynamic::a('b');
    takesNothing($static);
    $other = Dynamic::b('a');
    takesNothing($other);
    takesNothing(Dynamic::a('b'));
    takesNothing(Dynamic::b('a'));
}
"#;
    assert_eq!(
        argument_types(php),
        [
            "int", "string", "int", "int", "string", "int", "string", "int", "string"
        ]
    );
}

/// A handler called by its own name gets its arguments as they are written.
#[test]
fn a_handler_called_directly_keeps_its_own_arguments() {
    let php = r#"<?php
class Dynamic {
    /** @return ($name is 'a' ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
}
function run(Dynamic $d): void {
    $first = $d->__call('a', ['b']);
    takesNothing($first);
    $second = $d->__call('b', ['a']);
    takesNothing($second);
}
"#;
    assert_eq!(argument_types(php), ["int", "string"]);
}

/// The arguments arrive as an array, keyed by name where they are named.
#[test]
fn a_condition_on_the_arguments_reads_them_as_one_array() {
    let php = r#"<?php
class Dynamic {
    /** @return ($args is array{} ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
}
class Numbers {
    /** @return ($args is list<int> ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
}
class Named {
    /** @return ($args is array{id: int} ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
}
function run(Dynamic $d, Numbers $l, Named $n): void {
    $none = $d->a();
    takesNothing($none);
    $some = $d->a('b', 2);
    takesNothing($some);
    $numbers = $l->a(1, 2);
    takesNothing($numbers);
    $strings = $l->a('b', 'c');
    takesNothing($strings);
    $named = $n->a(id: 1);
    takesNothing($named);
    $positional = $n->a(1);
    takesNothing($positional);
}
"#;
    assert_eq!(
        argument_types(php),
        ["int", "string", "int", "string", "int", "string"]
    );
}

/// A method the call site cannot see is answered by the handler too.
#[test]
fn a_hidden_method_hands_its_name_to_the_handler() {
    let php = r#"<?php
class Dynamic {
    /** @return ($name is 'a' ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
    /** @return ($name is 'c' ? int : string) */
    public static function __callStatic(string $name, array $args): mixed { return 1; }
    private function a(string $x): array { return []; }
    private function b(string $x): array { return []; }
    private static function c(string $x): array { return []; }
}
function run(Dynamic $d): void {
    $first = $d->a('b');
    takesNothing($first);
    $second = $d->b('a');
    takesNothing($second);
    takesNothing($d->a('b'));
    takesNothing($d->b('a'));
    $static = Dynamic::c('b');
    takesNothing($static);
    takesNothing(Dynamic::c('b'));
}
"#;
    assert_eq!(
        argument_types(php),
        ["int", "string", "int", "string", "int", "int"]
    );
}

/// The handler's templates are bound by what PHP hands it.
#[test]
fn the_handlers_templates_are_bound_by_the_name_and_the_array() {
    let php = r#"<?php
class Dynamic {
    /**
     * @template T
     * @param list<T> $args
     * @return T
     */
    public function __call(string $name, array $args): mixed { return $args[0]; }
    private function hidden(): array { return []; }
}
class Item {}
function run(Dynamic $d, Item $date): void {
    $first = $d->a($date);
    takesNothing($first);
    $second = $d->hidden($date);
    takesNothing($second);
    takesNothing($d->a($date));
    takesNothing($d->hidden($date));
}
"#;
    assert_eq!(argument_types(php), ["Item", "Item", "Item", "Item"]);
}

/// A chain continues on the class the called name selects.
#[test]
fn a_chain_continues_on_the_class_the_name_selects() {
    let php = r#"<?php
class Apple { public function peel(): int { return 1; } }
class Pear { public function slice(): string { return ''; } }
class Dynamic {
    /** @return ($name is 'apple' ? Apple : Pear) */
    public function __call(string $name, array $args): object { return new Apple(); }
}
function run(Dynamic $d): void {
    takesNothing($d->apple('pear')->peel());
    takesNothing($d->pear('apple')->slice());
}
"#;
    assert_eq!(argument_types(php), ["int", "string"]);
}

/// A method named by a value hands the handler that value.
#[test]
fn a_method_named_by_a_variable_hands_over_its_value() {
    let php = r#"<?php
class Dynamic {
    /** @return ($name is 'a' ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
}
function run(Dynamic $d): void {
    $name = 'a';
    takesNothing($d->$name('b'));
    takesNothing($d->a(...)('b'));
    takesNothing($d->b(...)('a'));
}
"#;
    assert_eq!(argument_types(php), ["int", "int", "string"]);
}

/// The arguments of a first-class callable are not known, not absent.
#[test]
fn a_first_class_callable_does_not_bind_templates_to_an_empty_array() {
    let php = r#"<?php
class Dynamic {
    /**
     * @template T of array
     * @param T $args
     * @return T
     */
    public function __call(string $name, array $args): mixed { return $args; }
}
function run(Dynamic $d): void {
    takesNothing($d->a(...)('b'));
    $callable = $d->a(...);
    takesNothing($callable('b'));
}
"#;
    assert_eq!(argument_types(php), ["list{'b'}", "array"]);
}

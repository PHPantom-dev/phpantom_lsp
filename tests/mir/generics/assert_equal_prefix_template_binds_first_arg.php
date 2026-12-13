<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/assert_equal_prefix_template_binds_first_arg.phpt. See README.md.
//
// `@psalm-assert =T $actual` and `@phpstan-assert =T $actual` bind T from
// the argument bound to `$expected`, across static, instance, named-arg and
// variable-argument calls.

namespace Vendor;

use function PHPStan\Testing\assertType;

class Guard {
    /**
     * @template Expected
     * @param Expected $expected
     * @param mixed $actual
     * @psalm-assert =Expected $actual
     */
    public static function same(mixed $expected, mixed $actual): void {}

    /**
     * @template Expected
     * @param Expected $expected
     * @param mixed $actual
     * @phpstan-assert =Expected $actual
     */
    public function sameInstance(mixed $expected, mixed $actual): void {}
}

class Box {}

function takesInt(int $i): void {}

function staticLiteral(mixed $v): void {
    Guard::same(5, $v);
    takesInt($v);
    assertType('5', $v);
    echo "ok";
}

function staticString(mixed $v): void {
    Guard::same('a', $v);
    assertType("'a'", $v);
    echo "ok";
}

function staticNamedArgs(mixed $v): void {
    Guard::same(actual: $v, expected: 5);
    assertType('5', $v);
    echo "ok";
}

function staticVariableArg(int $expected, mixed $v): void {
    Guard::same($expected, $v);
    assertType('int', $v);
    echo "ok";
}

function staticObjectArg(Box $expected, mixed $v): void {
    Guard::same($expected, $v);
    assertType('Vendor\\Box', $v);
    echo "ok";
}

function instanceCall(Guard $g, mixed $v): void {
    $g->sameInstance(5, $v);
    takesInt($v);
    assertType('5', $v);
    echo "ok";
}

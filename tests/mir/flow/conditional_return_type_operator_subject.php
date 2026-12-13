<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/conditional_return_type_operator_subject.phpt. See README.md.
//
// A nested conditional tested on `value-of<T>` takes the union of its
// branches instead of being read as a class name.

namespace MirConditionalReturnTypeOperatorSubject;

use function PHPStan\Testing\assertType;

/**
 * @template T
 * @param T $value
 * @return (T is string ? string : (T is array ? array<key-of<T>, (value-of<T> is string ? string : value-of<T>)> : T))
 */
function slash(mixed $value): mixed { return $value; }

/** @param array<string, mixed> $row */
function f(array $row): array {
    $a = slash($row);
    assertType('array<string, mixed>', $a); // SKIP A union with `mixed` from a conditional return type is not collapsed (PHPantom gives `array<string, string|mixed>`)
    echo 1;
    $b = slash(['a' => 'x', 'b' => 1]);
    assertType('array<"a"|"b", string|1>', $b);
    echo 1;
    return [$a, $b];
}

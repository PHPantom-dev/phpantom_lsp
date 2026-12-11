<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/issue_1794.php. Each `return` Mago checks
// against the declared `@return` became an assertType(). See README.md.
namespace MagoArrayFilterPredicates;

use function PHPStan\Testing\assertType;

final class A {}

final class B {}

function is_a_instance(A|B $ab): bool
{
    return $ab instanceof A;
}

class Predicate
{
    public function isInt(mixed $v): bool
    {
        return is_int($v);
    }

    public function isPresent(?A $a): bool
    {
        return $a !== null;
    }
}

/**
 * @param array<int, A|B> $abIn
 * @param array<int, int|string> $values
 * @param array<int, ?A> $items
 */
function filters(array $abIn, array $values, array $items): void
{
    assertType('array<int, MagoArrayFilterPredicates\A>', array_filter($abIn, fn(A|B $ab): bool => $ab instanceof A));
    assertType('array<int, MagoArrayFilterPredicates\B>', array_filter($abIn, fn(A|B $ab): bool => !$ab instanceof A));
    assertType('array<int, int>', array_filter($values, fn(int|string $v): bool => is_int($v)));
    assertType('array<int, string>', array_filter($values, fn(int|string $v): bool => is_string($v)));
    assertType('array<int, MagoArrayFilterPredicates\A>', array_filter($items, fn(?A $a): bool => $a !== null));
    assertType('array<int, MagoArrayFilterPredicates\A>', array_filter($items, function (?A $a): bool {
        return $a !== null;
    }));

    assertType('array<int, MagoArrayFilterPredicates\A>', array_filter($abIn, is_a_instance(...))); // SKIP `array_filter()` does not read the guard a named function or method passed as a first-class callable returns
    $p = new Predicate();
    assertType('array<int, int>', array_filter($values, $p->isInt(...))); // SKIP `array_filter()` does not read the guard a named function or method passed as a first-class callable returns
    assertType('array<int, MagoArrayFilterPredicates\A>', array_filter($items, $p->isPresent(...))); // SKIP `array_filter()` does not read the guard a named function or method passed as a first-class callable returns
}

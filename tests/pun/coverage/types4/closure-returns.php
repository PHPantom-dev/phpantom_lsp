<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/types4/closure-returns.php. See README.md.

namespace Cov\ClosureReturns;


/** @param mixed $m */
function declared($m, ?int $n): void
{
    assertType('array{string, string}', array_map(fn ($value): string => $value, [1, 2]));
    assertType('array{1, 2}', array_map(fn ($value): int => $value, [1, 2]));
    assertType('array{string, string}', array_map(fn (int $value): string => $m, [1, 2]));
    assertType('array{int, int}', array_map(fn (int $value): int => $m, [1, 2]));
    assertType('array{string, string}', array_map(function (int $value): string { return $value; }, [1, 2]));
    assertType('array{int, int}', array_map(function (int $value) use ($m): int { return $m; }, [1, 2]));
    assertType('array{3: string, a: string}', array_map(fn (int $value): string => $value, [3 => 1, 'a' => 2]));
    assertType('array{array{1}, array{2}}', array_map(fn ($value) => [$value], [1, 2]));
    assertType('array{1, 2}', array_map(null, [1, 2]));
    assertType('Closure(): 5', fn (): ?int => 5); // PHPStan says `Closure(): (5|null)`; PHPantom is more precise here: the body always returns `5`
    assertType('Closure(): float', fn (): float => 1);
    assertType('Closure(): int', fn (): int => $n);
    assertType('Closure(): int', function (): int {
    });
}

$mapped = array_map(fn (int $value): string => $value, [1, 2]);
assertType('array{string, string}', $mapped);

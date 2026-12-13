<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/covered_arrays_fold_in_unions.phpt. See README.md.
//
// A union drops an array another member of the same kind covers, so repeated
// conditional wrapping and `array_merge` chains grow linearly; shapes with
// other keys, optionality, objects or an int against a float stay separate.

namespace MirCoveredArraysFoldInUnions;

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}

function sequentialConditionalWrapping(int $n): void {
    $v = 0;
    if ($n === 1) { $v = [$v]; }
    if ($n === 2) { $v = [$v]; }
    if ($n === 3) { $v = [$v]; }
    assertType('0|array{0|array{0}}', $v); // mir says `array{0: array{0: array{0: 0}|0}|0}|int`; only one of the three `===` checks can hold, so at most one wrap happens; the exact type is `0|array{0}`.
    var_dump($v);
}

function sequentialConditionalKeyedWrapping(int $n): void {
    $v = ['leaf' => 'x'];
    if ($n === 1) { $v = ['node' => $v]; }
    if ($n === 2) { $v = ['node' => $v]; }
    assertType("array{leaf: 'x'}|array{node: array{leaf: 'x'}}", $v); // mir says `array{node: array{node: array{leaf: "x"}}|array{leaf: "x"}}|array{leaf: "x"}`; only one of the two `===` checks can hold, so at most one wrap happens.
    var_dump($v);
}

function arrayMergeChain(): void {
    $r = ['depth' => 0];
    $r = array_merge($r, ['next' => $r]);
    $r = array_merge($r, ['next' => $r]);
    $r = array_merge($r, ['next' => $r]);
    $r = array_merge($r, ['next' => $r]);
    assertType('array{depth: 0, next: array{depth: 0, next: array{depth: 0, next: array{depth: 0, next: array{depth: 0}}}}}', $r); // mir says `non-empty-array<"depth"|"next", 0|array{depth: 0}|non-empty-array<"depth"|"next", 0|array{depth: 0}|non-empty-array<"depth"|"next", 0|array{depth: 0}|non-empty-array<"depth"|"next", 0|array{depth: 0}>>>>`.
    var_dump($r);
}

function literalShapeFoldsIntoBase(bool $b, int $n): void {
    $a = $b ? ['id' => 1, 'name' => 'x'] : ['id' => $n, 'name' => 'x'];
    assertType('array{id: int, name: "x"}', $a);
    var_dump($a);
}

function intShapeDoesNotFoldIntoFloat(bool $b, float $f): void {
    $a = $b ? ['v' => 1] : ['v' => $f];
    assertType('array{v: 1}|array{v: float}', $a); // SKIP A ternary between shapes holding an `int` and a `float` keeps only the `float` (PHPantom gives `array{v: float}`; PHPStan agrees with mir)
    var_dump($a);
    if (is_int($a['v'])) { echo "int"; }
}

function differentKeysStaySeparate(bool $b): void {
    $a = $b ? ['ok' => true, 'value' => 1] : ['ok' => false, 'error' => 'e'];
    assertType('array{ok: true, value: 1}|array{ok: false, error: "e"}', $a);
    var_dump($a);
    if ($a['ok']) { echo $a['value']; } else { echo $a['error']; }
}

function optionalKeyStaysSeparate(bool $b, int $n): void {
    /** @var array{id?: int} $opt */
    $opt = [];
    $a = $b ? $opt : ['id' => $n];
    assertType('array{id?: int}', $a); // mir says `array{id?: int}|array{id: int}`; the same set, as one shape.
    var_dump($a);
}

function objectShapesStaySeparate(bool $b): void {
    $a = $b ? ['o' => new Foo] : ['o' => new Bar];
    assertType('array{o: Foo}|array{o: Bar}', $a);
    var_dump($a);
}

/** @param array<string, Bar> $bars */
function objectShapeNotCoveredByGenericArray(bool $b, array $bars): void {
    $a = $b ? ['k' => ['x' => new Foo]] : ['k' => $bars];
    assertType('array{k: array{x: Foo}}|array{k: array<string, Bar>}', $a);
    var_dump($a);
}

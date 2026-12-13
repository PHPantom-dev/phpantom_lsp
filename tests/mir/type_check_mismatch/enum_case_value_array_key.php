<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_case_value_array_key.phpt. See README.md.
//
// An enum case's ->value used as an array index keeps the literal key on
// write and on read, like a literal-string key. A non-enum dynamic key still
// widens.

namespace MirEnumCaseValueArrayKey;

use function PHPStan\Testing\assertType;

enum Suit: string { case Hearts = 'h'; case Spades = 's'; }
enum Rank: int { case One = 1; }

function run(string $dyn): void {
    $a = [];
    $a[Suit::Hearts->value] = 1;
    assertType('array{h: 1}', $a);
    $_ = $a;
    $a[Suit::Spades->value] = 2;
    assertType('array{h: 1, s: 2}', $a);
    $_ = $a;
    assertType('1', $a[Suit::Hearts->value]);
    $_ = $a[Suit::Hearts->value];

    $n = [];
    $n[Rank::One->value] = 'x';
    assertType('array{1: "x"}', $n);
    $_ = $n;

    $d = [];
    $d[$dyn] = 1;
    assertType('non-empty-array<string, 1>', $d); // mir says `array<string, 1>`.
    $_ = $d;
}

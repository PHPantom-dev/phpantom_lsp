<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/interface_string_docblock_parsing.phpt. See README.md.
//
// `interface-string` and `interface-string<T>` parse from docblocks into
// Atomic::TInterfaceString, matching class-string's parsing shape.

namespace MirInterfaceStringDocblockParsing;

use function PHPStan\Testing\assertType;

interface Shape {}

/** @param interface-string $a */
function bare(string $a): void {
    assertType('interface-string', $a);
    $_ = $a;
}

/** @param interface-string<Shape> $b */
function bound(string $b): void {
    assertType('interface-string<Shape>', $b);
    $_ = $b;
}

function var_annotation(string $c): void {
    /** @var interface-string<Shape> $c */
    assertType('interface-string<Shape>', $c);
    $_ = $c;
}

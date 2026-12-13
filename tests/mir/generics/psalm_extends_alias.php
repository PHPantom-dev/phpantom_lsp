<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/psalm_extends_alias.phpt. See README.md.
//
// @psalm-extends is recognized as an alias for @extends (the vendor prefix
// was previously only accepted for @phpstan-extends, not @psalm-extends).

namespace MirPsalmExtendsAlias;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @var T */
    public $value;
}

/** @psalm-extends Box<int> */
class IntBox extends Box {}

function test(): void {
    $box = new IntBox();
    assertType('int', $box->value);
    $_ = $box->value;
}

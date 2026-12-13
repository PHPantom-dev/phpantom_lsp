<?php
declare(strict_types=1);
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/phan_assert_tags.phpt. See README.md.
//
// `@phan-assert`, `@phan-assert-true-condition` and `@phan-assert-false-
// condition` narrow like their `@psalm-assert` counterparts.

namespace MirPhanAssertTags;

use function PHPStan\Testing\assertType;

/** @phan-assert int $value */
function assertIsInt(mixed $value): void {}

/** @phan-assert-true-condition string $value */
function isString(mixed $value): bool { return is_string($value); }

/** @phan-assert-false-condition int $value */
function isNotInt(mixed $value): bool { return !is_int($value); }

function asserted(mixed $value): void {
    assertIsInt($value);
    assertType('int', $value);
    echo 1;
}

function trueCondition(mixed $value): void {
    if (isString($value)) {
        assertType('string', $value); // SKIP `@phan-assert` tags are not read (PHPantom gives `mixed`)
        echo 1;
    }
}

function falseCondition(mixed $value): void {
    if (!isNotInt($value)) {
        assertType('int', $value); // SKIP `@phan-assert` tags are not read (PHPantom gives `mixed`)
        echo 1;
    }
}

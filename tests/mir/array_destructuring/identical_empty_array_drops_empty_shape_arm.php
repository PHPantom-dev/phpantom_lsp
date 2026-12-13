<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/identical_empty_array_drops_empty_shape_arm.phpt. See README.md.
//
// `$row === []` / `$row !== []` on a union of a shape and `array{}` must
// drop the empty-shape arm from the non-empty branch, so the key access is
// valid.

namespace MirIdenticalEmptyArrayDropsEmptyShapeArm;

use function PHPStan\Testing\assertType;

/** @param array{algorithm: non-empty-string}|array{} $row */
function early_return(array $row): string {
    if ($row === []) {
        return '';
    }
    $v = $row;
    assertType('array{algorithm: non-empty-string}', $v);
    return $row['algorithm'];
}

/** @param array{algorithm: non-empty-string}|array{} $row */
function not_identical(array $row): string {
    if ($row !== []) {
        return $row['algorithm'];
    }
    return '';
}

/** @param array{algorithm: non-empty-string}|array{} $row */
function else_branch(array $row): string {
    if ($row === []) {
        $v = $row;
        assertType('array{}', $v);
        return '';
    } else {
        return $row['algorithm'];
    }
}

/** @param array{algorithm: non-empty-string}|array{} $row */
function reversed_operands(array $row): string {
    if ([] === $row) {
        return '';
    }
    return $row['algorithm'];
}

/** @param array{algorithm: non-empty-string}|array{} $row */
function count_check(array $row): string {
    if (count($row) === 0) {
        return '';
    }
    return $row['algorithm'];
}

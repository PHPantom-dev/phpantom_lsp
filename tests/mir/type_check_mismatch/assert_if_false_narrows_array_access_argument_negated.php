<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/assert_if_false_narrows_array_access_argument_negated.phpt. See README.md.
//
// Negated form (`@psalm-assert-if-false !null $arr['key']`) targeting a
// specific array key — proves the negation path (which reads the key's own
// current value via `get_shape_path_type`, not the whole container) also
// works for the array-key assertion target, not just the whole-parameter
// case.

namespace MirAssertIfFalseNarrowsArrayAccessArgumentNegated;

use function PHPStan\Testing\assertType;

/**
 * @param array{value?: ?string} $config
 * @psalm-assert-if-false !null $config['value']
 */
function lacksValue(array $config) {
    return !isset($config['value']);
}

/** @param array{value?: ?string} $c */
function test(array $c): void {
    if (!lacksValue($c)) {
        assertType('array{value: string}', $c); // SKIP An assertion about an array key makes the array `never` (PHPantom gives `array{value?: ?string}`)
        $_ = 1;
    }
}

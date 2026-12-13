<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/canonical_int_string_array_keys_only.phpt. See README.md.
//
// Only canonical integer strings become integer array keys.

namespace MirCanonicalIntStringArrayKeysOnly;

use function PHPStan\Testing\assertType;

function literalKeys(): void {
    $arr = [
        '0' => 'zero',
        '1' => 'one',
        '1234' => 'many',
        '-1' => 'neg',
        '007' => 'bond',
        '+1' => 'plus',
        '-0' => 'minus-zero',
        '1.0' => 'floatish',
    ];

    assertType("array{0: 'zero', 1: 'one', 1234: 'many', -1: 'neg', '007': 'bond', '+1': 'plus', '-0': 'minus-zero', '1.0': 'floatish'}", $arr);
    $_ = $arr;

    echo $arr[0];
    echo $arr[1];
    echo $arr[1234];
    echo $arr[-1];
    echo $arr['007'];
    echo $arr['+1'];
    echo $arr['-0'];
    echo $arr['1.0'];
}

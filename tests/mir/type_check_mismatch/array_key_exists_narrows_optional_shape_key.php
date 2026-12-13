<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_exists_narrows_optional_shape_key.phpt. See README.md.
//
// array_key_exists() clears `optional` but must not strip `null` — it proves
// key presence, not a non-null value.

namespace MirArrayKeyExistsNarrowsOptionalShapeKey;

use function PHPStan\Testing\assertType;

/** @param array{name?: string} $data */
function greet(array $data): string {
    if (array_key_exists('name', $data)) {
        return $data['name'];
    }
    return "unknown";
}

/** @param array{email: string|null} $data */
function contact(array $data): string {
    if (array_key_exists('email', $data)) {
        $email = $data['email'];
        if ($email === null) {
            return 'unknown';
        }
        assertType('string', $email);
        return $email;
    }
    return "no email";
}

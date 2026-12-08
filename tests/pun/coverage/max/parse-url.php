<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/max/parse-url.php. See README.md.
declare(strict_types=1);

namespace MaxParseUrl;

// ParseUrlFunctionDynamicReturnTypeExtension, and isset() on a loop variable's constant keys
function isValidUrl(string $token): bool
{
    $components = parse_url($token);
    if ($components === false) {
        return false;
    }
    foreach (['path', 'query', 'fragment'] as $part) {
        if (isset($components[$part]) && preg_match('/[\s<>]/', $components[$part])) {
            return false;
        }
        if (isset($components[$part])) {
            assertType('string', $components[$part]); // SKIP: a read with a union of literal keys takes every entry's value
        }
    }
    if (isset($components['port'])) {
        assertType('int<0, 65535>', $components['port']);
    }
    assertType('int<0, 65535>|false|null', parse_url($token, PHP_URL_PORT));
    assertType('string|false|null', parse_url($token, PHP_URL_HOST));
    assertType('lowercase-string|false|null', parse_url(strtolower($token), PHP_URL_PATH));
    assertType('never', parse_url($token, 42)); // PHPStan says `false`; PHP 8 throws on an unknown component

    return true;
}

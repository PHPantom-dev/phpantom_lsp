<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/coalesce-argument-offsets/offsets.php. See README.md.

declare(strict_types=1);

namespace CoalesceArgumentOffsets;

/** @phpstan-assert-if-true !=null $value */
function filled(mixed $value): bool
{
    return $value !== null;
}

/** @phpstan-assert-if-true string $value */
function isText(mixed $value): bool
{
    return is_string($value);
}

/**
 * @param array{title?: string, info?: string} $content
 */
function title(array $content): string
{
    return filled($content['title'] ?? null) ? $content['title'] : '';
}

/**
 * @param array{ssl?: array<string, mixed>} $hostname
 */
function sslStatus(array $hostname): ?string
{
    return is_string($hostname['ssl']['status'] ?? null) ? $hostname['ssl']['status'] : null;
}

/**
 * @param array{k?: string, n?: array<string, mixed>} $a
 * @param array{k?: int|string} $b
 */
function types(array $a, array $b, ?string $s): void
{
    if (is_string($a['k'] ?? null)) {
        assertType('array{k: string, n?: array<string, mixed>}', $a);
    }
    if (filled($a['k'] ?? null)) {
        assertType('array{k: string, n?: array<string, mixed>}', $a);
    }
    if (is_string($a['n']['s'] ?? null)) {
        assertType('string', $a['n']['s']);
    }
    if (isText($b['k'] ?? null)) {
        assertType('array{k: string}', $b);
    }
    assertType('array{k?: int|string}', $b); // PHPStan says `array{}|array{k: int|string}`; the same arrays, written as one shape
    if (filled($b['k'] ?? null)) {
        assertType('array{k: int|string}', $b);
    }
    if (isText($s ?? null)) {
        assertType('string', $s);
    }
    if (is_int($a['k'] ?? 0)) {
        assertType('array{k?: string, n?: array<string, mixed>}', $a);
    }
}

/**
 * @param array<string, mixed> $idea
 */
function remembered(array $idea): ?string
{
    $heading = is_string($idea['heading'] ?? null) ? $idea['heading'] : null;
    $body = is_string($idea['body'] ?? null) ? $idea['body'] : null;
    if ($heading === null || $body === null) {
        return null;
    }

    return in_array($idea['container'] ?? null, ['none', 'circle'], true) ? $idea['container'] : 'circle';
}

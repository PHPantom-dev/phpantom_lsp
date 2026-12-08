<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/array-filter-function-callbacks/filters.php. See README.md.

declare(strict_types=1);

namespace ArrayFilterFunctionCallbacks;


/** @param array<string, mixed> $config */
function existingFiles(array $config): int
{
    $paths = [$config['first'], $config['second']];
    $existing = array_filter($paths, is_file(...));
    assertType('array{0?: mixed, 1?: mixed}', $existing);

    if ($existing !== [] && count($existing) !== 2) {
        return -1;
    }

    return $existing === [] ? 0 : 2;
}

/** @param list<string> $paths */
function typed(array $paths): void
{
    assertType('array<int<0, max>, string>', array_filter($paths, is_file(...)));
    assertType('array<int<0, max>, string>', array_filter($paths, 'is_dir'));
    assertType('array<int<0, max>, string>', array_filter($paths, file_exists(...)));
    // PHPStan's stubs/file.stub narrows these to non-empty-string
    // a single type assertion still narrows, and drops what it rules out
}

/** @param list<mixed> $paths */
function closure(array $paths): void
{
    assertType('array<int<0, max>, string>', array_filter($paths, static fn (mixed $path): bool => is_string($path) && is_file($path)));
}

function conditions(mixed $value, string $path): void
{
    if (is_file($value)) {
        assertType('mixed', $value);
    }
    if (is_dir($path) || is_link($path)) {
        assertType('string', $path);
    }
    if (is_readable($path)) {
    } else {
        assertType('string', $path);
    }
}

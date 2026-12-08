<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/preg-match-falsey-subject/subject.php. See README.md.

declare(strict_types=1);

namespace PregMatchFalseySubject;

function single(string $value): string
{
    if (preg_match('/[\x00-\x20]/', $value)) {

        return '';
    }
    assertType('string', $value);

    return $value;
}

function orEmpty(string $value): ?string
{
    if ($value === '' || preg_match('/x/', $value)) {
        assertType('string', $value);

        return null;
    }
    assertType('non-empty-string', $value);

    return $value;
}

function orEmptyCompared(string $value): ?string
{
    if ($value === '' || preg_match('/x/', $value) === 1) {
        return null;
    }
    assertType('non-empty-string', $value);

    return $value;
}

function emptyLast(string $value): ?string
{
    if (preg_match('/x/', $value) || $value === '') {
        return null;
    }
    assertType('non-empty-string', $value);

    return $value;
}

function negated(string $value): ?string
{
    if (!preg_match('/(\d+)/', $value, $matches)) {
        assertType('string', $value);
        assertType('array{}', $matches);

        return null;
    }
    assertType('array{0: numeric-string, 1: numeric-string}', $matches); // PHPStan says `array{non-empty-string, numeric-string}`; PHPantom is more precise here: the whole match is the digits group 1 matched

    return $matches[1];
}

function bothNonEmpty(string $value): ?string
{
    if ($value !== '' && preg_match('/x/', $value)) {
        assertType('non-empty-string', $value);

        return $value;
    }
    assertType('string', $value);

    return null;
}

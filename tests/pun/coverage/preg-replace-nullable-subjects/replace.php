<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/preg-replace-nullable-subjects/replace.php. See README.md.

declare(strict_types=1);

namespace PregReplaceNullableSubjects;


function collapse(string $text): string
{
    $text = preg_replace('/\s+/', ' ', $text);
    assertType('string|null', $text);
    assertType('string|null', preg_replace('/,/', ';', $text));

    return (string) preg_replace('/,/', ';', $text);
}

function collapseTwice(string $text): string
{
    $text = preg_replace('/\s+/', ' ', $text);

    return preg_replace('/,/', ';', $text);
}

/**
 * @param array<string, string> $strings
 * @param array<string, string>|string $either
 */
function subjects(?string $nullable, int|string|null $scalar, array $strings, array|string $either, mixed $mixed): void
{
    assertType('string|null', preg_replace_callback('/a/', static fn (array $m): string => 'b', $nullable));
    assertType('string|null', preg_replace('/a/', 'b', $scalar));
    // an array subject keeps the array overload
    assertType('array<string, string>|string|null', preg_replace('/a/', 'b', $either));
    assertType('string', str_replace('a', 'b', $nullable));
}

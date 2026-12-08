<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/mb-convert-encoding-returns/returns.php. See README.md.

declare(strict_types=1);

namespace MbConvertEncodingReturns;

function takesString(string $value): string
{
    return $value;
}

function convert(string $text): string
{
    return takesString(mb_convert_encoding($text, 'UTF-8', 'UTF-8'));
}

/**
 * @param array<string> $list
 */
function types(string $text, string $from, array $list, mixed $mixed): void
{
    assertType('string', mb_convert_encoding($text, 'UTF-8'));
    assertType('string', mb_convert_encoding($text, 'UTF-8', 'ISO-8859-1'));
    assertType('string', mb_convert_encoding($text, 'UTF-8', null));
    assertType('string|false', mb_convert_encoding($text, 'UTF-8', 'auto'));
    assertType('string|false', mb_convert_encoding($text, 'UTF-8', ' AUTO '));
    assertType('string|false', mb_convert_encoding($text, 'UTF-8', 'UTF-8, ISO-8859-1'));
    assertType('string|false', mb_convert_encoding($text, 'UTF-8', $from));
    assertType('string', mb_convert_encoding($text, 'UTF-8', []));
    assertType('string', mb_convert_encoding($text, 'UTF-8', ['UTF-8']));
    assertType('string|false', mb_convert_encoding($text, 'UTF-8', ['UTF-8', 'ISO-8859-1']));
    assertType('string|false', mb_convert_encoding($text, 'UTF-8', $list));
    assertType('string|false', mb_convert_encoding($text, 'UTF-8', $mixed));
}

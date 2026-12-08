<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/implode-returns/returns.php. See README.md.

declare(strict_types=1);

namespace ImplodeReturns;

/**
 * @param literal-string $sql
 */
function raw(string $sql): void
{
}

/**
 * @param list<int> $ids
 */
function placeholders(array $ids, bool $own): void
{
    $column = $own ? 'lower(a.city)' : 'lower(b.city)';
    $in = implode(',', array_fill(0, count($ids), '?'));
    raw($column . ' in (' . $in . ')');
}

/**
 * @param list<literal-string> $literals
 * @param non-empty-list<literal-string> $nonEmptyLiterals
 * @param list<string> $strings
 * @param list<'a'|'b'> $letters
 * @param list<int> $ints
 * @param literal-string $separator
 */
function types(array $literals, array $nonEmptyLiterals, array $strings, array $letters, array $ints, string $separator, string $plain, int $count): void
{
    assertType('literal-string', implode(',', $literals));
    assertType('string', implode(',', $strings));
    assertType('string', implode($plain, $literals));
    assertType('literal-string', implode($separator, $letters));
    assertType('lowercase-string&uppercase-string', implode(',', $ints));
    assertType('literal-string', implode($literals));
    assertType('literal-string&lowercase-string&uppercase-string', implode(',', array_fill(0, $count, '?')));
    assertType('literal-string&lowercase-string', join(',', $letters));
    assertType('\'a,b\'', implode(',', ['a', 'b']));
}

<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/int-cast-templates/cast.php. See README.md.

namespace App;

use Closure;

/**
 * @template T of int|array<string, int>
 * @param  Closure(): T  $count
 * @return T|null
 */
function count(Closure $count, bool $skip): int|array|null
{
    if ($skip) {
        return null;
    }

    $value = $count();
    if (! is_array($value)) {
    }

    return is_array($value) ? $value : (int) $value;
}

/**
 * @template T of int
 * @param  T  $v
 * @return T
 */
function same(int $v): int
{
    assertType('T of int (function App\\same(), argument)', (int) $v);

    return (int) $v;
}

/**
 * @template T of positive-int
 * @param  T  $v
 * @return T
 */
function positive(int $v): int
{
    assertType('T of int<1, max> (function App\\positive(), argument)', (int) $v);

    return (int) $v;
}

/**
 * @template T of 5
 * @param  T  $v
 * @return T
 */
function five(int $v): int
{

    return (int) $v;
}

/**
 * @template T of string
 * @param  T  $v
 * @return T
 */
function text(string $v): string
{
    assertType('int', (int) $v);

    return (string) (int) $v;
}

/**
 * @template T of int|string
 * @param  T  $v
 * @return T
 */
function either(int|string $v): int|string
{
    assertType('int', (int) $v);

    return $v;
}

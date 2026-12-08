<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/bleeding-edge-static-variables/box.php. See README.md.

declare(strict_types=1);

namespace App;

final class Box
{
    public static function make(): self
    {
        return new self;
    }
}

function box(): Box
{
    static $box;

    return $box ??= Box::make();
}

function before(): void
{
    static $box;
    assertType('App\\Box|null', $box); // PHPStan says `mixed`; its bleeding edge says what PHPantom says
    $box ??= Box::make();
}

function counter(): void
{
    static $count = 0;
    assertType('0|1', $count); // PHPStan says `mixed`; its bleeding edge says what PHPantom says
    $count = 1;
}

function untouched(): void
{
    static $never;
    assertType('null', $never); // PHPStan says `mixed`; its bleeding edge says what PHPantom says
}

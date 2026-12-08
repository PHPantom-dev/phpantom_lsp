<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/attributes/global-initializer-defines.php. See README.md.

namespace GlobalInitializerDefines;

function beforeDeclarations(): void
{
    assertType('1', SPLIT); // PHPStan says `1|4`; the condition is a constant, so only one arm can run
    assertType('0', COALESCE); // PHPStan says `0|1`; the condition is a constant, so only one arm can run
    assertType('0', MIDDLE); // PHPStan says `1`; the condition is a constant, so only one arm can run
}

define('GlobalInitializerDefines\\SPLIT', true ? 1 : 4);
define('GlobalInitializerDefines\\COALESCE', 0 ?? 1);
define('GlobalInitializerDefines\\MIDDLE', true ? 0 : 1);

function afterDeclarations(): void
{
    assertType('1', SPLIT);
    assertType('0', COALESCE);
    assertType('0', MIDDLE);
    unrelated('GlobalInitializerDefines\\SPLIT', 9);
    assertType('1', SPLIT);
}

function unrelated(string $name, int $value): void {}

#[\Attribute(SPLIT)] class InvalidSplit {}
#[\Attribute(COALESCE)] class InvalidCoalesce {}
#[\Attribute(MIDDLE)] class ReflectionNotFlow {}

#[InvalidSplit, InvalidCoalesce, ReflectionNotFlow]
class Consumer {}

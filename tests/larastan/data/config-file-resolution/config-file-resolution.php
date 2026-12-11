<?php

namespace ConfigFileResolution;

use function PHPStan\Testing\assertType;

function test(): void
{
    // A key only matches a file whose whole name equals it, never a suffix of it
    // Larastan says `'from app.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('app.v'));
    // Larastan says `'from webapp.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('webapp.v'));
    // Larastan says `'from rcdup.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('rcdup.v'));
    // Larastan says `'from xrcdup.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('xrcdup.v'));
    assertType('mixed', config('rcapp.v'));

    // Files in subdirectories are keyed by their relative path, like Laravel does
    // Larastan says `'from nested/rcnest.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('nested.rcnest.v'));
    assertType("'from nested/deep/leaf.php'", config('nested.deep.leaf.v')); // SKIP: a config file two directories deep is not read
    assertType('int', config('nested.typed.v')); // SKIP: a config file two directories deep is not read
    assertType('mixed', config('rcnest.v'));
    assertType('mixed', config('leaf.v'));

    // Laravel sets nested files over nested.php, so the deepest file wins
    // Larastan says `'from nested.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('nested.v'));
    // Larastan says `'from nested.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('nested.deep.v'));
    // Larastan says `array{v: 'from nested/rcnest.php'}`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('array{v: string}', config('nested.rcnest'));

    // Values that Laravel merges from several files are not inferred
    assertType('mixed', config('nested')); // SKIP: a config file two directories deep is not read
    assertType('mixed', config('nested.deep')); // SKIP: a config file two directories deep is not read

    // Config directories can be glob patterns
    // Larastan says `'from modules/a/config/rcmoda.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('rcmoda.v'));
    // Larastan says `'from modules/b/config/rcmodb.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('rcmodb.v'));

    // A directory that exists is used as is, even if its path has glob characters
    // Larastan says `'from literal[1]/config/rcliteral.php'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('rcliteral.v'));
}

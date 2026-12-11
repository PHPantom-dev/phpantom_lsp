<?php

namespace ConfigHelperFunction;

use function PHPStan\Testing\assertType;

function test(): void
{
    assertType('mixed', config('foo'));
    // Larastan says `array{guard: 'web', passwords: 'users'}`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('array{guard: string, passwords: string}', config('auth.defaults'));

    // Larastan says `array{1, 2, 3}`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('list<int>', config('test.bar'));
    // Larastan says `'bar'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('test.foo'));
    assertType('mixed', config('test.foo.bar'));
    assertType('mixed', config('auth.defaults.missing'));
    assertType('string', config('test.default'));

    // Larastan says `'bar'|int`; the key exists, so the default is never returned. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('test.foo', 5));
    assertType('int', config('foo', 5)); // SKIP: Laravel return types an argument decides
}

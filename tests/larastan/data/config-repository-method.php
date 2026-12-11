<?php

namespace ConfigRepositoryMethod;

use Illuminate\Config\Repository;
use function PHPStan\Testing\assertType;

function test(Repository $config): void
{
    assertType('mixed', $config->get('foo'));
    // Larastan says `array{guard: 'web', passwords: 'users'}`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('array{guard: string, passwords: string}', $config->get('auth.defaults'));

    // Larastan says `array{1, 2, 3}`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('list<int>', $config->get('test.bar'));
    // Larastan says `'bar'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', $config->get('test.foo'));
    // Larastan says `'bar'|int`; the key exists, so the default is never returned. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', $config->get('test.foo', 5));
}

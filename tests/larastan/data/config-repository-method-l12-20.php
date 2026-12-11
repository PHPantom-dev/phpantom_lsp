<?php

namespace ConfigRepositoryMethod;

use Illuminate\Config\Repository;
use function PHPStan\Testing\assertType;

function test(Repository $config): void
{
    assertType("Illuminate\Support\Collection<'guard'|'passwords', 'users'|'web'>", $config->collection('auth.defaults')); // SKIP: `Config::collection()` is not typed from the config value

    assertType('Illuminate\Support\Collection<0|1|2, 1|2|3>', $config->collection('test.bar')); // SKIP: `Config::collection()` is not typed from the config value
}

<?php

namespace ConfigReproduction;

use function PHPStan\Testing\assertType;

function test(): void
{
    assertType('array{key: string}', config('reproduction.nested')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
    assertType('string', config('reproduction.nested.key')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
}

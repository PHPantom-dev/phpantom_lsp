<?php

namespace EnvironmentHelper;

use function PHPStan\Testing\assertType;

function test(): void
{
    assertType('string', app()->environment()); // SKIP: Laravel return types an argument decides
    assertType('bool', app()->environment('local')); // SKIP: Laravel return types an argument decides
    assertType('bool', app()->environment(['local', 'production'])); // SKIP: Laravel return types an argument decides
}

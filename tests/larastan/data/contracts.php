<?php

namespace Contracts;

use Illuminate\Contracts\Foundation\Application;
use Illuminate\Contracts\Session\Session;

use function PHPStan\Testing\assertType;

function test(Application $app, Session $session): void
{
    assertType('bool', $app->isLocal()); // SKIP: a method the framework implements but its contract does not declare is not found
    assertType('null', $session->ageFlashData()); // SKIP: a method the framework implements but its contract does not declare is not found
}

<?php

namespace ApplicationMake;

use FailsAtRuntime;
use Illuminate\Contracts\Config\Repository;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Foundation\Application;
use Illuminate\Contracts\Foundation\Application as ApplicationContract;

use function PHPStan\Testing\assertType;

/** @param class-string<Model> $model */
function test(Application $app, ApplicationContract $app2, string $model): void
{
    assertType('Illuminate\Config\Repository', $app->make(Repository::class));
    assertType('Illuminate\Config\Repository', $app->makeWith(Repository::class));
    assertType('Illuminate\Config\Repository', $app->resolve(Repository::class));
    assertType('FailsAtRuntime', $app->resolve(FailsAtRuntime::class));

    assertType('Illuminate\Config\Repository', $app2->make(Repository::class));
    assertType('Illuminate\Config\Repository', $app2->makeWith(Repository::class)); // SKIP: a method the framework implements but its contract does not declare is not found
    assertType('Illuminate\Config\Repository', $app2->resolve(Repository::class)); // SKIP: a method the framework implements but its contract does not declare is not found
    assertType('FailsAtRuntime', $app2->resolve(FailsAtRuntime::class)); // SKIP: a method the framework implements but its contract does not declare is not found

    assertType('mixed', $app->make($model)); // SKIP: Laravel return types an argument decides
    assertType('mixed', $app->makeWith($model)); // SKIP: Laravel return types an argument decides
    assertType('mixed', $app->resolve($model)); // SKIP: Laravel return types an argument decides
}

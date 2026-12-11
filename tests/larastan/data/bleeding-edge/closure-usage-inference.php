<?php

namespace BleedingEdgeClosureUsageInference;

use App\User;

use function PHPStan\Testing\assertType;

function relationCallbacks(): void
{
    $constrain = function ($query): void {
        assertType('Illuminate\Database\Eloquent\Builder<App\Account>', $query); // SKIP: an empty collection or an untyped closure parameter is not typed from its later use
    };
    User::query()->whereHas('accounts', $constrain);

    $each = function ($user): void {
        assertType('App\User', $user); // SKIP: an empty collection or an untyped closure parameter is not typed from its later use
    };
    User::all()->each($each);
}

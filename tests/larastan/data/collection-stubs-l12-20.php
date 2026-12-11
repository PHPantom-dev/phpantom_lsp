<?php

namespace CollectionStubsL1220;

use App\User;
use function PHPStan\Testing\assertType;

function test(): void
{
    assertType('Illuminate\Support\Collection<(int|string), non-falsy-string>', User::get()->pluck(fn (User $user) => "$user->id - $user->email", 'id')); // SKIP: `pluck()` keys are typed `int`
    assertType('Illuminate\Support\Collection<string, mixed>', User::get()->pluck('id', fn (User $user) => "$user->id - $user->email")); // SKIP: `pluck()` keys are typed `int`
    assertType('Illuminate\Support\Collection<string, string>', User::get()->pluck(fn (User $user) => $user->email, fn (User $user) => "$user->id - $user->email")); // SKIP: `pluck()` keys are typed `int`
}

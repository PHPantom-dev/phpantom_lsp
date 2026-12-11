<?php

namespace CollectionNullsafeChain;

use App\User;
use Illuminate\Support\Collection;

use function PHPStan\Testing\assertType;

class Holder
{
    /** @param Collection<int, User|null> $users */
    public function __construct(public Collection $users)
    {
    }
}

function test(?Holder $holder): void
{
    assertType('Illuminate\Support\Collection<int, App\User>|null', $holder?->users->filter(fn (?User $user) => $user instanceof User)); // SKIP: `filter()`, `reject()` and `whereNotNull()` do not narrow a collection's values
    assertType('Illuminate\Support\Collection<int, App\User>|null', $holder?->users->filter(function (?User $user) { // SKIP: `filter()`, `reject()` and `whereNotNull()` do not narrow a collection's values
        return $user instanceof User;
    }));
    assertType('Illuminate\Support\Collection<int, App\User>|null', $holder?->users->filter()); // SKIP: `filter()`, `reject()` and `whereNotNull()` do not narrow a collection's values
    assertType('Illuminate\Support\Collection<int, App\User>|null', $holder?->users->reject(fn (?User $user) => $user === null)); // SKIP: `filter()`, `reject()` and `whereNotNull()` do not narrow a collection's values
    assertType('Illuminate\Support\Collection<int, App\User>|null', $holder?->users->whereNotNull()); // SKIP: `filter()`, `reject()` and `whereNotNull()` do not narrow a collection's values
    assertType('Illuminate\Support\Collection<int, App\User>|null', $holder?->users->values()->filter(fn (?User $user) => $user instanceof User)); // SKIP: `filter()`, `reject()` and `whereNotNull()` do not narrow a collection's values
}

<?php

namespace MacrosProbe;

use App\User;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Support\Collection;
use Illuminate\Support\Str;

use function PHPStan\Testing\assertType;

/**
 * @param Collection<int, User> $users
 * @param Builder<User> $q
 */
function test(Collection $users, Builder $q): void
{
    assertType("'literal'", $users->probeUntyped());
    assertType('Illuminate\Support\Collection<int, decimal-int-string>', $users->probeNativeNarrowed()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('Illuminate\Support\Collection<int, App\User>', $users->probeThisGeneric()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('App\User|null', $users->probeThisFirst()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('Illuminate\Support\Collection<int, int>', $users->probeThisKeys());
    assertType('array{int, mixed}', $users->probeParam(1, 'a'));
    assertType('mixed', $users->probeRecursive(3));
    assertType('App\User|null', $users->probeCallsOther()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    // Larastan says `mixed`; the closure returns the array it captures.
    assertType('array{a: 1}', $users->probeUse());
    // Larastan says `mixed`, confusing the two macros registered on one line.
    assertType('1', $users->probeSameLineA());
    assertType('int', $users->probeFirstClass('abc')); // SKIP: a macro registered as a callable string, array or first-class callable is not typed
    assertType('Illuminate\Database\Eloquent\Builder<App\User>', $q);
    assertType('Illuminate\Database\Eloquent\Builder<App\User>', User::query());
    assertType('Illuminate\Database\Eloquent\Builder<App\User>', $q->probeBuilderThis()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    assertType('App\User|null', $q->probeBuilderFirst());
    assertType('App\User|null', User::query()->probeBuilderFirst());
    // Larastan says `Model|null`; the macro returns the first row of a `User` query.
    assertType('App\User|null', User::probeBuilderFirst());
    assertType('Illuminate\Support\Stringable', Str::probeStr('a')); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('Illuminate\Support\Collection<int, App\User>', $users->probeTypedThis()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('array<int, App\User>', $users->probeTypedArray()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('App\User|null', $users->probeTypedMixed()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('Illuminate\Database\Eloquent\Builder<App\User>', $q->probeTypedBuilder()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('App\User|null', $q->probeTypedModel()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('string', Str::trimMacro('a')); // SKIP: a macro registered as a callable string, array or first-class callable is not typed
    assertType('int', Str::probeLen('a')); // SKIP: a macro registered as a callable string, array or first-class callable is not typed
    assertType('array|int', Str::probeCount('a')); // SKIP: a macro registered as a callable string, array or first-class callable is not typed
    assertType('string', Str::trimMacro('a')); // SKIP: a macro registered as a callable string, array or first-class callable is not typed
}

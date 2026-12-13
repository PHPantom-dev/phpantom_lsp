<?php

namespace HigherOrderCollectionProxyMethods;

use App\Importer;
use App\ModelWithOnlyValueGenericCollection;
use App\NonGenericCollection;
use App\OnlyValueGenericCollection;
use App\Transaction;
use App\TransactionCollection;
use App\User;
use Illuminate\Database\Eloquent\Collection as EloquentCollection;
use Illuminate\Support\Collection as SupportCollection;

use function PHPStan\Testing\assertType;

/**
 * @param  EloquentCollection<int, User>  $users
 * @param  SupportCollection<int, Importer>  $collection
 * @param  SupportCollection<int, User>  $supportCollectionWithModels
 * @param  OnlyValueGenericCollection<ModelWithOnlyValueGenericCollection>  $onlyValueGenericCollection
 * @param  TransactionCollection<int, Transaction>  $transactionCollection
 */
function test(
    EloquentCollection $users,
    User $user,
    SupportCollection $collection,
    SupportCollection $supportCollectionWithModels,
    NonGenericCollection $nonGenericCollection,
    OnlyValueGenericCollection $onlyValueGenericCollection,
    TransactionCollection $transactionCollection,
): void {
    assertType('float', $users->avg->id() + $users->average->id()); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('bool', $users->contains->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->each->delete());
    assertType('bool', $users->every->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->filter->isActive());
    assertType('App\User|null', $users->first->isActive());
    assertType('Illuminate\Support\Collection<int, mixed>', $users->flatMap->isActive()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->getAllCapsName()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), App\User>', $users->keyBy->isActive()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    // Larastan says `(int|string)` for the key; `map()` keeps the collection's keys.
    assertType('Illuminate\Support\Collection<int, bool>', $users->map->isActive());
    assertType('Illuminate\Support\Collection<int, Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>>', $users->map->accounts());
    assertType('Illuminate\Support\Collection<int, int>', $users->map->id());
//    assertType('array<int, array>', $user->accounts->map->getAttributes()->all());
    assertType('int', $users->max->id()); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('int', $users->min->id()); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->partition->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->reject->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipUntil->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipWhile->isActive());
    assertType('int', $users->sum->id());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeUntil->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeWhile->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->unique->isActive());
    // Larastan says `(int|string)` for the key; `map()` keeps the collection's keys.
    assertType('Illuminate\Support\Collection<int, bool>', $collection->map->import());
    assertType('Illuminate\Support\Collection<int, App\Importer>', $collection->each->import());
    assertType('Illuminate\Support\Collection<int, App\Importer>', $collection->filter->isImported());

    assertType('float', $users->avg->id + $users->average->id); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('bool', $users->contains->email);
    assertType('bool', $users->every->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->each->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->filter->email);
    assertType('Illuminate\Support\Collection<int, mixed>', $users->flatMap->email); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\User|null', $users->first->email);
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->id);
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), App\User>', $users->keyBy->email);
    // Larastan says `(int|string)` for the key; `map()` keeps the collection's keys. It
    // also says `string` for `email` and `int<0, max>` for `id`, which it reads as
    // `int` on the model itself (see model-properties.php).
    assertType('Illuminate\Support\Collection<int, int>', $users->map->email); // SKIP: `Attribute::make(get: fn (): string => …)` without an `Attribute<…>` docblock leaves the accessor property `mixed`
    assertType('Illuminate\Support\Collection<int, int>', $users->map->id);
    assertType('Illuminate\Support\Collection<(int|string), int<0, max>>', $users->groupBy('status')->map->count());
    // Larastan says `(int|string)` for the key; `map()` keeps the collection's keys.
    assertType('Illuminate\Support\Collection<int, Carbon\Carbon|null>', $users->map->created_at);
    assertType('string', $users->max->email); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('int<0, max>', $users->max->id); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('string', $users->min->email); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('int<0, max>', $users->min->id); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->partition->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->reject->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipUntil->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipWhile->email);
    assertType('int', $users->sum->id);
    assertType('int', $users->sum->unsigned_integer);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeUntil->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeWhile->email);

    assertType('Illuminate\Support\Collection<int, App\User>', $supportCollectionWithModels->reject->isActive());

    // Custom collections
    assertType('App\NonGenericCollection', $nonGenericCollection->each->count()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\NonGenericCollection', $nonGenericCollection->reject->id);
    assertType('App\OnlyValueGenericCollection<App\ModelWithOnlyValueGenericCollection>', $onlyValueGenericCollection->each->count()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\OnlyValueGenericCollection<App\ModelWithOnlyValueGenericCollection>', $onlyValueGenericCollection->reject->id);
    assertType('App\TransactionCollection<int, App\Transaction>', $transactionCollection->each->count()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\TransactionCollection<int, App\Transaction>', $transactionCollection->reject->id);
}

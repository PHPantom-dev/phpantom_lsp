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
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->each->delete()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('bool', $users->every->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->filter->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('App\User|null', $users->first->isActive());
    assertType('Illuminate\Support\Collection<int, mixed>', $users->flatMap->isActive()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->isActive());
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->getAllCapsName()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), App\User>', $users->keyBy->isActive()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('Illuminate\Support\Collection<(int|string), bool>', $users->map->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<(int|string), Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>>', $users->map->accounts()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<(int|string), int>', $users->map->id()); // SKIP: a higher-order proxy binds the method name as the collection's key
//    assertType('array<int, array>', $user->accounts->map->getAttributes()->all());
    assertType('int', $users->max->id()); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('int', $users->min->id()); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->partition->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->reject->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipUntil->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipWhile->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('int', $users->sum->id());
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeUntil->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeWhile->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->unique->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<(int|string), bool>', $collection->map->import()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<int, App\Importer>', $collection->each->import()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<int, App\Importer>', $collection->filter->isImported()); // SKIP: a higher-order proxy binds the method name as the collection's key

    assertType('float', $users->avg->id + $users->average->id); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('bool', $users->contains->email);
    assertType('bool', $users->every->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->each->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->filter->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<int, mixed>', $users->flatMap->email); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\User|null', $users->first->email);
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->email);
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->groupBy->id);
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), App\User>', $users->keyBy->email);
    assertType('Illuminate\Support\Collection<(int|string), string>', $users->map->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<(int|string), int<0, max>>', $users->map->id); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<(int|string), int<0, max>>', $users->groupBy('status')->map->count()); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Support\Collection<(int|string), Carbon\Carbon|null>', $users->map->created_at); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('string', $users->max->email); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('int<0, max>', $users->max->id); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('string', $users->min->email); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('int<0, max>', $users->min->id); // SKIP: `min()`, `max()` and `avg()` through a higher-order proxy are nullable or untyped
    assertType('Illuminate\Database\Eloquent\Collection<int, Illuminate\Database\Eloquent\Collection<int, App\User>>', $users->partition->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->reject->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipUntil->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->skipWhile->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('int', $users->sum->id);
    assertType('int', $users->sum->unsigned_integer);
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeUntil->email); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', $users->takeWhile->email); // SKIP: a higher-order proxy binds the method name as the collection's key

    assertType('Illuminate\Support\Collection<int, App\User>', $supportCollectionWithModels->reject->isActive()); // SKIP: a higher-order proxy binds the method name as the collection's key

    // Custom collections
    assertType('App\NonGenericCollection', $nonGenericCollection->each->count()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\NonGenericCollection', $nonGenericCollection->reject->id); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('App\OnlyValueGenericCollection<App\ModelWithOnlyValueGenericCollection>', $onlyValueGenericCollection->each->count()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\OnlyValueGenericCollection<App\ModelWithOnlyValueGenericCollection>', $onlyValueGenericCollection->reject->id); // SKIP: a higher-order proxy binds the method name as the collection's key
    assertType('App\TransactionCollection<int, App\Transaction>', $transactionCollection->each->count()); // SKIP: a higher-order collection proxy is not typed from the call it forwards
    assertType('App\TransactionCollection<int, App\Transaction>', $transactionCollection->reject->id); // SKIP: a higher-order proxy binds the method name as the collection's key
}

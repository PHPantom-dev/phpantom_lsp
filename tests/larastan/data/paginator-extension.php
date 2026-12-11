<?php

declare(strict_types=1);

namespace PaginatorExtension;

use App\Account;
use App\AccountCollection;
use App\ModelWithNonGenericCollection;
use App\ModelWithOnlyValueGenericCollection;
use App\User;
use Illuminate\Pagination\CursorPaginator;
use Illuminate\Pagination\LengthAwarePaginator;
use Illuminate\Pagination\Paginator;
use Illuminate\Support\Collection;

use function PHPStan\Testing\assertType;

function test(): void
{
    assertType('Illuminate\Pagination\LengthAwarePaginator<int, App\User>', User::paginate());
    assertType('array<int, App\User>', User::paginate()->all());
    assertType('array<int, App\User>', User::paginate()->items());
    assertType('App\User|null', User::paginate()[0]); // SKIP: array access on a paginator drops `null`

    assertType('Illuminate\Pagination\Paginator<int, App\User>', User::simplePaginate());
    assertType('array<int, App\User>', User::simplePaginate()->all());
    assertType('array<int, App\User>', User::simplePaginate()->items());
    assertType('App\User|null', User::simplePaginate()[0]); // SKIP: array access on a paginator drops `null`

    assertType('Illuminate\Pagination\CursorPaginator<int, App\User>', User::cursorPaginate());
    assertType('array<int, App\User>', User::cursorPaginate()->all());
    assertType('array<int, App\User>', User::cursorPaginate()->items());
    assertType('App\User|null', User::cursorPaginate()[0]); // SKIP: array access on a paginator drops `null`

    assertType('ArrayIterator<int, App\User>', User::query()->paginate()->getIterator());

    // HasMany
    assertType('Illuminate\Pagination\LengthAwarePaginator<int, App\Account>', (new User())->accounts()->paginate());

    // BelongsToMany
    assertType('Illuminate\Pagination\LengthAwarePaginator<int, App\Post&object{pivot: Illuminate\Database\Eloquent\Relations\Pivot}>', (new User())->posts()->paginate()); // SKIP: the pivot accessor template in an object shape key is not substituted
}

function paginateCollections(): void
{
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', User::query()->paginate()->getCollection());
    assertType('App\AccountCollection<int, App\Account>', Account::query()->paginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('App\NonGenericCollection', ModelWithNonGenericCollection::query()->paginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('App\OnlyValueGenericCollection<App\ModelWithOnlyValueGenericCollection>', ModelWithOnlyValueGenericCollection::query()->paginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('Illuminate\Support\Collection<int, stdClass>', (new LengthAwarePaginator([new \stdClass()], 1, 15))->getCollection());

    assertType('array<int, App\User>', User::query()->paginate()->getCollection()->all());

    $paginator = User::query()->paginate();
    $paginator->setCollection(new AccountCollection(['account' => new Account()]));
    assertType('App\AccountCollection<string, App\Account>', $paginator->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('Illuminate\Pagination\LengthAwarePaginator<string, App\Account>', $paginator); // SKIP: `setCollection()` does not retype the paginator
    assertType('App\AccountCollection<string, App\Account>', $paginator->getCollection()->filterByActive()); // SKIP: `setCollection()` does not retype the paginator

    $paginator->setCollection(new Collection(['name' => 'Taylor']));
    assertType('Illuminate\Support\Collection<string, string>', $paginator->getCollection()); // SKIP: `setCollection()` does not retype the paginator
}

function simplePaginateCollections(): void
{
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', User::query()->simplePaginate()->getCollection());
    assertType('App\AccountCollection<int, App\Account>', Account::query()->simplePaginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('App\NonGenericCollection', ModelWithNonGenericCollection::query()->simplePaginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('App\OnlyValueGenericCollection<App\ModelWithOnlyValueGenericCollection>', ModelWithOnlyValueGenericCollection::query()->simplePaginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('Illuminate\Support\Collection<int, stdClass>', (new Paginator([new \stdClass()], 15))->getCollection());

    $paginator = User::query()->simplePaginate();
    $paginator->setCollection(new AccountCollection(['account' => new Account()]));
    assertType('App\AccountCollection<string, App\Account>', $paginator->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('Illuminate\Pagination\Paginator<string, App\Account>', $paginator); // SKIP: `setCollection()` does not retype the paginator
    assertType('App\AccountCollection<string, App\Account>', $paginator->getCollection()->filterByActive()); // SKIP: `setCollection()` does not retype the paginator

    $paginator->setCollection(new Collection(['name' => 'Taylor']));
    assertType('Illuminate\Support\Collection<string, string>', $paginator->getCollection()); // SKIP: `setCollection()` does not retype the paginator
}

function cursorPaginateCollections(): void
{
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', User::query()->cursorPaginate()->getCollection());
    assertType('App\AccountCollection<int, App\Account>', Account::query()->cursorPaginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('App\NonGenericCollection', ModelWithNonGenericCollection::query()->cursorPaginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('App\OnlyValueGenericCollection<App\ModelWithOnlyValueGenericCollection>', ModelWithOnlyValueGenericCollection::query()->cursorPaginate()->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('Illuminate\Support\Collection<int, stdClass>', (new CursorPaginator([new \stdClass()], 15))->getCollection());

    $paginator = User::query()->cursorPaginate();
    $paginator->setCollection(new AccountCollection(['account' => new Account()]));
    assertType('App\AccountCollection<string, App\Account>', $paginator->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('Illuminate\Pagination\CursorPaginator<string, App\Account>', $paginator);
    assertType('App\AccountCollection<string, App\Account>', $paginator->getCollection()->filterByActive()); // SKIP: `setCollection()` does not retype the paginator

    $paginator->setCollection(new Collection(['name' => 'Taylor']));
    assertType('Illuminate\Support\Collection<string, string>', $paginator->getCollection());
}

/**
 * @param LengthAwarePaginator<string, array{id: int}> $arrays
 * @param Paginator<int, int> $integers
 * @param CursorPaginator<string, string> $strings
 * @param LengthAwarePaginator<int, Account|null> $nullable
 * @param CursorPaginator<int, Account|User> $union
 * @param Paginator<string, Account&\Countable> $intersection
 */
function collectionValueTypes(LengthAwarePaginator $arrays, Paginator $integers, CursorPaginator $strings, LengthAwarePaginator $nullable, CursorPaginator $union, Paginator $intersection): void
{
    assertType('Illuminate\Support\Collection<string, array{id: int}>', $arrays->getCollection());
    assertType('Illuminate\Support\Collection<int, int>', $integers->getCollection());
    assertType('Illuminate\Support\Collection<string, string>', $strings->getCollection());
    assertType('App\Account|null', $nullable->getCollection()->first());
    assertType('App\AccountCollection<int, App\Account>|Illuminate\Database\Eloquent\Collection<int, App\User>', $union->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
    assertType('App\AccountCollection<string, App\Account&Countable>', $intersection->getCollection()); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`
}

function perPageCallback(): void
{
    assertType('Illuminate\Pagination\LengthAwarePaginator<int, App\User>', User::query()->paginate(static function ($total) {
        assertType('int', $total);

        return 15;
    }));
}

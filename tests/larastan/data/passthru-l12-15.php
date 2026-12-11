<?php

namespace Passthru;

use App\User;

use function PHPStan\Testing\assertType;

function test() {
    assertType('int<0, max>', User::query()->getCountForPagination());
    assertType('mixed', User::query()->aggregate('sum', ['id'])); // SKIP: calls the Eloquent builder passes through to the query builder keep the Eloquent builder
    assertType('mixed', User::query()->doesntExistOr(fn () => 'x')); // SKIP: calls the Eloquent builder passes through to the query builder keep the Eloquent builder
    assertType('mixed', User::query()->existsOr(fn () => 'x')); // SKIP: calls the Eloquent builder passes through to the query builder keep the Eloquent builder
    assertType('Illuminate\Support\Collection', User::query()->explain());
    assertType('array{select: list<mixed>, from: list<mixed>, join: list<mixed>, where: list<mixed>, groupBy: list<mixed>, having: list<mixed>, order: list<mixed>, union: list<mixed>, unionOrder: list<mixed>}', User::query()->getRawBindings());
    assertType('string', User::query()->implode('name'));
    assertType('int', User::query()->insertOrIgnoreUsing(['name'], 'select 1'));
    assertType('float|int', User::query()->numericAggregate('sum', ['id']));
    assertType('mixed', User::query()->rawValue('max(id)')); // SKIP: calls the Eloquent builder passes through to the query builder keep the Eloquent builder
}

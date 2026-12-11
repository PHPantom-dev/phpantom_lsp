<?php

namespace CollectionOfType;

use Illuminate\Database\Eloquent\Collection;
use Illuminate\Database\Eloquent\Model;
use function PHPStan\Testing\assertType;

/**
 * @param collection-of<\App\User> $param
 * @param collection-of<\App\Role> $param2
 * @param collection-of<\App\User|\App\Role> $union
 */
function test($param, Collection $param2, Collection $union): void
{
    assertType('Illuminate\Database\Eloquent\Collection<(int|string), App\User>', $param); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('App\RoleCollection<(int|string), App\Role>', $param2); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('App\RoleCollection<(int|string), App\Role>|Illuminate\Database\Eloquent\Collection<(int|string), App\User>', $union); // SKIP: a model's custom collection is not substituted where the framework returns `Eloquent\Collection`

    assertType('Illuminate\Database\Eloquent\Collection<(int|string), App\User>', genericMethod(\App\User::class)); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('App\RoleCollection<(int|string), App\Role>', genericMethod(\App\Role::class)); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
}

/**
 * @template T of Model
 *
 * @param class-string<T> $class
 *
 * @return collection-of<T>
 */
function genericMethod(string $class): Collection
{
    return (new $class)->newCollection();
}

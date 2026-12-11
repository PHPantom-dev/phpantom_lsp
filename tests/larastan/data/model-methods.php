<?php

namespace ModelMethods;

use App\User;

use function PHPStan\Testing\assertType;

function test(User $user): void
{
    assertType('array{name: string, email: string}', $user->only('name', 'email')); // SKIP: `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes
    assertType('array{name: string, email: string}', $user->only(['name', 'email'])); // SKIP: `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes
    assertType('array{name: string, nonexistent: null}', $user->only(['name', 'nonexistent'])); // SKIP: `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes
    assertType('array<string, mixed>', $user->only(['name', $foo]));

    $columns = ['name', 'email'];
    $foo = 'nonexistent';
    assertType('array{name: string, email: string}', $user->only(...$columns)); // SKIP: `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes
    assertType('array{name: string, email: string}', $user->only($columns)); // SKIP: `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes
    assertType('array{nonexistent: null}', $user->only($foo)); // SKIP: `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes
    assertType( // SKIP: `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes
        'array{name: string, email: string, nonexistent: null}',
        $user->only([...$columns, $foo]),
    );
}

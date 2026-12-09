<?php

namespace CallableInUnion;

use function PHPStan\Testing\assertType;

/** @param array<string, mixed>|(callable(array<string, mixed>): array<string, mixed>) $_ */
function acceptArrayOrCallable($_)
{
}

acceptArrayOrCallable(fn ($parameter) => assertType('array<string, mixed>', $parameter));

acceptArrayOrCallable(function ($parameter) {
	assertType('array<string, mixed>', $parameter);
	return $parameter;
});

/**
 * @param (callable(string): void)|callable(int): void $a
 * @return void
 */
function acceptCallableOrCallableLikeArray($a): void
{

}

acceptCallableOrCallableLikeArray(function ($p) {
	assertType('int|string', $p); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only
});

acceptCallableOrCallableLikeArray(fn ($p) => assertType('int|string', $p)); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only

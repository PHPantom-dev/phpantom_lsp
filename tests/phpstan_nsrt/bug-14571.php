<?php

namespace Bug14571Types;

use function PHPStan\Testing\assertType;

/**
 * @template T of array
 * @param T $shape
 * @param array<key-of<T>, int> $vals
 * @return array<key-of<T>, int>
 */
function bind(array $shape, array $vals): array
{
	return $vals;
}

/**
 * @template T of array<string>
 * @param T $shape
 * @return array<value-of<T>, int>
 */
function flip(array $shape): array
{
	return [];
}

function (): void {
	assertType("array<'hp'|'id', int>", bind(['id' => 1, 'hp' => 2], [])); // SKIP: PHPantom gives `array<'id'|'hp'|never, int>`
	assertType("array<'a'|'b', int>", flip(['x' => 'a', 'y' => 'b']));
};

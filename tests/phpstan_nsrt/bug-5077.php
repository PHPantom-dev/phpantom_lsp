<?php

namespace Bug5077;

use function PHPStan\Testing\assertType;

/**
 * @param array<int, array<string, int|string>> $array
 */
function test(array &$array): void
{
	$array[] = ['test' => rand(), 'p' => 'test'];
}

function (): void {
	$array = [];
	$array['key'] = [];

	assertType('array{key: array{}}', $array);
	assertType('array{}', $array['key']);

	test($array['key']);
	assertType('array{key: non-empty-array<int, array<string, int|string>>}', $array); // PHPStan says `array{key: array<int, array<string, int|string>>}`; PHPantom is more precise here: the callee always appends to the array it is passed
	assertType('non-empty-array<int, array<string, int|string>>', $array['key']); // PHPStan says `array<int, array<string, int|string>>`; PHPantom is more precise here: the callee always appends to the array it is passed

	test($array['key']);
	assertType('array{key: non-empty-array<int, array<string, int|string>>}', $array); // PHPStan says `array{key: array<int, array<string, int|string>>}`; PHPantom is more precise here: the callee always appends to the array it is passed
	assertType('non-empty-array<int, array<string, int|string>>', $array['key']); // PHPStan says `array<int, array<string, int|string>>`; PHPantom is more precise here: the callee always appends to the array it is passed

	test($array['key']);
	assertType('array{key: non-empty-array<int, array<string, int|string>>}', $array); // PHPStan says `array{key: array<int, array<string, int|string>>}`; PHPantom is more precise here: the callee always appends to the array it is passed
	assertType('non-empty-array<int, array<string, int|string>>', $array['key']); // PHPStan says `array<int, array<string, int|string>>`; PHPantom is more precise here: the callee always appends to the array it is passed
};

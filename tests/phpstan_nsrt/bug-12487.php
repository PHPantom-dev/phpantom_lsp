<?php declare(strict_types = 1);

namespace Bug12487;

use function PHPStan\Testing\assertType;

/** @return array{true, int} | array{false, string} */
function foo(): array
{
	return (rand() & 1) !== 0 ? [true, 42] : [false, 'bar'];
}

function doFoo(): void
{
	[$isInteger, $value] = foo();
	if ($isInteger) {
		assertType('int', $value); // SKIP: PHPantom gives `int|string`
	} else {
		assertType('string', $value); // SKIP: PHPantom gives `int|string`
	}

	$ret = foo();
	assertType('array{false, string}|array{true, int}', $ret);
	if ($ret[0]) {
		assertType('int', $ret[1]);
	} else {
		assertType('string', $ret[1]);
	}
}

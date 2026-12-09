<?php

namespace UnresolvableTypes;

use function PHPStan\Testing\assertType;

/**
 * @param array<int, int, int> $arrayWithTooManyArgs
 * @param iterable<int, int, int> $iterableWithTooManyArgs
 * @param \Foo<int> $genericFoo
 */
function test(
	$arrayWithTooManyArgs,
	$iterableWithTooManyArgs,
	$genericFoo
) {
	assertType('mixed', $arrayWithTooManyArgs); // SKIP: PHPantom gives `array<int, int, int>`
	assertType('mixed', $iterableWithTooManyArgs); // SKIP: PHPantom gives `iterable<int, int, int>`
	assertType('Foo<int>', $genericFoo);
}

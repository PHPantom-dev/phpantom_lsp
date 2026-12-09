<?php declare(strict_types = 1);

namespace Bug12208;

use function PHPStan\Testing\assertType;

/**
 * @phpstan-type Foo = array{baz: string, bar: int}
 * @return Foo
 */
function foo(): array
{
	/** @var Foo */
	return [];
}

/**
 * @phpstan-type Foo = array{baz: string, bar: int}
 */
class A {
	/**
	 * @return Foo
	 */
	public function foo(): array
	{
		/** @var Foo */
		return [];
	}
}

function (A $a): void {
	assertType('array{baz: string, bar: int}', foo()); // SKIP: PHPantom gives `array`
	assertType('array{baz: string, bar: int}', $a->foo());
};

<?php // lint >= 8.0

namespace Bug5782bPhp8;

use function PHPStan\Testing\assertType;

class X
{
	public function classMethod(): void
	{
	}

	static public function staticMethod(): void
	{
	}
}

function doFoo(): void {
	assertType('false', is_callable(['Bug5782bPhp8\X', 'classMethod'])); // should be true on php7, false on php8

	assertType('false', is_callable('Bug5782bPhp8\X::classMethod')); // should be true on php7, false on php8

}

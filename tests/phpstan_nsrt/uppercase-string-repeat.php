<?php

namespace UppercaseStringStrRepeat;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param uppercase-string $uppercase
	 */
	public function doRepeat(string $string, string $uppercase): void
	{
		assertType('string', str_repeat($string, 5));
	}

}

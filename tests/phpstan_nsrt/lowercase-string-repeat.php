<?php

namespace LowercaseStringStrRepeat;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param lowercase-string $lowercase
	 */
	public function doRepeat(string $string, string $lowercase): void
	{
		assertType('string', str_repeat($string, 5));
	}

}

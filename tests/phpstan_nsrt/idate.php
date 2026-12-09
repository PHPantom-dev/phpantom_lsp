<?php

namespace PHPStan\Analyser\nsrt;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param 'h'|'H' $hour
	 * @param 'm'|string $format
	 */
	public function doFoo(string $string, string $hour, string $format): void
	{
		assertType('int<1, 31>', idate('j')); // SKIP: PHPantom gives `int|false`
		assertType('int<1, 7>', idate('N')); // SKIP: PHPantom gives `int|false`
		assertType('int', idate('Y')); // SKIP: PHPantom gives `int|false`
		assertType('false', idate('wrong')); // SKIP: PHPantom gives `int|false`
		assertType('false', idate('')); // SKIP: PHPantom gives `int|false`
		assertType('int|false', idate($string));
		assertType('int<0, 23>', idate($hour)); // SKIP: PHPantom gives `int|false`
		assertType('int|false', idate($format));
	}

}

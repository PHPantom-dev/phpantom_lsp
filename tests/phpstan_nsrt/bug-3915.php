<?php

namespace Bug3915;

use function PHPStan\Testing\assertType;

class HelloWorld
{

	public function sayHello(): void
	{
		$lengths = [0];
		foreach ([1] as $row) {
			$lengths[] = self::getInt();
		}
		assertType('array{0, int}', $lengths); // PHPantom walks a loop over a short literal list once per entry, so this is what the loop leaves after its last entry
	}

	public static function getInt(): int
	{
		return 5;
	}

}

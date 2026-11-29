<?php declare(strict_types=1);

namespace Bug11384;

use function PHPStan\Testing\assertType;

class Bar
{
	public const VAL = 3;
}

class HelloWorld
{
	public function sayHello(string $s): void
	{
		if (preg_match('{(' . Bar::VAL . ')}', $s, $m)) {
			assertType("array{non-falsy-string&numeric-string, '3'}", $m); // PHPStan says `array{non-empty-string, '3'}`, but the whole match holds only digits
		}
	}
}

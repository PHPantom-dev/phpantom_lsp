<?php declare(strict_types = 1);

namespace Bug12665;

use function PHPStan\Testing\assertType;

class Broken
{
	/** @return array{a: string, b: int, c: int} */
	public function break(string $s, int $i): array
	{
		$array = ['a' => $s];
		foreach (['b', 'c'] as $letter) {
			$array[$letter] = $i;
		}
		// PHPStan says `array{a: string, b?: int, c?: int}`. The loop runs over both
		// literal keys, so each is written.
		assertType('array{a: string, b: int, c: int}', $array);
		return $array;
	}
}

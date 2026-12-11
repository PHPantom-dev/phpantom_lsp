<?php

namespace Bug8084b;

use Exception;
use function array_shift;
use function PHPStan\Testing\assertType;

class Bug8084
{
	/**
	 * @param array{a: 0, b?: 1} $arr
	 * @throws Exception
	 */
	public function run(array $arr): void
	{
		assertType('0|1', array_shift($arr) ?? throw new Exception());
		assertType('0|1|null', array_shift($arr)); // PHPStan says `1|null`, reading a PHPDoc shape's keys in the order they are written
	}
}

<?php

namespace DateIntervalFormat;

use DateInterval;

use function PHPStan\Testing\assertType;

class Foo
{
	/**
	 * @param string           $string
	 * @param non-empty-string $nonEmptyString
	 * @param '%Y'|'%D'        $unionString1
	 * @param '%Y'|'%y'        $unionString2
	 *
	 * @return void
	 */
	public function test(
		DateInterval $dateInterval,
		string $string,
		string $nonEmptyString,
		string $unionString1,
		string $unionString2,
	): void {
		assertType('string', $dateInterval->format($string));



	}
}

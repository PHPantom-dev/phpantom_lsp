<?php

namespace StrShuffle;

use function PHPStan\Testing\assertType;

class X {
	const ABC = 'abcdef';

	/**
	 * @param non-empty-string $nonES
	 * @param non-falsy-string $nonFalsyString
	 * @param numeric-string $numericString
	 * @param lowercase-string $lowercaseString
	 * @param uppercase-string $uppercaseString
	 * @param uppercase-string&non-empty-string $uppercaseNonEmptyString
	 */
	function doFoo(string $s, $nonES):void {
		assertType('string', str_shuffle($s));
	}
}

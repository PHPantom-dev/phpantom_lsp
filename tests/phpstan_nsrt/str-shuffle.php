<?php

namespace StrShuffle;

use function PHPStan\Testing\assertType;

class X {
	const ABC = 'abcdef';

	/**
	 * @param non-empty-string $nonES
	 */
	function doFoo(string $s, $nonES):void {
		assertType('string', str_shuffle($s));
	}
}

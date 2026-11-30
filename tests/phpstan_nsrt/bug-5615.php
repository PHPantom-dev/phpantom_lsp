<?php

namespace Bug5615;

use function PHPStan\Testing\assertType;

class Foo
{

	public function doFoo(): void
	{
		$cb = function (bool &$save): void {

		};
		$save = true;
		$cb($save);
		assertType('bool', $save); // PHPStan says `mixed`; PHPantom is more precise here: a by-reference parameter leaves the type the callable declares for it, as a declared function's does
	}

	/**
	 * @param callable(bool &$save): void $call
	 */
	function get(callable $call) {
		$save = true;
		$call($save);
		assertType('bool', $save); // PHPStan says `mixed`; PHPantom is more precise here: a by-reference parameter leaves the type the callable declares for it, as a declared function's does
	}

}

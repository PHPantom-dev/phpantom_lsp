<?php

namespace Bug2945;

use function PHPStan\Testing\assertNativeType;
use function PHPStan\Testing\assertType;

class A{
	/**
	 * @param \stdClass[] $blocks
	 *
	 * @return void
	 */
	public function doFoo(array $blocks){
		foreach($blocks as $b){
			if(!($b instanceof \stdClass)){
				assertType('stdClass', $b); // PHPStan says `*NEVER*`, but the element type is only documented, so the guard leaves it as the docblock declares it
				assertNativeType('mixed~stdClass', $b);
				throw new \TypeError();
			}
			$pk = new \Exception();

			$pk->x = $b->x;
		}
	}

	/**
	 * @param \stdClass[] $blocks
	 *
	 * @return void
	 */
	public function doBar(array $blocks){
		foreach($blocks as $b){
			if(!($b instanceof \stdClass)){
				assertType('stdClass', $b); // PHPStan says `*NEVER*`, but the element type is only documented, so the guard leaves it as the docblock declares it
				assertNativeType('mixed~stdClass', $b);
				throw new \TypeError();
			}
			$pk = new \Exception();

			$x = $b->x;
		}
	}
}

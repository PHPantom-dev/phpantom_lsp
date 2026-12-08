<?php

namespace Bug4741;

use function PHPStan\Testing\assertType;

class Foo
{

	public function isAnObject($object): void {
		$class = get_class($object);
		assertType('class-string<object>', $class); // PHPStan says `class-string|false`; PHP 8's `get_class()` throws on a non-object instead of returning `false`
	}

}

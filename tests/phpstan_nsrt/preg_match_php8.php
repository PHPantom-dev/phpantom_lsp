<?php // lint >= 8.0

namespace PregMatchPhp8;

use function PHPStan\Testing\assertType;

class Foo {
	public function doFoo() {
		assertType('0|1|false', preg_match('{}', ''));

	}
}

<?php // lint >= 8.3

namespace JsonValidate;

use function PHPStan\Testing\assertType;

class Foo
{

	public function doFoo(string $s): void
	{
		if (json_validate($s)) {
		} else {
			assertType('string', $s);
		}
	}

}

<?php

namespace Bug3993;

use function PHPStan\Testing\assertType;

class Foo
{

	public function doFoo($arguments)
	{
		if (!isset($arguments) || count($arguments) === 0) {
			return;
		}

		assertType('mixed~(array{}|null)', $arguments); // SKIP: a type with a subtracted part (`mixed~…`) is not modelled

		array_shift($arguments);

		assertType('array', $arguments);
		assertType('int<0, max>', count($arguments));
	}

}

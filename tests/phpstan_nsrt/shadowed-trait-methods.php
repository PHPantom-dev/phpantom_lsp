<?php

namespace ShadowedTraitMethods;

use function PHPStan\Testing\assertType;

trait FooTrait
{

	public function doFoo()
	{
		$a = 1;
		// PHPStan asserts 'foo' here, which it never evaluates: BarTrait's doFoo()
		// shadows this one. PHPantom reads every method body.
		assertType('1', $a);
	}

}

trait BarTrait
{

	use FooTrait;

	public function doFoo()
	{
		$a = 2;
		assertType('2', $a);
	}

}

class Foo
{

	use BarTrait;

}

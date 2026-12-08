<?php

namespace Bug3019;

use function PHPStan\Testing\assertType;

trait FooTrait
{
	public function doFoo(): void
	{
		assertType("'Bug3019'", __NAMESPACE__); // PHPStan says `literal-string`; a trait's namespace is fixed
	}

	public function doFooBaz(): void
	{
		$key = __CLASS__ === 'Bug3019\Foo' ? 'display' : 'layout';
	}
}

class Foo
{
	use FooTrait;

	public function doFooBar(): void
	{
		assertType('class-string<Foo>', __CLASS__); // PHPStan says `'Bug3019\\Foo'`
		assertType("'Bug3019'", __NAMESPACE__);
	}
}

class Bar
{
	use FooTrait;
}

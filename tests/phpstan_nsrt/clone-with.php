<?php // lint >= 8.5

namespace CloneWithType;

use function PHPStan\Testing\assertType;

class Foo
{

	public function doFoo(?object $object, $mixed): void
	{
		assertType('object', clone($object, [])); // SKIP: PHPantom gives `?object`
		assertType('object', clone($mixed, []));
		assertType('static(CloneWithType\\Foo)', clone(new $this, [])); // SKIP: PHPantom gives `Foo`
		assertType('static(CloneWithType\\Foo)', clone(new static, [])); // SKIP: PHPantom gives `Foo`
		assertType(self::class, clone(new self, []));
	}

	public function doBar(object $object): void
	{
		assertType('object&hasProperty(bar)&hasProperty(foo)', clone($object, [ // SKIP: PHPantom gives `object`
			'foo' => 1,
			'bar' => 2,
		]));
	}

}

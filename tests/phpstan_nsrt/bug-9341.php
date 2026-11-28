<?php // lint >= 8.0

declare(strict_types = 1);

namespace Bug9341;

use function PHPStan\Testing\assertType;

interface MyInterface {}

trait MyTrait
{
	public static function parse(): mixed
	{
		$class = get_called_class();
		assertType('class-string<static(Bug9341\MyAbstractBase)>', $class); // SKIP: `static::class` and `get_called_class()` drop the late static binding, typing `class-string<C>` rather than `class-string<static(C)>`
		if (!is_a($class, MyInterface::class, true)) {
			return false;
		}
		assertType('class-string<Bug9341\MyInterface&static(Bug9341\MyAbstractBase)>', $class); // SKIP: `static::class` and `get_called_class()` drop the late static binding, typing `class-string<C>` rather than `class-string<static(C)>`
		$fileObject = new $class();
		assertType('Bug9341\MyInterface&static(Bug9341\MyAbstractBase)', $fileObject); // SKIP: `static::class` and `get_called_class()` drop the late static binding, typing `class-string<C>` rather than `class-string<static(C)>`
		return $fileObject;
	}
}

abstract class MyAbstractBase {
	use MyTrait;
}

class MyClass extends MyAbstractBase implements MyInterface
{

}

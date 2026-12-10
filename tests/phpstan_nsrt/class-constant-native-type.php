<?php // lint >= 8.3

namespace ClassConstantNativeType;

use function PHPStan\Testing\assertNativeType;
use function PHPStan\Testing\assertType;

class Foo
{

	public const int FOO = 1;

	public function doFoo(): void
	{
		assertType('1', self::FOO);
		assertType('int', static::FOO); // SKIP: static::CONST over-narrows to the declaring class's value
		assertType('int', $this::FOO); // SKIP: static::CONST over-narrows to the declaring class's value
	}

}

final class FinalFoo
{

	public const int FOO = 1;

	public function doFoo(): void
	{
		assertType('1', self::FOO);
		assertType('1', static::FOO);
		assertType('1', $this::FOO);
	}

}

class FooWithPhpDoc
{

	/** @var positive-int */
	public const int FOO = 1;

	public function doFoo(): void
	{
		assertType('1', self::FOO);
		assertType('int<1, max>', static::FOO); // SKIP: static::CONST over-narrows to the declaring class's value
		assertType('int<1, max>', $this::FOO); // SKIP: static::CONST over-narrows to the declaring class's value
	}

}

final class FinalFooWithPhpDoc
{

	/** @var positive-int */
	public const int FOO = 1;

	public function doFoo(): void
	{
		assertType('1', self::FOO);
		assertType('1', static::FOO);
		assertType('1', $this::FOO);
	}

}

class FooWithOnlyPhpDoc
{

	/** @var non-empty-string */
	public const FOO = 'foo';

	/** @var non-empty-string */
	final public const FINAL_FOO = 'foo';

	public function doFoo(self $foo): void
	{
		assertType('\'foo\'', self::FOO);
		assertType('non-empty-string', static::FOO); // SKIP: static::CONST over-narrows to the declaring class's value
		assertType('non-empty-string', $foo::FOO); // SKIP: static::CONST over-narrows to the declaring class's value
		assertNativeType('\'foo\'', self::FOO);
		assertNativeType('mixed', static::FOO);
		assertNativeType('mixed', $foo::FOO);

		assertType('\'foo\'', static::FINAL_FOO); // PHPStan says `non-empty-string`; PHPantom is more precise: the constant is final
		assertNativeType('\'foo\'', static::FINAL_FOO);
	}

}

final class FinalFooWithOnlyPhpDoc
{

	/** @var non-empty-string */
	public const FOO = 'foo';

	public function doFoo(): void
	{
		assertType('\'foo\'', static::FOO);
		assertNativeType('\'foo\'', static::FOO);
	}

}

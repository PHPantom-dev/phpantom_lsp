<?php // lint >= 8.1

namespace EnumTypeAssertionsImportAlias;

use function PHPStan\Testing\assertType;

/**
 * @phpstan-import-type TypeAlias from \EnumTypeAssertions\EnumWithTypeAliases as TypeAlias2
 */
enum Foo
{

	/**
	 * @param TypeAlias2 $p
	 * @return TypeAlias2
	 */
	public function doFoo($p)
	{
		assertType('array{foo: int, bar: string}', $p);
	}

	public function doBar()
	{
		assertType('array{foo: int, bar: string}', $this->doFoo());
	}

}

// Inlined from upstream's `nsrt/enums.php`, without its assertions.
namespace EnumTypeAssertions;

use function in_array;
use function PHPStan\Testing\assertType;

enum Foo
{

	case ONE;
	case TWO;

	public function doFoo(): void
	{
		if ($this === self::ONE) {
			return;
		} else {
		}

	}

}


class FooClass
{

	public function doFoo(Foo $foo): void
	{
	}

}

enum Bar : string
{

	case ONE = 'one';
	case TWO = 'two';

}

class BarClass
{

	public function doFoo(string $s, Bar $bar): void
	{


	}

}

enum Baz : int
{

	case ONE = 1;
	case TWO = 2;
	const THREE = 3;
	const FOUR = 4;

}

class BazClass
{

	public function doFoo(int $i, Baz $baz): void
	{



	}

	/**
	 * @param Baz::ONE $enum
	 * @param Baz::THREE $constant
	 * @return void
	 */
	public function doBar($enum, $constant): void
	{
	}

	/**
	 * @param Baz::ONE $enum
	 * @param Baz::THREE $constant
	 * @return void
	 */
	public function doBaz(Baz $enum, $constant): void
	{
	}

	/**
	 * @param Foo::* $enums
	 * @return void
	 */
	public function doLorem($enums): void
	{
	}

}

class Lorem
{

	public function doFoo(Foo $foo): void
	{
		if ($foo === Foo::ONE) {
			return;
		}

	}

	public function doBar(Foo $foo): void
	{
		if (Foo::ONE === $foo) {
			return;
		}

	}

	public function doBaz(Foo $foo): void
	{
		if ($foo === Foo::ONE) {
			if ($foo === Foo::TWO) {
			} else {
			}

		}
	}

	public function doClass(Foo $foo): void
	{
	}

}

class EnumInConst
{

	const TEST = [Foo::ONE];

	public function doFoo()
	{
	}

}

/** @template T */
interface GenericInterface
{

	/** @return T */
	public function doFoo();

}

/** @implements GenericInterface<int> */
enum EnumImplementsGeneric: int implements GenericInterface
{

	case ONE = 1;

	public function doFoo()
	{
		return 1;
	}

}

class TestEnumImplementsGeneric
{

	public function doFoo(EnumImplementsGeneric $e): void
	{
	}

}

class MixedMethod
{

	public function doFoo(): int
	{
		return 1;
	}

}

/** @mixin MixedMethod */
enum EnumWithMixin
{

}

function (EnumWithMixin $i): void {
};

/**
 * @phpstan-type TypeAlias array{foo: int, bar: string}
 */
enum EnumWithTypeAliases
{

	/**
	 * @param TypeAlias $p
	 * @return TypeAlias
	 */
	public function doFoo($p)
	{
	}

	public function doBar()
	{
	}

}

class InArrayEnum
{

	/** @var list<Foo> */
	private $list;

	public function doFoo(Foo $foo): void
	{
		if (in_array($foo, $this->list, true)) {
			return;
		}

	}

}

class LooseComparisonWithEnums
{
	public function testEquality(Foo $foo, Bar $bar, Baz $baz, string $s, int $i, bool $b): void
	{



	}

	public function testNonEquality(Foo $foo, Bar $bar, Baz $baz, string $s, int $i, bool $b): void
	{



	}
}

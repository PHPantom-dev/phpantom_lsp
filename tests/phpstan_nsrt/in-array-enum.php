<?php // lint >= 8.1

declare(strict_types=1);

namespace InArrayEnum;

use function PHPStan\Testing\assertType;

enum FooUnitEnum
{
	case A;
	case B;
}

class Foo
{

	/**
	 * @param array<string> $strings
	 * @param array<int> $ints
	 */
	public function nonConstantValues(FooUnitEnum $a, array $strings, array $ints): void
	{

		assertType('bool', in_array($a->name, $strings, true));
		assertType('bool', in_array($a->name, $strings, false));
		assertType('bool', in_array($a->name, $strings));

		assertType('bool', in_array($a->name, $ints, false));
		assertType('bool', in_array($a->name, $ints));
	}

	public function looseCheckEnumSpecifyNeedle(mixed $v): void
	{
		if (in_array($v, FooUnitEnum::cases())) {
			assertType('InArrayEnum\FooUnitEnum|true', $v); // PHPStan says `InArrayEnum\FooUnitEnum::A|InArrayEnum\FooUnitEnum::B`, which are all of its cases, but `true` loosely equals any object

			if (in_array($v, ['A', null, FooUnitEnum::B])) {
				assertType('InArrayEnum\FooUnitEnum::B|true', $v); // PHPStan says `InArrayEnum\FooUnitEnum::B`, but `true` loosely equals `'A'` and any object
			}
		}

	}

	/** @param array<FooUnitEnum|int> $haystack */
	public function looseCheckEnumSpecifyHaystack(array $haystack): void
	{
		if (! in_array(FooUnitEnum::A, $haystack)) {
			assertType('array<InArrayEnum\FooUnitEnum::B|int>', $haystack);
		}

		if (! in_array(rand() ? FooUnitEnum::A : FooUnitEnum::B, $haystack, true)) {
			assertType('array<InArrayEnum\FooUnitEnum|int>', $haystack);
		}

		if (! in_array(rand() ? 5 : 6, $haystack, true)) {
			assertType('array<InArrayEnum\FooUnitEnum|int>', $haystack);
		}

		if (! in_array(rand() ? 5 : rand(), $haystack, true)) {
			assertType('array<InArrayEnum\FooUnitEnum|int>', $haystack);
		}
	}

	/** @param array<FooUnitEnum|string|null> $haystack */
	public function skipUnsafeLooseComparison(?FooUnitEnum $v, array $haystack): void
	{
		if (in_array($v, $haystack, false)) {
			assertType('InArrayEnum\FooUnitEnum|null', $v);
		}
	}

}

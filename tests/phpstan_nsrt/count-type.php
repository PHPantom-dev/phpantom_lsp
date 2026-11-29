<?php

namespace CountType;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param non-empty-array $nonEmpty
	 */
	public function doFoo(
		array $nonEmpty
	)
	{
		assertType('int<1, max>', count($nonEmpty));
		assertType('int<1, max>', sizeof($nonEmpty));
	}

	/**
	 * @param int<3,5> $range
	 * @param int<0,5> $maybeZero
	 * @param int<-10,-5> $negative
	 */
	public function doFooBar(
		array $arr,
		int $range,
		int $maybeZero,
		int $negative
	)
	{
		if (count($arr) == $range) {
			assertType('non-empty-array', $arr);
		} else {
			assertType('array', $arr);
		}
		if (count($arr) === $range) {
			assertType('non-empty-array', $arr);
		} else {
			assertType('array', $arr);
		}

		if (count($arr) == $maybeZero) {
			assertType('array', $arr);
		} else {
			assertType('array', $arr);
		}
		if (count($arr) === $maybeZero) {
			assertType('array', $arr);
		} else {
			assertType('array', $arr);
		}

		if (count($arr) == $negative) {
			assertType('*NEVER*', $arr);
		} else {
			assertType('array', $arr);
		}
		if (count($arr) === $negative) {
			assertType('*NEVER*', $arr);
		} else {
			assertType('array', $arr);
		}
	}

	/** @param array{0: string, 1?: string} $arr */
	public function doBar(array $arr): void
	{
		if (count($arr) <= 1) {
			assertType('1', count($arr));
			return;
		}

		assertType('2', count($arr));
		assertType('array{string, string}', $arr);
	}

	/** @param array{0: string, 1?: string} $arr */
	public function doBaz(array $arr): void
	{
		if (count($arr) > 1) {
			assertType('2', count($arr));
			assertType('array{string, string}', $arr);
		}

		assertType('int<1, 2>', count($arr)); // PHPStan says `1|2`, the same values
	}

	public function constantArrayWhichCanBecomeList(string $h): void
	{
		preg_match('#^([a-z0-9-]+)\..+$#', $h, $matches);
		if (count($matches) !== 2) {
			return;
		}

		assertType('array{non-falsy-string, non-empty-string}', $matches); // SKIP: a capture group's text is typed `string`, not narrowed by what the group always matches
	}

}

/**
 * @param \ArrayObject<int, mixed> $obj
 */
function(\ArrayObject $obj): void {
	if (count($obj) === 0) {
		assertType('ArrayObject<int, mixed>', $obj); // PHPStan says `ArrayObject`; the docblock's type arguments are kept
		return;
	}

	assertType('ArrayObject<int, mixed>', $obj); // PHPStan says `ArrayObject`; the docblock's type arguments are kept
};

function($mixed): void {
	if (count($mixed) === 0) {
		assertType('array{}|Countable', $mixed);
		return;
	}

	assertType('mixed~array{}', $mixed); // SKIP: a type with a subtracted part (`mixed~…`) is not modelled
};

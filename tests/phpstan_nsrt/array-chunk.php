<?php declare(strict_types = 1);

namespace ArrayChunk;

use function PHPStan\Testing\assertType;

class Foo
{

	public function generalArrays(array $arr): void
	{
		/** @var mixed[] $arr */
		assertType('list<non-empty-list<mixed>>', array_chunk($arr, 2));
		assertType('list<non-empty-array<mixed>>', array_chunk($arr, 2, true));

		/** @var array<string, int> $arr */
		assertType('list<non-empty-list<int>>', array_chunk($arr, 2));
		assertType('list<non-empty-array<string, int>>', array_chunk($arr, 2, true));

		/** @var non-empty-array<int|string, bool> $arr */
		assertType('non-empty-list<non-empty-list<bool>>', array_chunk($arr, 1));
		assertType('non-empty-list<non-empty-array<int|string, bool>>', array_chunk($arr, 1, true));
	}


	public function constantArrays(array $arr): void
	{
		/** @var array{a: 0, 17: 1, b: 2} $arr */
		assertType('array{array{0, 1}, array{2}}', array_chunk($arr, 2));
		assertType('array{array{a: 0, 17: 1}, array{b: 2}}', array_chunk($arr, 2, true));
		assertType('array{array{0}, array{1}, array{2}}', array_chunk($arr, 1));
		assertType('array{array{a: 0}, array{17: 1}, array{b: 2}}', array_chunk($arr, 1, true));
	}

	public function constantArraysWithOptionalKeys(array $arr): void
	{
		/** @var array{a: 0, b?: 1, c: 2} $arr */
		assertType('array{0: array{a: 0, b?: 1, c?: 2}, 1?: array{c: 2}}', array_chunk($arr, 2, true)); // PHPStan marks every piece required, but a piece past the required entries may not be there, and holds what can land in it when it is
		assertType('array{array{a: 0, b?: 1, c: 2}}', array_chunk($arr, 3, true));
		assertType('array{0: array{a: 0}, 1: array{b?: 1, c?: 2}, 2?: array{c: 2}}', array_chunk($arr, 1, true)); // PHPStan marks every piece required, but a piece past the required entries may not be there, and holds what can land in it when it is

		/** @var array{a?: 0, b?: 1, c?: 2} $arr */
		assertType('array{0?: array{a?: 0, b?: 1, c?: 2}, 1?: array{c: 2}}', array_chunk($arr, 2, true)); // PHPStan marks every piece required, but a piece past the required entries may not be there, and holds what can land in it when it is
	}

	/**
	 * @param int<2, 3> $positiveRange
	 * @param 2|3 $positiveUnion
	 */
	public function chunkUnionTypeLength(array $arr, $positiveRange, $positiveUnion) {
		/** @var array{a: 0, b?: 1, c: 2} $arr */
		assertType('array{0: array{0, 1|2}, 1?: array{2}}|array{list{0: 0, 1: 1|2, 2?: 2}}', array_chunk($arr, $positiveRange)); // PHPStan gives a piece cut past an optional entry one entry more than it can hold, and a piece past the required entries an optional entry where it holds one
		assertType('array{0: array{a: 0, b?: 1, c?: 2}, 1?: array{c: 2}}', array_chunk($arr, $positiveRange, true)); // PHPStan's second piece holds `c?: 2`, but it is there only when it holds `c`
		assertType('array{0: array{0, 1|2}, 1?: array{2}}|array{list{0: 0, 1: 1|2, 2?: 2}}', array_chunk($arr, $positiveUnion)); // as above
		assertType('array{0: array{a: 0, b?: 1, c?: 2}, 1?: array{c: 2}}', array_chunk($arr, $positiveUnion, true)); // as above
	}

	/**
	 * @param positive-int $positiveInt
	 * @param int<50, max> $bigger50
	 */
	public function lengthIntRanges(array $arr, int $positiveInt, int $bigger50) {
		assertType('list<non-empty-list>', array_chunk($arr, $positiveInt));
		assertType('list<non-empty-list>', array_chunk($arr, $bigger50));
	}

	/**
	 * @param int<1, 4> $oneToFour
	 * @param int<1, 5> $tooBig
	 */
	function testLimits(array $arr, int $oneToFour, int $tooBig) {
		/** @var array{a: 0, b?: 1, c: 2, d: 3} $arr */
		assertType('array{0: array{0}, 1: array{1|2}, 2: array{2|3}, 3?: array{3}}|array{array{0, 1|2}, list{0: 2|3, 1?: 3}}|array{0: array{0, 1|2, 2|3}, 1?: array{3}}|array{list{0: 0, 1: 1|2, 2: 2|3, 3?: 3}}', array_chunk($arr, $oneToFour)); // PHPStan gives a piece cut past an optional entry one entry more than it can hold, marks every piece required, and joins the lengths 2 and 4 into one shape
		assertType('non-empty-list<non-empty-list<0|1|2|3>>', array_chunk($arr, $tooBig));
	}

	/** @param array<string, string> $map */
	public function offsets(array $arr, array $map): void
	{
		if (array_key_exists('foo', $arr)) {
			assertType('non-empty-list<non-empty-list>', array_chunk($arr, 2));
			assertType('non-empty-list<non-empty-array>', array_chunk($arr, 2, true));
		}
		if (array_key_exists('foo', $arr) && $arr['foo'] === 'bar') {
			assertType('non-empty-list<non-empty-list>', array_chunk($arr, 2));
			assertType('non-empty-list<non-empty-array>', array_chunk($arr, 2, true));
		}

		if (array_key_exists('foo', $map)) {
			assertType('non-empty-list<non-empty-list<string>>', array_chunk($map, 2));
			assertType('non-empty-list<non-empty-array<string, string>>', array_chunk($map, 2, true));
		}
		if (array_key_exists('foo', $map) && $map['foo'] === 'bar') {
			assertType('non-empty-list<non-empty-list<string>>', array_chunk($map, 2));
			assertType('non-empty-list<non-empty-array<string, string>>', array_chunk($map, 2, true));
		}
	}

}

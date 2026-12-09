<?php

namespace ArraySpreadOperator;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param array<int, int> $integersArray
	 * @param array<int, int> $integersIterable
	 */
	public function doFoo(
		array $integersArray,
		iterable $integersIterable
	)
	{
		$integersOne = [1, 2, 3, ...$integersArray];
		$integersTwo = [1, 2, 3, ...$integersIterable];
		$integersThree = [1, 2, ...[3, 4, 5], 6, 7];

		$integersFour = array(1, 2, 3, ...$integersArray);
		$integersFive = array(1, 2, 3, ...$integersIterable);
		$integersSix = array(1, 2, ...[3, 4, 5], 6, 7);

		$integersSeven = array(1, 2, ...array(3, 4, 5), 6, 7);
		assertType('list{1, 2, 3, ...<int>}', $integersOne); // PHPStan says `non-empty-list<int>`; PHPantom is more precise: the entries before the spread keep their values
		assertType('list{1, 2, 3, ...<int>}', $integersTwo); // PHPStan says `non-empty-list<int>`; PHPantom is more precise: the entries before the spread keep their values
		assertType('array{1, 2, 3, 4, 5, 6, 7}', $integersThree);
		assertType('list{1, 2, 3, ...<int>}', $integersFour); // PHPStan says `non-empty-list<int>`; PHPantom is more precise: the entries before the spread keep their values
		assertType('list{1, 2, 3, ...<int>}', $integersFive); // PHPStan says `non-empty-list<int>`; PHPantom is more precise: the entries before the spread keep their values
		assertType('array{1, 2, 3, 4, 5, 6, 7}', $integersSix);
		assertType('array{1, 2, 3, 4, 5, 6, 7}', $integersSeven);
	}

}

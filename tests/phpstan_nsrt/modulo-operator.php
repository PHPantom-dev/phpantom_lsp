<?php

namespace ModuloOperator;

use function PHPStan\Testing\assertType;

class Foo
{
	/**
	 * @param positive-int $p
	 * @param int<5, 10> $range
	 * @param int<0, max> $zeroOrMore
	 * @param 1|2|3 $intConst
	 * @param int<min, 3>|int<4, max> $unionRange
	 * @param int<min, 3>|7 $hybridUnionRange
	 */
	function doBar(int $i, int $j, $p, $range, $zeroOrMore, $intConst, $unionRange, $hybridUnionRange, $mixed)
	{


		assertType('0|1|2', $intConst % 3); // SKIP: PHPantom gives `int`



		assertType('int', $i % $unionRange);



		if ($i === 0) {
			return;
		}

		assertType('int', $j % $i);
	}

	function moduleOne(int $i, float $f) {
		assertType('0', true % '1'); // SKIP: PHPantom gives `int`
		assertType('0', false % '1'); // SKIP: PHPantom gives `int`
		assertType('0', null % '1'); // SKIP: PHPantom gives `int`
		assertType('0', -1 % '1');
		assertType('0', 0 % '1');
		assertType('0', 1 % '1');
		assertType('0', '1' % '1');
		assertType('0', 1.24 % '1'); // SKIP: PHPantom gives `int`

		assertType('0', $i % 1.0); // SKIP: PHPantom gives `int`
		assertType('0', $f % 1.0); // SKIP: PHPantom gives `int`

		assertType('0', $i % '1.0'); // SKIP: PHPantom gives `int`
		assertType('0', $f % '1.0'); // SKIP: PHPantom gives `int`

		assertType('0', $i % '1'); // SKIP: PHPantom gives `int`
		assertType('0', $f % '1'); // SKIP: PHPantom gives `int`

		assertType('0', $i % true); // SKIP: PHPantom gives `int`
		assertType('0', $f % true); // SKIP: PHPantom gives `int`

		$i %= '1';
		$f %= '1';
		assertType('0', $i); // SKIP: PHPantom gives `int`
		assertType('0', $f); // SKIP: PHPantom gives `int`
	}
}

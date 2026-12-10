<?php // lint >= 8.0

namespace FloatRangeArithmetic;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param float<1, 2> $a
	 * @param float<-3, 4> $b
	 * @param positive-float $p
	 * @param non-negative-float $nn
	 * @param finite-float $fin
	 * @param int<1, 5> $i
	 */
	public function doFoo(float $a, float $b, float $p, float $nn, float $fin, int $i, float $f, int $int): void
	{

		// a non-int bounded operand stays unbounded on that side
		assertType('float', $a + $f);

		// overflow reaches the infinities

		// INF - INF and 0 * INF are NAN
		assertType('float', $p - $p);
		assertType('float', $nn * $p); // PHPStan says `NAN|float<0.0, max>`; the same type spelled differently: `NAN` is a float
		assertType('float', $b * $p);

		// division by a zero throws on PHP 8, so zero divisors are left out

		// union members are combined pairwise
		$u = $i > 2 ? $a : $i;

		$x = $a;
		$x++;
		$x += 0.5;
		$x--;
	}

	/**
	 * @param int<1, 5> $r
	 * @param 1.5|2 $u
	 * @param 1.5|int<1, 2> $v
	 */
	public function floatMembersOfIntegerUnions(int $r, $u, $v): void
	{
		assertType('2|4', $v << 1); // PHPStan says `int`; PHPantom is more precise: `1.5 << 1` is `2`
	}

	/**
	 * @param float<1, 2> $a
	 * @param float<-3.5, 4.5> $b
	 * @param positive-float $p
	 * @param non-negative-float $nn
	 * @param float<0, 1.0E+20> $huge
	 */
	public function casts(float $a, float $b, float $p, float $nn, float $huge): void
	{
		assertType('numeric-string&uppercase-string', (string) $b);

		assertType('int', (int) $p);
		assertType('int', (int) $huge);
	}

}

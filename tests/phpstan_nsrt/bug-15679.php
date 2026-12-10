<?php declare(strict_types = 1);

namespace Bug15679;

use function PHPStan\Testing\assertType;

function f(bool $b): void
{
	$x = $b ? [1 => 0, 0 => 0] : [0 => 1, 1 => 0];
	assertType('array{1: 0, 0: 0}|array{0: 1, 1: 0}', $x); // PHPStan says `array{0: 0|1, 1: 0}`; the same type spelled differently, a union of shapes
	assertType('bool', array_is_list($x));

	$y = $b ? [1 => 'a', 0 => 'b'] : [0 => 'c', 1 => 'a'];
	assertType('bool', array_is_list($y));
}

function g(bool $b): void
{
	$same = $b ? [1 => 'a', 0 => 'b'] : [0 => 'b', 1 => 'a'];
	assertType('bool', array_is_list($same));

	$y = $b ? [1 => 'a', 0 => 'b'] : [0 => 'c', 1 => 'a'];
	if (!array_is_list($y)) {
		assertType('array{1: \'a\', 0: \'b\'}', $y); // PHPStan says `array{0: 'b'|'c', 1: 'a'}`; PHPantom is more precise: `[0 => 'c', 1 => 'a']` is a list, so only the other arm is left
	}

	if ($b) {
		$z = [1 => 'a', 0 => 'b'];
	} else {
		$z = [0 => 'c', 1 => 'a'];
	}
	assertType('bool', array_is_list($z));

	$s = $b ? ['x' => 1, 'y' => 2] : ['y' => 2, 'x' => 3];
	assertType('array{x: 1, y: 2}|array{y: 2, x: 3}', $s); // PHPStan says `array{y: 2, x: 1|3}`; the same type spelled differently, a union of shapes
	assertType('bool', $s === ['x' => 1, 'y' => 2]);

	$ok = $b ? [1 => 'a', 0 => 'b'] : [0 => 'c', 1 => 'd'];
	assertType("array{'c', 'd'}|array{1: 'a', 0: 'b'}", $ok);
	assertType('bool', array_is_list($ok));
}

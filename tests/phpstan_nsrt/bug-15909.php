<?php declare(strict_types = 1);

namespace Bug15909;

use function PHPStan\Testing\assertType;

function takesInt(int $i): void {}

/** @param array{0: int, 1: string} $a */
function f(array $a): void {
	$id = !empty($a[0]) ? $a[0] : '';
	if (isset($a['childs'])) {
		assertType('*NEVER*', $a);
		assertType('*NEVER*', $id); // SKIP: PHPantom gives `int<min, -1>|int<1, max>|''`
		takesInt($id);
	}
}

/** @param array{0: int, 1: string} $a */
function ifElse(array $a): void {
	if (!empty($a[0])) {
		$id = $a[0];
	} else {
		$id = '';
	}
	if (isset($a['childs'])) {
		assertType('*NEVER*', $a);
		assertType('*NEVER*', $id); // SKIP: PHPantom gives `int<min, -1>|int<1, max>|''`
	}
}

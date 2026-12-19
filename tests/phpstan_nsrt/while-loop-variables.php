<?php

namespace LoopVariables;

use function PHPStan\Testing\assertType;

function () {
	$foo = null;
	$i = 0;
	$nullableVal = null;
	$falseOrObject = false;
	while (($val = fetch()) && $i++ < 10) {
		assertType('LoopVariables\Foo|LoopVariables\Lorem|null', $foo);
		assertType('1|int<10, max>|null', $nullableVal); // PHPStan says `int<1, max>|null`; PHPantom is more precise: it starts at 1 and the next step is ten times that, so it is never 2 to 9
		assertType('LoopVariables\Foo|false', $falseOrObject);
		$foo = new Foo();
		assertType('LoopVariables\Foo', $foo);

		if ($nullableVal === null) {
			assertType('null', $nullableVal);
			$nullableVal = 1;
		} else {
			$nullableVal *= 10;
			assertType('10|int<100, max>', $nullableVal); // PHPStan says `int<10, max>`; PHPantom is more precise: ten times 1 or at least 10 is never 11 to 99
		}

		if ($falseOrObject === false) {
			$falseOrObject = new Foo();
		}

		if (something()) {
			$foo = new Bar();
			break;
		}
		if (something()) {
			$foo = new Baz();
			return;
		}
		if (something()) {
			$foo = new Lorem();
			continue;
		}

		assertType('LoopVariables\Foo', $foo);

		assertType('LoopVariables\Foo', $falseOrObject);

	}


	assertType('LoopVariables\Bar|LoopVariables\Foo|LoopVariables\Lorem|null', $foo);

	assertType('null|10|int<100, max>|1', $nullableVal); // PHPStan says `1|int<10, max>|null`; PHPantom is more precise: the loop leaves 1, 10, or at least 100

	assertType('LoopVariables\Foo|false', $falseOrObject);
};

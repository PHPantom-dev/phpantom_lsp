<?php

namespace LoopVariables;

use function PHPStan\Testing\assertType;

function () {
	$foo = null;
	$i = 0;
	$nullableVal = null;
	$falseOrObject = false;
	$anotherFalseOrObject = false;
	do {
		assertType('LoopVariables\Foo|LoopVariables\Lorem|null', $foo);
		assertType('1|int<10, max>|null', $nullableVal); // PHPStan says `int<1, max>|null`; PHPantom is more precise: it starts at 1 and the next step is ten times that, so it is never 2 to 9
		assertType('LoopVariables\Foo|false', $falseOrObject);
		assertType('LoopVariables\Foo|false', $anotherFalseOrObject);
		$foo = new Foo();
		assertType('LoopVariables\Foo', $foo);

		if ($nullableVal === null) {
			assertType('null', $nullableVal);
			$nullableVal = 1;
		} else {
			$nullableVal *= 10;
			assertType('10|int<100, max>', $nullableVal); // PHPStan says `int<10, max>`; PHPantom is more precise: ten times 1 or at least 10 is never 11 to 99
		}

		if ($anotherFalseOrObject === false) {
			$anotherFalseOrObject = new Foo();
		}

		if (doFoo()) {
			break;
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

		$i++;

		assertType('LoopVariables\Foo', $foo);


		assertType('LoopVariables\Foo', $falseOrObject);

		assertType('LoopVariables\Foo', $anotherFalseOrObject);
	} while (doFoo() && $i++ < 10);

	assertType('LoopVariables\Bar|LoopVariables\Foo|LoopVariables\Lorem', $foo);


	assertType('10|int<100, max>|1', $nullableVal); // PHPStan says `1|int<10, max>`; PHPantom is more precise: the loop leaves 1, 10, or at least 100

	assertType('LoopVariables\Foo|false', $falseOrObject);

	assertType('LoopVariables\Foo', $anotherFalseOrObject);
};

<?php

namespace ClosurePassedByReference;

use function PHPStan\Testing\assertType;

function () {

	$progressStarted = false;
	$anotherVariable = false;
	$incrementedInside = 1;
	$fooOrNull = null;
	assertType('false', $progressStarted);
	assertType('false', $anotherVariable);
	assertType('1', $incrementedInside);
	assertType('null', $fooOrNull);
	$callback = function () use (&$progressStarted, $anotherVariable, &$untouchedPassedByRef, &$incrementedInside, &$fooOrNull): void {
		assertType('false', $progressStarted); // SKIP: a closure's by-reference `use` writes apply where it is created, not where it is called
		assertType('false', $anotherVariable);
		assertType('null', $untouchedPassedByRef);
		assertType('ClosurePassedByReference\Foo|null', $fooOrNull);
		if (doFoo()) {
			$progressStarted = 1;
			return;
		}
		if (!$progressStarted) {
			$progressStarted = true;
		}
		if (!$anotherVariable) {
			$anotherVariable = true;
		}
		if ($fooOrNull === null) {
			$fooOrNull = new Foo();
		}

		$incrementedInside++;

		assertType('true', $progressStarted); // SKIP: a closure's by-reference `use` writes apply where it is created, not where it is called

		assertType('true', $anotherVariable);


		assertType('ClosurePassedByReference\Foo', $fooOrNull);
	};

	assertType('false', $progressStarted); // SKIP: a closure's by-reference `use` writes apply where it is created, not where it is called

	assertType('false', $anotherVariable);

	assertType('null', $untouchedPassedByRef);


	assertType('null', $fooOrNull); // SKIP: a closure's by-reference `use` writes apply where it is created, not where it is called
};

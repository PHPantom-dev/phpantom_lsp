<?php

namespace PreDec;

use function PHPStan\Testing\assertType;

function doFoo() {
	$s = '';
	--$s;
	assertType("-1", $s);
}

function doFoo2() {
	$s = '123';
	--$s;
	assertType("122", $s);
}

function doFooBar() {
	$s = 'abc';
	--$s;
	// Decrementing a non-numeric string has no effect in PHP 8.
	assertType("'abc'", $s);
}

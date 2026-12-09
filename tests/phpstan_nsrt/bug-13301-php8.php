<?php // lint >= 8.0

namespace Bug13301Php8;

use function PHPStan\Testing\assertType;

function doFoo($mixed) {
	if (array_key_exists('a', $mixed)) {
		echo "has-a";
	} else {
		echo "NO-a";
	}
	assertType('array', $mixed); // SKIP: PHPantom gives no type
}

function doFooTrue($mixed) {
	if (array_key_exists('a', $mixed) === true) {
	} else {
	}
	assertType('array', $mixed); // SKIP: PHPantom gives no type
}

function doFooTruethy($mixed) {
	if (array_key_exists('a', $mixed) == true) {
	} else {
	}
	assertType('array', $mixed); // SKIP: PHPantom gives no type
}

function doFooFalsey($mixed) {
	if (array_key_exists('a', $mixed) == 0) {
	} else {
	}
	assertType('array', $mixed); // SKIP: PHPantom gives no type
}

function doArray(array $arr) {
	if (array_key_exists('a', $arr)) {
	} else {
	}
	assertType('array', $arr);
}

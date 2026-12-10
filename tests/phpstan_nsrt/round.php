<?php // lint < 8.0

namespace RoundFamilyTest;

use function PHPStan\Testing\assertType;

$maybeNull = null;
if (rand(0, 1)) {
	$maybeNull = 1.0;
}

// Round
assertType('123.0', round(123)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('float', round($_GET['foo'] / 60));
assertType('float', round('123'));
assertType('float', round('123.456'));
assertType('float', round(null));
assertType('float', round($maybeNull));
assertType('float', round(true));
assertType('float', round(false));
assertType('float', round(new \stdClass));
assertType('float', round(''));

// Ceil
assertType('123.0', ceil(123)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('124.0', ceil(123.456)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('float', ceil($_GET['foo'] / 60));
assertType('float', ceil('123'));
assertType('float', ceil('123.456'));
assertType('float', ceil(null));
assertType('float', ceil($maybeNull));
assertType('float', ceil(true));
assertType('float', ceil(false));
assertType('float', ceil(new \stdClass));
assertType('float', ceil(''));

// Floor
assertType('123.0', floor(123)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('123.0', floor(123.456)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('float', floor($_GET['foo'] / 60));
assertType('float', floor('123'));
assertType('float', floor('123.456'));
assertType('float', floor(null));
assertType('float', floor($maybeNull));
assertType('float', floor(true));
assertType('float', floor(false));
assertType('float', floor(new \stdClass));
assertType('float', floor(''));

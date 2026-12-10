<?php // lint >= 8.0

declare(strict_types=1);

namespace RoundFamilyTestPHP8StrictTypes;

use function PHPStan\Testing\assertType;

$maybeNull = null;
if (rand(0, 1)) {
	$maybeNull = 1.0;
}

// Round
assertType('123.0', round(123)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('float', round($_GET['foo'] / 60));
assertType('float', round($maybeNull));
assertType('float', round($_GET['foo']));

// Ceil
assertType('123.0', ceil(123)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('124.0', ceil(123.456)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('float', ceil($_GET['foo'] / 60));
assertType('float', ceil($maybeNull));
assertType('float', ceil($_GET['foo']));

// Floor
assertType('123.0', floor(123)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('123.0', floor(123.456)); // SKIP: `round()`, `ceil()` and `floor()` of a literal are not folded
assertType('float', floor($_GET['foo'] / 60));
assertType('float', floor($maybeNull));
assertType('float', floor($_GET['foo']));

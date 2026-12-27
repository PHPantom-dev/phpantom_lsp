<?php declare(strict_types = 1);

// phpcs:disable SlevomatCodingStandard.ControlStructures.DisallowYodaComparison.DisallowedYodaComparison
// phpcs:disable SlevomatCodingStandard.Operators.DisallowEqualOperators.DisallowedEqualOperator
// phpcs:disable SlevomatCodingStandard.Operators.DisallowEqualOperators.DisallowedNotEqualOperator
// phpcs:disable Squiz.Functions.GlobalFunction.Found
// phpcs:disable Squiz.Strings.DoubleQuoteUsage.NotRequired

namespace EqualTypeNarrowing;

use function PHPStan\Testing\assertType;

/**
 * @param 0|0.0|1|''|'0'|'x'|array{}|bool|object|null $x
 * @param int|string|null $y
 * @param mixed $z
 */
function doNull($x, $y, $z): void
{
	if ($x == null) {
		assertType("0|0.0|''|array{}|false|null", $x);
	} else {
		assertType("1|'0'|'x'|object|true", $x);
	}
	if (null != $x) {
		assertType("1|'0'|'x'|object|true", $x);
	} else {
		assertType("0|0.0|''|array{}|false|null", $x);
	}

	if ($y == null) {
		assertType("0|''|null", $y);
	} else {
		assertType("int<min, -1>|int<1, max>|non-empty-string", $y);
	}

	if ($z == null) {
		assertType("0|0.0|''|array{}|false|null", $z);
	} else {
		assertType("mixed~(0|0.0|''|array{}|false|null)", $z);
	}
}

/**
 * @param 0|0.0|1|''|'0'|'x'|array{}|bool|object|null $x
 * @param int|string|null $y
 * @param mixed $z
 */
function doFalse($x, $y, $z): void
{
	if ($x == false) {
		assertType("0|0.0|''|'0'|array{}|false|null", $x);
	} else {
		assertType("1|'x'|object|true", $x);
	}
	if (false != $x) {
		assertType("1|'x'|object|true", $x);
	} else {
		assertType("0|0.0|''|'0'|array{}|false|null", $x);
	}

	if (!$x) {
		assertType("0|0.0|''|'0'|array{}|false|null", $x);
	} else {
		assertType("1|'x'|object|true", $x);
	}

	if ($y == false) {
		assertType("0|''|'0'|null", $y);
	} else {
		assertType("int<min, -1>|int<1, max>|non-falsy-string", $y);
	}

	if ($z == false) {
		assertType("0|0.0|''|'0'|array{}|false|null", $z);
	} else {
		assertType("mixed~(0|0.0|''|'0'|array{}|false|null)", $z);
	}
}

/**
 * @param 0|0.0|1|''|'0'|'x'|array{}|bool|object|null $x
 * @param int|string|null $y
 * @param mixed $z
 */
function doTrue($x, $y, $z): void
{
	if ($x == true) {
		assertType("1|'x'|object|true", $x);
	} else {
		assertType("0|0.0|''|'0'|array{}|false|null", $x);
	}
	if (true != $x) {
		assertType("0|0.0|''|'0'|array{}|false|null", $x);
	} else {
		assertType("1|'x'|object|true", $x);
	}

	if ($x) {
		assertType("1|'x'|object|true", $x);
	} else {
		assertType("0|0.0|''|'0'|array{}|false|null", $x);
	}

	if ($y == true) {
		assertType("int<min, -1>|int<1, max>|non-falsy-string", $y);
	} else {
		assertType("0|''|'0'|null", $y);
	}

	if ($z == true) {
		assertType("mixed~(0|0.0|''|'0'|array{}|false|null)", $z);
	} else {
		assertType("0|0.0|''|'0'|array{}|false|null", $z);
	}
}

/**
 * @param 0|0.0|1|''|'0'|'x'|array{}|bool|object|null $x
 * @param int|string|null $y
 * @param mixed $z
 */
function doZero($x, $y, $z): void
{
	if (PHP_VERSION_ID < 80000) {
		// PHP 7 compares a non-numeric string with a number as a number
		if ($x == 0) {
			assertType("0|0.0|''|'0'|'x'|GMP|SimpleXMLElement|false|null", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		} else {
			assertType("1|'x'|array{}|object|true", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		}
		if (0 != $x) {
			assertType("1|'x'|array{}|object|true", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		} else {
			assertType("0|0.0|''|'0'|'x'|GMP|SimpleXMLElement|false|null", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		}

		if ($y == 0) {
		} else {
		}

		if ($z == 0) {
			assertType('mixed', $z); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		} else {
		}

		return;
	}

	// PHP 8.0 and later, BcMath\Number compares as its number since PHP 8.4
	if ($x == 0) {
		assertType("0|0.0|'0'|false|object|null", $x); // PHPStan says `0|0.0|''|'0'|'x'|false|null`, keeping the strings PHP 7 held equal to `0`; PHP 8 does not, and a number-like object such as `GMP` can be
	} else {
		assertType("1|''|'x'|array{}|object|true", $x);
	}
	if (0 != $x) {
		assertType("1|''|'x'|array{}|object|true", $x);
	} else {
		assertType("0|0.0|'0'|false|object|null", $x); // PHPStan says `0|0.0|''|'0'|'x'|false|null`, keeping the strings PHP 7 held equal to `0`; PHP 8 does not, and a number-like object such as `GMP` can be
	}

	if ($y == 0) {
		assertType("0|numeric-string|null", $y); // PHPStan says `0|string|null`, as in PHP 7; since PHP 8 only a numeric string equals `0`
	} else {
		assertType("int<min, -1>|int<1, max>|string", $y);
	}

	if ($z == 0) {
		assertType("0|0.0|numeric-string|false|null|object", $z); // PHPStan says `0|0.0|string|false|null`, as in PHP 7; since PHP 8 only a numeric string equals `0`, and a number-like object such as `GMP` can
	} else {
		assertType("mixed~(0|0.0|'0'|false|null)", $z);
	}
}

/**
 * @param 0|0.0|1|''|'0'|'x'|array{}|bool|object|null $x
 * @param int|string|null $y
 * @param mixed $z
 */
function doEmptyString($x, $y, $z): void
{
	if (PHP_VERSION_ID < 80000) {
		// PHP 7 compares an empty string with a number as 0, and has no Stringable to describe objects with __toString()
		if ($x == '') {
			assertType("0|0.0|''|object|false|null", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		} else {
			assertType("1|'0'|'x'|array{}|object|true", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		}
		if ('' != $x) {
			assertType("1|'0'|'x'|array{}|object|true", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		} else {
			assertType("0|0.0|''|object|false|null", $x); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		}

		if ($y == '') {
			assertType("0|''|null", $y); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		} else {
		}

		if ($z == '') {
			assertType('mixed', $z); // SKIP: compared the way PHP 7 does, which PHPantom does not model
		} else {
		}

		return;
	}

	// PHP 8.0 and later
	if ($x == '') {
		assertType("''|false|object|null", $x); // PHPStan says `0|0.0|''|false|null`, keeping the numbers PHP 7 held equal to `''`; PHP 8 does not, and an object can be through `__toString()`
	} else {
		assertType("0|0.0|1|'0'|'x'|array{}|object|true", $x);
	}
	if ('' != $x) {
		assertType("0|0.0|1|'0'|'x'|array{}|object|true", $x);
	} else {
		assertType("''|false|object|null", $x); // PHPStan says `0|0.0|''|false|null`, keeping the numbers PHP 7 held equal to `''`; PHP 8 does not, and an object can be through `__toString()`
	}

	if ($y == '') {
		assertType("''|null", $y); // PHPStan says `0|''|null`, as in PHP 7; since PHP 8 `0` is not equal to `''`
	} else {
		assertType("int|non-empty-string", $y);
	}

	if ($z == '') {
		assertType("''|false|null|Stringable", $z); // PHPStan says `0|0.0|''|false|null`, as in PHP 7; since PHP 8 a number is not equal to `''`, and an object can be through `__toString()`
	} else {
		assertType("mixed~(''|false|null)", $z);
	}
}

/**
 * @param '1.5'|'1e3'|'1000'|'x' $s
 */
function doNumberStrings(string $s): void
{
	// a number equals its own string, and a numeric string the other strings of its number
	if ($s != 1.5) {
		assertType("'1000'|'1e3'|'x'", $s);
	}
	if ($s != '1e3') {
		assertType("'1.5'|'x'", $s);
	}
}

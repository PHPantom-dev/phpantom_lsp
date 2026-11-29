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
		assertType("mixed~(0|0.0|''|array{}|false|null)", $z); // SKIP: a type with a subtracted part (`mixed~…`) is not modelled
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
	// PHP 7.x/8.x compatibility: Keep zero in both cases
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
		assertType("mixed~(0|0.0|'0'|false|null)", $z); // SKIP: a type with a subtracted part (`mixed~…`) is not modelled
	}
}

/**
 * @param 0|0.0|1|''|'0'|'x'|array{}|bool|object|null $x
 * @param int|string|null $y
 * @param mixed $z
 */
function doEmptyString($x, $y, $z): void
{
	// PHP 7.x/8.x compatibility: Keep zero in both cases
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
		assertType("mixed~(''|false|null)", $z); // SKIP: a type with a subtracted part (`mixed~…`) is not modelled
	}
}

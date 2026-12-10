<?php declare(strict_types = 1);

namespace TemplateRangeAndConstantFloatBound;

use function PHPStan\Testing\assertType;

/**
 * @template T of int<0, 5>
 * @param T $t
 * @param int<0, 9> $i
 */
function integerRange($t, int $i): void
{
	assertType('T of int<0, 5> (function TemplateRangeAndConstantFloatBound\integerRange(), argument)', $t);
	assertType('int<1, 6>', $t + 1);
	assertType('T of int<0, 5> (function TemplateRangeAndConstantFloatBound\integerRange(), argument)', abs($t)); // SKIP: PHPantom gives `int<0, 5>`
	assertType('7|T of int<0, 5> (function TemplateRangeAndConstantFloatBound\integerRange(), argument)', rand(0, 1) ? $t : 7);
	assertType('T of int<0, 5> (function TemplateRangeAndConstantFloatBound\integerRange(), argument)|int<6, 9>', rand(0, 1) ? $t : rand(6, 9)); // SKIP: PHPantom gives `int<0, 9>`

	if ($i !== $t) {
		assertType('int<0, 9>', $i);
	}
}

/**
 * @template T of int<0, 5>
 * @param T $t
 */
function narrowIntegerRange($t): void
{
	if ($t > 2) {
		assertType('T of int<3, 5> (function TemplateRangeAndConstantFloatBound\narrowIntegerRange(), argument)', $t); // SKIP: PHPantom gives `int<3, 5>`
	} else {
		assertType('T of int<0, 2> (function TemplateRangeAndConstantFloatBound\narrowIntegerRange(), argument)', $t); // SKIP: PHPantom gives `int<0, 2>`
	}
}

/**
 * @template T of float<0, 1>
 * @param T $t
 * @param float<0, 2> $f
 */
function floatRange($t, float $f): void
{
	assertType('T of float<0.0, 1.0> (function TemplateRangeAndConstantFloatBound\floatRange(), argument)', $t);
	assertType('0.5|T of float<0.0, 1.0> (function TemplateRangeAndConstantFloatBound\floatRange(), argument)', rand(0, 1) ? $t : 0.5); // SKIP: PHPantom gives `T`

	if ($f !== $t) {
	}
}

/**
 * @template T of float<0, 1>
 * @param T $t
 */
function narrowFloatRange($t): void
{
	if ($t > 0.5) {
		assertType('T of float<0.5000000000000001, 1.0> (function TemplateRangeAndConstantFloatBound\narrowFloatRange(), argument)', $t);
	} else {
		assertType('T of float<0.0, 0.5> (function TemplateRangeAndConstantFloatBound\narrowFloatRange(), argument)', $t);
	}
}

/**
 * @template T of 1.5
 * @param T $t
 */
function constantFloat($t): void
{
	assertType('T of 1.5 (function TemplateRangeAndConstantFloatBound\constantFloat(), argument)', $t);
	assertType('false', $t > 10.0);
	assertType('true', $t === 1.5);
	assertType('2.5', $t + 1);
	assertType('-1.5', -$t);
}

/**
 * @template T of int<0, 5>
 * @param T $t
 * @return T
 */
function identityIntegerRange($t)
{
	return $t;
}

/**
 * @template T of float<0, 1>
 * @param T $t
 * @return T
 */
function identityFloatRange($t)
{
	return $t;
}

/**
 * @template T of 1.5
 * @param T $t
 * @return T
 */
function identityConstantFloat($t)
{
	return $t;
}

/**
 * @param int<1, 2> $i
 */
function calls(int $i): void
{
	assertType('3', identityIntegerRange(3));
	assertType('int<1, 2>', identityIntegerRange($i));
	assertType('0.5', identityFloatRange(0.5)); // SKIP: PHPantom gives `float`
	assertType('1.5', identityConstantFloat(1.5)); // SKIP: PHPantom gives `float`
}

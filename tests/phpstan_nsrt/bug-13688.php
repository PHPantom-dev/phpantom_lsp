<?php declare(strict_types = 1);

namespace Bug13688Nsrt;

use function PHPStan\Testing\assertType;

function doFoo(string $input): void
{
	$inputLen = strlen($input);
	assertType('string', $input);

	if ($inputLen > 0) {
		assertType('non-empty-string', $input);
	}
}

function doBar(string $s): void
{
	$len = strlen($s);
	if ($len) {
		assertType('non-empty-string', $s);
	} else {
		assertType("''", $s);
	}
}

/**
 * @param ''|':' $input
 */
function doBaz(string $input): void
{
	$inputLen = strlen($input);
	if ($inputLen > 0) {
		assertType("':'", $input);
		assertType('1', $inputLen);
	}
}

function directTruthy(string $s): void
{
	if (strlen($s)) {
	} else {
		assertType("''", $s); // SKIP: PHPantom gives `string`
	}
	assertType('string', $s);
}

function directNegation(string $s): void
{
	if (!strlen($s)) {
		assertType("''", $s); // SKIP: PHPantom gives `string`
	} else {
	}
	assertType('string', $s);
}

function mbStrlenTruthy(string $s): void
{
	if (mb_strlen($s)) {
	} else {
		assertType("''", $s); // SKIP: PHPantom gives `string`
	}
}

function mbStrlenNegation(string $s): void
{
	if (!mb_strlen($s)) {
		assertType("''", $s); // SKIP: PHPantom gives `string`
	} else {
	}
}

function booleanAnd(string $a, string $b): void
{
	if (strlen($a) && strlen($b)) {
	}
}

function booleanOr(string $a, string $b): void
{
	if (!strlen($a) || !strlen($b)) {
		return;
	}
}

function ternary(string $s): void
{
	$result = strlen($s) ? 'non-empty' : 'empty';
	assertType("'empty'|'non-empty'", $result);
}

/** @param int|string $intOrString */
function nonStringInput($intOrString): void
{
	if (strlen($intOrString)) {
		assertType('int|string', $intOrString);
	}
}

/** @param float|string $floatOrString */
function nonStringInputFloat($floatOrString): void
{
	if (strlen($floatOrString)) {
		assertType('float|string', $floatOrString);
	}
}

/** @param bool|string $boolOrString */
function nonStringInputBool($boolOrString): void
{
	if (strlen($boolOrString)) {
		assertType('bool|string', $boolOrString);
	}
}

function looseComparisonTrue(string $s): void
{
	if (strlen($s) == true) {
	} else {
		assertType("''", $s); // SKIP: PHPantom gives `string`
	}
}

function looseComparisonFalse(string $s): void
{
	if (strlen($s) == false) {
		assertType("''", $s); // SKIP: PHPantom gives `string`
	} else {
	}
}

<?php declare(strict_types = 1);

namespace Bug14654;

use function PHPStan\Testing\assertType;

function foo(): void {
	$a = \ord('a');
	$b = \ord('b');

	assertType('int<0, 255>', $a);
	assertType('int<0, 255>', $b);
}

/**
 * @param int<0, 255> $c
 */
function withConstantOperand(int $c): void {
}

/**
 * @param int<0, 255> $c
 */
function withOperandCoercedToInteger(int $integer, int $c): void {
}

/**
 * @param int<0, 20> $x
 * @param int<0, 20> $y
 */
function smallRanges(int $x, int $y): void {
}

/**
 * @param int<0, 255> $a
 * @param int<0, 20> $x
 */
function differentRangeSizes(int $a, int $x): void {
}

/**
 * @param int<0, max> $unbounded
 * @param int<0, 255> $a
 */
function unboundedRanges(int $unbounded, int $a): void {
}

function nonNegativeUnboundedFunctionCalls(string $a, string $b): void {
}

/**
 * @param int<-10, 10> $signed
 * @param int<0, 20> $x
 * @param int<0, max> $unbounded
 */
function negativeRanges(int $signed, int $x, int $unbounded): void {
	assertType('int', $signed ^ $x);
	assertType('int', $signed | $x);
	assertType('int', $signed ^ $unbounded);
	assertType('int', $signed | $unbounded);
}

/**
 * @param int<0, 255> $a
 * @param int<0, 20> $x
 * @param int<min, 10> $minBounded
 * @param int<-5, max> $maxBounded
 */
function bitwiseNot(int $a, int $x, int $minBounded, int $maxBounded): void {
}

<?php // lint >= 8.0

namespace ConcatNumericStringTrailingWhitespace;

use function PHPStan\Testing\assertType;

/**
 * @param numeric-string $numericString
 * @param decimal-int-string $decimalIntString
 * @param int<0, max> $nonNegative
 */
function doFoo(string $numericString, string $decimalIntString, int $int, float $float, $nonNegative): void
{
	// PHP 8 allows trailing whitespace in numeric strings: '1 ' . '5' is not numeric

	// integers, floats and decimal-int-strings never end in whitespace
	assertType('lowercase-string&non-falsy-string&numeric-string&uppercase-string', $int . $nonNegative);
	assertType('lowercase-string&non-falsy-string&numeric-string&uppercase-string', '15' . $nonNegative);
}

<?php declare(strict_types = 1);

namespace SprintfUnpackedArgs;

use function PHPStan\Testing\assertType;
use function sprintf;

/**
 * @param non-empty-string $format
 * @param lowercase-string $lowerFormat
 * @param non-empty-string&lowercase-string $nonEmptyLowerFormat
 * @param list<string> $strings
 * @param list<non-empty-string> $nonEmptyStrings
 * @param list<lowercase-string> $lowerStrings
 * @param list<non-empty-string&lowercase-string> $nonEmptyLowerStrings
 * @param list<int> $ints
 * @param array{non-empty-string, non-empty-string} $shape
 * @param array{non-empty-string, string} $partialShape
 * @param iterable<non-empty-string> $iterable
 * @param \Traversable<int, non-empty-string> $traversable
 */
function doFoo(
	string $format,
	string $lowerFormat,
	string $nonEmptyLowerFormat,
	array $strings,
	array $nonEmptyStrings,
	array $lowerStrings,
	array $nonEmptyLowerStrings,
	array $ints,
	array $shape,
	array $partialShape,
	iterable $iterable,
	\Traversable $traversable
): void
{
	assertType('string', sprintf($format, ...$strings));
	assertType('string', sprintf($format, ...$partialShape));

	assertType('string', sprintf($format, '', ...$nonEmptyStrings));
	assertType('string', sprintf($format, 'a', ...$strings));
	assertType('string', sprintf($format, ...$nonEmptyStrings, ...$strings));

	assertType('string', sprintf($lowerFormat, ...$strings));

}

/**
 * @param non-empty-string $nonEmpty
 * @param non-falsy-string $nonFalsy
 * @param lowercase-string $lower
 * @param list<non-empty-string> $nonEmptyStrings
 * @param list<lowercase-string> $lowerStrings
 * @param list<int> $ints
 */
function doBar(
	string $nonEmpty,
	string $nonFalsy,
	string $lower,
	array $nonEmptyStrings,
	array $lowerStrings,
	array $ints,
	int $int
): void
{
	// %c turns a number into any byte, including an uppercase letter
	assertType('non-empty-string', sprintf('%c', $int)); // '0' for 48
	assertType('non-empty-string', sprintf('%c', ...$ints));
	assertType('non-falsy-string', sprintf('%c%c', $int, $int));
	assertType('non-falsy-string', sprintf('a%c', $lower));
	assertType('non-falsy-string', sprintf('a%1$c', ...$lowerStrings));

	// a precision of zero leaves nothing of a string
	assertType('string', sprintf('%.0s', $nonEmpty));
	assertType('string', sprintf('%.s', $nonEmpty));
	assertType('non-falsy-string', sprintf('%5.00s%.0s', $nonEmpty, $nonEmpty)); // padded to the width
	assertType('string', sprintf('%.0s', ...$nonEmptyStrings));
	assertType('string', sprintf('%.0s%.0s', ...$nonEmptyStrings));
	assertType('string', vsprintf('%.0s', $nonEmptyStrings));

	// a precision can cut a non-falsy string down to '0'
}

<?php declare(strict_types = 1);

namespace ArrayPopShiftHasOffset;

use function PHPStan\Testing\assertType;

function testPop(string $addressLine): void
{
	$words = explode(' ', $addressLine);

	if (count($words) < 3) {
		return;
	}

	$a = array_pop($words);
	assertType('string', $a);
	$b = array_pop($words);
	$c = array_pop($words);
	assertType('list<string>', $words);
	$d = array_pop($words);
	assertType('string|null', $d);

	// the pattern this locks in: both pops inside the literal stay strings
	$words2 = explode(' ', $addressLine);
	if (count($words2) < 3) {
		return;
	}
	$lastTwo = [array_pop($words2), array_pop($words2)];
}

function testShift(string $addressLine): void
{
	$words = explode(' ', $addressLine);

	if (count($words) < 3) {
		return;
	}

	$a = array_shift($words);
	assertType('string', $a);
	$b = array_shift($words);
	$c = array_shift($words);
	assertType('list<string>', $words);
	$d = array_shift($words);
	assertType('string|null', $d);
}

/**
 * A list can never carry a string offset - narrowing by one is provably false,
 * so the list branches only ever see integer offsets.
 *
 * @param list<string> $list
 */
function testStringOffsetOnListIsImpossible(array $list): void
{
}

/**
 * With a string offset in the mix the type is not a list, so pop/shift keep
 * their previous behavior: pop may remove any known offset (iteration order
 * decides), so all offset knowledge is dropped.
 *
 * @param array<string> $arr
 */
function testPopMixedOffsets(array $arr): void
{
	if (!array_key_exists('name', $arr)) {
		return;
	}
	if (!array_key_exists(0, $arr)) {
		return;
	}
	if (!array_key_exists(1, $arr)) {
		return;
	}

	$a = array_pop($arr);
	assertType('string', $a);
	assertType('array<string>', $arr);
}

/**
 * @param array<string> $arr
 */
function testShiftMixedOffsets(array $arr): void
{
	if (!array_key_exists('name', $arr)) {
		return;
	}
	if (!array_key_exists(0, $arr)) {
		return;
	}
	if (!array_key_exists(1, $arr)) {
		return;
	}

	$a = array_shift($arr);
	assertType('string', $a);
	assertType('array<string>', $arr);
}

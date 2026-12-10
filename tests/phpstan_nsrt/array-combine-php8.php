<?php // lint >= 8.0

namespace ArrayCombinePHP8;

use function PHPStan\Testing\assertType;

class Foo
{
	/** @phpstan-return 'foo' */
	public function __toString(): string
	{
		return 'foo';
	}
}

class Bar
{
	public function __toString(): string
	{
		return 'bar';
	}
}

class Baz {}

function withBoolKey(): void
{
	$a = [true, 'red', 'yellow'];
	$b = ['avocado', 'apple', 'banana'];

	assertType("array{1: 'avocado', red: 'apple', yellow: 'banana'}", array_combine($a, $b));

	$c = [false, 'red', 'yellow'];
	$d = ['avocado', 'apple', 'banana'];

	assertType("array{'': 'avocado', red: 'apple', yellow: 'banana'}", array_combine($c, $d));
}

function withFloatKey(): void
{
	$a = [1.5, 'red', 'yellow'];
	$b = ['avocado', 'apple', 'banana'];

	assertType("array{'1.5': 'avocado', red: 'apple', yellow: 'banana'}", array_combine($a, $b));
}

function withIntegerKey(): void
{
	$a = [1, 2, 3];
	$b = ['avocado', 'apple', 'banana'];

	assertType("array{1: 'avocado', 2: 'apple', 3: 'banana'}", array_combine($a, $b));
}

function withNumericStringKey(): void
{
	$a = ["1", "2", "3"];
	$b = ['avocado', 'apple', 'banana'];

	assertType("array{1: 'avocado', 2: 'apple', 3: 'banana'}", array_combine($a, $b));
}

function withObjectKey() : void
{
	$a = [new Foo, 'red', 'yellow'];
	$b = ['avocado', 'apple', 'banana'];

	assertType("array{foo: 'avocado', red: 'apple', yellow: 'banana'}", array_combine($a, $b));
	assertType("non-empty-array<string, 'apple'|'avocado'|'banana'>", array_combine([new Bar, 'red', 'yellow'], $b));
	assertType("*NEVER*", array_combine([new Baz, 'red', 'yellow'], $b));
}

function withUnionConstArrays(): void
{
	if (rand(0, 1)) {
		$a = [1];
		$b = ['avocado'];
	} else {
		$a = ["2", "3"];
		$b = ['apple', 'banana'];
	}

	assertType("array{1: 'avocado'}|array{2: 'apple', 3: 'banana'}", array_combine($a, $b));
}

function withUnionConstArraysDifferentKeyValueCount(): void
{
	if (rand(0, 1)) {
		$a = [1];
		$b = [];
	} else {
		$a = ["2", "3"];
		$b = ['apple', 'banana'];
	}

	assertType("array{2: 'apple', 3: 'banana'}", array_combine($a, $b)); // PHPStan says `*NEVER*`, but the second branch's arrays have the same length
}

function withUnionConstArraysDifferentArraysCount(): void
{
	if (rand(0, 1)) {
		$a = [1];
		$b = ['avocado'];
	} else {
		$a = ["2", "3"];
		if (rand(0, 1)) {
			$b = ['apple', 'banana'];
		} else {
			$b = ['banana', 'pear'];
		}
	}

	assertType("array{1: 'avocado'}|array{2: 'apple', 3: 'banana'}|array{2: 'banana', 3: 'pear'}", array_combine($a, $b)); // PHPStan generalizes to `non-empty-array<1|'2'|'3', 'apple'|'avocado'|'banana'|'pear'>`
}

function withUnionConstArraysAndDifferentFiniteKeysCount(bool $bool): void
{
	if (rand(0, 1)) {
		$a = [$bool]; // translates to [true, false]
		$b = ['avocado'];
	} else {
		$a = ["2", $bool]; // translates to ["2", true, false]
		$b = ['apple', 'banana'];
	}

	assertType("non-empty-array<''|1|2, 'apple'|'avocado'|'banana'>", array_combine($a, $b)); // PHPStan says `''|'1'|'2'`, but PHP stores `'1'` and `'2'` as int keys
}

/**
 * @param non-empty-array<int, 'foo'|'bar'|'baz'> $a
 * @param non-empty-array<int, 'apple'|'avocado'|'banana'> $b
 */
function withNonEmptyArray(array $a, array $b): void
{
	assertType("non-empty-array<'bar'|'baz'|'foo', 'apple'|'avocado'|'banana'>", array_combine($a, $b));
}

function withDifferentNumberOfElements(): void
{
	assertType('*NEVER*', array_combine(['foo'], ['bar', 'baz']));
}

function bug11819(): void
{
	$keys = [1, 2, 3];
	$types = array_combine($keys, array_fill(0, \count($keys), false));
	$types[] = 'foo';
	assertType('array{1: false, 2: false, 3: false, 4: \'foo\'}', $types);
}

function withMixed(mixed $mixed1, mixed $mixed2)
{
	assertType('array', array_combine($mixed1, $mixed2));
}

/**
 * @param 1|true $oneOrBool
 */
function withUnionAsKey(int|bool $oneOrBool)
{
	$keys = [$oneOrBool];

	assertType("array{1: 'bar'}", array_combine($keys, ['bar']));
}

/**
 * @param array{'a', 'b', ...<int, string>} $keys
 * @param array{1, 2, ...<int, int>} $values
 */
function bothUnsealed(array $keys, array $values)
{
	// Both arrays carry unsealed extras of matching (unbounded) count;
	// the extra key/value pairs become the result's unsealed slot:
	// `<string, int>` (the keys' unsealed value, as a key, mapped to the
	// values' unsealed value).
	assertType('array{a: 1, b: 2, ...<string, int>}', array_combine($keys, $values)); // SKIP: PHPantom gives `non-empty-array<string, int>`
}

/**
 * @param array{'a', 'b', ...<int, string>} $keys
 */
function onlyKeysUnsealed(array $keys)
{
	// The values array is sealed (exactly 2), so array_combine only
	// succeeds when the keys array also has exactly 2 — the extras can't
	// exist. Result stays sealed.
	assertType('array{a: 1, b: 2}', array_combine($keys, [1, 2])); // SKIP: PHPantom gives `non-empty-array<string, 1|2>`
}

/**
 * @param list<'1'|'2'> $constantIntStrings
 * @param array{'1', '2'} $sealedIntStrings
 */
function withConstantIntStringKeys(array $constantIntStrings, array $sealedIntStrings): void
{
	assertType("array<1|2, '1'|'2'>", array_combine($constantIntStrings, $constantIntStrings));
	assertType("array{1: '1', 2: '2'}", array_combine($sealedIntStrings, $sealedIntStrings));
}

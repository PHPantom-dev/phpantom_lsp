<?php declare(strict_types = 1);

namespace ArrayShapeKeyOrder;

use function PHPStan\Testing\assertType;

/**
 * @param array{a: int, b: int} $p
 * @param array{b: int, a: int} $q
 */
function phpDocShapes(array $p, array $q): void
{
	// a PHPDoc shape does not say in which order its keys come
	assertType('bool', $p === $q);

	$x = ['b' => 2, 'a' => 1];
	assertType('bool', $p === $x);
}

/**
 * @param array{a: int, b: int} $p
 * @param array{a: int, c: int} $q
 * @param array{a: int, b?: int} $r
 */
function phpDocShapesWithDifferentKeys(array $p, array $q, array $r): void
{
	assertType('bool', $p === $r);
}

/**
 * @param array{a: int, b: 1} $s
 * @param array{a: int, b: 2} $t
 */
function phpDocShapesWithDifferentValues(array $s, array $t): void
{
}

/**
 * @param array{a: int, b: string} $p
 */
function firstAndLast(array $p): void
{
	// the first and last key of a PHPDoc shape can be any of its keys
	assertType("'a'|'b'", array_key_first($p)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("'a'|'b'", array_key_last($p)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('int|string', reset($p));
	assertType('int|string', end($p));
	assertType('int|string', array_first($p));
	assertType('int|string', array_last($p));
	assertType('int|string', array_pop($p)); // SKIP: a shape is assumed to have its keys in the order they are written

	$x = ['a' => 1, 'b' => 'x'];
	assertType("'a'", array_key_first($x));
	assertType("'b'", array_key_last($x));
	assertType('1', reset($x)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("'x'", end($x)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType('1', array_first($x)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("'x'", array_last($x)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType('1', array_shift($x));

	$y = rand(0, 1) ? ['a' => 1, 'b' => 'x'] : ['c' => true];
	assertType("'a'|'c'", array_key_first($y));
	assertType("'b'|'c'", array_key_last($y));
}

function literalArrays(): void
{
	$x = ['a' => 1, 'b' => 2];
	$y = ['b' => 2, 'a' => 1];
}

/**
 * @param array{a: int, b: int} $p
 */
function searchFindsFirstMatchingKey(array $p, bool $b): void
{
	// array_search() returns the first key whose value matches
	assertType("'a'", array_search(1, ['a' => 1, 'b' => 1]));
	assertType("'b'", array_search(1, ['a' => 2, 'b' => 1, 'c' => 1], true));
	assertType("'b'", array_search('1', ['a' => 2, 'b' => 1, 'c' => '1'])); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("'c'", array_search('1', ['a' => 2, 'b' => 1, 'c' => '1'], true));

	// a key that might be missing does not hide the keys after it
	$x = ['a' => 1, 'b' => 1];
	if ($b) {
		unset($x['a']);
	}
	assertType("'a'|'b'", array_search(1, $x));

	// a PHPDoc shape does not say which of its keys comes first
	$p['a'] = 1;
	$p['b'] = 1;
	assertType("'a'|'b'", array_search(1, $p)); // SKIP: a shape is assumed to have its keys in the order they are written
}

/**
 * @param list<array{start: float, end: float}> $segments
 * @param array<string, mixed> $call
 */
function literalShapeHoldsPhpDocShape(array &$segments, array $call): void
{
	$start = $call['start'];
	$end = $start + $call['time'];
	$segments[] = ['start' => $start, 'end' => $end];

	// the literal shape holds the PHPDoc one once it forgets its key order
	assertType('non-empty-list<array{start: mixed, end: (array|float|int)}>', $segments);
}

/**
 * @param array{foo: int, bar: string, baz?: float} $a
 */
function positionsOfShapeWithKeysInAnyOrder(array $a): void
{
	// any of the keys can come at any position
	assertType("list{0: 'bar'|'baz'|'foo', 1: 'bar'|'baz'|'foo', 2?: 'bar'|'baz'|'foo'}", array_keys($a)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('list{0: float|int|string, 1: float|int|string, 2?: float|int|string}', array_values($a)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('array{foo?: int, bar?: string, baz?: float}', array_slice($a, 0, 1)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('array{baz?: float, bar: string, foo: int}', array_reverse($a));

	$popped = $a;
	array_pop($popped);
	assertType('array{foo?: int, bar?: string, baz?: float}', $popped); // SKIP: a shape is assumed to have its keys in the order they are written

	$shifted = $a;
	array_shift($shifted);
	assertType('array{foo?: int, bar?: string, baz?: float}', $shifted); // SKIP: a shape is assumed to have its keys in the order they are written
}

function positionsOfIntegerKeysInAnyOrder(bool $b): void
{
	$x = $b ? [1 => 'a', 0 => 'b'] : [0 => 'b', 1 => 'a'];
	assertType("array{'a'|'b', 'a'|'b'}", array_values($x)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{'a'|'b'}", array_slice($x, 0, 1)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{'a'|'b', 'a'|'b'}", array_reverse($x)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{0: 'b', 1: 'a'}", array_reverse($x, true));

	$shifted = $x;
	array_shift($shifted);
	assertType("array{'a'|'b'}", $shifted); // SKIP: a shape is assumed to have its keys in the order they are written
}

/**
 * @param array{a: int, b: string} $s
 * @param array{0: int, a: string} $m
 * @param array{1: int, 0: string} $i
 */
function positionsOfKeysInAnyOrderMaybePreserved(array $s, array $m, array $i, bool $b): void
{
	// the keys may be renumbered by positions that are not known
	assertType('array{array{int|string}, array{int|string}}', array_chunk($s, 1, $b)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('array{int|string, int|string}', array_reverse($i, $b)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('array{int|string}', array_slice($i, 0, 1, $b)); // SKIP: a shape is assumed to have its keys in the order they are written

	// the string key keeps its name, the integer key is renumbered by a position that is not known
	assertType("non-empty-array<0|'a', int|string>", array_reverse($m)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("non-empty-array<0|'a', int|string>", array_reverse($m, $b)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array<0|'a', int|string>", array_slice($m, 0, 1)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array<0|'a', int|string>", array_slice($m, 0, 1, $b)); // SKIP: a shape is assumed to have its keys in the order they are written
}

/**
 * @param array{x: array{id: 'a', v: 1}, y: array{id: 'b', v: 2}} $rows
 * @param array{x?: array{v: 1}, y: array{v: 2}} $optionalRows
 * @param array{x: array{id: 'a', v: 1}, y: array{v: 2}, z: array{v: 3}} $stringIndexed
 * @param array{x: array{id: 5, v: 1}, y: array{v: 2}} $integerIndexed
 * @param array{x: array{id: int|string, v: 1}, y: array{v: 2}} $maybeIntegerIndexed
 * @param array{a: array{v: 1}, b: array{v: 3}, ...<string, array{v: 2}>} $unsealedRows
 * @param array{x: array{id: 'a', v: 1}, y: array{v: 2}, ...<string, array{id: 'b', v: 3}>} $stringIndexedExtras
 * @param array{x: array{id: 'a', v: 1}, y: array{v: 2}, ...<string, array{id: 5, v: 3}>} $integerIndexedExtras
 * @param array{x: array{id: 'a', v: 1}, y: array{v: 2}, ...<string, array{id: int|string, v: 3}>} $maybeIntegerIndexedExtras
 */
function columnsOfRowsInAnyOrder(
	array $rows,
	array $optionalRows,
	array $stringIndexed,
	array $integerIndexed,
	array $maybeIntegerIndexed,
	array $unsealedRows,
	array $stringIndexedExtras,
	array $integerIndexedExtras,
	array $maybeIntegerIndexedExtras,
): void
{
	// the rows without the index are numbered by their positions, which are not known
	assertType('array{1|2, 1|2}', array_column($rows, 'v', 'nope')); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('0', array_key_first(array_column($rows, 'v', 'nope')));
	assertType('list{0: 1|2, 1?: 1|2}', array_column($optionalRows, 'v')); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('array{a: 1, 0: 2|3, 1: 2|3}', array_column($stringIndexed, 'v', 'id')); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('array{1|2|3, 1|2|3, ...<2>}', array_column($unsealedRows, 'v')); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('array{1|2|3, 1|2|3, ...<3>}', array_column($stringIndexedExtras, 'v', 'nope')); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{a: 1, 0: 2, ...<'b', 3>}", array_column($stringIndexedExtras, 'v', 'id')); // SKIP: a shape is assumed to have its keys in the order they are written

	// the numbers continue after the integer keys of the rows that come before them
	assertType('non-empty-array<int, 1|2>', array_column($integerIndexed, 'v', 'id')); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('non-empty-array<int|string, 1|2>', array_column($maybeIntegerIndexed, 'v', 'id'));
	assertType("non-empty-array<'a'|int, 1|2|3>", array_column($integerIndexedExtras, 'v', 'id'));
	assertType('non-empty-array<int|string, 1|2|3>', array_column($maybeIntegerIndexedExtras, 'v', 'id')); // SKIP: a shape is assumed to have its keys in the order they are written

	// the same rows in a literal array know their positions
	assertType('array{1, 2}', array_column(['x' => ['id' => 'a', 'v' => 1], 'y' => ['id' => 'b', 'v' => 2]], 'v', 'nope'));
	assertType('array{5: 1, 6: 2}', array_column(['x' => ['id' => 5, 'v' => 1], 'y' => ['v' => 2]], 'v', 'id'));
}

/**
 * @param array{x: 'p', y: 'q'} $k
 * @param list{1, 2} $l
 * @param array{foo: int, bar: string} $a
 */
function functionsWalkingShapeWithKeysInAnyOrder(array $k, array $l, array $a, bool $b): void
{
	$u = $b ? [1 => 'a', 0 => 'b'] : [0 => 'b', 1 => 'a'];

	// pairs, values and renumbered keys come in the order the array has its keys
	assertType("'p,p'|'p,q'|'q,p'|'q,q'", implode(',', $k)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("'a,a'|'a,b'|'b,a'|'b,b'", implode(',', $u)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{1: 'p'|'q', 2: 'p'|'q'}", array_combine($l, $k)); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{'a'|'b', 'a'|'b', 'c'}", array_merge($u, ['c'])); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{'a'|'b', 'a'|'b', 'c'}", [...$u, 'c']); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("array{array{'a'|'b'}, array{'a'|'b'}}", array_chunk($u, 1)); // SKIP: a shape is assumed to have its keys in the order they are written

	// the merged arrays do not know the order of their keys either
	assertType("'bar'|'foo'|'z'", array_key_first(array_merge($a, ['z' => true]))); // SKIP: a shape is assumed to have its keys in the order they are written
}

/**
 * @param list{0: int, 1: string, 2: float} $l
 */
function listKnowsItsKeyOrder(array $l, bool $b): void
{
	assertType('array{1: string}', array_slice($l, 1, 1, true));

	$u = $b ? ['a' => 0, 17 => 1, 'b' => 2] : [17 => 1, 'a' => 0, 'b' => 2];
	assertType('array{array{0|1|2}, array{0|1|2}, array{0|1|2}}', array_chunk($u, 1)); // SKIP: a shape is assumed to have its keys in the order they are written
}

/**
 * @param array{a: array{id: 1}, b: array{id: 2}} $rows
 * @param array{a: int, b: string} $ab
 */
function functionsBuildingArraysFromShapeWithKeysInAnyOrder(array $rows, array $ab): void
{
	// the new array has its keys in the order of a shape that does not know it
	assertType('array{1|2, 1|2}', array_column($rows, 'id')); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType('1|2', array_key_first(array_column($rows, 'id', 'id'))); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("'a'|'b'", array_key_first(array_filter($ab, static fn ($v): bool => true))); // SKIP: a shape is assumed to have its keys in the order they are written
	assertType("'a'|'b'|'c'", array_key_first(array_replace($ab, ['c' => 1]))); // SKIP: a shape is assumed to have its keys in the order they are written

	// the same functions over literal arrays know the order
	assertType('array{1, 2}', array_column(['a' => ['id' => 1], 'b' => ['id' => 2]], 'id'));
	assertType('1', array_key_first(array_column(['a' => ['id' => 1], 'b' => ['id' => 2]], 'id', 'id')));
	assertType("'a'", array_key_first(array_filter(['a' => 1, 'b' => 'x'], static fn ($v): bool => true)));
	assertType("'a'", array_key_first(array_replace(['a' => 1, 'b' => 2], ['c' => 1])));
	assertType("'rows'", array_key_first(compact('rows', 'ab')));
}

/**
 * @param list<bool> $flags
 */
function loopWideningKeyOrder(array $flags, string $s): void
{
	// the same keys in the same order in every pass keep it
	$data = [];
	foreach ($flags as $i => $flag) {
		$data[] = ['int', 'string|null', $s . $i];
	}
	foreach ($data as $row) {
		assertType('0', array_key_first($row));
	}

	// a pass can add the keys in another order than the previous one did
	$x = ['bundle' => 'b'];
	foreach ($flags as $flag) {
		if ($flag) {
			$x['css'] = 1;
		} else {
			$x['js'] = 2;
		}
	}
	assertType("'bundle'|'css'|'js'", array_key_last($x));
}

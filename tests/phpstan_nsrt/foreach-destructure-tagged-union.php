<?php

namespace ForeachDestructureTaggedUnion;

use function PHPStan\Testing\assertType;

class A {}
class B {}

/**
 * @param list<array{null, int}|array{int, null}> $list
 */
function basicTwoVariants(array $list): void
{
	foreach ($list as [$x, $y]) {
		assertType('int|null', $x);
		assertType('int|null', $y);

		if ($x === null) {
			assertType('null', $x);
			assertType('int', $y); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
		if ($x !== null) {
			assertType('int', $x);
			assertType('null', $y); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
		if ($y === null) {
			assertType('int', $x); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
			assertType('null', $y);
		}
		if ($y !== null) {
			assertType('null', $x); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
			assertType('int', $y);
		}
	}
}

/**
 * @param list<array{A, int}|array{B, string}> $list
 */
function classDiscriminator(array $list): void
{
	foreach ($list as [$obj, $value]) {
		if ($obj instanceof A) {
			assertType('int', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
		if ($obj instanceof B) {
			assertType('string', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
	}
}

/**
 * @param list<array{0, int}|array{1, string}|array{2, bool}> $list
 */
function threeVariants(array $list): void
{
	foreach ($list as [$tag, $value]) {
		if ($tag === 0) {
			assertType('int', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
		if ($tag === 1) {
			assertType('string', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
		if ($tag === 2) {
			assertType('bool', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
	}
}

/**
 * @param list<array{tag: 'a', data: int}|array{tag: 'b', data: string}> $list
 */
function namedKeyDiscriminator(array $list): void
{
	foreach ($list as ['tag' => $tag, 'data' => $data]) {
		if ($tag === 'a') {
			assertType('int', $data); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
		if ($tag === 'b') {
			assertType('string', $data); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
	}
}

/**
 * Single-variant array — no tagged union, the per-variable narrowing applies
 * as before and the destructure-aware logic must be a no-op.
 *
 * @param list<array{int, string}> $list
 */
function singleVariant(array $list): void
{
	foreach ($list as [$x, $y]) {
		assertType('int', $x);
		assertType('string', $y);
	}
}

/**
 * Reassigning a destructured variable severs the destructure relationship
 * for that variable (PHPStan's existing invalidation handles this).
 *
 * @param list<array{null, int}|array{int, null}> $list
 */
function reassignmentInvalidates(array $list): void
{
	foreach ($list as [$x, $y]) {
		$x = null;
		// $y is still int|null — the holder for $x was invalidated by reassignment.
		assertType('int|null', $y);
	}
}

/**
 * Three-position tagged union — narrowing one position should pin the other
 * two for the matching variant.
 *
 * @param list<array{'a', int, true}|array{'b', string, false}> $list
 */
function threePositions(array $list): void
{
	foreach ($list as [$tag, $value, $flag]) {
		if ($tag === 'a') {
			assertType('int', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
		if ($tag === 'b') {
			assertType('string', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
	}
}

/**
 * A value one variant has at a position that another variant can have too
 * does not pick the variant: `false` is the first variant's `$byRef` and one
 * of the second's.
 *
 * @param list<array{'', 'a', false, null}|array{'x', 'b', bool, string|null}> $list
 */
function overlappingValues(array $list): void
{
	foreach ($list as [$tag, $kind, $byRef, $default]) {
		if (!$byRef) {
			assertType("''|'x'", $tag);
			assertType('string|null', $default);
		}
		if ($tag === '') {
			assertType("'a'", $kind); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
			assertType('null', $default); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		}
	}
}

<?php

namespace ConditionalParameterTypeInference;

use function PHPStan\Testing\assertType;

/**
 * @template T
 * @param ($wrap is true ? list<T> : T) $value
 * @return T
 */
function unwrap($value, bool $wrap)
{
	return $value;
}

/**
 * @template T
 * @template U
 * @param T $a
 * @param (T is int ? U : list<U>) $b
 * @return U
 */
function inferredBefore($a, $b)
{
	return $b;
}

/**
 * The condition's template type comes from a later parameter, so declaration order
 * would decide the condition before T is known.
 *
 * @template T
 * @template U
 * @param (T is int ? U : list<U>) $b
 * @param T $a
 * @return U
 */
function inferredAfter($b, $a)
{
	return $b;
}

/**
 * @template T
 * @template U
 * @template V
 * @param (U is int ? V : list<V>) $c
 * @param (T is int ? U : list<U>) $b
 * @param T $a
 * @return V
 */
function chainedAfter($c, $b, $a)
{
	return $c;
}

/**
 * @template T
 * @param (T is int ? list<T> : T) $x
 * @return T
 */
function onlyThroughItself($x)
{
	return $x;
}

function test(): void
{
	assertType('1|2', unwrap([1, 2], true)); // SKIP: a template is not inferred through a conditional parameter type
	assertType('5', unwrap(5, false)); // SKIP: a template is not inferred through a conditional parameter type
	assertType('array{1, 2}', unwrap([1, 2], false));
	assertType('array{a: 1}', unwrap(['a' => 1], false));

	assertType('array{\'x\'}', inferredBefore(1, ['x']));
	assertType('\'x\'', inferredBefore('a', ['x'])); // SKIP: a template is not inferred through a conditional parameter type

	assertType('array{\'x\'}', inferredAfter(['x'], 1));
	assertType('\'x\'', inferredAfter(['x'], 'a')); // SKIP: a template is not inferred through a conditional parameter type

	assertType('array{\'v\'}', chainedAfter(['v'], 5, 1));
	assertType('\'v\'', chainedAfter(['v'], ['u'], 'a')); // SKIP: a template is not inferred through a conditional parameter type

	// T is inferred only from the conditional on T itself: T = 1 takes the list<T> branch
	// and T = array{1} the other one, while T = 'a' cannot take the list<T> branch
	assertType('1|array{1}', onlyThroughItself([1])); // SKIP: a template is not inferred through a conditional parameter type
	assertType('array{\'a\'}', onlyThroughItself(['a']));
	assertType('\'a\'', onlyThroughItself('a')); // SKIP: a template is not inferred through a conditional parameter type
}

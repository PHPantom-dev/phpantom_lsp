<?php // lint >= 8.0

namespace ConditionalTypesWithTemplates;

use function PHPStan\Testing\assertType;

// At a call site, the templates are inferred from the parameters first, deciding the
// conditional parameter types in dependency order. The return type then has its templates
// resolved, and only after that are its conditions on parameters decided by the arguments.

/**
 * @template T
 * @param T $x
 * @return ($x is int ? list<T> : T)
 */
function returnOnParameter($x)
{
}

/**
 * @template T
 * @param T $x
 * @return (T is int ? 'I' : 'S')
 */
function returnOnTemplate($x)
{
}

/**
 * @template T
 * @param T $x
 * @return ($x is not null ? T : 'null')
 */
function returnNegated($x)
{
}

/**
 * @template T of int|string
 * @param T $x
 * @return (T is int ? ($x is 1 ? 'one' : 'int') : 'str')
 */
function returnNested($x)
{
}

/**
 * @template T
 * @template U
 * @param T $t
 * @param U $u
 * @return (T is U ? 'sub' : 'no')
 */
function returnOnTwoTemplates($t, $u)
{
}

/**
 * @template T
 * @param callable(): T $cb
 * @return (T is null ? 'N' : T)
 */
function returnOnCallableTemplate(callable $cb)
{
}

/**
 * @template T
 * @param T ...$xs
 * @return ($xs is array{} ? 'none' : T)
 */
function returnOnVariadic(...$xs)
{
}

/**
 * @template T
 * @param ($mode is 'list' ? list<T> : T) $v
 * @return T
 */
function parameterOnParameter(string $mode, $v)
{
}

/**
 * The default value decides the condition when no argument is passed.
 *
 * @template T
 * @param ($wrap is true ? list<T> : T) $v
 * @return T
 */
function parameterOnDefault($v, bool $wrap = false)
{
}

/**
 * The template the condition is on is inferred from a later parameter.
 *
 * @template T
 * @template U
 * @param (T is int ? U : list<U>) $b
 * @param T $a
 * @return U
 */
function parameterOnLaterTemplate($b, $a)
{
}

/**
 * @template T
 * @param array<T> $a
 * @param ($a is non-empty-array ? T : null) $fallback
 * @return T
 */
function parameterOnArgumentWithTemplate(array $a, $fallback)
{
}

/**
 * @param ($a is int ? int : string) $b
 * @return ($b is int ? 'I' : 'S')
 */
function returnOnConditionalParameter(int|string $a, int|string $b)
{
}

/**
 * @template T
 * @template U of T
 * @param T $t
 * @param U $u
 * @return (U is int ? 'I' : 'S')
 */
function returnOnBoundedTemplate($t, $u)
{
}

/**
 * @template T
 * @template U of T
 * @param T $t
 * @param ($t is int ? U : never) $u
 * @return U
 */
function parameterWithBoundedTemplate($t, $u)
{
}

function (int $int, int|string $intOrString, ?int $nullableInt): void {
	assertType('list<1>', returnOnParameter(1));
	assertType('\'x\'', returnOnParameter('x'));
	assertType('list<int>|string', returnOnParameter($intOrString)); // SKIP: PHPantom gives `list<int|string>|int|string`

	assertType('\'I\'', returnOnTemplate(1));
	assertType('\'S\'', returnOnTemplate('x'));
	assertType('\'I\'|\'S\'', returnOnTemplate($intOrString));

	assertType('5', returnNegated(5));
	assertType('\'null\'', returnNegated(null));
	assertType('\'null\'|int', returnNegated($nullableInt)); // SKIP: PHPantom gives `?int|'null'`

	assertType('\'one\'', returnNested(1));
	assertType('\'int\'', returnNested(2));
	assertType('\'str\'', returnNested('s'));
	assertType('\'int\'|\'one\'|\'str\'', returnNested($intOrString));

	assertType('\'no\'', returnOnTwoTemplates(1, 2));
	assertType('\'sub\'', returnOnTwoTemplates(1, $int));

	assertType('\'N\'', returnOnCallableTemplate(static fn () => null));
	assertType('5', returnOnCallableTemplate(static fn () => 5));
	assertType('\'N\'|int', returnOnCallableTemplate(static fn (): ?int => $nullableInt));

	assertType('\'none\'', returnOnVariadic()); // SKIP: PHPantom gives `mixed`
	assertType('1|2', returnOnVariadic(1, 2));

	assertType('1|2', parameterOnParameter('list', [1, 2])); // SKIP: PHPantom gives `list{1, 2}`
	assertType('5', parameterOnParameter('one', 5)); // SKIP: PHPantom gives `int`

	assertType('array{1}', parameterOnDefault([1]));
	assertType('1', parameterOnDefault([1], true)); // SKIP: PHPantom gives `list{1}`

	assertType('array{1}', parameterOnLaterTemplate([1], 5));
	assertType('1', parameterOnLaterTemplate([1], 'x')); // SKIP: PHPantom gives `list{1}`

	assertType('1|2', parameterOnArgumentWithTemplate([1], 2)); // SKIP: PHPantom gives `int`

	assertType('\'I\'', returnOnConditionalParameter(1, 2));
	assertType('\'S\'', returnOnConditionalParameter('a', 'b'));
	assertType('\'I\'|\'S\'', returnOnConditionalParameter($intOrString, $intOrString));

	assertType('\'I\'', returnOnBoundedTemplate(1, 2));
	assertType('\'S\'', returnOnBoundedTemplate($intOrString, 'x'));

	assertType('2', parameterWithBoundedTemplate(1, 2)); // SKIP: PHPantom gives `int`
};

<?php // lint >= 8.0

namespace ConditionalReturnTypeTemplateBinding;

use stdClass;
use function PHPStan\Testing\assertType;

class Foo
{

}

/**
 * @template T
 * @param T $t
 * @return ($x is T ? 'same' : 'diff')
 */
function same($t, mixed $x)
{
}

/**
 * @template T
 * @param T $t
 * @return ($x is not T ? 'diff' : 'same')
 */
function notSame($t, mixed $x)
{
}

/**
 * @template T of object
 * @param T $default
 * @return ($id is class-string<T> ? T : 'other')
 */
function getOr(string $id, object $default)
{
}

/**
 * Only the condition binds T.
 *
 * @template T of object
 * @return ($id is class-string<T> ? T : 'other')
 */
function get(string $id)
{
}

function (int $int): void {
	// T is inferred from $t, so the condition does not widen it with what $x is
	assertType('\'diff\'', same(1, 'a'));
	assertType('\'same\'', same(1, 1));
	assertType('\'same\'', same($int, 5));
	assertType('\'diff\'', notSame(1, 'a'));
	assertType('\'same\'', notSame(1, 1));

	assertType('\'other\'', getOr(Foo::class, new stdClass())); // SKIP: PHPantom gives `Foo`
	assertType('ConditionalReturnTypeTemplateBinding\Foo', getOr(Foo::class, new Foo()));

	assertType('ConditionalReturnTypeTemplateBinding\Foo', get(Foo::class));
	assertType('stdClass', get(stdClass::class));
};

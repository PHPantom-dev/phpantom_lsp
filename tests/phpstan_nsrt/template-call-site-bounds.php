<?php declare(strict_types = 1);

namespace TemplateCallSiteBounds;

use function PHPStan\Testing\assertType;

interface Animal {}
final class Dog implements Animal {}
final class Cat implements Animal {}

/**
 * @template T
 * @param T $a
 * @param T $b
 * @return T
 */
function same($a, $b)
{
	return $a;
}

/**
 * @template T
 * @template U of T
 * @param T $t
 * @param U $u
 * @return array{T, U}
 */
function pair($t, $u)
{
	return [$t, $u];
}

/**
 * @template T
 * @template U of T
 * @template V of U
 * @param T $t
 * @param V $v
 * @return T
 */
function chain($t, $v)
{
	return $t;
}

/**
 * @template T of int
 * @template U of int
 * @template V of T
 * @param U $u
 * @return V
 */
function boundedByUnresolved($u)
{
	throw new \Exception();
}

function calls(Dog $dog, Cat $cat, Animal $animal): void
{
	assertType('1|\'a\'', same(1, 'a'));
	assertType('TemplateCallSiteBounds\Cat|TemplateCallSiteBounds\Dog', same($dog, $cat));
	assertType('TemplateCallSiteBounds\Animal', same($dog, $animal)); // SKIP: PHPantom gives `Dog|Animal`
	assertType('array{1|\'a\', \'a\'}', pair(1, 'a'));
	assertType('1|\'a\'', chain(1, 'a')); // SKIP: PHPantom gives `1`
	assertType('int', boundedByUnresolved(5));
}

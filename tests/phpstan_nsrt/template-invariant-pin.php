<?php declare(strict_types = 1);

namespace TemplateInvariantPinNsrt;

use function PHPStan\Testing\assertType;

interface Animal {}
final class Dog implements Animal {}

/** @template T */
final class Inv
{

}

/** @template-covariant T */
final class Cov
{

}

/**
 * @template T
 * @param Inv<T> $box
 * @param T $value
 * @return T
 */
function put(Inv $box, $value)
{
	return $value;
}

/**
 * @template T
 * @param Cov<T> $box
 * @param T $value
 * @return T
 */
function putCovariant(Cov $box, $value)
{
	return $value;
}

/**
 * @param Inv<int> $int
 * @param Inv<Animal> $animal
 * @param Cov<int> $covariantInt
 */
function calls(Inv $int, Inv $animal, Cov $covariantInt, Dog $dog): void
{
	assertType('int', put($int, 'a')); // SKIP: PHPantom gives `int|'a'`
	assertType('int', put($int, 5));
	assertType('TemplateInvariantPinNsrt\Animal', put($animal, $dog)); // SKIP: PHPantom gives `Animal|Dog`
	assertType('\'a\'|int', putCovariant($covariantInt, 'a'));
}

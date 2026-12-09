<?php // lint >= 8.1

namespace TemplateBoundDependencyOrder;

use function PHPStan\Testing\assertType;

class Foo {}

/**
 * @template A of int
 * @template B of A
 * @template C of B
 * @template D of C
 * @template E of D
 * @param E $e
 */
function depth5($e): void
{
	assertType('E of D of C of B of A of int (function TemplateBoundDependencyOrder\depth5(), argument) (function TemplateBoundDependencyOrder\depth5(), argument) (function TemplateBoundDependencyOrder\depth5(), argument) (function TemplateBoundDependencyOrder\depth5(), argument) (function TemplateBoundDependencyOrder\depth5(), argument)', $e);
}

/**
 * @template D of C
 * @template C of B
 * @template B of A
 * @template A of Foo
 * @param D $d
 */
function reversed($d): void
{
	assertType('D of C of B of A of TemplateBoundDependencyOrder\Foo (function TemplateBoundDependencyOrder\reversed(), argument) (function TemplateBoundDependencyOrder\reversed(), argument) (function TemplateBoundDependencyOrder\reversed(), argument) (function TemplateBoundDependencyOrder\reversed(), argument)', $d);
}

/**
 * @template B of A
 * @template A of C
 * @template C of int
 * @template D of B|null
 * @param D $d
 */
function mixedOrder($d): void
{
	assertType('D of B of A of C of int (function TemplateBoundDependencyOrder\mixedOrder(), argument) (function TemplateBoundDependencyOrder\mixedOrder(), argument) (function TemplateBoundDependencyOrder\mixedOrder(), argument)|null (function TemplateBoundDependencyOrder\mixedOrder(), argument)', $d);
}

/**
 * @template A of int
 * @template B of list<A>
 * @template C of array<string, B>
 * @template D of C|null
 * @param D $d
 */
function wrapped($d): void
{
	assertType('D of C of array<string, B of list<A of int (function TemplateBoundDependencyOrder\wrapped(), argument)> (function TemplateBoundDependencyOrder\wrapped(), argument)> (function TemplateBoundDependencyOrder\wrapped(), argument)|null (function TemplateBoundDependencyOrder\wrapped(), argument)', $d);
}

/**
 * @template A of Foo
 * @template B of A
 * @template C of B
 * @template D of C
 */
class ClassChain
{

	/** @param D $d */
	public function m($d): void
	{
		assertType('D of C of B of A of TemplateBoundDependencyOrder\Foo (class TemplateBoundDependencyOrder\ClassChain, argument) (class TemplateBoundDependencyOrder\ClassChain, argument) (class TemplateBoundDependencyOrder\ClassChain, argument) (class TemplateBoundDependencyOrder\ClassChain, argument)', $d);
	}

	/**
	 * @template E of D
	 * @param E $e
	 */
	public function n($e): void
	{
		assertType('E of D of C of B of A of TemplateBoundDependencyOrder\Foo (class TemplateBoundDependencyOrder\ClassChain, argument) (class TemplateBoundDependencyOrder\ClassChain, argument) (class TemplateBoundDependencyOrder\ClassChain, argument) (class TemplateBoundDependencyOrder\ClassChain, argument) (method TemplateBoundDependencyOrder\ClassChain::n(), argument)', $e);
	}

}

/**
 * @template T of string
 */
class Shadow
{

	/**
	 * @template U of T
	 * @template T of int
	 * @param U $u
	 */
	public function forwardToShadowing($u): void
	{
		assertType('U of T of int (method TemplateBoundDependencyOrder\Shadow::forwardToShadowing(), argument) (method TemplateBoundDependencyOrder\Shadow::forwardToShadowing(), argument)', $u);
	}

}

/**
 * @method C magic<A of int, B of A, C of B>(C $c)
 */
class MagicHost
{

}

/**
 * @template T of int
 * @template U of TList
 * @phpstan-type TList list<T>
 */
class ClassBoundViaAlias
{

	/** @param U $u */
	public function m($u): void
	{
		assertType('U of list<T of int (class TemplateBoundDependencyOrder\ClassBoundViaAlias, argument)> (class TemplateBoundDependencyOrder\ClassBoundViaAlias, argument)', $u);
	}

}

/**
 * @phpstan-type Num int|float
 * @phpstan-type NumList list<Num>
 */
class AliasWithoutTemplates
{

	/**
	 * @template T of Num
	 * @template U of NumList
	 * @template V of T
	 * @param V $v
	 * @param U $u
	 */
	public function m($v, $u): void
	{
		assertType('V of T of float|int (method TemplateBoundDependencyOrder\AliasWithoutTemplates::m(), argument) (method TemplateBoundDependencyOrder\AliasWithoutTemplates::m(), argument)', $v);
		assertType('U of list<float|int> (method TemplateBoundDependencyOrder\AliasWithoutTemplates::m(), argument)', $u);
	}

}

function test(MagicHost $h): void
{
	assertType('Closure<A of int, B of A, C of B>(C): C', $h->magic(...)); // SKIP: PHPantom gives `Closure(C): int`

	/** @var callable<A of int, B of A, C of B>(C): C $f */
	$f = doFoo();
	assertType('callable<A of int, B of A, C of B>(C): C', $f);
}

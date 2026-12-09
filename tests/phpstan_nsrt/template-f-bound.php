<?php declare(strict_types = 1);

namespace TemplateFBound;

use function PHPStan\Testing\assertType;

/** @template T */
interface Comparable
{

	/** @param T $other */
	public function compareTo($other): int;

	/** @return T */
	public function self();

}

/** @implements Comparable<Num> */
final class Num implements Comparable
{

	public function compareTo($other): int
	{
		return 0;
	}

	public function self()
	{
		return $this;
	}

}

/**
 * @template T of Comparable<T>
 * @param T $a
 * @param T $b
 * @return T
 */
function max($a, $b)
{
	assertType('T of TemplateFBound\Comparable<T (function TemplateFBound\max(), argument)> (function TemplateFBound\max(), argument)', $a);
	assertType('T (function TemplateFBound\max(), argument)', $a->self());
	assertType('int', $a->self()->compareTo($b));

	return $a->compareTo($b) > 0 ? $a : $b->self();
}

function callMax(Num $a, Num $b): void
{
	assertType('TemplateFBound\Num', max($a, $b));
}

/**
 * @template A of list<B>
 * @template B of array<string, A>
 * @template N of array{value: int, next: N|null}
 * @param A $a
 * @param B $b
 * @param N $n
 */
function guardedCycles($a, $b, $n): void
{
	assertType('A of list<B (function TemplateFBound\guardedCycles(), argument)> (function TemplateFBound\guardedCycles(), argument)', $a);
	assertType('B of array<string, A of list<B (function TemplateFBound\guardedCycles(), argument)> (function TemplateFBound\guardedCycles(), argument)> (function TemplateFBound\guardedCycles(), argument)', $b);
	assertType('N of array{value: int, next: N (function TemplateFBound\guardedCycles(), argument)|null} (function TemplateFBound\guardedCycles(), argument)', $n);
	assertType('int', $n['value']);
	assertType('N (function TemplateFBound\guardedCycles(), argument)|null', $n['next']);
}

/**
 * @template T of U
 * @template U of list<T>
 * @param T $t
 * @param U $u
 */
function bareReferenceIntoGuardedCycle($t, $u): void
{
	assertType('T of U of list<T (function TemplateFBound\bareReferenceIntoGuardedCycle(), argument)> (function TemplateFBound\bareReferenceIntoGuardedCycle(), argument) (function TemplateFBound\bareReferenceIntoGuardedCycle(), argument)', $t);
	assertType('U of list<T (function TemplateFBound\bareReferenceIntoGuardedCycle(), argument)> (function TemplateFBound\bareReferenceIntoGuardedCycle(), argument)', $u);
}

/**
 * @template T of Builder<T>
 */
abstract class Builder
{

	/** @return static */
	public function with(): static
	{
		return $this;
	}

	/** @return T */
	abstract public function build();

}

/** @extends Builder<QueryBuilder> */
final class QueryBuilder extends Builder
{

	public function build()
	{
		return $this;
	}

}

function builders(QueryBuilder $qb): void
{
	assertType('TemplateFBound\QueryBuilder', $qb->with());
	assertType('TemplateFBound\QueryBuilder', $qb->build());
}

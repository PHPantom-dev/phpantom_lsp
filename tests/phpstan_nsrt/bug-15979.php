<?php

namespace Bug15979;

use function PHPStan\Testing\assertType;

/**
 * @phpstan-type TCondition Condition|array{int, string}
 * @implements \IteratorAggregate<int, TCondition>
 */
class Condition implements \IteratorAggregate
{
	public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}

function f(Condition $c): void {}

/**
 * @template T
 * @param \IteratorAggregate<int, T> $aggregate
 * @return T
 */
function value(\IteratorAggregate $aggregate)
{
	throw new \Exception();
}

function g(Condition $c): void
{
	assertType('array{int, string}|Bug15979\Condition', value($c));
}

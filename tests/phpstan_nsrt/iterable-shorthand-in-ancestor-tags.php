<?php

namespace IterableShorthandInAncestorTags;

use function PHPStan\Testing\assertType;

/**
 * @implements \IteratorAggregate<int, A|int[]>
 */
class A implements \IteratorAggregate
{
	public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}

/**
 * @implements \IteratorAggregate<int, Child|int[]>
 */
class Parent_ implements \IteratorAggregate
{
	public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}

class Child extends Parent_
{
}

/** @template T */
class Base
{
}

/**
 * @extends Base<Collection|int[]>
 */
class Collection extends Base implements \IteratorAggregate
{
	public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}

/**
 * @template T
 * @param \IteratorAggregate<int, T> $aggregate
 * @return T
 */
function value(\IteratorAggregate $aggregate)
{
	throw new \Exception();
}

/**
 * @template T
 * @param Base<T> $base
 * @return T
 */
function argument(Base $base)
{
	throw new \Exception();
}

/**
 * @param Other|int[] $other
 */
function doFoo(A $a, Parent_ $parent, Child $child, Collection $collection, $other): void
{
	assertType('array<int>|IterableShorthandInAncestorTags\A', value($a));
	assertType('array<int>|IterableShorthandInAncestorTags\Child', value($parent));
	assertType('array<int>|IterableShorthandInAncestorTags\Child', value($child));
	assertType('array<int>|IterableShorthandInAncestorTags\Collection', argument($collection));
	assertType('iterable<int>&IterableShorthandInAncestorTags\Other', $other);
}

class Other implements \IteratorAggregate
{
	public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}

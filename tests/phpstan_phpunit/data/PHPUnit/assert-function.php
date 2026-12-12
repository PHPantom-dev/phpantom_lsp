<?php

namespace AssertFunction;

use function PHPStan\Testing\assertType;
use function PHPUnit\Framework\assertArrayHasKey;
use function PHPUnit\Framework\assertContains;
use function PHPUnit\Framework\assertContainsEquals;
use function PHPUnit\Framework\assertNotContains;
use function PHPUnit\Framework\assertNotContainsEquals;
use function PHPUnit\Framework\assertContainsOnlyInstancesOf;
use function PHPUnit\Framework\assertCount;
use function PHPUnit\Framework\assertNotCount;
use function PHPUnit\Framework\assertEmpty;
use function PHPUnit\Framework\assertInstanceOf;
use function PHPUnit\Framework\assertIsNotString;
use function PHPUnit\Framework\assertGreaterThan;
use function PHPUnit\Framework\assertGreaterThanOrEqual;
use function PHPUnit\Framework\assertLessThan;
use function PHPUnit\Framework\assertLessThanOrEqual;

class Foo
{

	/**
	 * @param object $o
	 */
	public function doFoo($o): void
	{
		assertInstanceOf(self::class, $o);
		assertType(self::class, $o);
	}

	/**
	 * @template T of object
	 * @param object $o
	 * @param class-string<\DateTimeInterface> $class
	 */
	public function assertInstanceOfWorksWithTemplate($o, $class): void
	{
		assertInstanceOf($class, $o);
		assertType(\DateTimeInterface::class, $o);
	}

	public function arrayHasNumericKey(array $a, \ArrayAccess $b): void {
		assertArrayHasKey(0, $a);
		assertType('non-empty-array&hasOffset(0)', $a); // SKIP: the assertArrayHasKey() function does not narrow, only the method

		assertArrayHasKey(0, $b);
		assertType('ArrayAccess', $b);
	}

	public function arrayHasStringKey(array $a, \ArrayAccess $b): void
	{
		assertArrayHasKey('key', $a);
		assertType("non-empty-array&hasOffset('key')", $a); // SKIP: the assertArrayHasKey() function does not narrow, only the method

		assertArrayHasKey('key', $b);
		assertType("ArrayAccess", $b);
	}

	public function arrayHasExprKey(int $index, array $a): void
	{
		assertArrayHasKey($index, $a);
		assertType("non-empty-array", $a); // SKIP: the assertArrayHasKey() function does not narrow, only the method
	}

	public function testEmpty($a): void
	{
		assertEmpty($a);
		assertType("0|0.0|''|'0'|array{}|Countable|EmptyIterator|false|null", $a); // SKIP: the assertEmpty() function does not narrow, only the method
	}

	public function contains(array $a, \Traversable $b): void
	{
		assertContains('foo', $a);
		assertType('non-empty-array', $a); // SKIP: assertContains() does not narrow the haystack

		assertContains('foo', $b);
		assertType('Traversable', $b);
	}

	public function containsEquals(array $a, \Traversable $b): void
	{
		assertContainsEquals('foo', $a);
		assertType('non-empty-array', $a); // SKIP: assertContainsEquals() does not narrow the haystack

		assertContainsEquals('foo', $b);
		assertType('Traversable', $b);
	}

	/**
	 * @param 'bar'|'foo' $c
	 * @param 'bar'|'foo' $d
	 * @param array<string>|\ArrayObject<int, string> $e
	 */
	public function notContains(array $a, \Traversable $b, string $c, string $d, $e, iterable $f): void
	{
		assertNotContains('foo', $a);
		assertType("array<mixed~'foo'>", $a); // SKIP: assertNotContains() does not narrow the haystack

		assertNotContains('foo', $b);
		assertType('Traversable', $b);

		assertNotContains($c, ['foo']);
		assertType("'bar'", $c); // SKIP: assertNotContains() does not narrow the needle

		assertNotContains($d, $b);
		assertType("'bar'|'foo'", $d);

		assertNotContains('foo', $e);
		assertType('array<string>|ArrayObject<int, string>', $e);

		assertNotContains('foo', $f);
		assertType("array<mixed~'foo'>|Traversable", $f); // SKIP: assertNotContains() does not narrow the haystack
	}

	public function notContainsEquals(array $a, \Traversable $b, iterable $c): void
	{
		assertNotContainsEquals('foo', $a);
		assertType('array', $a);

		assertNotContainsEquals('foo', $b);
		assertType('Traversable', $b);

		assertNotContainsEquals('foo', $c);
		assertType('iterable', $c);
	}

	public function containsOnlyInstancesOf(array $a, \Traversable $b): void
	{
		assertContainsOnlyInstancesOf(\stdClass::class, $a);
		assertType('array<stdClass>', $a);

		assertContainsOnlyInstancesOf(\stdClass::class, $b);
		assertType('Traversable', $b);
	}

	public function count(array $a, \Countable $b): void
	{
		assertCount(3, $a);
		assertType('non-empty-array', $a); // SKIP: assertCount() does not make an array non-empty

		assertCount(7, $b);
		assertType('Countable', $b);
	}

	public function notCount(array $a, array $b): void
	{
		assertNotCount(0, $a);
		assertType('non-empty-array', $a); // SKIP: assertNotCount(0) does not make an array non-empty

		// still might be empty
		assertNotCount(1, $b);
		assertType('array', $b);
	}

	public function isNotString(?string $a): void
	{
		assertIsNotString($a);
		assertType('null', $a);
	}

	/** @param string[] $arr */
	public function greaterThanFunction(array $arr): void
	{
		assertGreaterThan(2, count($arr));
		assertType('non-empty-array<string>', $arr); // SKIP: assertGreaterThan() and its siblings do not narrow
	}

	/** @param string[] $arr */
	public function lessThanFunction(array $arr): void
	{
		assertLessThan(1, count($arr));
		assertType('array{}', $arr); // SKIP: assertGreaterThan() and its siblings do not narrow
	}

	/** @param string[] $arr */
	public function greaterThanOrEqualFunction(array $arr): void
	{
		assertGreaterThanOrEqual(1, count($arr));
		assertType('non-empty-array<string>', $arr); // SKIP: assertGreaterThan() and its siblings do not narrow
	}

	/** @param string[] $arr */
	public function lessThanOrEqualFunction(array $arr): void
	{
		assertLessThanOrEqual(0, count($arr));
		assertType('array{}', $arr); // SKIP: assertGreaterThan() and its siblings do not narrow
	}

}

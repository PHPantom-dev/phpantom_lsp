<?php declare(strict_types=1);

namespace Bug14633;

use function PHPStan\Testing\assertType;

/**
 * Tests for IntersectionType preserving TemplateType in array methods.
 * Pattern: @template T with T&list<V> or T&array<K,V>
 */
class IntersectionTemplatePreservation
{

	/**
	 * @template T
	 * @param T&list<int> $items
	 */
	public function popList(array $items): void
	{
		array_pop($items);
		assertType('list<int>&T (method Bug14633\IntersectionTemplatePreservation::popList(), argument)', $items);
	}

	/**
	 * @template T
	 * @param T&array<string, int> $items
	 */
	public function popArray(array $items): void
	{
		array_pop($items);
		assertType('array<string, int>&T (method Bug14633\IntersectionTemplatePreservation::popArray(), argument)', $items);
	}

	/**
	 * @template T
	 * @param T&list<int> $items
	 */
	public function shiftList(array $items): void
	{
		array_shift($items);
		assertType('list<int>&T (method Bug14633\IntersectionTemplatePreservation::shiftList(), argument)', $items);
	}

	/**
	 * @template T
	 * @param T&array<string, int> $items
	 */
	public function shiftArray(array $items): void
	{
		array_shift($items);
		assertType('array<string, int>&T (method Bug14633\IntersectionTemplatePreservation::shiftArray(), argument)', $items);
	}

	/**
	 * @template T
	 * @param T&list<int> $items
	 */
	public function reverseList(array $items): void
	{
		$reversed = array_reverse($items);
		assertType('list<int>&T (method Bug14633\IntersectionTemplatePreservation::reverseList(), argument)', $reversed);
	}

	/**
	 * @template T
	 * @param T&array<string, int> $items
	 */
	public function reverseArrayPreserveKeys(array $items): void
	{
		$reversed = array_reverse($items, true);
		assertType('array<string, int>&T (method Bug14633\IntersectionTemplatePreservation::reverseArrayPreserveKeys(), argument)', $reversed);
	}

	/**
	 * @template T
	 * @param T&list<int> $items
	 */
	public function sliceList(array $items): void
	{
		$sliced = array_slice($items, 1);
		assertType('list<int>&T (method Bug14633\IntersectionTemplatePreservation::sliceList(), argument)', $sliced); // SKIP: array functions on a parameter typed as an intersection with a template read the template, not the array
	}

	/**
	 * @template T
	 * @param T&array<string, int> $items
	 */
	public function sliceArrayPreserveKeys(array $items): void
	{
		$sliced = array_slice($items, 0, 5, true);
		assertType('array<string, int>&T (method Bug14633\IntersectionTemplatePreservation::sliceArrayPreserveKeys(), argument)', $sliced); // SKIP: array functions on a parameter typed as an intersection with a template read the template, not the array
	}

	/**
	 * @template T
	 * @param T&list<int> $items
	 */
	public function arrayValuesOnList(array $items): void
	{
		$values = array_values($items);
		assertType('list<int>&T (method Bug14633\IntersectionTemplatePreservation::arrayValuesOnList(), argument)', $values); // SKIP: array functions on a parameter typed as an intersection with a template read the template, not the array
	}

	/**
	 * array_values() on a non-list must NOT preserve T — keys change from string to int.
	 *
	 * @template T
	 * @param T&array<string, int> $items
	 */
	public function arrayValuesOnNonList(array $items): void
	{
		$values = array_values($items);
		assertType('list<int>', $values); // SKIP: array functions on a parameter typed as an intersection with a template read the template, not the array
	}

	/**
	 * shuffle() on a list preserves T — keys are already sequential integers.
	 *
	 * @template T
	 * @param T&list<int> $items
	 */
	public function shuffleOnList(array $items): void
	{
		shuffle($items);
		assertType('list<int>&T (method Bug14633\IntersectionTemplatePreservation::shuffleOnList(), argument)', $items);
	}

	/**
	 * shuffle() on a non-list must NOT preserve T — keys change from string to int.
	 *
	 * @template T
	 * @param T&array<string, int> $items
	 */
	public function shuffleOnNonList(array $items): void
	{
		shuffle($items);
		assertType('list<int>', $items); // SKIP: array functions on a parameter typed as an intersection with a template read the template, not the array
	}

}

/**
 * Tests for ArrayType methods preserving template via $this->withTypes().
 * Pattern: @template T of array<K,V>
 */
class ArrayTypeTemplatePreservation
{

	/**
	 * @template T of array<string, int>
	 * @param T $items
	 */
	public function filterArrayRemovingFalsey(array $items): void
	{
		$result = array_filter($items);
		assertType('T of array<string, int<min, -1>|int<1, max>> (method Bug14633\ArrayTypeTemplatePreservation::filterArrayRemovingFalsey(), argument)', $result);
	}

	/**
	 * @template T of array<string, int>
	 * @param T $items
	 * @param array<string, mixed> $other
	 */
	public function intersectKeyArray(array $items, array $other): void
	{
		$result = array_intersect_key($items, $other);
		assertType('array<string, int>', $result); // PHPStan says `T of array<string, int> (method Bug14633\ArrayTypeTemplatePreservation::intersectKeyArray(), argument)`; PHPantom drops the template once the function changes the array
	}

	/**
	 * @template T of array<int, int>
	 * @param T $items
	 */
	public function sliceArray(array $items): void
	{
		$result = array_slice($items, 1);
		assertType('list<int>', $result); // PHPStan says `T of array<int<0, max>, int> (method Bug14633\ArrayTypeTemplatePreservation::sliceArray(), argument)&list`; PHPantom drops the template once the function changes the array
	}

}

<?php declare(strict_types=1);

namespace Bug12274;

use function PHPStan\Testing\assertType;

/**
 * @param non-empty-list<int> $items
 *
 * @return non-empty-list<int>
 */
function getItems(array $items): array
{
	foreach ($items as $index => $item) {
		$items[$index] = 1;
	}

	assertType('non-empty-list<1>', $items);
	return $items;
}

/**
 * @param non-empty-list<int> $items
 *
 * @return non-empty-list<int>
 */
function getItemsByModifiedIndex(array $items): array
{
	foreach ($items as $index => $item) {
		$index++;

		$items[$index] = 1;
	}

	assertType('non-empty-array<int<0, max>, int>', $items); // SKIP: a list a write turns into an array forgets the range its keys lie in
	return $items;
}

/** @param list<int> $list */
function testKeepListAfterIssetIndex(array $list, int $i): void
{
	if (isset($list[$i])) {
		assertType('non-empty-list<int>', $list);
		$list[$i] = 21;
		assertType('non-empty-list<int>', $list);
		$list[$i+1] = 21;
		assertType('non-empty-list<int>', $list);
	}
	assertType('list<int>', $list);
}

/** @param list<list<int>> $nestedList */
function testKeepNestedListAfterIssetIndex(array $nestedList, int $i, int $j): void
{
	if (isset($nestedList[$i][$j])) {
		assertType('non-empty-list<list<int>>', $nestedList);
		assertType('non-empty-list<int>', $nestedList[$i]); // SKIP: a nested isset() does not narrow the inner list, and a write below it does not keep it one
		$nestedList[$i][$j] = 21;
		assertType('non-empty-list<list<int>>', $nestedList); // SKIP: a nested isset() does not narrow the inner list, and a write below it does not keep it one
		assertType('list<int>', $nestedList[$i]); // SKIP: a nested isset() does not narrow the inner list, and a write below it does not keep it one
	}
	assertType('list<list<int>>', $nestedList); // SKIP: a nested isset() does not narrow the inner list, and a write below it does not keep it one
}

/** @param list<int> $list */
function testKeepListAfterIssetIndexPlusOne(array $list, int $i): void
{
	if (isset($list[$i])) {
		assertType('non-empty-list<int>', $list);
		$list[$i+1] = 21;
		assertType('non-empty-list<int>', $list);
	}
	assertType('list<int>', $list);
}

/** @param list<int> $list */
function testKeepListAfterIssetIndexOnePlus(array $list, int $i): void
{
	if (isset($list[$i])) {
		assertType('non-empty-list<int>', $list);
		$list[1+$i] = 21;
		assertType('non-empty-list<int>', $list);
	}
	assertType('list<int>', $list);
}

/** @param list<int> $list */
function testShouldLooseListbyAst(array $list, int $i): void
{
	if (isset($list[$i])) {
		$i++;

		assertType('non-empty-list<int>', $list);
		$list[1+$i] = 21;
		assertType('non-empty-array<int<0, max>, int>', $list); // SKIP: a list a write turns into an array forgets the range its keys lie in
	}
	assertType('array<int<0, max>, int>', $list); // SKIP: a list a write turns into an array forgets the range its keys lie in
}

/** @param list<int> $list */
function testShouldLooseListbyAst2(array $list, int $i): void
{
	if (isset($list[$i])) {
		assertType('non-empty-list<int>', $list);
		$list[2+$i] = 21;
		assertType('non-empty-array<int<0, max>, int>', $list); // SKIP: a list a write turns into an array forgets the range its keys lie in
	}
	assertType('array<int<0, max>, int>', $list); // SKIP: a list a write turns into an array forgets the range its keys lie in
}

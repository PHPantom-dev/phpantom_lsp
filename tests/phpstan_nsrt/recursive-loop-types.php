<?php declare(strict_types = 1);

namespace RecursiveLoopTypes;

use function PHPStan\Testing\assertType;

class Foo
{

	/** @param list<int> $items */
	public function linkedList(array $items): void
	{
		$node = null;
		foreach ($items as $item) {
			$node = ['value' => $item, 'next' => $node];
		}
		// the loop ends with the value of a pass, the type that contains itself one level down
		assertType('array{value: int, next: __recursive<array{value: int, next: __recursion|null}>|null}|null', $node); // SKIP: a value nested into itself in a loop is cut off after a few levels

		$current = $node;
		while ($current !== null) {
			assertType('int', $current['value']);
			assertType('__recursive<array{value: int, next: __recursion|null}>|null', $current['next']); // SKIP: a value nested into itself in a loop is cut off after a few levels
			$current = $current['next'];
		}
		assertType('null', $current);
	}

	public function wrap(int $n): void
	{
		$a = 1;
		for ($i = 0; $i < $n; $i++) {
			$a = [$a];
		}
		assertType('1|array{1|__recursive<array{1|__recursion}>}', $a); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	public function wrapTwice(int $n): void
	{
		$a = 1;
		for ($i = 0; $i < $n; $i++) {
			$a = [[$a]];
		}
		assertType('1|array{array{1|__recursive<array{array{1|__recursion}}>}}', $a); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	public function wrapInNestedLoops(): void
	{
		$a = 0;
		while (rand(0, 1)) {
			$a = [$a];
			while (rand(0, 1)) {
				$a = [$a];
			}
		}
		assertType('0|array{0|array{0|__recursive<array{0|__recursion}>}}', $a); // SKIP: a value nested into itself in a loop is cut off after a few levels
		while (is_array($a)) {
			$a = $a[0];
		}
		assertType('0', $a);
	}

	public function wrapInThreeNestedLoops(): void
	{
		$a = 0;
		while (rand(0, 1)) {
			$a = [$a];
			while (rand(0, 1)) {
				$a = [$a];
				while (rand(0, 1)) {
					$a = [$a];
				}
			}
		}
		while (is_array($a)) {
			$a = $a[0];
		}
		assertType('0', $a);
	}

	public function wrapInFourNestedLoops(): void
	{
		$a = 0;
		while (rand(0, 1)) {
			$a = [$a];
			while (rand(0, 1)) {
				$a = [$a];
				while (rand(0, 1)) {
					$a = [$a];
					while (rand(0, 1)) {
						$a = [$a];
					}
				}
			}
		}
		while (is_array($a)) {
			$a = $a[0];
		}
		assertType('0', $a);
	}

	/** @param list<list<list<int>>> $pages */
	public function listsInThreeNestedLoops(array $pages): void
	{
		$node = null;
		foreach ($pages as $rows) {
			$node = ['kind' => 'page', 'next' => $node];
			foreach ($rows as $cells) {
				$node = ['kind' => 'row', 'next' => $node];
				foreach ($cells as $cell) {
					$node = ['kind' => 'cell', 'next' => $node];
				}
			}
		}
		while ($node !== null) {
			assertType("'cell'|'page'|'row'", $node['kind']);
			$node = $node['next'];
		}
	}

	/** @param list<string> $names */
	public function tree(array $names): void
	{
		$tree = null;
		foreach ($names as $name) {
			$tree = ['name' => $name, 'left' => $tree, 'right' => $tree];
		}
		assertType('array{name: string, left: __recursive<array{name: string, left: __recursion|null, right: __recursion|null}>|null, right: __recursive<array{name: string, left: __recursion|null, right: __recursion|null}>|null}|null', $tree); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	/** @param list<int> $items */
	public function whileLoop(array $items): void
	{
		$stack = [];
		while ($items !== []) {
			$stack = ['top' => array_pop($items), 'rest' => $stack];
		}
		assertType('array{}|array{top: int, rest: array{}|__recursive<array{top: int, rest: array{}|__recursion}>}', $stack); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	/** @param list<list<int>> $rows */
	public function nestedLoops(array $rows): void
	{
		$table = null;
		foreach ($rows as $row) {
			$cells = null;
			foreach ($row as $cell) {
				$cells = ['cell' => $cell, 'next' => $cells];
			}
			assertType('array{cell: int, next: __recursive<array{cell: int, next: __recursion|null}>|null}|null', $cells); // SKIP: a value nested into itself in a loop is cut off after a few levels
			$table = ['cells' => $cells, 'next' => $table];
		}
		assertType('array{cells: array{cell: int, next: __recursive<array{cell: int, next: __recursion|null}>|null}|null, next: __recursive<array{cells: array{cell: int, next: __recursive<array{cell: int, next: __recursion|null}>|null}|null, next: __recursion|null}>|null}|null', $table); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	/** @param list<int> $items */
	public function notRecursive(array $items): void
	{
		$a = 1;
		foreach ($items as $item) {
			$a = $item > 0 ? [1] : 1;
		}
		assertType('1|array{1}', $a);

		$b = null;
		foreach ($items as $item) {
			$b = ['value' => $item, 'previous' => $b === null ? null : $b['value']];
		}
		assertType('array{value: int, previous: int|null}|null', $b);
	}

	/** @param list<int> $items */
	public function offsetOfVariable(array $items): void
	{
		$list = ['count' => 0, 'head' => null];
		foreach ($items as $item) {
			$list['head'] = ['value' => $item, 'next' => $list['head']];
			$list['count']++;
		}
		assertType('array{value: int, next: __recursive<array{value: int, next: __recursion|null}>|null}|null', $list['head']); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	/** @param list<int> $items */
	public function byReferenceClosure(array $items): void
	{
		$node = null;
		$push = function (int $item) use (&$node): void {
			$node = ['value' => $item, 'next' => $node];
		};
		foreach ($items as $item) {
			$push($item);
		}
		assertType('array{value: int, next: __recursive<array{value: int, next: __recursion|null}>|null}|null', $node); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	/**
	 * @param __recursive<array<string, string|__recursion>> $tree
	 */
	public function recursiveTypeInLoop(array $tree, int $n): void
	{
		$x = 'leaf';
		for ($i = 0; $i < $n; $i++) {
			$x = ['value' => $x, 'tree' => $tree];
		}
		assertType("'leaf'|array{value: 'leaf'|__recursive<array{value: 'leaf'|__recursion, tree: __recursive<array<string, __recursion|string>>}>, tree: __recursive<array<string, __recursion|string>>}", $x); // SKIP: a value nested into itself in a loop is cut off after a few levels
	}

	/** @param array<string, list<array{string, string, string, int}>> $collected */
	public function pairsWithTheKeysOfTheListTheyAreIn(array $collected): void
	{
		$calls = [];
		foreach ($collected as $file => $data) {
			foreach ($data as [$declaringClassName, $methodName, $parameterName, $callLine]) {
				$calls[$declaringClassName][$methodName][$parameterName][] = [$file, $callLine];
			}
		}
		assertType('array<string, non-empty-array<string, non-empty-array<string, non-empty-list<array{string, int}>>>>', $calls);
	}

}

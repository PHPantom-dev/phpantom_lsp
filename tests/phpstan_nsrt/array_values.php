<?php // lint >= 8.0

namespace ArrayValues;

use function PHPStan\Testing\assertType;

class HelloWorld
{
	public function foo1($mixed): void
	{
		if(is_array($mixed)) {
			assertType('list<mixed>', array_values($mixed));
		} else {
		}
	}

	/**
	 * @param list<string> $list
	 */
	public function foo2($list): void
	{
		if(is_array($list)) {
			assertType('list<string>', array_values($list));
		} else {
			assertType('*NEVER*', $list);
			assertType('*NEVER*', array_values($list));
		}
	}

	public function constantArrayType(): void
	{
		$numbers = array_filter(
			[1 => 'a', 2 => 'b', 3 => 'c'],
			static fn ($value) => mt_rand(0, 1) === 0,
		);
		assertType("list{0?: 'a'|'b'|'c', 1?: 'b'|'c', 2?: 'c'}", array_values($numbers));
	}

	public function optionalKeysBetweenRequiredKeys(): void
	{
		$shape = ['a' => 1, 'b' => 2, 'c' => 3, 'd' => 4, 'e' => 5, 'f' => 6];
		if (rand(0, 1)) {
			unset($shape['b']);
		}
		if (rand(0, 1)) {
			unset($shape['d']);
		}
		if (rand(0, 1)) {
			unset($shape['e']);
		}
		assertType('list{0: 1, 1: 2|3, 2: 3|4|5|6, 3?: 4|5|6, 4?: 5|6, 5?: 6}', array_values($shape));
	}

	/**
	 * @param array<string, non-empty-array<string, int>> $a
	 */
	public function arrayMap(array $a): void
	{
		assertType('array<string, non-empty-list<int>>', array_map(array_values(...), $a));
	}
}

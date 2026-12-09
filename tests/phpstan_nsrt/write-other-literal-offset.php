<?php

namespace WriteOtherLiteralOffset;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param array<int, array{id: int, items: array<int, int>}> $out
	 * @param array<string, int> $row
	 */
	public function otherKey(array $out, array $row): void
	{
		if (!isset($out[$row['s']])) {
			$out[$row['s']] = ['id' => 1, 'items' => []];
		}
		$row['other'] = 5;
		$out[$row['s']]['items'][1] = 5;
		assertType('non-empty-array<int, array{id: int, items: array<int, int>}>', $out); // SKIP: PHPantom gives `non-empty-array<int, array{id?: int, items: array<int, int>}>`
	}

	/**
	 * @param array<int, array{id: int, items: array<int, int>}> $out
	 * @param array<string, int> $row
	 */
	public function sameKey(array $out, array $row): void
	{
		if (!isset($out[$row['s']])) {
			$out[$row['s']] = ['id' => 1, 'items' => []];
		}
		$row['s'] = 5;
		$out[$row['s']]['items'][1] = 5;
	}

	/**
	 * @param array<int, array{id: int, items: array<int, int>}> $out
	 * @param array<int, int> $row
	 */
	public function sameKeyWrittenAsString(array $out, array $row): void
	{
		if (!isset($out[$row[1]])) {
			$out[$row[1]] = ['id' => 1, 'items' => []];
		}
		$row['1'] = 5;
		$out[$row[1]]['items'][1] = 5;
	}

	/**
	 * @param array<int, array{id: int, items: array<int, int>}> $out
	 * @param array<string, int> $row
	 */
	public function nonLiteralKey(array $out, array $row, string $key): void
	{
		if (!isset($out[$row['s']])) {
			$out[$row['s']] = ['id' => 1, 'items' => []];
		}
		$row[$key] = 5;
		$out[$row['s']]['items'][1] = 5;
	}

	/**
	 * @param array<string, int> $row
	 */
	public function readOfTheVariable(array $row): void
	{
		if ($row['s'] === 1 && count($row) === 3) {
			assertType('3', count($row));
			$row['other'] = 5;
			assertType('1', $row['s']);
		}
	}


}

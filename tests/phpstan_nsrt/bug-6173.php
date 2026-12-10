<?php declare(strict_types=1);

namespace Bug6173;

use function PHPStan\Testing\assertType;

class HelloWorld
{
	/**
	 * @param int[] $ids1
	 * @param int[] $ids2
	 */
	public function sayHello(array $ids1, array $ids2): bool
	{
		$res = [];
		foreach ($ids1 as $id) {
			$res[$id]['foo'] = $id;
		}

		foreach ($ids2 as $id) {
			$res[$id]['bar'] = $id;
		}

		assertType('array<int, array{foo: int}|array{foo?: int, bar: int}>', $res); // SKIP: PHPantom gives `array<int, non-empty-array{foo?: int, bar?: int}>`
		foreach ($res as $id => $r) {
			assertType('array{foo: int}|array{foo?: int, bar: int}', $r); // SKIP: PHPantom gives `non-empty-array{foo?: int, bar?: int}`
			return isset($r['foo']);
		}

		return false;
	}
}

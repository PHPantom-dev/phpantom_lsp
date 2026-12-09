<?php declare(strict_types=1);

namespace ClosureByRefUseCallForgetsReads;

use function PHPStan\Testing\assertType;

function immediatelyInvoked(int $need): void
{
	$ids = [];
	if (count($ids) >= $need) {
		return;
	}

	(function () use (&$ids): void {
		$ids[] = 1;
	})();
	assertType('array{1}', $ids); // SKIP: PHPantom gives `array{1, 1?: 1, 2?: 1}`
	assertType('1', count($ids)); // SKIP: PHPantom gives `int<1, 3>`
}

/** @param list<int> $more */
function passedAsCallback(int $need, array $more): void
{
	$ids = [];
	if (count($ids) >= $need) {
		return;
	}

	array_map(function (int $id) use (&$ids): void {
		$ids[] = $id;
	}, $more);
	assertType('list<int>', $ids);
	assertType('int<0, max>', count($ids));
}

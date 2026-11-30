<?php

namespace Bug11846;

use function PHPStan\Testing\assertType;

function demo(): void
{
	$outerList = [];
	$idList = [1, 2];

	foreach ($idList as $id) {
		$outerList[$id] = [];
		array_push($outerList[$id], []);
	}
	assertType('array{1: array{array{}}, 2: array{array{}}}', $outerList); // PHPStan says `non-empty-array<1|2, array{array{}}>`; PHPantom is more precise here: a loop over a literal list is walked once per entry

	foreach ($outerList as $key => $outerElement) {
		$result = false;

		assertType('array{array{}}', $outerElement);
		foreach ($outerElement as $innerElement) {
			$result = true;
		}
		assertType('true', $result);

	}
}

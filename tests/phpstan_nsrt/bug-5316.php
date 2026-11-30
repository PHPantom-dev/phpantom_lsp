<?php

namespace Bug5316;

use function PHPStan\Testing\assertType;

function (): void {
	$map = [
		1 => 'foo',
		2 => 'foo',
		3 => 'bar',
	];
	$names = ['foo', 'bar', 'baz'];
	$array = ['foo' => [], 'bar' => [], 'baz' => []];

	foreach ($map as $value => $name) {
		$array[$name][] = $value;
	}


	foreach ($array as $name => $elements) {
		assertType('bool', count($elements) > 0);
		assertType('array{1, 2}|array{3}|array{}', $elements); // PHPStan says `list<1|2|3>`; PHPantom is more precise here: a loop over a literal map is walked once per entry
	}
};

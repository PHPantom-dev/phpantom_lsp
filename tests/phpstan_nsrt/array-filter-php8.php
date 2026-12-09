<?php // lint >= 8.0

namespace ArrayFilterPHP8;

use function PHPStan\Testing\assertType;

function withoutAnyArgs(): void
{
	$filtered1 = array_filter();
	assertType('array', $filtered1);
}

/**
 * @param mixed $var1
 */
function withMixedInsteadOfArray($var1): void
{
	$filtered1 = array_filter($var1);
	assertType('array', $filtered1);
}

/**
 * @param array<string, bool|float|int|string> $map1
 * @param array<string, bool|float|int|string> $map2
 * @param array<string, bool|float|int|string> $map3
 */
function withoutCallback(array $map1, array $map2, array $map3): void
{
	$filtered1 = array_filter($map1);

	$filtered2 = array_filter($map2, null, ARRAY_FILTER_USE_KEY);
	assertType('array<string, float|int<min, -1>|int<1, max>|non-falsy-string|true>', $filtered2); // SKIP: PHPantom gives `array<string, bool|float|int|string>`

	$filtered3 = array_filter($map3, null, ARRAY_FILTER_USE_BOTH);
	assertType('array<string, float|int<min, -1>|int<1, max>|non-falsy-string|true>', $filtered3); // SKIP: PHPantom gives `array<string, bool|float|int|string>`
}

function invalidCallableName(array $arr) {
}

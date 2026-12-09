<?php // lint >= 8.0

declare(strict_types = 1);

namespace ConditionalVarsPhp8;

use function PHPStan\Testing\assertType;

class HelloWorld
{
	/** @param array<mixed> $innerHits */
	public function conditionalVarInTernary(array $innerHits): void
	{
		if (array_key_exists('nearest_premise', $innerHits) || array_key_exists('matching_premises', $innerHits)) {
			assertType('array{nearest_premise: mixed, ...}|array{matching_premises: mixed, ...}', $innerHits); // PHPStan says `non-empty-array`; PHPantom is more precise: one of the two keys exists
			$x = array_key_exists('nearest_premise', $innerHits)
				? assertType("non-empty-array&hasOffset('nearest_premise')", $innerHits) // SKIP: `hasOffset` is out of scope
				: assertType("non-empty-array<mixed~'nearest_premise', mixed>", $innerHits); // SKIP: subtraction types are out of scope

			assertType('array{nearest_premise: mixed, ...}|array{matching_premises: mixed, ...}', $innerHits); // PHPStan says `non-empty-array`; PHPantom is more precise: one of the two keys exists
		}
		assertType('array', $innerHits);
	}

	/** @param array<mixed> $innerHits */
	public function conditionalVarInIf(array $innerHits): void
	{
		if (array_key_exists('nearest_premise', $innerHits) || array_key_exists('matching_premises', $innerHits)) {
			assertType('array{nearest_premise: mixed, ...}|array{matching_premises: mixed, ...}', $innerHits); // PHPStan says `non-empty-array`; PHPantom is more precise: one of the two keys exists
			if (array_key_exists('nearest_premise', $innerHits)) {
			} else {
			}

			assertType('array{nearest_premise: mixed, ...}|array{matching_premises: mixed, ...}', $innerHits); // PHPStan says `non-empty-array`; PHPantom is more precise: one of the two keys exists
		}
		assertType('array', $innerHits);
	}
}

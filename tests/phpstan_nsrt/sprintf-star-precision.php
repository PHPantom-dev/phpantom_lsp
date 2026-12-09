<?php // lint >= 8.0

declare(strict_types = 1);

namespace SprintfStarPrecision;

use function PHPStan\Testing\assertType;
use function sprintf;

/**
 * @param non-empty-string $nonEmpty
 */
function doFoo(string $nonEmpty, int $int): void
{
	// the precision may be zero
	assertType('string', sprintf('%.*s', $int, $nonEmpty));
}

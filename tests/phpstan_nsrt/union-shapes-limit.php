<?php declare(strict_types = 1);

namespace UnionShapesLimit;

use function PHPStan\Testing\assertType;

/**
 * Only a list counts once per length it can have; shapes that are not known to
 * be lists count once each, so these six stay apart.
 *
 * @param array{array{0: 'a', 1?: 'p', 2?: 'q'}, array{0: 'a', 1: 'b', 2?: 'p', 3?: 'q'}, array{0: 'a', 1: 'b', 2: 'c', 3?: 'p', 4?: 'q'}, array{0: 'a', 1: 'b', 2: 'c', 3: 'd', 4?: 'p', 5?: 'q'}, array{0: 'a', 1: 'b', 2: 'c', 3: 'd', 4: 'e', 5?: 'p', 6?: 'q'}, array{0: 'a', 1: 'b', 2: 'c', 3: 'd', 4: 'e', 5: 'f', 6?: 'p', 7?: 'q'}} $shapes
 */
function maybeListShapes(array $shapes): void
{
	foreach ($shapes as $shape) {
		assertType("array{0: 'a', 1: 'b', 2: 'c', 3: 'd', 4: 'e', 5: 'f', 6?: 'p', 7?: 'q'}|array{0: 'a', 1: 'b', 2: 'c', 3: 'd', 4: 'e', 5?: 'p', 6?: 'q'}|array{0: 'a', 1: 'b', 2: 'c', 3: 'd', 4?: 'p', 5?: 'q'}|array{0: 'a', 1: 'b', 2: 'c', 3?: 'p', 4?: 'q'}|array{0: 'a', 1: 'b', 2?: 'p', 3?: 'q'}|array{0: 'a', 1?: 'p', 2?: 'q'}", $shape);
	}
}

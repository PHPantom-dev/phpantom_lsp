<?php // lint >= 8.1

declare(strict_types = 1);

namespace ArrayChunkPhp81;

use function PHPStan\Testing\assertType;

class Foo
{
	/**
	 * @param 1|2 $union
	 */
	public function enumTest($union) {
		$arr = [];
		$arr[] = Status::DRAFT;
		$arr[] = Status::PUBLISHED;
		if (rand(0,1)) {
			$arr[] = Status::ARCHIVED;
		}

		assertType('array{0: array{ArrayChunkPhp81\Status::DRAFT, ArrayChunkPhp81\Status::PUBLISHED}, 1?: array{ArrayChunkPhp81\Status::ARCHIVED}}|array{0: array{ArrayChunkPhp81\Status::DRAFT}, 1: array{ArrayChunkPhp81\Status::PUBLISHED}, 2?: array{ArrayChunkPhp81\Status::ARCHIVED}}', array_chunk($arr, $union)); // PHPStan marks the last piece required and its entry optional, but the piece is there only when it holds `ARCHIVED`
	}

}

enum Status
{
	case DRAFT;
	case PUBLISHED;
	case ARCHIVED;
}

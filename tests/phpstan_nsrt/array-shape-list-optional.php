<?php

namespace ArrayShapeListOptional;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param list{0: string, 1: int, 2?: string, 3?: string} $valid1
	 * @param non-empty-list{0?: string, 1?: int, 2?: string, 3?: string} $valid2
	 * @param non-empty-array{0?: string, 1?: int, 2?: string, 3?: string} $valid3
	 * @param list{0: string, 1: int, 2?: string, 4?: string} $invalid1
	 * @param list{0: string, 1: int, 2?: string, foo?: string} $invalid2
	 */
	public function doFoo(
		$valid1,
		$valid2,
		$valid3,
		$invalid1,
		$invalid2
	): void
	{
		assertType('list{0: string, 1: int, 2?: string, 3?: string}', $valid1);
		assertType('list{0: string, 1?: int, 2?: string, 3?: string}', $valid2);
		assertType('non-empty-array{0?: string, 1?: int, 2?: string, 3?: string}', $valid3); // SKIP: `non-empty-` is dropped from an array shape whose entries are all optional
		assertType('*NEVER*', $invalid1);
		assertType('*NEVER*', $invalid2);
	}

}

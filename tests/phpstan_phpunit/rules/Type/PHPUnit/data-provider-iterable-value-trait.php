<?php

namespace DataProviderIterableValueTraitTest;

use PHPUnit\Framework\TestCase;

trait DataProviders {
	public function traitDataProvider(): iterable {
		return [
			[1, 2],
		];
	}

	public function notATraitDataProvider(): iterable {
		return [
			[1, 2],
		];
	}
}

class Foo extends TestCase {
	use DataProviders;

	/**
	 * @dataProvider traitDataProvider
	 */
	public function testFoo(): void {

	}
}

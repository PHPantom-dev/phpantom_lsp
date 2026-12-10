<?php

namespace PrestashopBreakdownsEmptyArray;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param mixed[] $arrayMixed
	 */
	public function getTaxBreakdown($mixed, $arrayMixed): void
	{
		$breakdowns = [
			'product_tax' => $mixed,
			'shipping_tax' => $arrayMixed,
			'ecotax_tax' => $arrayMixed,
			'wrapping_tax' => $arrayMixed,
		];

		foreach ($breakdowns as $type => $bd) {
			if (empty($bd)) {
				assertType('array{product_tax?: mixed, shipping_tax?: array<mixed>, ecotax_tax?: array<mixed>, wrapping_tax: array<mixed>}', $breakdowns); // SKIP: PHPantom gives `array{product_tax?: mixed, shipping_tax?: array, ecotax_tax?: array, wrapping_tax?: array}`
				unset($breakdowns[$type]);
				assertType('array{product_tax?: mixed, shipping_tax?: array<mixed>, ecotax_tax?: array<mixed>, wrapping_tax?: array<mixed>}', $breakdowns);
			}
		}

		assertType('array{product_tax?: mixed, shipping_tax?: array<mixed>, ecotax_tax?: array<mixed>, wrapping_tax?: array<mixed>}', $breakdowns);
	}

	public function doFoo(): void
	{
		$a = ['foo' => 1, 'bar' => 2];
		assertType('array{foo: 1, bar: 2}', $a);
		unset($a['foo']);
		assertType('array{bar: 2}', $a);
	}

}

class Foo2
{

	/**
	 * @param non-empty-array{product_tax?: mixed, shipping_tax?: array<mixed>, ecotax_tax?: array<mixed>, wrapping_tax?: array<mixed>} $breakdowns
	 */
	public function getTaxBreakdown(array $breakdowns): void
	{
		foreach ($breakdowns as $type => $bd) {
			if (empty($bd)) {
				unset($breakdowns[$type]);
				assertType('array{product_tax?: mixed, shipping_tax?: array<mixed>, ecotax_tax?: array<mixed>, wrapping_tax?: array<mixed>}', $breakdowns);
			}
		}

		assertType('array{product_tax?: mixed, shipping_tax?: array<mixed>, ecotax_tax?: array<mixed>, wrapping_tax?: array<mixed>}', $breakdowns);
	}

}

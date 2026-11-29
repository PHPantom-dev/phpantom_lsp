<?php

namespace OverwrittenArrays;

use function PHPStan\Testing\assertType;

class Foo
{

	/** @var array<string> */
	private array $a;

	public function doFooProp1(): void
	{
		foreach ($this->a as $k => $v) {
			if (rand(0, 1)) {
				$this->a[$k] = 2;
				continue;
			}

			$this->a[$k] = 1;
		}

		assertType('array<1|2>', $this->a); // SKIP: a write under the `foreach` key into an iterated property does not replace its element type
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo(array $a): void
	{
		foreach ($a as $k => $v) {
			$a[$k] = 1;
		}

		assertType('array<int, 1>', $a);
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo2(array $a): void
	{
		foreach ($a as $k => $v) {
			if (rand(0, 1)) {
				$a[$k] = 2;
				continue;
			}
			$a[$k] = 1;
		}

		assertType('array<int, 1|2>', $a);
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo3(array $a): void
	{
		foreach ($a as $k => $v) {
			if (rand(0, 1)) {
				break;
			}
			if (rand(0, 1)) {
				$a[$k] = 2;
				continue;
			}
			$a[$k] = 1;
		}

		assertType('array<int, 1|2|string>', $a); // SKIP: a union of generic arrays is not joined into one array
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo4(array $a): void
	{
		foreach ($a as $k => $v) {
			$k++;
			$a[$k] = 1;
		}

		assertType('array<int, 1|string>', $a); // SKIP: a union of generic arrays is not joined into one array
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo5(array $a): void
	{
		foreach ($a as $k => $v) {
			if (rand(0, 1)) {
				$k++;
				$a[$k] = 2;
				continue;
			}
			$a[$k] = 1;
		}

		assertType('array<int, 1|2|string>', $a); // SKIP: a union of generic arrays is not joined into one array
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo6(array $a): void
	{
		foreach ($a as $k => $v) {
			if (rand(0, 1)) {
				$a[$k] = 2;
				continue;
			}
			$k++;
			$a[$k] = 1;
		}

		assertType('array<int, 1|2|string>', $a); // SKIP: a union of generic arrays is not joined into one array
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo7(array $a): void
	{
		foreach ($a as &$v) {
			$v = 1;
		}

		assertType('array<int, 1>', $a); // PHPStan says `array<int, 1|string>`; PHPantom is more precise here
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo8(array $a): void
	{
		foreach ($a as &$v) {
			if (rand(0, 1)) {
				$v = 1;
			}
		}

		assertType('array<int, 1|string>', $a);
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo9(array $a): void
	{
		foreach ($a as $k => &$v) {
			$v = 1;
			assertType('non-empty-array<int, 1|string>', $a); // SKIP: a by-reference write is not seen through the array
			assertType('1', $a[$k]); // SKIP: a by-reference write is not seen through the array
		}

		assertType('array<int, 1>', $a);
	}

	/**
	 * @param array<int, string> $a
	 */
	public function doFoo10(array $a): void
	{
		foreach ($a as $k => &$v) {
			$k++;
			$v = 1;
			assertType('non-empty-array<int, 1|string>', $a); // SKIP: a by-reference write is not seen through the array
			assertType('1|string', $a[$k]); // SKIP: a by-reference write is not seen through the array
		}

		assertType('array<int, 1>', $a); // PHPStan says `array<int, 1|string>`; PHPantom is more precise here: `$v` still references the entry the loop bound
	}

}

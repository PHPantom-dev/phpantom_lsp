<?php

namespace HasOffsetTypeBug;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param string[] $errorMessages
	 * @return void
	 */
	public function doFoo(array $errorMessages): void
	{
		$fileErrorsCounts = [];
		assertType('array{}', $fileErrorsCounts);
		foreach ($errorMessages as $errorMessage) {
			assertType('string', $errorMessage);
			if (!isset($fileErrorsCounts[$errorMessage])) {
				assertType('array<string, int<1, max>>', $fileErrorsCounts);
				// The entry was just found unset, so reading it gives null.
				assertType('null', $fileErrorsCounts[$errorMessage]);
				$fileErrorsCounts[$errorMessage] = 1;
				assertType('non-empty-array<string, int<1, max>>', $fileErrorsCounts);
				assertType('1', $fileErrorsCounts[$errorMessage]);
				continue;
			}

			assertType('non-empty-array<string, int<1, max>>', $fileErrorsCounts);
			assertType('int<1, max>', $fileErrorsCounts[$errorMessage]);

			$fileErrorsCounts[$errorMessage]++;

			assertType('non-empty-array<string, int<1, max>>', $fileErrorsCounts);
			assertType('int<2, max>', $fileErrorsCounts[$errorMessage]);
		}

		assertType('array<string, int<1, max>>', $fileErrorsCounts);
	}

	/**
	 * @param mixed[] $result
	 * @return void
	 */
	public function doBar(array $result): void
	{
		assertType('array<mixed>', $result);
		assert($result['totals']['file_errors'] === 3);
		assertType("array<mixed>", $result);
		// An offset of null reads null, so one that is an int was not read from null.
		assertType("mixed~null", $result['totals']);
		assertType('3', $result['totals']['file_errors']);
		assertType('mixed', $result['totals']['errors']);
		assert($result['totals']['errors'] === 0);
		assertType("array<mixed>", $result);
		// An offset of null reads null, so one that is an int was not read from null.
		assertType("mixed~null", $result['totals']);
		assertType('3', $result['totals']['file_errors']);
		assertType('0', $result['totals']['errors']);
	}

	/**
	 * @param array{}|array{min?: bool|float|int|string|null, max?: bool|float|int|string|null} $range
	 * @return void
	 */
	public function testIsset($range): void
	{
		// array{} is already one of the values this shape allows.
		assertType('array{min?: bool|float|int|string|null, max?: bool|float|int|string|null}', $range);
		if (isset($range['min']) || isset($range['max'])) {
			assertType("array{min: bool|float|int|string|null, max?: bool|float|int|string|null}|array{min?: bool|float|int|string|null, max: bool|float|int|string|null}", $range); // SKIP: PHPantom gives `non-empty-array{min?: bool|float|int|string|null, max?: bool|float|int|string|null}`
		} else {
			// array{} is already one of the values this shape allows.
			assertType('array{min?: bool|float|int|string|null, max?: bool|float|int|string|null}', $range);
		}

		// array{} is already one of the values this shape allows.
		assertType('array{min?: bool|float|int|string|null, max?: bool|float|int|string|null}', $range);
	}

}

class TryMixed
{

	public function doFoo($mixed)
	{
		if (isset($mixed[0])) {
			assertType("mixed~null", $mixed[0]);
		} else {
			assertType("mixed", $mixed);
		}

		assertType("mixed", $mixed);
	}

	public function doFoo2($mixed)
	{
		if (isset($mixed['foo'])) {
			assertType("mixed~null", $mixed['foo']);
		} else {
			assertType("mixed", $mixed);
		}

		assertType("mixed", $mixed);
	}

	public function doBar(\SimpleXMLElement $xml)
	{
		if (isset($xml['foo'])) {
			assertType('SimpleXMLElement', $xml['foo']);
		}
	}

}


class AssignVsNarrow
{

	/**
	 * @param array{a: string} $a
	 * @return void
	 */
	public function doFoo(array $a)
	{
		if (is_int($a['a'])) {
			// PHPStan: *NEVER*. PHP does not enforce the `@param`, so the
			// check can hold, and then the entry is what it found.
			assertType('array{a: int}', $a);
		}
	}

	/**
	 * @param array{a: string} $a
	 * @return void
	 */
	public function doBar(array $a, int $i)
	{
		$a['a'] = $i;
		assertType('array{a: int}', $a);
	}

	/**
	 * @param array<string, string> $a
	 * @return void
	 */
	public function doFoo2(array $a)
	{
		if (is_int($a['a'])) {
		}
	}

	/**
	 * @param array<string, string> $a
	 * @return void
	 */
	public function doBar2(array $a, int $i, string $s)
	{
		$a['a'] = $i;
		$a['a'] = $s;
	}

}

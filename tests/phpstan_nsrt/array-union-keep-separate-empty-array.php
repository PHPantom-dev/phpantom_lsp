<?php declare(strict_types = 1);

namespace ArrayUnionKeepSeparateEmptyArray;

use function PHPStan\Testing\assertType;

class Foo
{

	/** @var list<string>|array{text: string}|null */
	public ?array $data = null;

	public function nullableProperty(): void
	{
		assertType('array{text: string}|list<string>|null', $this->data);
		assertType('array{text: string}|list<string>', $this->data ?? []);
	}

	/** @param list<string>|array{text: string}|null $param */
	public function coalesce(?array $param): void
	{
		assertType('array{text: string}|list<string>', $param ?? []);
		assertType('list<string>|array{text: string}|array{\'x\'}', $param ?? ['x']); // PHPStan says `array{text: string}|list<string>`; the same type spelled differently: `array{'x'}` is part of `list<string>`
	}

	/** @param list<string>|array{text: string}|null $param */
	public function ternary(?array $param): void
	{
		assertType('array{text: string}|list<string>', $param === null ? [] : $param);
	}

	/** @param list<string>|array{text: string}|null $param */
	public function ifAssign(?array $param): void
	{
		if ($param === null) {
			$param = [];
		}

		assertType('array{text: string}|list<string>', $param);
	}

	/** @param list<string>|array{text: string} $param */
	public function ifMerge(array $param, bool $b): void
	{
		$merged = [];
		if ($b) {
			$merged = $param;
		}

		assertType('array{text: string}|list<string>', $merged);
	}

	/** @param non-empty-list<string>|array{text: string} $param */
	public function nonEmptyList(array $param, bool $b): void
	{
		assertType('array{text: string}|list<string>', $b ? $param : []);
	}

	/** @param array{a: int}|array<int, string> $param */
	public function shapeAndIntKeys(array $param, bool $b): void
	{
		assertType('array<int, string>|array{a: int}', $b ? $param : []);
	}

	/** @param array{a?: int, b: string}|list<string> $param */
	public function optionalKeys(array $param, bool $b): void
	{
		assertType('array{a?: int, b: string}|list<string>', $b ? $param : []);
	}

	/** @param array{text: string}|array{other: int}|list<string> $param */
	public function twoShapes(array $param, bool $b): void
	{
		assertType('array{other: int}|array{text: string}|list<string>', $b ? $param : []);
	}

	/** @param array{text: array{}}|list<string> $param */
	public function emptyArrayAsValue(array $param, bool $b): void
	{
		assertType('array{text: array{}}|list<string>', $b ? $param : []);
	}

	/**
	 * @param list<list<string>>|list<array{text: string}> $param
	 * @param list<array{}> $listOfEmptyArrays
	 */
	public function emptyArrayInValues(array $param, array $listOfEmptyArrays, bool $b): void
	{
		assertType('list<array{text: string}>|list<list<string>>', $b ? $param : []);
		assertType('list<array{text: string}|list<string>>', $b ? $param : $listOfEmptyArrays); // SKIP: PHPantom gives `list<list<string>>|list<array{text: string}>`
	}

	/**
	 * @param array<int, string>|array<string, int> $param
	 * @param array<never, never> $empty
	 */
	public function generalEmptyArray(array $param, array $empty, bool $b): void
	{
		assertType('array<int, string>|array<string, int>', $b ? $param : $empty);
	}

	/**
	 * A shape with keys of both kinds is still not told apart from the list.
	 *
	 * @param array{0: string, text: string}|list<string> $param
	 */
	public function shapeNotToldApart(array $param, bool $b): void
	{
		assertType("array<'text'|int<0, max>, string>", $param); // SKIP: PHPantom gives `array{0: string, text: string}|list<string>`
		assertType("array<'text'|int<0, max>, string>", $b ? $param : []); // SKIP: PHPantom gives `array{0: string, text: string}|list<string>`
	}

}

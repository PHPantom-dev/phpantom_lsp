<?php // lint >= 8.6

declare(strict_types = 1);

namespace PartialFunctionApplicationPipe;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param list<int> $items
	 * @return list<int>
	 */
	public function append(int $value, array $items): array
	{
		$items[] = $value;
		return $items;
	}

	/**
	 * @template T
	 * @param T $value
	 * @return array{T, T}
	 */
	public static function twice(mixed $value, int $count = 2): array
	{
		return [$value, $value];
	}

}

/** @param list<string> $items */
function run(array $items): mixed
{
	return $items |> array_filter(?, fn (string $item): bool => $item !== '');
}

/**
 * @param list<string> $items
 * @param array<string, int> $map
 */
function closureArguments(array $items, array $map): void
{
	assertType('array<int<0, max>, non-empty-string>', $items |> array_filter(?, fn (string $item): bool => $item !== '')); // SKIP: a partial application piped with `|>` is not resolved as the call it completes
	assertType('array<int<0, max>, non-empty-string>', $items |> array_filter(?, fn ($item) => $item !== '')); // SKIP: a partial application piped with `|>` is not resolved as the call it completes
	assertType('array<int<0, max>, non-empty-string>', $items |> array_filter(array: ?, callback: fn ($item) => $item !== '')); // SKIP: a partial application piped with `|>` is not resolved as the call it completes
	assertType('array<string, int>', $map |> array_filter(?, fn ($key) => assertType('string', $key) !== '', ARRAY_FILTER_USE_KEY)); // SKIP: a partial application piped with `|>` is not resolved as the call it completes

	assertType('list<int<0, max>>', $items |> array_map(fn ($item) => assertType('string', $item) === '' ? 0 : strlen($item), ?)); // SKIP: a partial application piped with `|>` is not resolved as the call it completes
	assertType('list<int<0, max>>', $items |> array_map(callback: fn ($item) => strlen($item), array: ?)); // SKIP: a partial application piped with `|>` is not resolved as the call it completes
	assertType('list<string>', $items |> array_map(null, ?)); // SKIP: a partial application piped with `|>` is not resolved as the call it completes

	assertType('string|null', $items |> array_find(?, fn ($item) => assertType('string', $item) !== '')); // SKIP: a partial application piped with `|>` is not resolved as the call it completes

	assertType('string|null', 'abc' |> preg_replace_callback('/(a)(b)?/', function ($matches): string {
		assertType("list{0: non-falsy-string, 1: 'a', 2?: 'b'}", $matches);
		return $matches[1];
	}, ?));
}

/** @param list<string> $items */
function variadicPlaceholder(array $items, string $s): void
{
	assertType('array<int<0, max>, non-empty-string>', $items |> array_filter(..., callback: fn ($item) => $item !== '')); // SKIP: a partial application piped with `|>` is not resolved as the call it completes
	assertType('string', $s |> str_replace('a', 'b', ...));
	assertType('non-empty-list<string>', $s |> explode(',', ...));
}

/** @param list<int> $items */
function methods(Foo $foo, array $items, int $i, string $s): void
{
	assertType('list<int>', $i |> $foo->append(?, $items));
	assertType('list<int>', $items |> $foo->append(1, ?));
	assertType('array{string, string}', $s |> Foo::twice(?, 3)); // SKIP: a partial application piped with `|>` is not resolved as the call it completes
	assertType('array{int, int}', $i |> Foo::twice(...));
}

/** @param list<string> $items */
function chained(array $items): void
{
	assertType('int<0, max>', $items
		|> array_filter(?, fn ($item) => $item !== '')
		|> array_map(fn ($item) => assertType('non-empty-string', $item), ?)
		|> count(?));
}

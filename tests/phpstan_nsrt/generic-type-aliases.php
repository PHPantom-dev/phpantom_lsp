<?php // lint >= 8.0

declare(strict_types = 1);

namespace GenericTypeAliases;

use function PHPStan\Testing\assertType;

/**
 * @phpstan-type MyType<T> array{create: callable(): T, test: callable(T): void}
 */
class Bug6099
{

	/**
	 * @template U
	 * @param MyType<U> $case
	 * @return U
	 */
	public static function takesMyType(array $case): mixed
	{
		assertType('array{create: callable(): U, test: callable(U): void}', $case);
		$theThing = $case['create']();
		$case['test']($theThing);

		return $theThing;
	}

	public function doFoo(string $s): void
	{
		assertType('1', self::takesMyType(['create' => static fn (): int => 1, 'test' => static function (int $i): void {}])); // SKIP: PHPantom gives `int`
		assertType('string', self::takesMyType(['create' => static fn (): string => $s, 'test' => static function (string $s): void {}]));
	}

}

/**
 * @phpstan-type Pair<TFirst, TSecond> array{first: TFirst, second: TSecond}
 * @phpstan-type Map<TKey of array-key, TValue> array<TKey, TValue>
 * @phpstan-type Item<T> array{id: int, data: T}
 * @phpstan-type ItemList<T> list<Item<T>>
 * @phpstan-type WithDefault<T = string> array{value: T}
 * @phpstan-type PairWithDefault<A, B = A> array{A, B}
 */
class Holder
{

	/**
	 * @param Pair<string, int> $pair
	 * @param Map<string, int> $map
	 * @param ItemList<string> $items
	 * @param WithDefault<int> $explicit
	 * @param WithDefault $implicit
	 * @param PairWithDefault<int> $pairWithDefault
	 * @param list<Pair<int, Pair<bool, float>>> $nested
	 */
	public function doFoo(array $pair, array $map, array $items, array $explicit, array $implicit, array $pairWithDefault, array $nested): void
	{
		assertType('array{first: string, second: int}', $pair);
		assertType('array<string, int>', $map);
		assertType('list<array{id: int, data: string}>', $items);
		assertType('array{value: int}', $explicit);
		assertType('array{value: string}', $implicit);
		assertType('array{int, int}', $pairWithDefault);
		assertType('list<array{first: int, second: array{first: bool, second: float}}>', $nested);
	}

	/** @var Pair<int, string> */
	public array $property = [1, 'a'];

	public function doBar(): void
	{
		assertType('array{first: int, second: string}', $this->property);
	}

}

/**
 * @phpstan-import-type Pair from Holder
 * @phpstan-import-type Map from Holder as ImportedMap
 */
class ImportConsumer
{

	/**
	 * @param Pair<int, bool> $pair
	 * @param ImportedMap<int, string> $map
	 */
	public function doFoo(array $pair, array $map): void
	{
		assertType('array{first: int, second: bool}', $pair);
		assertType('array<int, string>', $map);
	}

}

/**
 * @template T
 * @phpstan-type WithClassTemplate<U> array{T, U}
 */
class ClassTemplateInAlias
{

	/**
	 * @param WithClassTemplate<int> $a
	 */
	public function doFoo(array $a): void
	{
		assertType('array{T (class GenericTypeAliases\ClassTemplateInAlias, argument), int}', $a);
	}

	/**
	 * @param ClassTemplateInAlias<string> $c
	 */
	public function doBar(self $c): void
	{
		assertType('array{string, bool}', $c->doBaz());
	}

	/**
	 * @return WithClassTemplate<bool>
	 */
	public function doBaz(): array
	{
		return [];
	}

}

/**
 * @phpstan-type Box<T> array{value: T, all: list<T>}
 * @phpstan-type NumberBox<N of int|float> array{value: N}
 */
class MethodTemplateAsArgument
{

	/**
	 * @template T
	 * @param Box<T> $a
	 * @return T
	 */
	public function unbox(array $a)
	{
		assertType('array{value: T (method GenericTypeAliases\MethodTemplateAsArgument::unbox(), argument), all: list<T (method GenericTypeAliases\MethodTemplateAsArgument::unbox(), argument)>}', $a);
		assertType('T (method GenericTypeAliases\MethodTemplateAsArgument::unbox(), argument)', $a['value']);

		return $a['value'];
	}

	/**
	 * @template T
	 * @param Box<T> $a
	 * @param Box<T> $b
	 * @return T
	 */
	public function unboxEither(array $a, array $b)
	{
		return $a['value'];
	}

	/**
	 * @template N of int|float
	 * @param NumberBox<N> $a
	 * @return N
	 */
	public function unboxNumber(array $a)
	{
		assertType('N of float|int (method GenericTypeAliases\MethodTemplateAsArgument::unboxNumber(), argument)', $a['value']);

		return $a['value'];
	}

	/**
	 * @param list<int> $ints
	 */
	public function doFoo(int $i, string $s, float $f, array $ints): void
	{
		assertType('int', $this->unbox(['value' => $i, 'all' => $ints]));
		assertType('int|string', $this->unbox(['value' => $s, 'all' => $ints])); // SKIP: PHPantom gives `string`
		assertType('int|string', $this->unboxEither(['value' => $i, 'all' => [$i]], ['value' => $s, 'all' => [$s]]));
		assertType('float', $this->unboxNumber(['value' => $f]));
		assertType('int', $this->unboxNumber(['value' => $i]));
	}

}

/**
 * @phpstan-import-type Box from MethodTemplateAsArgument
 */
class ImportedAliasWithMethodTemplate
{

	/**
	 * @template T
	 * @param Box<T> $a
	 * @return T
	 */
	public function unbox(array $a)
	{
		assertType('T (method GenericTypeAliases\ImportedAliasWithMethodTemplate::unbox(), argument)', $a['value']);

		return $a['value'];
	}

	public function doFoo(bool $b): void
	{
		assertType('bool', $this->unbox(['value' => $b, 'all' => [$b]]));
	}

}

/**
 * @phpstan-type Tree<T> array{value: T, children: list<Tree<T>>}
 * @phpstan-type Node<T> array{value: T, next: Link<T>}
 * @phpstan-type Link<T> Node<T>|null
 * @phpstan-type Wrapped<T> array<Box<Wrapped<T>>>
 * @phpstan-type Box<T> array{inner: T}
 */
class RecursiveGenericAliases
{

	/**
	 * @param Tree<int> $ints
	 * @param Tree<string> $strings
	 * @param Node<bool> $node
	 * @param Wrapped<int> $wrapped
	 */
	public function doFoo(array $ints, array $strings, array $node, array $wrapped): void
	{
		assertType('int', $ints['value']); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('int', $ints['children'][0]['value']); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('int', $ints['children'][0]['children'][0]['children'][0]['value']); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('string', $strings['children'][0]['children'][0]['value']); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('bool', $node['value']); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('bool', $node['next']['next']['value'] ?? true); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('array{inner: array<array{inner: Wrapped}>}', $wrapped[0]['inner'][0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('array{inner: array<array{inner: Wrapped}>}', $wrapped[0]['inner'][0]['inner'][0]['inner'][0]); // SKIP T90: Recursive `@phpstan-type` aliases
	}

	/**
	 * @template T
	 * @param Tree<T> $tree
	 * @return list<T>
	 */
	public function flatten(array $tree): array
	{
		assertType('T (method GenericTypeAliases\RecursiveGenericAliases::flatten(), argument)', $tree['children'][0]['children'][0]['value']); // SKIP T90: Recursive `@phpstan-type` aliases

		return [];
	}

	/**
	 * @param Tree<float> $floats
	 */
	public function doBar(array $floats): void
	{
		assertType('list<float>', $this->flatten($floats)); // SKIP T90: Recursive `@phpstan-type` aliases
	}

}

/**
 * @template T
 */
class Bar
{

	/** @return T */
	public function get()
	{
		throw new \Exception();
	}

}

/**
 * @phpstan-type BarOf<T> Bar<T>
 * @phpstan-type Comparable<T> array{compare: callable(T): int}
 */
class AliasInMethodTemplateBound
{

	/**
	 * @template U of BarOf<int>
	 * @param U $u
	 * @return U
	 */
	public function bounded($u)
	{
		assertType('U of GenericTypeAliases\Bar<int> (method GenericTypeAliases\AliasInMethodTemplateBound::bounded(), argument)', $u);
		assertType('int', $u->get());

		return $u;
	}

	/**
	 * @template U of Comparable<U>
	 * @param U $u
	 * @return U
	 */
	public function fBounded($u)
	{
		assertType('U of array{compare: callable(U): int} (method GenericTypeAliases\AliasInMethodTemplateBound::fBounded(), argument)', $u);

		return $u;
	}

	/**
	 * @param Bar<int> $bar
	 * @param array{compare: callable(mixed): int} $comparable
	 */
	public function doFoo(Bar $bar, array $comparable): void
	{
		assertType('GenericTypeAliases\Bar<int>', $this->bounded($bar));
		assertType('array{compare: callable(mixed): int}', $this->fBounded($comparable));
	}

}

/**
 * @template T
 * @template U of BarOf<T>
 * @phpstan-type BarOf<V> Bar<V>
 */
class AliasInClassTemplateBound
{

	/**
	 * @param U $u
	 */
	public function doFoo($u): void
	{
		assertType('T (class GenericTypeAliases\AliasInClassTemplateBound, argument)', $u->get()); // SKIP B1160: An alias in a class template's bound does not reach a member call
	}

	/**
	 * @param AliasInClassTemplateBound<string, Bar<string>> $c
	 * @return void
	 */
	public function doBar(self $c): void
	{
	}

}

/**
 * @template T of int|string
 * @phpstan-type WithClassBound<U of T> array{T, U}
 * @phpstan-type ShadowsClassTemplate<T> array{T}
 */
class ClassTemplateInAliasBound
{

	/**
	 * @param ShadowsClassTemplate<float> $b
	 */
	public function doFoo(array $b): void
	{
		assertType('array{float}', $b);
	}

	/**
	 * @template M
	 * @param WithClassBound<T> $a
	 * @param ShadowsClassTemplate<M> $b
	 * @return M
	 */
	public function doBar(array $a, array $b)
	{
		assertType('array{T of int|string (class GenericTypeAliases\ClassTemplateInAliasBound, argument), T of int|string (class GenericTypeAliases\ClassTemplateInAliasBound, argument)}', $a);
		assertType('array{M (method GenericTypeAliases\ClassTemplateInAliasBound::doBar(), argument)}', $b);

		return $b[0];
	}

	/**
	 * @param ClassTemplateInAliasBound<int> $c
	 */
	public function doBaz(self $c, bool $bool): void
	{
		assertType('bool', $c->doBar([1, 1], [$bool]));
	}

}

/**
 * @phpstan-import-type WithClassBound from ClassTemplateInAliasBound
 */
class ImportsAliasWithForeignTemplate
{

	/**
	 * @param WithClassBound<1> $a
	 */
	public function doFoo(array $a): void
	{
		assertType('array{int|string, 1}', $a);
	}

}

/**
 * @phpstan-type Swapped<A, B> array{A, list<Swapped<B, A>>}
 * @phpstan-type Entry<T> array{value: T, pair: PairOf<T, int>}
 * @phpstan-type PairOf<A, B> array{A, B, list<Entry<A>>}
 */
class FiniteIrregularRecursion
{

	/**
	 * @param Swapped<int, string> $swapped
	 * @param Swapped<bool, bool> $same
	 * @param Entry<string> $entry
	 */
	public function doFoo(array $swapped, array $same, array $entry): void
	{
		assertType('int', $swapped[0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('string', $swapped[1][0][0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('int', $swapped[1][0][1][0][0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('int', $swapped[1][0][1][0][1][0][1][0][0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('string', $swapped[1][0][1][0][1][0][1][0][1][0][0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('bool', $same[1][0][1][0][0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('string', $entry['value']); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('int', $entry['pair'][1]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('string', $entry['pair'][2][0]['pair'][2][0]['value']); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('int', $entry['pair'][2][0]['pair'][1]); // SKIP T90: Recursive `@phpstan-type` aliases
	}

	/**
	 * @template X
	 * @template Y
	 * @param Swapped<X, Y> $swapped
	 * @return Y
	 */
	public function second(array $swapped)
	{
		assertType('Y (method GenericTypeAliases\FiniteIrregularRecursion::second(), argument)', $swapped[1][0][0]); // SKIP T90: Recursive `@phpstan-type` aliases
		assertType('X (method GenericTypeAliases\FiniteIrregularRecursion::second(), argument)', $swapped[1][0][1][0][0]); // SKIP T90: Recursive `@phpstan-type` aliases

		return $swapped[1][0][0];
	}

	/**
	 * @param Swapped<int, float> $swapped
	 */
	public function doBar(array $swapped): void
	{
		assertType('float', $this->second($swapped)); // SKIP T90: Recursive `@phpstan-type` aliases
	}

}

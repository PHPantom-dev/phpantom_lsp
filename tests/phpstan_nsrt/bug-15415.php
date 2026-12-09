<?php // lint >= 8.0

declare(strict_types = 1);

namespace Bug15415;

use function PHPStan\Testing\assertType;

/**
 * @template TKey of array-key
 * @template TValue
 */
final class Coll
{
	/**
	 * @template TNewKey of array-key
	 * @param callable(TValue): TNewKey $callback
	 * @return Coll<TNewKey, TValue>
	 */
	public function keyBy(callable $callback): Coll
	{
		return new Coll();
	}
}

/**
 * @template T
 * @param callable(): T $callback
 * @return T
 */
function run(callable $callback): mixed
{
	return $callback();
}

final class Holder
{
	/** @var Coll<string, int>|null */
	public ?Coll $coll = null;
}

/** @param Coll<string, int> $c */
function takesStringKeyed(Coll $c): void
{
}

/** @template T */
final class Box
{
	/** @param T $value */
	public function __construct(public $value)
	{
	}
}

/**
 * @template U
 * @param callable(): Box<U> $f
 * @return Box<U>
 */
function unwrapBox(callable $f): Box
{
	return $f();
}

/**
 * @template U
 * @param (callable(): Box<U>)|null $f
 * @return Box<U>
 */
function unwrapNullableBox(?callable $f): Box
{
	return $f();
}

/**
 * @template U
 * @param (callable(): Box<U>)|string $f
 * @return Box<U>
 */
function unwrapBoxOrString(callable|string $f): Box
{
	return $f();
}

function closureReturnsToCallableReturn(): void
{
	assertType('Bug15415\Box<array{1}>', unwrapBox(fn (): Box => new Box([1])));
	assertType('Bug15415\Box<array{1}>', unwrapBox(function (): Box {
		return new Box([1]);
	}));
	assertType('Bug15415\Box<array{1}>', unwrapNullableBox(fn (): Box => new Box([1])));
	assertType('Bug15415\Box<array{1}>', unwrapNullableBox(function (): Box {
		return new Box([1]);
	}));
	assertType('Bug15415\Box<array{1}>', unwrapBoxOrString(fn (): Box => new Box([1])));
	assertType('Bug15415\Box<array{1}>', unwrapBoxOrString(function (): Box {
		return new Box([1]);
	}));
}

final class Test
{
	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function blockClosure(Coll $c): Coll
	{
		$result = run(function () use ($c): Coll {
			return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		});
		assertType('Bug15415\Coll<string, int>', $result);

		return $result;
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function blockClosureWithoutReturnType(Coll $c): Coll
	{
		$result = run(function () use ($c) {
			return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		});
		assertType('Bug15415\Coll<string, int>', $result);

		return $result;
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function blockClosureReturningVariable(Coll $c): Coll
	{
		return run(function () use ($c): Coll {
			$keyed = $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
			assertType('Bug15415\Coll<string, int>', $keyed);

			return $keyed;
		});
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function arrowFunction(Coll $c): Coll
	{
		$result = run(fn (): Coll => $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative'));
		assertType('Bug15415\Coll<string, int>', $result);

		return $result;
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function closureInVariable(Coll $c): Coll
	{
		$f = function () use ($c): Coll {
			return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		};
		$result = $f();
		assertType('Bug15415\Coll<string, int>', $result);

		return $result;
	}

	/**
	 * @param Coll<int, int> $c
	 */
	public function closureInVariableResultUnused(Coll $c): void
	{
		$f = function () use ($c): Coll {
			return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		};
		assertType('Bug15415\Coll<\'negative\'|\'positive\', int>', $f()); // SKIP: PHPantom gives `Coll<string, int>`
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function immediatelyInvoked(Coll $c): Coll
	{
		$result = (function () use ($c): Coll {
			return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		})();
		assertType('Bug15415\Coll<string, int>', $result);

		return $result;
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function nestedClosures(Coll $c): Coll
	{
		$result = (function () use ($c): Coll {
			return (function () use ($c): Coll {
				return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
			})();
		})();
		assertType('Bug15415\Coll<string, int>', $result);

		return $result;
	}

	/**
	 * @param Coll<int, int> $c
	 * @return array{Coll<string, int>}
	 */
	public function wrappedInArray(Coll $c): array
	{
		$result = (function () use ($c): array {
			return [$c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative')];
		})();
		assertType('array{Bug15415\Coll<string, int>}', $result);

		return $result;
	}

	/**
	 * @param Coll<int, int> $c
	 * @return \Generator<int, Coll<string, int>>
	 */
	public function generatorClosure(Coll $c): \Generator
	{
		$g = function () use ($c): \Generator {
			$keyed = $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
			assertType('Bug15415\Coll<string, int>', $keyed);

			yield $keyed;
		};

		yield from $g();
	}

	/**
	 * @param Coll<int, int> $c
	 */
	public function sentToProperty(Coll $c, Holder $h): void
	{
		$h->coll = (function () use ($c): Coll {
			return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		})();
		assertType('Bug15415\Coll<string, int>', $h->coll);
	}

	/**
	 * @param Coll<int, int> $c
	 */
	public function sentToParameter(Coll $c): void
	{
		$result = (function () use ($c): Coll {
			return $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		})();
		assertType('Bug15415\Coll<string, int>', $result);
		takesStringKeyed($result);
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function keyByOutsideClosure(Coll $c): Coll
	{
		$keyed = $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		assertType('Bug15415\Coll<string, int>', $keyed);

		return run(function () use ($keyed): Coll {
			return $keyed;
		});
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function keyByOutsideArrowFunction(Coll $c): Coll
	{
		$keyed = $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		assertType('Bug15415\Coll<string, int>', $keyed);

		return run(fn (): Coll => $keyed);
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function direct(Coll $c): Coll
	{
		$keyed = $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		assertType('Bug15415\Coll<string, int>', $keyed);

		return $keyed;
	}

	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	public function staticVariable(Coll $c): Coll
	{
		static $cached = null;
		assertType('Bug15415\Coll<string, int>|null', $cached);
		$cached ??= $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		assertType('Bug15415\Coll<string, int>', $cached);

		return $cached;
	}
}

/** @param Coll<int, int> $c */
function declaresFunction(Coll $c): void
{
	/**
	 * @param Coll<int, int> $c
	 * @return Coll<string, int>
	 */
	function declaredInFunction(Coll $c): Coll
	{
		$keyed = $c->keyBy(fn (int $i): string => $i > 0 ? 'positive' : 'negative');
		assertType('Bug15415\Coll<string, int>', $keyed); // SKIP: PHPantom gives no type

		return $keyed;
	}
}

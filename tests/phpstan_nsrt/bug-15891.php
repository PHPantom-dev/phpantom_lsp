<?php // lint >= 8.1

declare(strict_types = 1);

namespace Bug15891;

use function PHPStan\Testing\assertType;

final class Holder
{
	public ?string $value = 'abc';
}

function capturedProperty(Holder $holder): int
{
	if ($holder->value === null) {
		return 0;
	}

	$length = function () use ($holder): int {
		assertType('string|null', $holder->value); // SKIP: narrowing of a writable property leaks into a closure that may run later
		return strlen($holder->value);
	};
	$holder->value = null;

	return $length(); // TypeError: strlen(): Argument #1 ($string) must be of type string, null given
}

function capturedPropertyArrowFn(Holder $holder): int
{
	if ($holder->value === null) {
		return 0;
	}

	$length = fn (): int => strlen($holder->value);
	$holder->value = null;

	return $length(); // TypeError as well
}

function capturedConditionalNarrowing(Holder $holder): void
{
	$isString = $holder->value !== null;
	$f = fn () => $isString ? assertType('string|null', $holder->value) : null; // SKIP: narrowing of a writable property leaks into a closure that may run later
	$g = function () use ($isString, $holder): void {
		if ($isString) {
			assertType('string|null', $holder->value);
		}
	};
	if ($isString) {
		assertType('string', $holder->value);
	}
}

final class ReadonlyHolder
{
	public function __construct(public readonly ?string $value, public readonly ?Holder $holder)
	{
	}
}

/** @param-later-invoked-callable $callback */
function later(callable $callback): void
{
}

final class Foo
{

	public ?string $value = null;

	public function takesCallable(callable $callback): void
	{
	}

	public function doFoo(Holder $holder, ReadonlyHolder $readonlyHolder, array $list): void
	{
		if ($holder->value === null || $this->value === null || $readonlyHolder->value === null || $readonlyHolder->holder === null || $readonlyHolder->holder->value === null) {
			return;
		}

		// run during the call: nothing can reassign the property in between
		array_map(function () use ($holder): void {
			assertType('string', $holder->value);
		}, [1]);
		array_map(fn () => assertType('string', $holder->value), [1]);
		array_map(fn () => assertType('string', $this->value), [1]);
		usort($list, fn ($a, $b) => assertType('string', $holder->value));
		(function () use ($holder): void {
			assertType('string', $holder->value);
		})();
		(fn () => assertType('string', $holder->value))();

		// may run after the property is reassigned
		$f = fn () => assertType('string|null', $this->value); // SKIP: narrowing of a writable property leaks into a closure that may run later
		later(fn () => assertType('string|null', $holder->value)); // SKIP: narrowing of a writable property leaks into a closure that may run later
		later(function () use ($holder): void {
			assertType('string|null', $holder->value); // SKIP: narrowing of a writable property leaks into a closure that may run later
		});
		$this->takesCallable(fn () => assertType('string|null', $holder->value)); // SKIP: narrowing of a writable property leaks into a closure that may run later
		array_map(function () use ($holder): void {
			$f = fn () => assertType('string|null', $holder->value); // SKIP: narrowing of a writable property leaks into a closure that may run later
		}, [1]);

		// a readonly property cannot be reassigned, but the object it holds can change
		$f = fn () => assertType('string', $readonlyHolder->value);
		$f = function () use ($readonlyHolder): void {
			assertType('string', $readonlyHolder->value);
			assertType('string|null', $readonlyHolder->holder->value); // SKIP: narrowing of a writable property leaks into a closure that may run later
		};
	}

}

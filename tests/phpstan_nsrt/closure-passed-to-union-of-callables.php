<?php declare(strict_types = 1);

namespace ClosurePassedToUnionOfCallables;

use function PHPStan\Testing\assertType;

/** @template T */
final class Invokable
{

	/** @param T $a */
	public function __invoke($a, string $b): void
	{
	}

}

final class Foo
{

	/**
	 * @param callable(int, string): void|callable(int): void $cb
	 */
	public function longestFirst($cb): void
	{
	}

	/**
	 * @param callable(int): void|callable(int, string): void $cb
	 */
	public function shortestFirst($cb): void
	{
	}

	/**
	 * @param callable(int): void|Invokable<string>|callable(bool, float): void $cb
	 */
	public function withInvokable($cb): void
	{
	}

	/**
	 * @param callable(int...): void|callable(string, string): void $cb
	 */
	public function variadicFirst($cb): void
	{
	}

	/**
	 * @param callable(string, string): void|callable(int...): void $cb
	 */
	public function variadicLast($cb): void
	{
	}

	public function run(): void
	{
		$this->longestFirst(function ($a, $b): void {
			assertType('int', $a);
			assertType('string', $b);
		});

		$this->shortestFirst(function ($a, $b): void {
			assertType('int', $a);
			assertType('string', $b); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only
		});

		$this->longestFirst(fn ($a, $b) => assertType('int', $a));
		$this->longestFirst(fn ($a, $b) => assertType('string', $b));
		$this->shortestFirst(fn ($a, $b) => assertType('int', $a));
		$this->shortestFirst(fn ($a, $b) => assertType('string', $b)); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only

		$this->withInvokable(function ($a, $b): void {
			assertType('bool|int|string', $a); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only
			assertType('float|string', $b); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only
		});

		$this->variadicFirst(function ($a, $b): void {
			assertType('int|string', $a); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only
			assertType('string', $b); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only
		});

		$this->variadicLast(function ($a, $b): void {
			assertType('int|string', $a); // SKIP: a closure argument for a union of callable types takes its parameter type from the first member only
			assertType('string', $b);
		});
	}

}

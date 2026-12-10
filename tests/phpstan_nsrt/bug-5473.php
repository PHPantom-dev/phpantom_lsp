<?php // lint >= 8.1

declare(strict_types = 1);

namespace Bug5473;

use function PHPStan\Testing\assertType;

class HelloWorld
{
	public function one(?string $string): void
	{
		assert($string !== null);
		assert(strlen($string) > 1);
	}

	public function two(?string $string): void
	{
		assert($string !== null) && assert(strlen($string) > 1);
		assertType('non-falsy-string', $string); // SKIP: an `assert()` joined by `&&` in an expression statement does not narrow
	}

	public function three(?string $string): void
	{
		assert($string !== null && strlen($string) > 1);
	}

	public function run(?string $string): void
	{
		if ($string !== null && strlen($string) === 1) {
		}
	}
}

class AssertResult
{
	private function __construct(public readonly bool $ok) {}

	public static function pass(): self { return new self(ok: true); }
	public static function fail(): self { return new self(ok: false); }

	/**
	 * Throw the given exception if the assertion failed.
	 *
	 * @throws \Throwable
	 */
	public function throws(\Throwable $exception): void
	{
		if (! $this->ok) {
			throw $exception;
		}
	}
}

final class Assert
{
	/**
	 * @phpstan-assert !null $value
	 */
	public static function notNull(mixed $value): AssertResult
	{
		if ($value !== null) {
			return AssertResult::pass();
		}
		return AssertResult::fail();
	}

	/**
	 * @phpstan-assert !null $value
	 * @return void
	 */
	public static function notNullVoid(mixed $value): void
	{
		if ($value === null) {
			throw new \RuntimeException('Value is null');
		}
	}
}

function testStandaloneVoid(?string $value): void
{
	Assert::notNullVoid($value);
	assertType('string', $value);
}

function testStandaloneNonVoid(?string $value): void
{
	Assert::notNull($value);
	assertType('string', $value);
}

function testChained(?string $value): void
{
	Assert::notNull($value)->throws(new \RuntimeException('Value is null'));
	assertType('string', $value); // SKIP: an assertion call used as the receiver of a chained call does not narrow its argument
}

function testAssigned(?string $value): void
{
	$_ = Assert::notNull($value);
	assertType('string', $value);
}

function testPropertyAccess(?object $cart): void
{
	Assert::notNull($cart)->throws(new \RuntimeException('Cart not found'));
	assertType('object', $cart); // SKIP: an assertion call used as the receiver of a chained call does not narrow its argument
}

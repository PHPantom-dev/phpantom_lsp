<?php // lint >= 8.1

declare(strict_types = 1);

namespace Bug15056;

use function PHPStan\Testing\assertType;

class ServiceWithSleep
{
	private readonly string $readonlyString;
	private string $string;

	public function __construct()
	{
		$this->readonlyString = 'foo';
		$this->string = 'bar';
	}

	public function doFoo(): void
	{
		assertType('string', $this->readonlyString); // SKIP: a readonly property's constructor value is remembered in a class with `__sleep()`
		assertType('string|null', $this->readonlyString ?? null); // SKIP: a readonly property's constructor value is remembered in a class with `__sleep()`
		assertType('string|null', $this->string ?? null);
	}

	/** @return list<string> */
	public function __sleep(): array
	{
		return [];
	}
}

class ServiceWithoutSleep
{
	private readonly string $readonlyString;
	private string $string;

	public function __construct()
	{
		$this->readonlyString = 'foo';
		$this->string = 'bar';
	}

	public function doFoo(): void
	{
		assertType("'foo'", $this->readonlyString);
		assertType("'foo'", $this->readonlyString ?? null); // SKIP: `??` on a readonly property the constructor assigned still adds `null`
		assertType('string|null', $this->string ?? null);
	}
}

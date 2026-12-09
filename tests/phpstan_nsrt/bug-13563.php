<?php // lint >= 7.4

declare(strict_types = 1);

namespace Bug13563;

use Closure;
use DateTime;
use function PHPStan\Testing\assertType;

class Invoker
{
	/**
	 * @var array<string, Closure>
	 */
    private array $callbacks = [];
	
	public function willReturnCallback(string $method, callable $callback): void
	{
		$this->callbacks[$method] = Closure::fromCallable($callback);
	}

	public function doSomethingToReadProperty(string $method): ?Closure
	{
		return $this->callbacks[$method] ?? null;
	}
}

class MyTest
{
	/**
	 * @var array<int, DateTime>
	 */
    private array $dates = [];
	
	/**
	 * @var array<int, DateTime>
	 */
    private array $propNotCleared = [];

	public function setUp(): void
	{
		$invoker = new Invoker();
		$this->dates = [];
		assertType('array{}', $this->dates);
		$invoker->willReturnCallback('get', fn (int $id) => assertType('array<int, DateTime>', $this->dates)); // SKIP: PHPantom gives `array{}`
		$invoker->willReturnCallback('get', function (int $id) {
			assertType('array<int, DateTime>', $this->dates); // SKIP: PHPantom gives `array{}`
		});
		assertType('array<int, DateTime>', $this->propNotCleared);
		$invoker->willReturnCallback('get', fn (int $id) => assertType('array<int, DateTime>', $this->propNotCleared));
		$invoker->willReturnCallback('get', function (int $id) {
			assertType('array<int, DateTime>', $this->propNotCleared);
		});
	}
}

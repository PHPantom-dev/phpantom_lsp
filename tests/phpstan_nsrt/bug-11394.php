<?php declare(strict_types = 1);

namespace Bug11394;

use function PHPStan\Testing\assertType;

class HelloWorld
{
	private ?self $self = null;

	public function sayHello(): void
	{
		$i = new Invoker();
		if ($this->self) {
			assertType('Bug11394\HelloWorld', $this->self);

			$i->callImmediately(function() {
				assertType('Bug11394\HelloWorld', $this->self);
			});

			$i->callLater(function() {
				assertType('Bug11394\HelloWorld|null', $this->self); // SKIP: PHPantom gives `HelloWorld`
			});
		}
	}

}

class Invoker {
	/**
	 * @param-immediately-invoked-callable $cb
	 */
	public function callImmediately(callable $cb): void {
		$cb();
	}

	/**
	 * @param-later-invoked-callable $cb
	 */
	public function callLater(callable $cb): void {
	}
}

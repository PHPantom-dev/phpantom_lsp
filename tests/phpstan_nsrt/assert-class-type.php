<?php

namespace AssertClassType;

use Exception;
use function PHPStan\Testing\assertType;

/**
 * @template T
 */
class HelloWorld {
	/** @var T */
	private $value;

	/** @param T $value */
	public function __construct($value)
	{
		$this->value = $value;
	}

	/**
	 * @template K
	 * @param K $data
	 * @phpstan-assert T $data
	 */
	public function assert($data): void
	{
		if ($data !== $this->value) {
			throw new Exception();
		}
	}
}

function () {
	$a = new HelloWorld(123);
	assertType('AssertClassType\\HelloWorld<int>', $a); // PHPStan says `AssertClassType\HelloWorld<123>`; PHPStan keeps the literal with its bleeding-edge bidirectional template inference; without it, as here, a template bound from a literal argument is generalized

	$b = $_GET['value'];
	$a->assert($b);

	assertType('int', $b); // PHPStan says `123`; PHPStan keeps the literal with its bleeding-edge bidirectional template inference; without it, as here, a template bound from a literal argument is generalized
};

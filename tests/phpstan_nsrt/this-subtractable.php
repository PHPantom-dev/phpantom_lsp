<?php

namespace ThisSubtractable;

use function PHPStan\Testing\assertType;

class Foo
{

	public function doFoo()
	{
		assertType('$this(ThisSubtractable\Foo)', $this);

		if (!$this instanceof Bar && !$this instanceof Baz) {
		} else {
			assertType('($this(ThisSubtractable\Foo)&ThisSubtractable\Bar)|($this(ThisSubtractable\Foo)&ThisSubtractable\Baz)', $this); // SKIP: PHPantom gives `Bar|Baz`
		}

		assertType('$this(ThisSubtractable\Foo)', $this); // SKIP: PHPantom gives `$this(Foo)|Bar|Baz`
	}

	public function doBar()
	{
		$s = $this->returnStatic();
		assertType('static(ThisSubtractable\Foo)', $s);

		if (!$s instanceof Bar && !$s instanceof Baz) {
		} else {
			assertType('(static(ThisSubtractable\Foo)&ThisSubtractable\Bar)|(static(ThisSubtractable\Foo)&ThisSubtractable\Baz)', $s); // SKIP: PHPantom gives `Bar|Baz`
		}

		assertType('static(ThisSubtractable\Foo)', $s); // SKIP: PHPantom gives `static(Foo)|Bar|Baz`
	}

	public function doBaz(self $s)
	{
		assertType('ThisSubtractable\Foo', $s);

		if (!$s instanceof Lorem && !$s instanceof Ipsum) {
			assertType('ThisSubtractable\Foo', $s);
		} else {
			assertType('(ThisSubtractable\Foo&ThisSubtractable\Ipsum)|(ThisSubtractable\Foo&ThisSubtractable\Lorem)', $s);
		}

		assertType('ThisSubtractable\Foo', $s);
	}

	public function doBazz(self $s)
	{
		assertType('ThisSubtractable\Foo', $s);

		if (!$s instanceof Bar && !$s instanceof Baz) {
		} else {
			assertType('ThisSubtractable\Bar|ThisSubtractable\Baz', $s);
		}

		assertType('ThisSubtractable\Foo', $s);
	}

	public function doBazzz(self $s)
	{
		assertType('ThisSubtractable\Foo', $s);
		if (!method_exists($s, 'test123', $s)) {
			return;
		}

		assertType('ThisSubtractable\Foo&hasMethod(test123)', $s); // SKIP: PHPantom gives `Foo`

		if (!$s instanceof Bar && !$s instanceof Baz) {
		} else {
			assertType('(ThisSubtractable\Bar&hasMethod(test123))|(ThisSubtractable\Baz&hasMethod(test123))', $s); // SKIP: PHPantom gives `Bar|Baz`
		}

	}

	/**
	 * @return static
	 */
	public function returnStatic()
	{
		return $this;
	}

}

class Bar extends Foo
{

}

class Baz extends Foo
{

}

interface Lorem
{

}

interface Ipsum
{

}

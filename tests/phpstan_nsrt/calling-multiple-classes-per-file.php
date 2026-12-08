<?php

namespace CallingMultipleClasses;

use function PHPStan\Testing\assertType;

function () {
	$foo = new \MultipleClasses\Foo();
	$bar = new \MultipleClasses\Bar();
	assertType('MultipleClasses\Foo', $foo->returnSelf());
	assertType('MultipleClasses\Bar', $bar->returnSelf());
};

// Inlined from upstream's `nsrt/multiple-classes-per-file.php`, without its assertions.
namespace MultipleClasses;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param self $self
	 */
	public function doFoo($self)
	{
	}

	/**
	 * @return self
	 */
	public function returnSelf()
	{

	}

}

class Bar
{

	/**
	 * @param self $self
	 */
	public function doFoo($self)
	{
	}

	/**
	 * @return self
	 */
	public function returnSelf()
	{

	}

}

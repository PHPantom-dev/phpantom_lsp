<?php

namespace Bug7698;

declare(strict_types=1);

use function PHPStan\Testing\assertType;

final class A
{
}

final class B
{
}

final class Test
{
	public function __construct(public readonly A|B $value)
	{
	}
}

function foo()
{
	$t = new Test(new A());
	$class = $t->value::class;
	assertType('class-string<A>|class-string<B>', $class); // PHPStan says `'Bug7698\\A'|'Bug7698\\B'`

	if ($class === A::class) {
		return;
	}

	assertType('class-string<B>', $class); // PHPStan says `'Bug7698\\B'`

	if ($class === B::class) {
		return;
	}

	assertType('*NEVER*', $class);
}

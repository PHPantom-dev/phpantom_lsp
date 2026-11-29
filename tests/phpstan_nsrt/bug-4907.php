<?php

namespace Bug4907;

use function PHPStan\Testing\assertType;

function sayHello(): void
{
	$foo = [5,6,7];
	foreach ($foo as $i => $foo) {
		// ...
	}

	assertType('7', $foo); // PHPantom walks a loop over a short literal list once per entry, so this is what the loop leaves after its last entry
}

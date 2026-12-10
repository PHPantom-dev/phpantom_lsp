<?php

namespace NativeReflectionDefaultValues;

use function PHPStan\Testing\assertType;

function () {
	assertType('ArrayObject<mixed, mixed>', new \ArrayObject()); // PHPStan says `ArrayObject<*NEVER*, *NEVER*>`; an omitted `= []` leaves the templates at their bounds, so an object made empty still accepts items later
	assertType('ArrayObject<*NEVER*, *NEVER*>', new \ArrayObject([]));
	assertType('ArrayObject<string, int>', new \ArrayObject(['key' => 1])); // PHPStan says `ArrayObject<'key', 1>`; PHPStan keeps the literal with its bleeding-edge bidirectional template inference; without it, as here, a template bound from a literal argument is generalized
};

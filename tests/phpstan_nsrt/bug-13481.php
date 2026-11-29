<?php

namespace bug13481;

use function PHPStan\Testing\assertType;
use function str_increment;

function bug13481() {
	$s = 'ab c1';
	assertType("*NEVER*", str_increment($s));

	++$s;
	assertType("'ab c2'", $s); // PHPStan says `*NEVER*`; `++` on a non-alphanumeric string is deprecated, not an error, and PHP steps the trailing alphanumeric run
}

function bug13481b() {
	$s = '%';
	assertType("*NEVER*", str_increment($s));

	++$s;
	assertType("'%'", $s); // PHPStan says `*NEVER*`; PHP leaves a string with no trailing alphanumeric run unchanged
}


<?php // lint >= 8.5

use function PHPStan\Testing\assertType;

assertType('non-falsy-string', PHP_BUILD_DATE);
assertType('string', PHP_BUILD_PROVIDER); // SKIP: a constant that depends on the PHP build takes the stub's sample value

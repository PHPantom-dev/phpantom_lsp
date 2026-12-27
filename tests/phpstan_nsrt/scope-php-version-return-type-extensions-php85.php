<?php // lint >= 8.5

namespace ScopePhpVersionReturnTypeExtensionsPhp85;

use function PHPStan\Testing\assertType;

function filterVarThrowOnFailure(string $s): void
{
	if (PHP_VERSION_ID >= 80500) {
		assertType('int', filter_var($s, FILTER_VALIDATE_INT, FILTER_THROW_ON_FAILURE));
	} else {
		assertType('int|false', filter_var($s, FILTER_VALIDATE_INT, FILTER_THROW_ON_FAILURE)); // SKIP: the branch cannot run on the PHP version the runner analyses for
	}
}

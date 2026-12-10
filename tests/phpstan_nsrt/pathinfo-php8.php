<?php // lint >= 8.0

namespace pathinfo;

use function PHPStan\Testing\assertType;

function doFoo(string $s,  int $i) {
	assertType('array{dirname?: string, basename: string, extension?: string, filename: string}', pathinfo($s, PATHINFO_ALL));
	if ($i === PATHINFO_ALL) {
		assertType('array{dirname?: string, basename: string, extension?: string, filename: string}', pathinfo($s, $i));
	}
	if ($i === PATHINFO_ALL || $i === PATHINFO_DIRNAME) {
		assertType('array{dirname?: string, basename: string, extension?: string, filename: string}|string', pathinfo($s, $i));
	}
}

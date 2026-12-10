<?php

namespace NarrowBoolCast;

use function PHPStan\Testing\assertType;

/** @param array<mixed> $arr */
function doFoo(string $x, array $arr): void {
	if ((bool) strlen($x)) {
	} else {
		assertType("''", $x); // SKIP: PHPantom gives `string`
	}
	assertType('string', $x);

	if ((bool) array_search($x, $arr, true)) {
	} else {
		assertType('array<mixed>', $arr);
	}
	assertType('string', $x);

	if ((bool) preg_match('~.*~', $x, $matches)) {
		assertType('array{string}', $matches);
	} else {
		assertType('array{}', $matches);
	}
	assertType('array{}|array{string}', $matches);
}

/** @param int<-5, 5> $x */
function castString($x, string $s, bool $b) {
	if ((string) $x) {
	} else {
	}

	if ((string) $b) {
	} else {
	}

	if ((string) strrchr($s, 'xy')) {
		assertType('string', $s); // could be non-empty-string
	} else {
		assertType('string', $s);
	}
}

/** @param int<-5, 5> $x */
function castInt($x, string $s, bool $b) {
    if ((int) $x) {
    } else {
    }

    if ((int) $b) {
    } else {
    }

	if ((int) $s) {
	} else {
		assertType('string', $s);
	}

    if ((int) strpos($s, 'xy')) {
        assertType('string', $s);
    } else {
        assertType('string', $s);
    }
}

/** @param int<-5, 5> $x */
function castFloat($x, string $s, bool $b) {
    if ((float) $x) {
    } else {
        assertType('0', $x); // SKIP: PHPantom gives `int<-5, 5>`
    }

    if ((float) $b) {
    } else {
    }

    if ((float) $s) {
    } else {
        assertType("string", $s);
    }
}

<?php // lint >= 8.2

namespace PregMatchShapesPhp82;

use function PHPStan\Testing\assertType;

// n modifier captures only named groups
// https://php.watch/versions/8.2/preg-n-no-capture-modifier
function doNonAutoCapturingFlag(string $s): void {
	if (preg_match('/(\d+)/n', $s, $matches)) {
		assertType('array{0: numeric-string}', $matches); // PHPStan says `array{non-empty-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric
	}
	assertType('array{}|array{0: numeric-string}', $matches); // PHPStan says `array{}|array{non-empty-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric

	if (preg_match('/(\d+)(?P<num>\d+)/n', $s, $matches)) {
		assertType('array{0: non-falsy-string&numeric-string, num: numeric-string, 1: numeric-string}', $matches); // PHPStan says `array{0: non-falsy-string, num: numeric-string, 1: numeric-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric
	}
	assertType('array{}|array{0: non-falsy-string&numeric-string, num: numeric-string, 1: numeric-string}', $matches); // PHPStan says `array{}|array{0: non-falsy-string, num: numeric-string, 1: numeric-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric

	if (preg_match('/(\w)-(?P<num>\d+)-(\w)/n', $s, $matches)) {
		assertType('array{0: non-falsy-string, num: numeric-string, 1: numeric-string}', $matches);
	}
	assertType('array{}|array{0: non-falsy-string, num: numeric-string, 1: numeric-string}', $matches);
}

// delimiter variants, see https://www.php.net/manual/en/regexp.reference.delimiters.php
function (string $s): void {
	if (preg_match('{(\d+)(?P<num>\d+)}n', $s, $matches)) {
		assertType('array{0: non-falsy-string&numeric-string, num: numeric-string, 1: numeric-string}', $matches); // PHPStan says `array{0: non-falsy-string, num: numeric-string, 1: numeric-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric
	}
};
function (string $s): void {
	if (preg_match('<(\d+)(?P<num>\d+)>n', $s, $matches)) {
		assertType('array{0: non-falsy-string&numeric-string, num: numeric-string, 1: numeric-string}', $matches); // PHPStan says `array{0: non-falsy-string, num: numeric-string, 1: numeric-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric
	}
};
function (string $s): void {
	if (preg_match('((\d+)(?P<num>\d+))n', $s, $matches)) {
		assertType('array{0: non-falsy-string&numeric-string, num: numeric-string, 1: numeric-string}', $matches); // PHPStan says `array{0: non-falsy-string, num: numeric-string, 1: numeric-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric
	}
};
function (string $s): void {
	if (preg_match('[(\d+)(?P<num>\d+)]n', $s, $matches)) {
		assertType('array{0: non-falsy-string&numeric-string, num: numeric-string, 1: numeric-string}', $matches); // PHPStan says `array{0: non-falsy-string, num: numeric-string, 1: numeric-string}`; PHPantom is more precise: `/n` does not capture, and a run of digits is numeric
	}
};

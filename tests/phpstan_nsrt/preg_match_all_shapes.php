<?php // lint >= 7.2

namespace PregMatchAllShapes;

use function PHPStan\Testing\assertType;

function (string $size): void {
	preg_match_all('/ab(\d+)?/', $size, $matches, PREG_UNMATCHED_AS_NULL);
	assertType('array{list<non-falsy-string>, list<numeric-string|null>}', $matches); // PHPStan says `array{list<string>, list<numeric-string|null>}`, but the whole match is never empty or `0`
};

function (string $size): void {
	preg_match_all('/ab(?P<num>\d+)?/', $size, $matches);
	assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`
};

function (string $size): void {
	preg_match_all('/ab(\d+)?/', $size, $matches, PREG_UNMATCHED_AS_NULL|PREG_PATTERN_ORDER);
	assertType('array{list<non-falsy-string>, list<numeric-string|null>}', $matches); // PHPStan says `array{list<string>, list<numeric-string|null>}`, but the whole match is never empty or `0`
};

function (string $size): void {
	preg_match_all('/ab(?P<num>\d+)?/', $size, $matches, PREG_PATTERN_ORDER);
	assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)?/', $size, $matches)) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<''|numeric-string>, 1: non-empty-list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	} else {
		assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPantom: a failed preg_match_all() still leaves one empty list per group
	}
	assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPantom: a failed preg_match_all() still leaves one empty list per group
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)?/', $size, $matches) > 0) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<''|numeric-string>, 1: non-empty-list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	} else {
		assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`
	}
	assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)?/', $size, $matches) != false) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<''|numeric-string>, 1: non-empty-list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	} else {
		assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPantom: a failed preg_match_all() still leaves one empty list per group
	}
	assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPantom: a failed preg_match_all() still leaves one empty list per group
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)?/', $size, $matches) == true) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<''|numeric-string>, 1: non-empty-list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	} else {
		assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPantom: a failed preg_match_all() still leaves one empty list per group
	}
	assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPantom: a failed preg_match_all() still leaves one empty list per group
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)?/', $size, $matches) === 1) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<''|numeric-string>, 1: non-empty-list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	} else {
		assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`
	}
	assertType("array{0: list<non-falsy-string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}", $matches); // PHPStan says `array{0: list<string>, num: list<''|numeric-string>, 1: list<''|numeric-string>}`, but the whole match is never empty or `0`
};

function (string $size): void {
	preg_match_all('/a(b)(\d+)?/', $size, $matches, PREG_SET_ORDER);
	assertType("list<array{0: non-falsy-string, 1: 'b', 2?: numeric-string}>", $matches); // PHPStan says `list<array{0: string, 1: 'b', 2?: numeric-string}>`, but the whole match is never empty or `0`
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches)) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<numeric-string>, 1: non-empty-list<numeric-string>, suffix: non-empty-list<''|'ab'>, 2: non-empty-list<''|'ab'>}", $matches); // PHPStan says `array{0: list<string>, num: list<numeric-string>, 1: list<numeric-string>, suffix: list<''|'ab'>, 2: list<''|'ab'>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_UNMATCHED_AS_NULL)) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<numeric-string>, 1: non-empty-list<numeric-string>, suffix: non-empty-list<'ab'|null>, 2: non-empty-list<'ab'|null>}", $matches); // PHPStan says `array{0: list<string>, num: list<numeric-string>, 1: list<numeric-string>, suffix: list<'ab'|null>, 2: list<'ab'|null>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_SET_ORDER)) {
		assertType("non-empty-list<array{0: non-falsy-string, num: numeric-string, 1: numeric-string, suffix?: 'ab', 2?: 'ab'}>", $matches); // PHPStan says `list<array{0: string, num: numeric-string, 1: numeric-string, suffix?: 'ab', 2?: 'ab'}>`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_PATTERN_ORDER)) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<numeric-string>, 1: non-empty-list<numeric-string>, suffix: non-empty-list<''|'ab'>, 2: non-empty-list<''|'ab'>}", $matches); // PHPStan says `array{0: list<string>, num: list<numeric-string>, 1: list<numeric-string>, suffix: list<''|'ab'>, 2: list<''|'ab'>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_UNMATCHED_AS_NULL|PREG_SET_ORDER)) {
		assertType("non-empty-list<array{0: non-falsy-string, num: numeric-string, 1: numeric-string, suffix: 'ab'|null, 2: 'ab'|null}>", $matches); // PHPStan says `list<array{0: string, num: numeric-string, 1: numeric-string, suffix: 'ab'|null, 2: 'ab'|null}>`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_UNMATCHED_AS_NULL|PREG_PATTERN_ORDER)) {
		assertType("array{0: non-empty-list<non-falsy-string>, num: non-empty-list<numeric-string>, 1: non-empty-list<numeric-string>, suffix: non-empty-list<'ab'|null>, 2: non-empty-list<'ab'|null>}", $matches); // PHPStan says `array{0: list<string>, num: list<numeric-string>, 1: list<numeric-string>, suffix: list<'ab'|null>, 2: list<'ab'|null>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_SET_ORDER|PREG_OFFSET_CAPTURE)) {
		assertType("non-empty-list<array{0: array{non-falsy-string, int<-1, max>}, num: array{numeric-string, int<-1, max>}, 1: array{numeric-string, int<-1, max>}, suffix?: array{'ab', int<-1, max>}, 2?: array{'ab', int<-1, max>}}>", $matches); // PHPStan says `list<array{0: array{string, int<-1, max>}, num: array{numeric-string, int<-1, max>}, 1: array{numeric-string, int<-1, max>}, suffix?: array{'ab', int<-1, max>}, 2?: array{'ab', int<-1, max>}}>`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_PATTERN_ORDER|PREG_OFFSET_CAPTURE)) {
		assertType("array{0: non-empty-list<array{non-falsy-string, int<-1, max>}>, num: non-empty-list<array{numeric-string, int<-1, max>}>, 1: non-empty-list<array{numeric-string, int<-1, max>}>, suffix: non-empty-list<array{''|'ab', int<-1, max>}>, 2: non-empty-list<array{''|'ab', int<-1, max>}>}", $matches); // PHPStan says `array{0: list<array{string, int<-1, max>}>, num: list<array{numeric-string, int<-1, max>}>, 1: list<array{numeric-string, int<-1, max>}>, suffix: list<array{''|'ab', int<-1, max>}>, 2: list<array{''|'ab', int<-1, max>}>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_UNMATCHED_AS_NULL|PREG_SET_ORDER|PREG_OFFSET_CAPTURE)) {
		assertType("non-empty-list<array{0: array{non-falsy-string|null, int<-1, max>}, num: array{numeric-string|null, int<-1, max>}, 1: array{numeric-string|null, int<-1, max>}, suffix: array{'ab'|null, int<-1, max>}, 2: array{'ab'|null, int<-1, max>}}>", $matches); // PHPStan says `list<array{0: array{string|null, int<-1, max>}, num: array{numeric-string|null, int<-1, max>}, 1: array{numeric-string|null, int<-1, max>}, suffix: array{'ab'|null, int<-1, max>}, 2: array{'ab'|null, int<-1, max>}}>`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

function (string $size): void {
	if (preg_match_all('/ab(?P<num>\d+)(?P<suffix>ab)?/', $size, $matches, PREG_UNMATCHED_AS_NULL|PREG_PATTERN_ORDER|PREG_OFFSET_CAPTURE)) {
		assertType("array{0: non-empty-list<array{non-falsy-string|null, int<-1, max>}>, num: non-empty-list<array{numeric-string|null, int<-1, max>}>, 1: non-empty-list<array{numeric-string|null, int<-1, max>}>, suffix: non-empty-list<array{'ab'|null, int<-1, max>}>, 2: non-empty-list<array{'ab'|null, int<-1, max>}>}", $matches); // PHPStan says `array{0: list<array{string|null, int<-1, max>}>, num: list<array{numeric-string|null, int<-1, max>}>, 1: list<array{numeric-string|null, int<-1, max>}>, suffix: list<array{'ab'|null, int<-1, max>}>, 2: list<array{'ab'|null, int<-1, max>}>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}
};

class Bug11457
{
	public function sayHello(string $content): void
	{
		if (preg_match_all("~text=~mU", $content, $matches, PREG_OFFSET_CAPTURE) === 0) {
			return;
		}

		assertType('array{non-empty-list<array{non-falsy-string, int<-1, max>}>}', $matches); // PHPStan says `array{list<array{string, int<-1, max>}>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}

	public function sayFoo(string $content): void
	{
		if (preg_match_all("~text=~mU", $content, $matches, PREG_SET_ORDER) === 0) {
			return;
		}

		assertType('non-empty-list<array{non-falsy-string}>', $matches); // PHPStan says `list<array{string}>`, but the whole match is never empty or `0`, and a match leaves no list empty
	}

	public function sayBar(string $content): void
	{
		if (preg_match_all("~text=~mU", $content, $matches, PREG_PATTERN_ORDER) === 0) {
			return;
		}

		assertType('array{non-empty-list<non-falsy-string>}', $matches); // PHPStan says `array{list<string>}`, but the whole match is never empty or `0`, and a match leaves no list empty
	}

	function doFoobar(string $s): void {
		if (preg_match_all('/(foo)?(bar)?(baz)?/', $s, $matches, PREG_OFFSET_CAPTURE)) {
			assertType("array{non-empty-list<array{string, int<-1, max>}>, non-empty-list<array{''|'foo', int<-1, max>}>, non-empty-list<array{''|'bar', int<-1, max>}>, non-empty-list<array{''|'baz', int<-1, max>}>}", $matches);
		}
	}

	function doFoobarNull(string $s): void {
		if (preg_match_all('/(foo)?(bar)?(baz)?/', $s, $matches, PREG_OFFSET_CAPTURE|PREG_UNMATCHED_AS_NULL)) {
			assertType("array{non-empty-list<array{string|null, int<-1, max>}>, non-empty-list<array{'foo'|null, int<-1, max>}>, non-empty-list<array{'bar'|null, int<-1, max>}>, non-empty-list<array{'baz'|null, int<-1, max>}>}", $matches);
		}
	}
}

function bug14781(string $s): void {
	if (preg_match_all('/(\d+)/', $s, $matches)) {
		assertType('array{0: non-empty-list<numeric-string>, 1: non-empty-list<numeric-string>}', $matches); // PHPStan says `array{non-empty-list<string>, non-empty-list<numeric-string>}`, but the whole match is only digits
		// accessing offset 0 is safe because the lists are non-empty
		assertType('numeric-string', $matches[1][0]);
	}

	if (preg_match_all('/(\d+)/', $s, $setMatches, PREG_SET_ORDER)) {
		assertType('non-empty-list<array{numeric-string, numeric-string}>', $setMatches); // PHPStan says `non-empty-list<array{string, numeric-string}>`, but the whole match is only digits
		assertType('array{numeric-string, numeric-string}', $setMatches[0]); // PHPStan says `array{string, numeric-string}`, but the whole match is only digits
	}
}

function bug11661(): void {
	preg_match_all('/(ERR)?(.+)/', 'abc', $results, PREG_SET_ORDER);
	assertType("list<array{non-empty-string, ''|'ERR', non-empty-string}>", $results); // PHPStan says `list<array{string, ''|'ERR', non-empty-string}>`, but the whole match is never empty

	preg_match_all('/(ERR)?.+/', 'abc', $results, PREG_SET_ORDER);
	assertType("list<array{0: non-empty-string, 1?: 'ERR'}>", $results); // PHPStan says `list<array{0: string, 1?: 'ERR'}>`, but the whole match is never empty

	// from php-src ext/pcre/tests/bug61780_2.phpt
	if (preg_match_all('/(?<a>4)?(?<b>2)?\d/', $s, $matches, PREG_SET_ORDER)) {
		assertType("non-empty-list<array{0: numeric-string, a?: ''|'4', 1?: ''|'4', b?: '2', 2?: '2'}>", $matches); // PHPStan says `non-empty-list<array{0: string, a?: ''|'4', 1?: ''|'4', b?: '2', 2?: '2'}>`, but the whole match is only digits
	}

	// from php-src ext/pcre/tests/preg_replace_callback_flags.phpt
	if (preg_match_all('/(a)|(b)/', $s, $matches, PREG_SET_ORDER)) {
		assertType("non-empty-list<array{0: non-falsy-string, 1?: ''|'a', 2?: 'b'}>", $matches); // PHPStan says `non-empty-list<array{0: string, 1?: ''|'a', 2?: 'b'}>`, but the whole match is never empty or `0`
	}
}

function markVerbs(string $s): void {
	// from PCRE2 testdata/testinput1
	if (preg_match_all('/A(*:A)B|XX(*:B)Y/', $s, $matches)) {
		assertType("array{0: non-empty-list<non-falsy-string>, MARK?: non-empty-array<int<0, max>, 'A'|'B'>}", $matches); // PHPStan says `array{0: non-empty-list<string>, MARK?: non-empty-array<int<0, max>, 'A'|'B'>}`, but the whole match is never empty or `0`
	}

	if (preg_match_all('/A(*:A)B|XX(*:B)Y/', $s, $matches, PREG_SET_ORDER)) {
	}
}

function testBranchReset(string $s): void {
	// from PCRE2 testdata/testinput2
	if (preg_match_all('/(?|(abc)|(xyz))/', $s, $matches)) {
		assertType('array{non-empty-list<non-falsy-string>, non-empty-list<non-falsy-string>}', $matches); // PHPStan says `array<list<string>>`, but the branch reset gives one group `1`, the whole match is never empty or `0`, and a match leaves no list empty
	}
}

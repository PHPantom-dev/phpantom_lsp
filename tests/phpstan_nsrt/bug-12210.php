<?php // lint >= 7.4

declare(strict_types = 1);

namespace Bug12210;

use function PHPStan\Testing\assertType;

function bug12210a(string $text): void {
	assert(preg_match('(((sum|min|max)))', $text, $match) === 1);
	assertType("array{non-falsy-string, 'sum'|'min'|'max', 'sum'|'min'|'max'}", $match); // PHPStan says `array{non-empty-string, 'max'|'min'|'sum', 'max'|'min'|'sum'}`, but the whole match can never be `0`
}

function bug12210b(string $text): void {
	assert(preg_match('(((sum|min|ma.)))', $text, $match) === 1);
	assertType("array{non-falsy-string, non-falsy-string, non-falsy-string}", $match); // PHPStan says `array{non-empty-string, non-empty-string, non-falsy-string}`, but the whole match and group 1 can never be `0`
}

function bug12210c(string $text): void {
	assert(preg_match('(((su.|min|max)))', $text, $match) === 1);
	assertType("array{non-falsy-string, non-falsy-string, non-falsy-string}", $match); // PHPStan says `array{non-empty-string, non-empty-string, non-falsy-string}`, but the whole match and group 1 can never be `0`
}

function bug12210d(string $text): void {
	assert(preg_match('(((sum|mi.|max)))', $text, $match) === 1);
	assertType("array{non-falsy-string, non-falsy-string, non-falsy-string}", $match); // PHPStan says `array{non-empty-string, non-empty-string, non-falsy-string}`, but the whole match and group 1 can never be `0`
}

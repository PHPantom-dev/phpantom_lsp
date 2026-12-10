<?php

namespace Bug15287;

use function PHPStan\Testing\assertType;

function strSplit(string $s, int $i): void
{
	if (PHP_VERSION_ID >= 80200) {
		assertType('array{}', str_split(''));
		assertType('list<non-empty-string>', str_split($s));
		assertType('list<non-empty-string>', str_split($s, $i));
	} elseif (PHP_VERSION_ID >= 80000) {
	} else {
	}
}

function mbFunctions(string $s): void
{
	if (PHP_VERSION_ID >= 80000) {
		assertType('*NEVER*', mb_strlen($s, 'foo'));
		assertType('*NEVER*', mb_ord($s, 'foo'));
	} else {
	}
}

function mbSubstituteCharacter(): void
{
	if (PHP_VERSION_ID >= 80000) {
		assertType('true', mb_substitute_character(0));
		assertType('\'entity\'|\'long\'|\'none\'|int<0, 55295>|int<57344, 1114111>', mb_substitute_character(null)); // PHPStan says `true`; PHP returns the current setting for `null`
		assertType('*NEVER*', mb_substitute_character(''));
		assertType('*NEVER*', mb_substitute_character('123'));
		assertType('*NEVER*', mb_substitute_character(0x110000));
		assertType('*NEVER*', mb_substitute_character('foo'));
		assertType('*NEVER*', mb_substitute_character(new \stdClass()));
		assertType("'entity'|'long'|'none'|int<0, 55295>|int<57344, 1114111>", mb_substitute_character());
	} elseif (PHP_VERSION_ID >= 70200) {
	}
}

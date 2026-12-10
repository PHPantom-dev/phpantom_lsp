<?php

namespace NonEmptyStringStrContains;

use function PHPStan\Testing\assertType;

class Foo {
	/**
	 * @param non-empty-string $nonES
	 * @param non-falsy-string $nonFalsy
	 * @param numeric-string $numS
	 * @param literal-string $literalS
	 * @param non-empty-string&numeric-string $nonEAndNumericS
	 * @param uppercase-string $upper
	 * @param lowercase-string $lower
	 */
	public function strContains(string $s, string $s2, $nonES, $nonFalsy, $numS, $literalS, $nonEAndNumericS, int $i, $upper, $lower): void
	{
		if (str_contains($i, 0)) {
			assertType('int', $i);
		}
		if (str_contains($s, 0)) {
		}
		if (str_contains($s, 1)) {
		}

		if (str_contains($s, ':')) {
		}
		assertType('string', $s);

		if (str_contains($s, '0')) {
		}
		assertType('string', $s);

		if (str_contains($s, $s2)) {
			assertType('string', $s);
		}

		if (str_contains($s, $nonES)) {
		}
		if (str_contains($s, $numS)) {
		}
		if (str_contains($s, $literalS)) {
			assertType('string', $s);
		}

		if (str_contains($s, $nonEAndNumericS)) {
		}
		if (str_contains($numS, $nonEAndNumericS)) {
		}

		if (str_contains($nonES, $s)) {
			assertType('non-empty-string', $nonES);
		}
		if (str_contains($nonEAndNumericS, $s)) {
		}

		if (str_contains($i, $s2)) {
			assertType('int', $i);
		}

		if (str_contains($s, $nonFalsy)) {
		}
		if (str_contains($numS, $nonFalsy)) {
		}

		if (str_contains($upper, ':')) {
			assertType('non-falsy-string&uppercase-string', $upper);
		}
		assertType('uppercase-string', $upper);

		if (str_contains($lower, ':')) {
			assertType('lowercase-string&non-falsy-string', $lower);
		}
		assertType('lowercase-string', $lower);
	}

	public function variants(string $s) {
		if (fnmatch("*gr[ae]y", $s)) {
		}
		assertType('string', $s);

		if (str_starts_with($s, ':')) {
		}
		assertType('string', $s);

		if (str_ends_with($s, ':')) {
		}
		assertType('string', $s);

		if (strpos($s, ':') !== false) {
		}
		assertType('string', $s);
		if (strpos($s, ':') === false) {
			assertType('string', $s);
		}
		assertType('string', $s);

		if (strpos($s, ':') === 5) {
		}
		assertType('string', $s);
		if (strpos($s, ':') !== 5) {
			assertType('string', $s);
		}
		assertType('string', $s);

		if (strrpos($s, ':') !== false) {
		}
		assertType('string', $s);

		if (stripos($s, ':') !== false) {
		}
		assertType('string', $s);

		if (strripos($s, ':') !== false) {
		}
		assertType('string', $s);

		if (strstr($s, ':') === 'hallo') {
		}
		assertType('string', $s);
		if (strstr($s, ':', true) === 'hallo') {
		}
		assertType('string', $s);
		if (strstr($s, ':', true) !== false) {
		}
		assertType('string', $s);
		if (strstr($s, ':', true) === false) {
			assertType('string', $s);
		} else {
		}
		assertType('string', $s);

		if (mb_strpos($s, ':') !== false) {
		}
		assertType('string', $s);
		if (mb_strpos($s, ':') === false) {
			assertType('string', $s);
		}
		assertType('string', $s);

		if (mb_strpos($s, ':') === 5) {
		}
		assertType('string', $s);
		if (mb_strpos($s, ':') !== 5) {
			assertType('string', $s);
		}
		assertType('string', $s);

		if (mb_strrpos($s, ':') !== false) {
		}
		assertType('string', $s);

		if (mb_stripos($s, ':') !== false) {
		}
		assertType('string', $s);

		if (mb_strripos($s, ':') !== false) {
		}
		assertType('string', $s);

		if (mb_strstr($s, ':') === 'hallo') {
		}
		assertType('string', $s);
		if (mb_strstr($s, ':', true) === 'hallo') {
		}
		assertType('string', $s);
		if (mb_strstr($s, ':', true) !== false) {
		}
		assertType('string', $s);
		if (mb_strstr($s, ':', true) === false) {
			assertType('string', $s);
		} else {
		}
		assertType('string', $s);
	}

}

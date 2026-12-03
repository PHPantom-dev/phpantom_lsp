<?php

namespace Bug3981;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param string $s
	 * @param non-empty-string $nonEmptyString
	 */
	public function doFoo(string $s, string $nonEmptyString): void
	{
		// strtok() on a string of only delimiters returns false.
		assertType('string|false', strtok($nonEmptyString, ' '));
		assertType('false', strtok('', ' ')); // SKIP B975

		assertType('non-empty-string', $nonEmptyString[0]);
		assertType('non-empty-string', $nonEmptyString[1]);
		assertType('non-empty-string', $s[0]);

		assertType('string', $s);

		$s[0] = '1';
	}

	/**
	 * @param literal-string $literalString
	 */
	public function doBar(string $literalString, string $generalString): void
	{
		$literalString[0] = 'a';

		$literalString[1] = $generalString;
	}

	/**
	 * @param non-falsy-string $nonFalsyString
	 */
	public function doBaz(string $nonFalsyString, string $generalString): void
	{
		$nonFalsyString[0] = 'a';

		$nonFalsyString[1] = $generalString;
	}

}

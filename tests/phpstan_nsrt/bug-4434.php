<?php

namespace Bug4434;

use function PHPStan\Testing\assertType;
use const PHP_MAJOR_VERSION;

class HelloWorld
{
	public function testSendEmailToLog(): void
	{
		foreach ([1] as $emailFile) {
			assertType('8', PHP_MAJOR_VERSION); // PHPStan says `int<5, 8>`; PHPantom reads the configured PHP version
			assertType('8', \PHP_MAJOR_VERSION); // PHPStan says `int<5, 8>`; PHPantom reads the configured PHP version
			if (PHP_MAJOR_VERSION === 7) {
				assertType('*NEVER*', PHP_MAJOR_VERSION); // PHPStan says `7`, but the configured PHP version's major version is 8
				assertType('*NEVER*', \PHP_MAJOR_VERSION); // PHPStan says `7`, but the configured PHP version's major version is 8
			} else {
				assertType('8', PHP_MAJOR_VERSION); // PHPStan says `8|int<5, 6>`; PHPantom reads the configured PHP version
				assertType('8', \PHP_MAJOR_VERSION); // PHPStan says `8|int<5, 6>`; PHPantom reads the configured PHP version
			}
		}
	}
}

class HelloWorld2
{
	public function testSendEmailToLog(): void
	{
		foreach ([1] as $emailFile) {
			assertType('8', PHP_MAJOR_VERSION); // PHPStan says `int<5, 8>`; PHPantom reads the configured PHP version
			assertType('8', \PHP_MAJOR_VERSION); // PHPStan says `int<5, 8>`; PHPantom reads the configured PHP version
			if (PHP_MAJOR_VERSION === 100) {
				assertType('*NEVER*', PHP_MAJOR_VERSION);
				assertType('*NEVER*', \PHP_MAJOR_VERSION);
			} else {
				assertType('8', PHP_MAJOR_VERSION); // PHPStan says `int<5, 8>`; PHPantom reads the configured PHP version
				assertType('8', \PHP_MAJOR_VERSION); // PHPStan says `int<5, 8>`; PHPantom reads the configured PHP version
			}
		}
	}
}

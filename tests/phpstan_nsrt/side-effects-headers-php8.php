<?php // lint >= 8.0

declare(strict_types = 1);

namespace SideEffectsHeadersPhp8;

use function PHPStan\Testing\assertType;

class Foo
{

	public function headerWritesForgetApacheResponseHeaders(): void
	{
		if (apache_response_headers() === []) {
			assertType('array{}', apache_response_headers());
			header('X-Frame-Options: DENY');
			assertType('array', apache_response_headers()); // SKIP: PHPantom gives `array{}`
		}
	}

}

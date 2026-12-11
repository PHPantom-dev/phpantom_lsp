<?php

declare(strict_types=1);

namespace RequestHeader;

use Illuminate\Http\Request;

use function PHPStan\Testing\assertType;

function test(Request $request): void
{
    assertType('array<string, array<int, string|null>>', $request->header()); // SKIP: request input accessors are not typed from the arguments
    assertType('string|null', $request->header('key'));
    // Larastan says `string`; PHPantom keeps the default's literal.
    assertType('string|\'default\'', $request->header('key', 'default'));
}

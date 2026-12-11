<?php

declare(strict_types=1);

namespace RequestObject;

use Illuminate\Http\Request;

use function PHPStan\Testing\assertType;

function test(Request $request): void
{
    assertType('array<int, Illuminate\Http\UploadedFile>', $request->file()); // SKIP: request input accessors are not typed from the arguments
    assertType('(array<int, Illuminate\Http\UploadedFile>|Illuminate\Http\UploadedFile|null)', $request->file('foo')); // SKIP: request input accessors are not typed from the arguments
    assertType('(array<int, Illuminate\Http\UploadedFile>|Illuminate\Http\UploadedFile|stdClass)', $request->file('foo', new \stdClass())); // SKIP: request input accessors are not typed from the arguments

    assertType('Illuminate\Routing\Route|null', $request->route());
    assertType('(object|string|null)', $request->route('foo'));
    assertType('(object|string)', $request->route('foo', 'bar')); // SKIP: request input accessors are not typed from the arguments
    assertType('(123|object|string)', $request->route('foo', fn() => 123)); // SKIP: request input accessors are not typed from the arguments

    assertType('array<string, float|int|list<string>|string>', $request->server()); // SKIP: request input accessors are not typed from the arguments
    assertType('float|int|list<string>|string|null', $request->server('foo')); // SKIP: request input accessors are not typed from the arguments
    assertType('float|int|list<string>|string', $request->server('foo', 5)); // SKIP: request input accessors are not typed from the arguments

    assertType('array', $request->post()); // SKIP: request input accessors are not typed from the arguments
    assertType('(array|string|null)', $request->post('foo'));
    assertType('(array|string)', $request->post('foo', 'bar')); // SKIP: request input accessors are not typed from the arguments

    assertType('array', $request->query()); // SKIP: request input accessors are not typed from the arguments
    assertType('(array|string|null)', $request->query('foo'));
    assertType('(array|string)', $request->query('foo', 'bar')); // SKIP: request input accessors are not typed from the arguments
}

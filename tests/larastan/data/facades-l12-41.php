<?php

namespace FacadesL1241;

use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Http;

use function PHPStan\Testing\assertType;

function test(): void
{
    assertType('Illuminate\Http\Client\Response', Http::get('https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::post('https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::put('https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::patch('https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::delete('https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::head('https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::send('GET', 'https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::timeout(30)->get('https://example.test'));
    assertType('Illuminate\Http\Client\Response', Http::withHeaders(['X-Foo' => 'bar'])->post('https://example.test'));

    assertType('int', Http::get('https://example.test')->getStatusCode());

    assertType('Illuminate\Http\Client\Promises\LazyPromise', Http::async()->get('https://example.test')); // SKIP: Laravel return types an argument decides
    assertType('Illuminate\Http\Client\Promises\LazyPromise', Http::async()->post('https://example.test')); // SKIP: Laravel return types an argument decides
    assertType('Illuminate\Http\Client\Promises\LazyPromise', Http::async()->send('GET', 'https://example.test'));
    assertType('Illuminate\Http\Client\Promises\LazyPromise', Http::timeout(30)->async()->get('https://example.test')); // SKIP: Laravel return types an argument decides
    assertType('Illuminate\Http\Client\Promises\LazyPromise', Http::withHeaders(['X-Foo' => 'bar'])->async()->post('https://example.test')); // SKIP: a call a class forwards through `__call` is not typed from the class it forwards to

    assertType('Illuminate\Contracts\Cache\Repository', Cache::driver());
    // Larastan says `'123'` from the callback's body. PHPantom reads the closure's declared return type.
    assertType('string', Cache::remember(
        key: 'cache-key',
        ttl: 60,
        callback: static fn (): string => '123',
    ));
    // Larastan says `123` from the callback's body. PHPantom reads the closure's declared return type.
    assertType('int', Cache::rememberForever(
        key: 'cache-key',
        callback: static fn (): int => 123,
    ));
}

<?php // lint >= 8.1

declare(strict_types = 1);

namespace Bug15890;

use function PHPStan\Testing\assertType;

/**
 * @template T of array<string, mixed>
 * @param T $x
 * @return array<key-of<T>, string>
 */
function describeValues(array $x): array { return array_map(get_debug_type(...), $x); }

/**
 * @template T of array<string, mixed>
 * @param T $x
 * @return list<key-of<T>>
 */
function keysOf(array $x): array { return array_keys($x); }

/**
 * @template T of array<string, string>
 * @param T $x
 * @return array<value-of<T>, key-of<T>>
 */
function flipIt(array $x): array { return array_flip($x); }

/**
 * @template T of array<string, mixed>
 * @param T $x
 * @return array{a: int, ...<key-of<T>, string>}
 */
function unsealed(array $x): array { return ['a' => 1]; }

/**
 * @template T of array<string, string>
 * @template K of key-of<T>
 * @param T $x
 * @param K $k
 * @return array<T[K], string>
 */
function offsetAsKey(array $x, $k): array { return []; }

/**
 * @template T of array<string, mixed>
 * @param T $x
 * @return array<key-of<T>|'x', string>
 */
function unionKey(array $x): array { return []; }

function (): void {
	$config = ['host' => 'localhost', 'port' => 8080];
	assertType("array<'host'|'port', string>", describeValues($config));
	assertType("list<'host'|'port'>", keysOf($config));
	assertType("array<'x'|'y', 'a'|'b'>", flipIt(['a' => 'x', 'b' => 'y']));
	assertType("array{a: int, host?: string, port?: string}", unsealed($config)); // SKIP: PHPantom gives `array{a: int, ...<'host'|'port', string>}`
	assertType("array<'localhost', string>", offsetAsKey(['host' => 'localhost', 'user' => 'root'], 'host')); // SKIP: PHPantom gives `array<array{host: 'localhost', user: 'root'}|string['host'], string>`
	assertType("array<'host'|'port'|'x', string>", unionKey($config));
};

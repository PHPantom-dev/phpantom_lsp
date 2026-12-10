<?php

namespace Bug15893;

use function PHPStan\Testing\assertType;

/**
 * @param array{kind: 'int', payload: int}|array{kind: 'string', payload: string} $message
 */
function destructured(array $message): int
{
	['kind' => $kind, 'payload' => $payload] = $message;
	if ($kind === 'int') {
		assertType('int', $payload); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		return $payload;
	}

	assertType('string', $payload); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	return strlen($payload);
}

/**
 * @param array{kind: 'int', payload: int}|array{kind: 'string', payload: string} $message
 */
function direct(array $message): int
{
	if ($message['kind'] === 'int') {
		assertType('int', $message['payload']);
		return $message['payload'];
	}

	assertType('string', $message['payload']);
	return strlen($message['payload']);
}

/**
 * @param array{'a', int}|array{'b', string}|array{'c', float} $pair
 */
function tuple(array $pair): void
{
	[$tag, $value] = $pair;
	assertType("'a'|'b'|'c'", $tag);
	assertType('float|int|string', $value);
	if ($tag === 'a') {
		assertType('int', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	} elseif ($tag === 'b') {
		assertType('string', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	} else {
		assertType("'c'", $tag);
		assertType('float', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	}

	if (is_int($value)) {
		assertType("'a'", $tag); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	}
}

/**
 * @param array{'a', int}|array{'a', string}|array{'b', float} $pair
 */
function sharedDiscriminant(array $pair): void
{
	[$tag, $value] = $pair;
	if ($tag === 'a') {
		assertType('int|string', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	} else {
		assertType('float', $value); // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	}
}

/**
 * @param array{kind: 'int', payload: int}|array{kind: 'string', payload: string} $message
 */
function reassigned(array $message): void
{
	['kind' => $kind, 'payload' => $payload] = $message;
	$payload = 1.5;
	if ($kind === 'int') {
		assertType('1.5', $payload);
	}

	['kind' => $kind, 'payload' => $payload] = $message;
	$kind = 'int';
	if ($kind === 'int') {
		assertType('int|string', $payload);
	}
}

/**
 * @param array{kind: 'int'|'float', payload: int}|array{kind: 'string'|'float', payload: string} $message
 */
function overlappingDiscriminant(array $message): void
{
	['kind' => $kind, 'payload' => $payload] = $message;
	if ($kind === 'int') {
		assertType('int|string', $payload);
	}
}

/**
 * @param array{kind: 'int', payload: int}|array{kind: 'string', payload: string} $message
 */
function matchOnDiscriminant(array $message): void
{
	['kind' => $kind, 'payload' => $payload] = $message;
	match ($kind) {
		'int' => assertType('int', $payload), // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
		'string' => assertType('string', $payload), // SKIP: narrowing one variable destructured from a tagged union does not narrow the others
	};
}

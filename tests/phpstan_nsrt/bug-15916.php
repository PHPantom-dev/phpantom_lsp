<?php declare(strict_types = 1);

namespace Bug15916;

use function PHPStan\Testing\assertNativeType;
use function PHPStan\Testing\assertType;

/**
 * @param array<string, mixed> $data
 * @return array<string, mixed>|null
 */
function pageContext(array $data): ?array
{
	$value = $data['pageContext'] ?? null;
	if ($value === null) {
		return null;
	}

	if (!is_array($value) || ($value !== [] && array_is_list($value))) {
		throw new \InvalidArgumentException();
	}

	assertType('array<mixed>', $value);
	assertNativeType('array<mixed>', $value);

	$context = [];
	foreach ($value as $key => $nestedValue) {
		assertType('(int|string)', $key);
		if (!is_string($key)) {
			throw new \InvalidArgumentException();
		}

		$context[$key] = $nestedValue;
	}

	return $context;
}

/** @param array<string, int> $value */
function countAfterConstantArray(array $value): void
{
	if ($value === ['x' => 1] || count($value) > 0) {
		assertType('non-empty-array<string, int>', $value);
	}
}

/** @param array<string, int> $value */
function notListAfterConstantArray(array $value): void
{
	if ($value === [] || !array_is_list($value)) {
		assertType('array<string, int>', $value);
	}
}

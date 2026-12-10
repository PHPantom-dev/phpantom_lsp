<?php // lint >= 8.0

declare(strict_types = 1);

namespace AssertIfTrueConjunction;

use function PHPStan\Testing\assertType;

final class Sponsor
{

	public ?string $sponsorName = null;

	public ?string $sponsorUrl = null;

	/**
	 * @phpstan-assert-if-true !null $this->sponsorName
	 * @phpstan-assert-if-true !null $this->sponsorUrl
	 */
	public function isSponsored(): bool
	{
		return $this->sponsorName !== null && $this->sponsorUrl !== null;
	}

	/**
	 * @phpstan-assert-if-false null $this->sponsorName
	 * @phpstan-assert-if-false null $this->sponsorUrl
	 */
	public function isPartiallySponsored(): bool
	{
		return $this->sponsorName !== null || $this->sponsorUrl !== null;
	}

}

/**
 * @phpstan-assert-if-true !null $value
 * @phpstan-assert-if-true !false $value
 */
function isPresent(mixed $value): bool
{
	return $value !== null && $value !== false;
}

/**
 * @phpstan-assert-if-true int $value
 * @phpstan-assert-if-true positive-int|string $value
 */
function isPositiveInt(mixed $value): bool
{
	return is_int($value) && $value > 0;
}

/**
 * @phpstan-assert-if-true int $value
 * @phpstan-assert-if-true !null $other
 */
function twoParameters(mixed $value, mixed $other): bool
{
	return is_int($value) && $other !== null;
}

function (Sponsor $sponsor): void {
	if ($sponsor->isSponsored()) {
		assertType('string', $sponsor->sponsorName);
		assertType('string', $sponsor->sponsorUrl);
	} else {
		assertType('string|null', $sponsor->sponsorName);
		assertType('string|null', $sponsor->sponsorUrl);
	}

	if ($sponsor->isPartiallySponsored()) {
		assertType('string|null', $sponsor->sponsorName);
		assertType('string|null', $sponsor->sponsorUrl);
	} else {
		assertType('null', $sponsor->sponsorName);
		assertType('null', $sponsor->sponsorUrl);
	}
};

function (int|string|false|null $value, ?int $other): void {
	if (isPresent($value)) {
		assertType('int|string', $value); // SKIP: several `@phpstan-assert-if-true` tags on one parameter are not combined
	} else {
		assertType('false|null', $value); // SKIP: several `@phpstan-assert-if-true` tags on one parameter are not combined
	}

	if (isPositiveInt($value)) {
		assertType('int<1, max>', $value); // SKIP: several `@phpstan-assert-if-true` tags on one parameter are not combined
	} else {
	}

	if (twoParameters($value, $other)) {
		assertType('int', $value);
		assertType('int', $other);
	} else {
		assertType('int|string|false|null', $value);
		assertType('int|null', $other);
	}
};

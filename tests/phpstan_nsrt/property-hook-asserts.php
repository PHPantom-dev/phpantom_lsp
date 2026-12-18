<?php // lint >= 8.4

declare(strict_types = 1);

namespace PropertyHookAsserts;

use function PHPStan\Testing\assertType;

final class Sponsor
{

	public ?string $sponsorName = null;

	public ?string $sponsorUrl = null;

	/**
	 * @phpstan-assert-if-true !null $this->sponsorName
	 * @phpstan-assert-if-true !null $this->sponsorUrl
	 */
	public bool $sponsored {
		get => $this->sponsorName !== null && $this->sponsorUrl !== null;
	}

	/** @phpstan-assert-if-false null $this->sponsorName */
	public bool $named {
		get => $this->sponsorName !== null;
	}

	public bool $unnamed {
		/** @phpstan-assert-if-true null $this->sponsorName */
		get => $this->sponsorName === null;
	}

}

interface HasValue
{

	/** @phpstan-assert-if-true int $this->value */
	public bool $hasValue { get; }

	public ?int $value { get; }

}

final class ValueImpl implements HasValue
{

	public ?int $value = null;

	public bool $hasValue {
		get => $this->value !== null;
	}

}

/** @template T of object */
class Box
{

	/** @var T|null */
	public ?object $value = null;

	/** @phpstan-assert-if-true T $this->value */
	public bool $full {
		get => $this->value !== null;
	}

}

/** @extends Box<\stdClass> */
final class StdClassBox extends Box
{

}

function doFoo(Sponsor $sponsor): void
{
	if ($sponsor->sponsored) {
		assertType('string', $sponsor->sponsorName);
		assertType('string', $sponsor->sponsorUrl);
	} else {
		assertType('string|null', $sponsor->sponsorName);
		assertType('string|null', $sponsor->sponsorUrl);
	}
	assertType('string|null', $sponsor->sponsorName);

	if (!$sponsor->sponsored) {
		return;
	}
	assertType('string', $sponsor->sponsorUrl);
}

function doBar(Sponsor $sponsor): void
{
	if ($sponsor->named) {
		assertType('string', $sponsor->sponsorName);
	} else {
		assertType('null', $sponsor->sponsorName);
	}

	if ($sponsor->unnamed) {
		assertType('null', $sponsor->sponsorName);
	} else {
		assertType('string', $sponsor->sponsorName);
	}
}

/**
 * @param Box<\DateTimeImmutable> $box
 */
function doBaz(HasValue $hasValue, ValueImpl $valueImpl, Box $box, StdClassBox $stdClassBox): void
{
	if ($hasValue->hasValue) {
		assertType('int', $hasValue->value);
	}

	if ($valueImpl->hasValue) {
		assertType('int', $valueImpl->value);
	}

	if ($box->full) {
		assertType('DateTimeImmutable', $box->value);
	} else {
		assertType('null', $box->value);
	}

	if ($stdClassBox->full) {
		assertType('stdClass', $stdClassBox->value);
	}
}

function doLorem(?Sponsor $sponsor): void
{
	if ($sponsor?->sponsored) {
		assertType('string', $sponsor->sponsorName);
	} else {
		assertType('string|null', $sponsor?->sponsorName);
	}
}

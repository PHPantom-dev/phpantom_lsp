<?php // lint >= 8.4

namespace Bug15165Types;

use ReflectionEnum;
use UnitEnum;
use function PHPStan\Testing\assertType;

/** @param class-string<UnitEnum> $class */
function testNarrowGetNameTypeAfterIsBacked(string $class): void
{
	$r = new ReflectionEnum($class);
	assertType('class-string<UnitEnum>', $r->getName());
	assertType('class-string<UnitEnum>', $r->name);
	assertType('ReflectionNamedType|null', $r->getBackingType());
	assertType('list<ReflectionEnumUnitCase>', $r->getCases()); // PHPStan says `array<ReflectionEnumUnitCase>`; PHPantom is more precise: the cases are a list
	assertType('ReflectionEnumUnitCase', $r->getCase('A'));
	if ($r->isBacked()) {
		assertType('array<ReflectionEnumBackedCase>', $r->getCases()); // SKIP: `ReflectionEnum::isBacked()` does not narrow the reflection to a backed enum
		assertType('ReflectionEnumBackedCase', $r->getCase('A')); // SKIP: `ReflectionEnum::isBacked()` does not narrow the reflection to a backed enum
		assertType('class-string<BackedEnum>', $r->getName()); // SKIP: `ReflectionEnum::isBacked()` does not narrow the reflection to a backed enum
		assertType('class-string<BackedEnum>', $r->name); // SKIP: `ReflectionEnum::isBacked()` does not narrow the reflection to a backed enum
		assertType('ReflectionNamedType', $r->getBackingType());
	}
}

/**
 * @template T of UnitEnum
 * @param ReflectionEnum<T> $enum
 */
function testTemplate(ReflectionEnum $enum): void
{
	assertType('ReflectionEnumUnitCase', $enum->getCase('A'));
	if ($enum->isBacked()) {
		assertType('ReflectionEnum<T of UnitEnum (function Bug15165Types\testTemplate(), argument)>', $enum);
		assertType('ReflectionNamedType', $enum->getBackingType());
		assertType('array<ReflectionEnumBackedCase>', $enum->getCases()); // SKIP: `ReflectionEnum::isBacked()` does not narrow the reflection to a backed enum
		assertType('ReflectionEnumBackedCase', $enum->getCase('A')); // SKIP: `ReflectionEnum::isBacked()` does not narrow the reflection to a backed enum
	}
}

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
		assertType('list<ReflectionEnumBackedCase>', $r->getCases()); // PHPStan says `array<ReflectionEnumBackedCase>`; PHPantom is more precise: the cases are a list
		assertType('ReflectionEnumBackedCase', $r->getCase('A'));
		assertType('class-string<BackedEnum>', $r->getName());
		assertType('class-string<BackedEnum>', $r->name);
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
		assertType('ReflectionEnum<T&BackedEnum>', $enum); // PHPStan says `ReflectionEnum<T of UnitEnum>`; PHPantom keeps what `isBacked()` proved
		assertType('ReflectionNamedType', $enum->getBackingType());
		assertType('list<ReflectionEnumBackedCase>', $enum->getCases()); // PHPStan says `array<ReflectionEnumBackedCase>`; PHPantom is more precise: the cases are a list
		assertType('ReflectionEnumBackedCase', $enum->getCase('A'));
	}
}

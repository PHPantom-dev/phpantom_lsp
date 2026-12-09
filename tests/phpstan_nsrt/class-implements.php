<?php // lint >= 8.0

namespace ClassImplements;

use function PHPStan\Testing\assertType;

class ClassImplements
{
	/**
	 * @param object|class-string $objectOrClassString
	 * @param class-string $classString
	 */
	public function test(
		object $object,
		object|string $objectOrClassString,
		object|string $objectOrString,
		string $classString,
		string $string,
		bool $bool,
		mixed $mixed,
	): void {
		assertType('array<string, interface-string>', class_implements($object)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrClassString)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrString)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($classString)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($string)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('false', class_implements('thisIsNotAClass')); // SKIP: PHPantom gives `array<string, interface-string>|false`

		assertType('array<string, interface-string>', class_implements($object, true)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrClassString, true)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrString, true)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($classString, true)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($string, true)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('false', class_implements('thisIsNotAClass', true)); // SKIP: PHPantom gives `array<string, interface-string>|false`

		assertType('array<string, interface-string>', class_implements($object, false)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrClassString, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrString, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($classString, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($string, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('false', class_implements('thisIsNotAClass', false)); // SKIP: PHPantom gives `array<string, interface-string>|false`

		assertType('array<string, interface-string>', class_implements($object, $bool)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrClassString, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrString, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($classString, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($string, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('false', class_implements('thisIsNotAClass', $bool)); // SKIP: PHPantom gives `array<string, interface-string>|false`

		assertType('array<string, interface-string>', class_implements($object, $mixed)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrClassString, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($objectOrString, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($classString, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('array<string, interface-string>|false', class_implements($string, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_implements()` returns interface names
		assertType('false', class_implements('thisIsNotAClass', $mixed)); // SKIP: PHPantom gives `array<string, interface-string>|false`

		assertType('array<string, trait-string>', class_uses($object)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrClassString)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrString)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($classString)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($string)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('false', class_uses('thisIsNotAClass')); // SKIP: PHPantom gives `array<string, trait-string>|false`

		assertType('array<string, trait-string>', class_uses($object, true)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrClassString, true)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrString, true)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($classString, true)); // PHPStan says `(array<string, class-string>|false)`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($string, true)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('false', class_uses('thisIsNotAClass', true)); // SKIP: PHPantom gives `array<string, trait-string>|false`

		assertType('array<string, trait-string>', class_uses($object, false)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrClassString, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrString, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($classString, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($string, false)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('false', class_uses('thisIsNotAClass', false)); // SKIP: PHPantom gives `array<string, trait-string>|false`

		assertType('array<string, trait-string>', class_uses($object, $bool)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrClassString, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrString, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($classString, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($string, $bool)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('false', class_uses('thisIsNotAClass', $bool)); // SKIP: PHPantom gives `array<string, trait-string>|false`

		assertType('array<string, trait-string>', class_uses($object, $mixed)); // PHPStan says `array<string, class-string>`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrClassString, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($objectOrString, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($classString, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('array<string, trait-string>|false', class_uses($string, $mixed)); // PHPStan says `array<string, class-string>|false`; PHPantom is more precise: `class_uses()` returns trait names
		assertType('false', class_uses('thisIsNotAClass', $mixed)); // SKIP: PHPantom gives `array<string, trait-string>|false`

		assertType('array<string, class-string>', class_parents($object));
		assertType('(array<string, class-string>|false)', class_parents($objectOrClassString));
		assertType('array<string, class-string>|false', class_parents($objectOrString));
		assertType('(array<string, class-string>|false)', class_parents($classString));
		assertType('array<string, class-string>|false', class_parents($string));
		assertType('false', class_parents('thisIsNotAClass')); // SKIP: PHPantom gives `array<string, class-string>|false`

		assertType('array<string, class-string>', class_parents($object, true));
		assertType('(array<string, class-string>|false)', class_parents($objectOrClassString, true));
		assertType('array<string, class-string>|false', class_parents($objectOrString, true));
		assertType('(array<string, class-string>|false)', class_parents($classString, true));
		assertType('array<string, class-string>|false', class_parents($string, true));
		assertType('false', class_parents('thisIsNotAClass', true)); // SKIP: PHPantom gives `array<string, class-string>|false`

		assertType('array<string, class-string>', class_parents($object, false));
		assertType('array<string, class-string>|false', class_parents($objectOrClassString, false));
		assertType('array<string, class-string>|false', class_parents($objectOrString, false));
		assertType('array<string, class-string>|false', class_parents($classString, false));
		assertType('array<string, class-string>|false', class_parents($string, false));
		assertType('false', class_parents('thisIsNotAClass', false)); // SKIP: PHPantom gives `array<string, class-string>|false`

		assertType('array<string, class-string>', class_parents($object, $bool));
		assertType('array<string, class-string>|false', class_parents($objectOrClassString, $bool));
		assertType('array<string, class-string>|false', class_parents($objectOrString, $bool));
		assertType('array<string, class-string>|false', class_parents($classString, $bool));
		assertType('array<string, class-string>|false', class_parents($string, $bool));
		assertType('false', class_parents('thisIsNotAClass', $bool)); // SKIP: PHPantom gives `array<string, class-string>|false`

		assertType('array<string, class-string>', class_parents($object, $mixed));
		assertType('array<string, class-string>|false', class_parents($objectOrClassString, $mixed));
		assertType('array<string, class-string>|false', class_parents($objectOrString, $mixed));
		assertType('array<string, class-string>|false', class_parents($classString, $mixed));
		assertType('array<string, class-string>|false', class_parents($string, $mixed));
		assertType('false', class_parents('thisIsNotAClass', $mixed)); // SKIP: PHPantom gives `array<string, class-string>|false`
	}

}

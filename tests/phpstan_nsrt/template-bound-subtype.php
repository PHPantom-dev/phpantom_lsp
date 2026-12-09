<?php declare(strict_types = 1);

namespace TemplateBoundSubtypeNsrt;

use function PHPStan\Testing\assertType;

interface Animal {}
class Dog implements Animal {}

/**
 * @template T of Animal
 * @template U of T
 * @param T $t
 * @param U $u
 */
function narrowing($t, $u): void
{
	assertType('T of TemplateBoundSubtypeNsrt\Animal (function TemplateBoundSubtypeNsrt\narrowing(), argument)', rand() ? $t : $u);
	if ($t === $u) {
		assertType('U of T of TemplateBoundSubtypeNsrt\Animal (function TemplateBoundSubtypeNsrt\narrowing(), argument) (function TemplateBoundSubtypeNsrt\narrowing(), argument)', $t); // SKIP: `===` between two template-typed values does not narrow to the tighter template
		assertType('U of T of TemplateBoundSubtypeNsrt\Animal (function TemplateBoundSubtypeNsrt\narrowing(), argument) (function TemplateBoundSubtypeNsrt\narrowing(), argument)', $u);
	}
	if ($t instanceof Dog) {
		assertType('T of TemplateBoundSubtypeNsrt\Animal (function TemplateBoundSubtypeNsrt\narrowing(), argument)&TemplateBoundSubtypeNsrt\Dog', $t);
	}
}

/**
 * @template T
 * @template U of T
 * @param U $u
 * @return T
 */
function upcast($u)
{
	return $u;
}

function callSite(): void
{
	assertType('TemplateBoundSubtypeNsrt\Dog', upcast(new Dog()));
}

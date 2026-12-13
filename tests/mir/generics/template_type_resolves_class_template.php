<?php
declare(strict_types=1);
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_type_resolves_class_template.phpt. See README.md.
//
// `template-type<Box<T>, Box, 'T'>` is the argument the object supplies for
// that template, so the call result is typed.

namespace App;

use function PHPStan\Testing\assertType;

/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(public mixed $value) {}
}

/**
 * @template T
 * @param Box<T> $box
 * @return template-type<Box<T>, Box, 'T'>
 */
function unwrap(Box $box): mixed {
    return $box->value;
}

function takesString(string $value): void {}

takesString(unwrap(new Box('text')));
takesString(unwrap(new Box(1)));
$number = unwrap(new Box(5));
assertType('int', $number); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported (PHPantom gives `template-type<Box<T>, Box, 'T'>`)
echo $number + 1;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_class_string_subject.phpt. See README.md.
//
// `($c is class-string ? A : B)` resolves to A for a `Foo::class` argument
// and to B for a non-string

namespace MirConditionalReturnClassStringSubject;

use function PHPStan\Testing\assertType;

class Foo {}
/** @return ($c is class-string ? int : string) */
function pick(string|int $c) { return is_string($c) ? 1 : ''; }

$a = pick(Foo::class);
assertType('int', $a); // SKIP A conditional return on `class-string` gives the class for a `Foo::class` argument (PHPantom gives `Foo`)
echo $a;
$b = pick(1);
assertType('string', $b);
echo $b;

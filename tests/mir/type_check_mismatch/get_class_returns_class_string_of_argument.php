<?php
declare(strict_types=1);
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/get_class_returns_class_string_of_argument.phpt. See README.md.
//
// `get_class($obj)` is `class-string<T>` for the object's class `T`, so a
// static property read through the result is typed.

namespace MirGetClassReturnsClassStringOfArgument;

use function PHPStan\Testing\assertType;

final class Holder {
    public static int $count = 1;
}

function takesInt(int $value): void {}
function takesString(string $value): void {}

function fromGetClass(Holder $holder): void {
    $class = get_class($holder);
    assertType('class-string<Holder>', $class);
    takesInt($class::$count);
    takesString($class::$count);
    takesString($class);
}

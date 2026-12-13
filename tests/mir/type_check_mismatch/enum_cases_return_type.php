<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_cases_return_type.phpt. See README.md.
//
// Enum ::cases() returns list<EnumType> for both pure and backed enums.
// Expected: no issue.

namespace MirEnumCasesReturnType;

use function PHPStan\Testing\assertType;

enum Color: string {
    case Red = 'r';
    case Green = 'g';
}

enum Direction {
    case North;
    case South;
}

$colors = Color::cases();
assertType('list{Color::Red, Color::Green}', $colors); // mir says `list<Color>`.
foreach ($colors as $c) {
    echo $c->value;
}

$dirs = Direction::cases();
assertType('list{Direction::North, Direction::South}', $dirs); // mir says `list<Direction>`.
foreach ($dirs as $d) {
    echo $d->name;
}

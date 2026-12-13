<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_case_access.phpt. See README.md.
//
// Enum::Case assignment resolves to the enum type, not mixed

namespace MirEnumCaseAccess;

use function PHPStan\Testing\assertType;

enum Suit { case Hearts; case Spades; }
$s = Suit::Hearts;
assertType('Suit::Hearts', $s); // mir says `Suit`.
echo $s->name;

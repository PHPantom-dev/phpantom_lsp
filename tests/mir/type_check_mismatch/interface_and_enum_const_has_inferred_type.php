<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/interface_and_enum_const_has_inferred_type.phpt. See README.md.
//
// Interface and enum class constants must resolve to their declared/inferred
// type (native type hint, @var docblock, or the literal value) instead of
// always being `mixed` — collector/interface.rs and collector/enum.rs
// hardcoded `Type::mixed()` for every ClassConst, never running the same
// docblock/hint/literal resolution chain collector/class.rs already uses for
// plain classes.

namespace MirInterfaceAndEnumConstHasInferredType;

use function PHPStan\Testing\assertType;

interface IBase {
    const LIMIT = 10;
}
class Impl implements IBase {}
function fromInterfaceConst(): int {
    $x = Impl::LIMIT;
    assertType('10', $x); // mir says `int`.
    return $x;
}
function fromSelfInterfaceConst(): int {
    $x = IBase::LIMIT;
    assertType('10', $x); // mir says `int`.
    return $x;
}

enum Status {
    case Active;
    case Inactive;
    const DEFAULT_LIMIT = 20;
}
function fromEnumConst(): int {
    $y = Status::DEFAULT_LIMIT;
    assertType('20', $y); // mir says `int`.
    return $y;
}

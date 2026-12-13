<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/literal_prop_narrowing_on_untyped_mixed_property.phpt. See README.md.
//
// `$this->prop === 'literal'` / `=== 42` / `=== EnumCase` must narrow an
// untyped (declared-mixed) property the same way a plain variable already
// does — narrow_prop_literal_string/_int/_to_literal_enum_case each had an
// early `current.is_mixed()` bail that their var-receiver siblings (and the
// sibling narrow_prop_to_class_string/_to_specific_class) don't have, even
// though the narrowing logic itself already handles a TMixed atom correctly.

namespace MirLiteralPropNarrowingOnUntypedMixedProperty;

use function PHPStan\Testing\assertType;

enum Status {
    case Active;
    case Done;
}

class C {
    public $status;
    public $count;
    public $state;

    public function stringLiteral(): void {
        if ($this->status === 'active') {
            assertType("'active'", $this->status);
            $_ = 1;
        }
    }

    public function intLiteral(): void {
        if ($this->count === 5) {
            assertType('5', $this->count);
            $_ = 1;
        }
    }

    public function enumCase(): void {
        if ($this->state === Status::Active) {
            assertType('Status::Active', $this->state);
            $_ = 1;
        }
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/count_strlen_array_key_first_last_narrows_property_receiver.phpt. See README.md.
//
// count()/strlen()/array_key_first()/array_key_last() narrowing on a
// property receiver (`$this->prop`), the property-access counterpart of the
// already-existing plain-variable narrowing for the same builtins.

namespace MirCountStrlenArrayKeyFirstLastNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var list<int>|non-empty-array<string, int> */
    public $arr;
    /** @var non-empty-string|numeric-string */
    public $str;

    public function countEquality(): void {
        if (count($this->arr) === 0) {
            assertType('array{}', $this->arr);
            $_ = 1;
        }
    }

    public function countRelational(): void {
        if (count($this->arr) > 0) {
            assertType('non-empty-list<int>|non-empty-array<string, int>', $this->arr);
            $_ = 1;
        }
    }

    public function reversedCountRelational(): void {
        if (0 === count($this->arr)) {
            assertType('array{}', $this->arr);
            $_ = 1;
        }
    }

    // `numeric-string` can never be "" (is_numeric('') is false in PHP), so
    // this branch is unreachable for either atom; the type stays unchanged
    // rather than asserting an impossible narrower type.
    public function strlenEquality(): void {
        if (strlen($this->str) === 0) {
            assertType('never', $this->str); // mir says `non-empty-string|numeric-string`; the branch cannot be reached.
            $_ = 1;
        }
    }

    public function strlenRelational(): void {
        if (strlen($this->str) < 1) {
            assertType('never', $this->str); // mir says `non-empty-string|numeric-string`; the branch cannot be reached.
            $_ = 1;
        }
    }

    public function arrayKeyFirstNull(): void {
        if (array_key_first($this->arr) === null) {
            assertType('array{}', $this->arr);
            $_ = 1;
        }
    }

    public function arrayKeyLastNullReversed(): void {
        if (null === array_key_last($this->arr)) {
            assertType('array{}', $this->arr);
            $_ = 1;
        }
    }
}

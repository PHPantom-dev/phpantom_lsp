<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/type_fn_narrows_property_receiver.phpt. See README.md.
//
// The whole
// `is_*`/`ctype_*`/`array_is_list`/`method_exists`/`property_exists` type-
// check dispatch (`narrow_from_type_fn`) previously only ever narrowed a
// plain-variable receiver — unlike the analogous `instanceof`/null/literal-
// match arms elsewhere in narrowing.rs, which all already have a property-
// access fallback. `is_string($this->prop)` etc. narrowed nothing.

namespace MirTypeFnNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var int|string */
    public $scalar;

    public function narrowsIsStringTrueBranch(): void {
        if (is_string($this->scalar)) {
            assertType('string', $this->scalar);
            $_ = 1;
        }
    }

    public function narrowsIsIntTrueBranch(): void {
        if (is_int($this->scalar)) {
            assertType('int', $this->scalar);
            $_ = 1;
        }
    }

    public function narrowsFalseBranch(): void {
        if (!is_string($this->scalar)) {
            assertType('int', $this->scalar);
            $_ = 1;
        }
    }

    /** @var array<int, string>|string */
    public $shape;

    public function narrowsIsArray(): void {
        if (is_array($this->shape)) {
            assertType('array<int, string>', $this->shape);
            $_ = 1;
        }
    }

    /** @var list<int>|array{a: string} */
    public $listy;

    public function narrowsArrayIsList(): void {
        if (array_is_list($this->listy)) {
            assertType('list<int>', $this->listy);
            $_ = 1;
        }
    }

    /** @var string */
    public $str;

    public function narrowsCtypeDigit(): void {
        if (ctype_digit($this->str)) {
            assertType('numeric-string', $this->str); // mir says `non-empty-string`.
            $_ = 1;
        }
    }

    /** @var object|string */
    public $methodTarget;

    public function narrowsMethodExists(): void {
        if (method_exists($this->methodTarget, 'foo')) {
            assertType('object|string', $this->methodTarget);
            $_ = 1;
        }
    }
}

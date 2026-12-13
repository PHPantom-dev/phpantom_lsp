<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/psalm_assert_narrows_property_arg.phpt. See README.md.
//
// A user-defined `@psalm-assert`/`@psalm-assert !Type` function narrows a
// property-access argument, not just a bare variable —
// `apply_docblock_assertions` only tried `extract_var_name`, unlike the
// built-in `assert()` path which already handles properties. An unrelated
// property stays untouched.

namespace MirPsalmAssertNarrowsPropertyArg;

use function PHPStan\Testing\assertType;

/** @psalm-assert string $value */
function assertIsStringProbe(mixed $value): void {}

/** @psalm-assert !null $x */
function assertNotNullProbe(mixed $x): void {}

class Holder {
    public mixed $prop;
    public mixed $other;

    public function testPlainAssertNarrowsProp(): void {
        assertIsStringProbe($this->prop);
        assertType('string', $this->prop);
        echo $this->prop;
        assertType('mixed', $this->other);
        $_ = 1;
    }

    public function testNegatedAssertNarrowsProp(?string $s): void {
        $this->prop = $s;
        assertNotNullProbe($this->prop);
        assertType('string', $this->prop);
        echo $this->prop;
    }
}

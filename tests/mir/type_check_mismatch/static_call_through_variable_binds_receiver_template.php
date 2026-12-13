<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_call_through_variable_binds_receiver_template.phpt. See README.md.
//
// `$var::method()` now binds the class-level `@template` from the receiver
// variable's own concrete type args (e.g. `Box<int> $b`), matching what
// `$b->method()` already did — a static method's `@return T`/`@param T` no
// longer leaks the raw template atom or skips argument-type checking.

namespace MirStaticCallThroughVariableBindsReceiverTemplate;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @param T $seed */
    public static function make($seed): static { return new static(); }
    /** @return T */
    public static function peek() {
        return null;
    }
}

/** @param Box<int> $b */
function reads_bound_template(Box $b): void {
    $x = $b::peek();
    assertType('int', $x);
    $_ = $x;
}

/** @param Box<int> $b */
function checks_bound_template(Box $b): void {
    $b::make('not an int');
}

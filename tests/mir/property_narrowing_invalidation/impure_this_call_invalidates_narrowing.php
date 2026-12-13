<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/impure_this_call_invalidates_narrowing.phpt. See README.md.
//
// A property narrowed by direct assignment (`$this->user = $u`) must not
// stay narrowed across a call to another method of the same class that isn't
// proven pure/mutation-free — the callee's `$this` is the same object and
// may reassign the property (e.g. reset it back to null).

namespace MirImpureThisCallInvalidatesNarrowing;

use function PHPStan\Testing\assertType;

class Session {
    private ?string $user = null;

    public function login(string $u): void {
        $this->user = $u;
        assertType('string', $this->user);
        $_ = 1;
        $this->reset();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    private function reset(): void {
        if (rand(0, 1) === 1) {
            $this->user = null;
        }
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/pure_and_mutation_free_calls_preserve_narrowing.phpt. See README.md.
//
// Narrowing must survive a call to a method proven not to touch `$this`
// (`@pure` or `@psalm-mutation-free`) — only calls we can't prove safe
// should invalidate a previously narrowed property.

namespace MirPureAndMutationFreeCallsPreserveNarrowing;

use function PHPStan\Testing\assertType;

class Session {
    private ?string $user = null;

    public function withPureCall(string $u): void {
        $this->user = $u;
        $this->describe();
        assertType('string', $this->user);
        $_ = 1;
    }

    public function withMutationFreeCall(string $u): void {
        $this->user = $u;
        $this->currentUser();
        assertType('string', $this->user);
        $_ = 1;
    }

    /** @pure */
    public function describe(): string {
        return 'session';
    }

    /** @psalm-mutation-free */
    public function currentUser(): ?string {
        return $this->user;
    }
}

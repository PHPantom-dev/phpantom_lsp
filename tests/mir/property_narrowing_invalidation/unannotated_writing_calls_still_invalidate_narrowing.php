<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/unannotated_writing_calls_still_invalidate_narrowing.phpt. See README.md.
//
// An unannotated method is not treated as mutation-free when its body can
// write a property: a direct write, an increment, a by-ref parameter, an
// unknown call, or a call to another method that does. A method that only
// writes another property (`$this->hits++`) keeps the narrowing of
// `$this->user`.

namespace MirUnannotatedWritingCallsStillInvalidateNarrowing;

use function PHPStan\Testing\assertType;

class Session {
    private ?string $user = null;
    private int $hits = 0;

    public function directWrite(string $u): void {
        $this->user = $u;
        $this->clear();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function viaCaller(string $u): void {
        $this->user = $u;
        $this->clearVia();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function viaUnknownCall(string $u): void {
        $this->user = $u;
        $this->callsUnknown();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function viaByRefParam(string $u): void {
        $this->user = $u;
        $this->fill($this->user);
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function viaIncrement(string $u): void {
        $this->user = $u;
        $this->bump();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    private function clear(): void {
        $this->user = null;
    }

    private function clearVia(): void {
        $this->clear();
    }

    private function callsUnknown(): void {
        helper($this);
    }

    private function fill(?string &$out): void {
        $out = null;
    }

    private function bump(): void {
        $this->hits++;
    }
}

function helper(Session $s): void {}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/unannotated_calls_with_safe_constructs_preserve_narrowing.phpt. See README.md.
//
// An unannotated method whose body only reads, writes locals, or calls pure
// builtins and same-class static methods keeps the caller's `$this->prop`
// narrowing.

namespace MirUnannotatedCallsWithSafeConstructsPreserveNarrowing;

use function PHPStan\Testing\assertType;

class Reader {
    private ?string $user = null;

    public function readsOnlyCaller(string $u): void {
        $this->user = $u;
        $this->readsOnly();
        assertType('string', $this->user);
        $_ = 1;
    }

    public function unsetsLocalCaller(string $u): void {
        $this->user = $u;
        $this->unsetsLocal();
        assertType('string', $this->user);
        $_ = 1;
    }

    public function foreachesLocalCaller(string $u): void {
        $this->user = $u;
        $this->foreachesLocal();
        assertType('string', $this->user);
        $_ = 1;
    }

    public function incrementsLocalCaller(string $u): void {
        $this->user = $u;
        $this->incrementsLocal();
        assertType('string', $this->user);
        $_ = 1;
    }

    public function assignsLocalArrayElementCaller(string $u): void {
        $this->user = $u;
        $this->assignsLocalArrayElement();
        assertType('string', $this->user);
        $_ = 1;
    }

    public function callsPureBuiltinWithLocalsCaller(string $u): void {
        $this->user = $u;
        $this->callsPureBuiltinWithLocals();
        assertType('string', $this->user);
        $_ = 1;
    }

    public function callsSelfStaticCaller(string $u): void {
        $this->user = $u;
        $this->callsSelfStatic();
        assertType('string', $this->user);
        $_ = 1;
    }

    private function readsOnly(): int {
        return strlen((string) $this->user);
    }

    private function unsetsLocal(): int {
        $a = [1]; unset($a[0]); return 1;
    }

    private function foreachesLocal(): int {
        $t = 0; foreach ([1, 2] as $v) { $t += $v; } return $t;
    }

    private function incrementsLocal(): int {
        $i = 0; $i++; ++$i; return $i;
    }

    private function assignsLocalArrayElement(): int {
        $a = []; $a['k'] = 1; [$x, $y] = [1, 2]; return $x;
    }

    private function callsPureBuiltinWithLocals(): int {
        $s = 'abc'; return strlen(trim($s));
    }

    private function callsSelfStatic(): int {
        return self::answer() + static::answer();
    }

    private static function answer(): int {
        return 42;
    }
}

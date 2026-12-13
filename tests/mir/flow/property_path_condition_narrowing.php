<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/property_path_condition_narrowing.phpt. See README.md.
//
// Truthiness and null checks on a two-hop property path
// (`$this->cfg->domain`) narrow it in `&&` chains, ternaries and guards. A
// call on the receiver or a write to an intermediate property discards the
// narrowing.

namespace MirPropertyPathConditionNarrowing;

use function PHPStan\Testing\assertType;

class Cfg {
    public bool $isLocal = false;
    public ?string $domain = null;
    public ?Cfg $next = null;
    public int $resets = 0;
    public function reset(): void { $this->resets++; }
}

class A {
    private Cfg $cfg;
    private ?Cfg $maybe = null;
    private int $touched = 0;

    public function andTernary(): string {
        if ($this->cfg->isLocal && $this->cfg->domain) {
            $v = $this->cfg->domain;
            assertType('non-falsy-string', $v);
            return $v;
        }
        return $this->cfg->isLocal && $this->cfg->domain ? $this->cfg->domain : 'default';
    }

    public function notNullInAnd(): string {
        return $this->cfg->isLocal && $this->cfg->domain !== null ? $this->cfg->domain : 'default';
    }

    public function looseNotNull(): string {
        return $this->cfg->domain != null ? $this->cfg->domain : 'default';
    }

    public function guardReturn(): string {
        if ($this->cfg->domain === null) {
            return 'default';
        }
        $v = $this->cfg->domain;
        assertType('string', $v);
        return $v;
    }

    public function falsyKeepsNull(): ?string {
        if (!$this->cfg->domain) {
            $v = $this->cfg->domain;
            assertType("''|'0'|null", $v); // mir says `string|null`.
            return $v;
        }
        return null;
    }

    public function nullBranch(): ?string {
        if ($this->cfg->domain === null) {
            $v = $this->cfg->domain;
            assertType('null', $v);
            return $v;
        }
        return null;
    }

    public function mergedBranches(bool $c): ?string {
        $v = $c && $this->cfg->domain ? $this->cfg->domain : null;
        assertType('non-falsy-string|null', $v);
        return $v;
    }

    public function callOnReceiverInvalidates(): string {
        if ($this->cfg->domain === null) {
            return 'default';
        }
        $this->cfg->reset();
        return $this->cfg->domain;
    }

    public function callOnThisWritingOtherPropertyKeeps(): string {
        if ($this->cfg->domain === null) {
            return 'default';
        }
        $this->touch();
        return $this->cfg->domain;
    }

    public function callOnThisReplacingInvalidates(): string {
        if ($this->cfg->domain === null) {
            return 'default';
        }
        $this->replaceCfg();
        return $this->cfg->domain;
    }

    public function callOnThisMutatingInvalidates(): string {
        if ($this->cfg->domain === null) {
            return 'default';
        }
        $this->resetCfg();
        return $this->cfg->domain;
    }

    public function intermediateWriteInvalidates(Cfg $other): string {
        if ($this->cfg->domain === null) {
            return 'default';
        }
        $this->cfg = $other;
        return $this->cfg->domain;
    }

    public function leafWriteReplacesNarrowing(): string {
        if ($this->cfg->domain === null) {
            return 'default';
        }
        $this->cfg->domain = null;
        return $this->cfg->domain;
    }

    public function nullableIntermediateStaysNullable(): ?string {
        if ($this->maybe?->domain) {
            $m = $this->maybe;
            assertType('Cfg', $m);
            return $m->domain;
        }
        return null;
    }

    private function touch(): void { $this->touched++; }
    private function replaceCfg(): void { $this->cfg = new Cfg(); }
    private function resetCfg(): void { $this->cfg->reset(); }
}

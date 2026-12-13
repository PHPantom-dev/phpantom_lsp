<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/chained_property_narrowed_by_assignment.phpt. See README.md.
//
// Assigning a property inside its own null guard narrows it for later reads,
// including a property reached through one more receiver hop
// (`$this->cfg->p`). Reassigning the intermediate property discards the
// stale narrowing.

namespace MirChainedPropertyNarrowedByAssignment;

use function PHPStan\Testing\assertType;

class Cfg {
    public ?string $p = null;
}

class A {
    private ?string $p = null;
    private ?Cfg $cfg = null;
    private static ?string $sp = null;

    public function direct(): string {
        if ($this->p === null) { $this->p = 'x'; }
        $v = $this->p;
        assertType('string', $v);
        return $this->p;
    }

    public function bothBranches(): string {
        if ($this->p === null) {
            if (rand(0, 1)) { $this->p = 'x'; } else { $this->p = 'y'; }
        }
        return $this->p;
    }

    public function chained(): string {
        if ($this->cfg === null) { $this->cfg = new Cfg(); }
        if ($this->cfg->p === null) { $this->cfg->p = 'x'; }
        $v = $this->cfg->p;
        assertType('string', $v);
        return $this->cfg->p;
    }

    public function intermediateReassigned(Cfg $other): string {
        if ($this->cfg === null) { $this->cfg = new Cfg(); }
        if ($this->cfg->p === null) { $this->cfg->p = 'x'; }
        $this->cfg = $other;
        return $this->cfg->p;
    }

    public function otherObject(A $o): string {
        if ($o->cfg === null) { $o->cfg = new Cfg(); }
        if ($o->cfg->p === null) { $o->cfg->p = 'x'; }
        return $o->cfg->p;
    }

    public function staticProp(): string {
        if (self::$sp === null) { self::$sp = 'x'; }
        return self::$sp;
    }

    public function notAssignedOnEveryPath(): string {
        if ($this->p === null && rand(0, 1)) { $this->p = 'x'; }
        return $this->p;
    }
}

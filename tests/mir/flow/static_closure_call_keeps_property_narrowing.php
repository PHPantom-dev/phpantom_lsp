<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/static_closure_call_keeps_property_narrowing.phpt. See README.md.
//
// Calling a `static` closure value keeps property narrowing: it has no
// `$this` to mutate. Any other callable (non-static closure, `Closure`
// param, first-class callable of a method) or `$this` passed as an argument
// still clears it.

namespace MirStaticClosureCallKeepsPropertyNarrowing;

use function PHPStan\Testing\assertType;
use stdClass;

final class Holder {
    private ?\stdClass $bc = null;

    public function staticArrow(): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            $f = static fn ($o) => $o;
            $f($this->bc);
        }
        assertType('stdClass', $this->bc);
        return $this->bc;
    }

    public function staticFunction(): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            $f = static function (\stdClass $o): \stdClass { return $o; };
            $f($this->bc);
        }
        return $this->bc;
    }

    public function nonStatic(): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            $f = fn ($o) => $o;
            $f($this->bc);
        }
        return $this->bc;
    }

    public function staticReceivesThis(): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            $f = static fn ($o) => $o;
            $f($this);
        }
        return $this->bc;
    }

    /** @param \Closure(\stdClass): \stdClass $f */
    public function closureParam(\Closure $f): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            $f($this->bc);
        }
        return $this->bc;
    }

    public function methodCallable(): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            $f = $this->reset(...);
            $f();
        }
        return $this->bc;
    }

    public function reboundStatic(): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            (static fn (\stdClass $o): \stdClass => $o)->bindTo(null, self::class)($this->bc);
        }
        assertType('stdClass', $this->bc);
        return $this->bc;
    }

    public function reboundNonStatic(): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            (fn (\stdClass $o): \stdClass => $o)->bindTo($this)($this->bc);
        }
        return $this->bc;
    }

    public function staticOrNot(bool $flag): \stdClass {
        if ($this->bc === null) {
            $this->bc = new \stdClass();
            $f = $flag ? static fn ($o) => $o : fn ($o) => $o;
            $f($this->bc);
        }
        return $this->bc;
    }

    private function reset(): void {
        $this->bc = null;
    }
}

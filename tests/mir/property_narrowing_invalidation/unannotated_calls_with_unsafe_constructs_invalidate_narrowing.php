<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/unannotated_calls_with_unsafe_constructs_invalidate_narrowing.phpt. See README.md.
//
// An unannotated method is not treated as mutation-free when its body
// contains any construct that may write a property or run unknown code, so
// the caller's `$this->prop` narrowing is dropped after the call. Unsetting
// or incrementing another property only invalidates that property, and
// calling builtins or methods of other objects can't reach `$this`, so
// `$this->user` stays narrowed in those cases.

namespace MirUnannotatedCallsWithUnsafeConstructsInvalidateNarrowing;

use function PHPStan\Testing\assertType;

class Other { public function touch(): void {} public static function make(): void {} }

class Session {
    private ?string $user = null;
    private int $hits = 0;
    /** @var list<int> */
    private array $items = [];

    public function unsetsPropertyCaller(string $u): void {
        $this->user = $u;
        $this->unsetsProperty();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function foreachIntoPropertyCaller(string $u): void {
        $this->user = $u;
        $this->foreachIntoProperty();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function usesGlobalCaller(string $u): void {
        $this->user = $u;
        $this->usesGlobal();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function usesStaticVarCaller(string $u): void {
        $this->user = $u;
        $this->usesStaticVar();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function declaresFunctionCaller(string $u): void {
        $this->user = $u;
        $this->declaresFunction();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function assignsByRefCaller(string $u): void {
        $this->user = $u;
        $this->assignsByRef();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function preIncrementsPropertyCaller(string $u): void {
        $this->user = $u;
        $this->preIncrementsProperty();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function postIncrementsPropertyCaller(string $u): void {
        $this->user = $u;
        $this->postIncrementsProperty();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function passesPropertyToBuiltinCaller(string $u): void {
        $this->user = $u;
        $this->passesPropertyToBuiltin();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function callsImpureBuiltinCaller(string $u): void {
        $this->user = $u;
        $this->callsImpureBuiltin();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function callsOtherReceiverCaller(string $u): void {
        $this->user = $u;
        $this->callsOtherReceiver();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function callsNullsafeCaller(string $u): void {
        $this->user = $u;
        $this->callsNullsafe();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function callsDynamicStaticCaller(string $u): void {
        $this->user = $u;
        $this->callsDynamicStatic();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function createsObjectCaller(string $u): void {
        $this->user = $u;
        $this->createsObject();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    public function clonesObjectCaller(string $u): void {
        $this->user = $u;
        $this->clonesObject();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function includesFileCaller(string $u): void {
        $this->user = $u;
        $this->includesFile();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function evalsCaller(string $u): void {
        $this->user = $u;
        $this->evals();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function runsShellCaller(string $u): void {
        $this->user = $u;
        $this->runsShell();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function usesVariableVariableCaller(string $u): void {
        $this->user = $u;
        $this->usesVariableVariable();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function buildsClosureCaller(string $u): void {
        $this->user = $u;
        $this->buildsClosure();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function buildsArrowFunctionCaller(string $u): void {
        $this->user = $u;
        $this->buildsArrowFunction();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function buildsAnonymousClassCaller(string $u): void {
        $this->user = $u;
        $this->buildsAnonymousClass();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function buildsCallableCaller(string $u): void {
        $this->user = $u;
        $this->buildsCallable();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    public function callsStaticOnOtherCaller(string $u): void {
        $this->user = $u;
        $this->callsStaticOnOther();
        assertType('string', $this->user); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        $_ = 1;
    }

    private function unsetsProperty(): void {
        unset($this->items[0]);
    }

    private function foreachIntoProperty(): void {
        foreach ([1] as $this->hits) {}
    }

    private function usesGlobal(): void {
        global $g;
    }

    private function usesStaticVar(): void {
        static $n = 0;
    }

    private function declaresFunction(): void {
        function inner(): void {}
    }

    private function assignsByRef(): void {
        $a = 1; $b = &$a;
    }

    private function preIncrementsProperty(): void {
        ++$this->hits;
    }

    private function postIncrementsProperty(): void {
        $this->hits++;
    }

    private function passesPropertyToBuiltin(): void {
        count($this->items);
    }

    private function callsImpureBuiltin(): void {
        file_put_contents('x', 'y');
    }

    private function callsOtherReceiver(): void {
        $o = new Other(); $o->touch();
    }

    private function callsNullsafe(): void {
        $o = null; $o?->touch();
    }

    private function callsDynamicStatic(): void {
        $m = 'x'; self::$m();
    }

    private function createsObject(): void {
        new Other();
    }

    private function clonesObject(): void {
        clone $this;
    }

    private function includesFile(): void {
        include 'x.php';
    }

    private function evals(): void {
        eval('1;');
    }

    private function runsShell(): void {
        `ls`;
    }

    private function usesVariableVariable(): void {
        $n = 'a'; $$n = 1;
    }

    private function buildsClosure(): void {
        $f = function (): void {};
    }

    private function buildsArrowFunction(): void {
        $f = fn() => 1;
    }

    private function buildsAnonymousClass(): void {
        new class {};
    }

    private function buildsCallable(): void {
        $f = strlen(...);
    }

    private function callsStaticOnOther(): void {
        Other::make();
    }
}

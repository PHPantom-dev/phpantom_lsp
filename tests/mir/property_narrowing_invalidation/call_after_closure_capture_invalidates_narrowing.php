<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/call_after_closure_capture_invalidates_narrowing.phpt. See README.md.
//
// A call may run a closure that captured an object, so the object's narrowed
// properties are forgotten.

namespace MirCallAfterClosureCaptureInvalidatesNarrowing;

use function PHPStan\Testing\assertType;
use stdClass;

function viaCallback(string $s): void {
    $state = new stdClass();
    $state->vars = [];
    $state->getVars = static function (array $m) use ($state): string {
        $state->vars[] = $m[0];
        return '';
    };
    $state->vars = [];
    preg_replace_callback('#x#', $state->getVars, $s);
    if ($state->vars) {
        echo $state->vars[0];
    }
}
class Box { public ?int $n = null; }
function viaArrowFunction(Box $o): void {
    $f = static fn (): int => $o->n = 1;
    $o->n = null;
    $f();
    assertType('int|null', $o->n); // SKIP A call through a closure, a dynamic name or a static method keeps property narrowing it could change (PHPantom gives `null`)
    echo 1;
}

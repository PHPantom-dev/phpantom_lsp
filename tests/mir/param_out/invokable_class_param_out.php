<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/invokable_class_param_out.phpt. See README.md.
//
// Invokable class (__invoke with @param-out): calling via variable uses the
// declared @param-out type, not the in-type (mixed), for the writeback.

namespace MirInvokableClassParamOut;

use function PHPStan\Testing\assertType;

class Filler {
    /**
     * @param-out string $result
     */
    public function __invoke(mixed &$result): void {
        $result = "hello";
    }
}

$fn = new Filler();
$fn($out);
assertType('string', $out); // SKIP A by-reference argument through a first-class callable or an invokable object is not written back (PHPantom gives nothing)
$_ = $out;

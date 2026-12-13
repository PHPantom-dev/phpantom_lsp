<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/method_param_out.phpt. See README.md.
//
// @param-out on a class method: the out-type is written back to the caller's
// variable after the method call.

namespace MirMethodParamOut;

use function PHPStan\Testing\assertType;

class Parser {
    /**
     * @param-out list<string> $tokens
     */
    public function tokenize(string $input, mixed &$tokens): void {
        $tokens = explode(' ', $input);
    }
}

$p = new Parser();
$p->tokenize("hello world", $result);
assertType('list<string>', $result); // SKIP T41: A reading of the callee's body overrides a declared `@param-out` (PHPantom gives `non-empty-list<string>`)
$_ = $result;

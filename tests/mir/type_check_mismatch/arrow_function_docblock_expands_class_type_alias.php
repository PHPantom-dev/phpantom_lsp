<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/arrow_function_docblock_expands_class_type_alias.phpt. See README.md.
//
// Same gap as the closure sibling, but for an arrow function's own `@param`
// docblock — a separate, duplicated code path (analyze_arrow_function) that
// needed the identical fix. An arrow function's body is a single expression,
// so the proof here is the call-site RESULT type: `$r['ok']` on the resolved
// shape yields `bool`; on the still-unresolved literal class atom `Result`
// it would not.

namespace MirArrowFunctionDocblockExpandsClassTypeAlias;

use function PHPStan\Testing\assertType;

/** @psalm-type Result = array{ok: bool, value: mixed} */
class Processor {
    public function run(): void {
        $fn = /** @param Result $r */
            fn($r) => $r['ok'];
        $result = $fn(['ok' => true, 'value' => 1]);
        assertType('bool', $result); // SKIP A class's type alias in a closure's docblock is not resolved (PHPantom gives `mixed`)
        $_ = 1;
    }
}

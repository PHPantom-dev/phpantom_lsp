<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/with_params.phpt. See README.md.
//
// mir-check works with function parameters

namespace MirWithParams;

use function PHPStan\Testing\assertType;

function process(string $input, int $count): void {
    assertType('string', $input);
    assertType('int', $count);
    echo $input . $count;
}

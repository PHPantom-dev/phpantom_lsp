<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/method_chain_same_file_type.phpt. See README.md.
//
// Method chain resolves intermediate type from same-file class definition

namespace MirMethodChainSameFileType;

use function PHPStan\Testing\assertType;

class A {
    public function getB(): B { return new B(); }
}
class B {
    public function getValue(): int { return 42; }
}
function test(A $a): void {
    $result = $a->getB()->getValue();
    assertType('int', $result);
    $_ = $result;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/cross_file_method_return.phpt. See README.md.
//
// Cross-file method return type propagates to variable assignment

// Maker.php
namespace MirCrossFileMethodReturn;

class Apple {}
class Maker {
    public function make(): Apple { return new Apple(); }
}

// Consumer.php
namespace MirCrossFileMethodReturn;

use function PHPStan\Testing\assertType;

$x = (new Maker)->make();
assertType('Apple', $x);
$_ = $x;

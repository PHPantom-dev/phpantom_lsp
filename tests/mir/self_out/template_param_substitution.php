<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/template_param_substitution.phpt. See README.md.
//
// @psalm-self-out substitutes a method-level @template bound from the call's
// argument, same as a normal @return type would.

namespace MirTemplateParamSubstitution;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
class Box {
    /**
     * @template U
     * @param U $v
     * @psalm-self-out Box<U>
     */
    public function set($v): void {}
}

$box = new Box();
$box->set("hello");
assertType('Box<string>', $box);
$_ = 1;

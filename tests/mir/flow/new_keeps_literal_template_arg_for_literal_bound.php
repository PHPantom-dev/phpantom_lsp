<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/new_keeps_literal_template_arg_for_literal_bound.phpt. See README.md.
//
// `new` keeps a literal template argument when the template's bound only
// admits literals

namespace MirNewKeepsLiteralTemplateArgForLiteralBound;

use function PHPStan\Testing\assertType;

/** @template T of 'a'|'b' */
final class Tree {
    /** @param T $type */
    public function __construct(string $type) {}
}

/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(mixed $value) {}
}

/** @return Tree<'a'> */
function tree(): Tree {
    $box = new Box(5);
    assertType('Box<int>', $box);
    return new Tree('a');
}

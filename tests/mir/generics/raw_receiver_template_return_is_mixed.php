<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/raw_receiver_template_return_is_mixed.phpt. See README.md.

namespace MirRawReceiverTemplateReturnIsMixed;

use function PHPStan\Testing\assertType;

/** @template T */
interface Box {
    /** @return T */
    public function get(): mixed;
}

function user_class(Box $b): mixed {
    $x = $b->get();
    assertType('mixed', $x);
    return $x;
}

function stub_class(\Iterator $i): string {
    $x = $i->current();
    if (!is_string($x)) {
        if (!is_scalar($x)) {
            return '';
        }
        $x = (string) $x;
    }
    return $x;
}

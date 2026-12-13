<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/inheritdoc_inline_syntax.phpt. See README.md.
//
// FALSE POSITIVE reproducer. The inline {@inheritdoc} syntax (curly-brace
// form) should also trigger docblock inheritance, the same as the tag form.

namespace MirInheritdocInlineSyntax;

use function PHPStan\Testing\assertType;

class Item {}

interface ItemLoader {
    /** @return Item */
    public function load(int $id): mixed;
}

class FileItemLoader implements ItemLoader {
    /**
     * Loads an item from disk.
     *
     * {@inheritdoc}
     */
    public function load(int $id): mixed {
        return new Item();
    }
}

function test(FileItemLoader $loader): void {
    $item = $loader->load(1);
    assertType('Item', $item);
    echo get_class($item);
}

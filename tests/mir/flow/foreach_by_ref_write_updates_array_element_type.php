<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/foreach_by_ref_write_updates_array_element_type.phpt. See README.md.
//
// Assigning to a by-reference foreach value changes the iterated array's
// element type

namespace MirForeachByRefWriteUpdatesArrayElementType;

use function PHPStan\Testing\assertType;

/**
 * @param list<int|string> $list
 * @param array<string, int> $map
 * @return list<string>
 */
function f(array $list, array $map): array {
    foreach ($list as &$item) {
        $item = (string) $item;
    }
    unset($item);
    foreach ($map as &$value) {
        $value = $value > 0 ? 'yes' : null;
    }
    unset($value);
    assertType('array<string, "yes"|null>', $map);
    return $list;
}

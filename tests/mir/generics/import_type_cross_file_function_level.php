<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/import_type_cross_file_function_level.phpt. See README.md.
//
// A function-level cross-file `@psalm-import-type` expands in `@param`,
// `@return`, local `@var`, and the call-site result.

// lib.php
namespace Lib;

class Item {}

/**
 * @psalm-type Items = array<int, Item>
 * @psalm-type Shape = array{item: Item, n: int}
 */
class Box {}

// app.php
namespace App;

use function PHPStan\Testing\assertType;

use Lib\Box;

/**
 * @psalm-import-type Items from Box
 * @psalm-import-type Shape as S from \Lib\Box
 * @param Items $items
 * @param S $s
 * @return Items
 */
function pick($items, $s) {
    assertType('array<int, Lib\\Item>', $items);
    echo 1;
    assertType('array{item: Lib\\Item, n: int}', $s); // SKIP T89: `@phpstan-type` and `@phpstan-import-type` above a function or method (PHPantom gives `S`)
    echo 1;
    /** @var Items $local */
    $local = $GLOBALS['x'];
    assertType('array<int, Lib\\Item>', $local);
    echo 1;
    return $items;
}

$r = pick([], ['item' => new \Lib\Item(), 'n' => 1]);
assertType('array<int, Lib\\Item>', $r); // SKIP T89: `@phpstan-type` and `@phpstan-import-type` above a function or method (PHPantom gives `Items`)
echo 1;

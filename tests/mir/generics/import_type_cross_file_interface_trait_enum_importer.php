<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/import_type_cross_file_interface_trait_enum_importer.phpt. See README.md.
//
// Interfaces, traits and enums can import a cross-file `@psalm-type` alias;
// it expands in method return/param types, properties and constants.

// lib.php
namespace Lib;

class Item {}

/** @psalm-type Items = array<int, Item> */
class Box {}

// app.php
namespace App;

use function PHPStan\Testing\assertType;

use Lib\Box;

/** @psalm-import-type Items from Box */
interface Repo {
    /** @return Items */
    public function all(): array;
}

/** @psalm-import-type Items from Box */
trait HasItems {
    /** @var Items */
    public array $items = [];
    /** @param Items $i */
    public function take($i): void {
        assertType('array<int, Lib\\Item>', $i);
        echo 1;
    }
}

/** @psalm-import-type Items from Box */
enum Kind {
    case A;
    /** @return Items */
    public function items(): array { return []; }
}

function use_them(Repo $r, Kind $k): void {
    $a = $r->all();
    assertType('array<int, Lib\\Item>', $a);
    echo 1;
    $b = $k->items();
    assertType('array<int, Lib\\Item>', $b);
    echo 1;
}

class UsesTrait {
    use HasItems;
    public function p(): void {
        $p = $this->items;
        assertType('array<int, Lib\\Item>', $p);
        echo 1;
    }
}

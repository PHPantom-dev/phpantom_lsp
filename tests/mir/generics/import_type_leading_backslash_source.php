<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/import_type_leading_backslash_source.phpt. See README.md.
//
// `@psalm-import-type ... from \Fqcn` resolves the source as a global name
// for class, interface, trait and enum sources, not relative to the
// importer's namespace.

// lib.php
namespace Lib\Sub;

class Item {}

/** @psalm-type Items = array<int, Item> */
class C {}

/** @psalm-type Items = array<int, Item> */
interface I {}

/** @psalm-type Items = array<int, Item> */
trait T {}

/** @psalm-type Items = array<int, Item> */
enum E { case A; }

// app.php
namespace App;

use function PHPStan\Testing\assertType;

/**
 * @psalm-import-type Items as CI from \Lib\Sub\C
 * @psalm-import-type Items as II from \Lib\Sub\I
 * @psalm-import-type Items as TI from \Lib\Sub\T
 * @psalm-import-type Items as EI from \Lib\Sub\E
 */
class User {
    /** @param CI $i */
    public function c($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i); // SKIP `@psalm-import-type` with `as` or a fully qualified source class is not resolved (PHPantom gives `CI`)
        echo 1;
    }
    /** @param II $i */
    public function i($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i); // SKIP `@psalm-import-type` with `as` or a fully qualified source class is not resolved (PHPantom gives `II`)
        echo 1;
    }
    /** @param TI $i */
    public function t($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i); // SKIP `@psalm-import-type` with `as` or a fully qualified source class is not resolved (PHPantom gives `TI`)
        echo 1;
    }
    /** @param EI $i */
    public function e($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i); // SKIP `@psalm-import-type` with `as` or a fully qualified source class is not resolved (PHPantom gives `EI`)
        echo 1;
    }
}

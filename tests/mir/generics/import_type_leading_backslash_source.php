<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/import_type_leading_backslash_source.phpt. See README.md.
//
// `@psalm-import-type ... from \Fqcn` resolves the source as a global name
// for class, interface, trait and enum sources, not relative to the
// importer's namespace.
//
// mir's case writes the imports `Items as CI from \Lib\Sub\C`. PHPStan and
// Psalm only read the rename after the source class, so they are written
// `Items from \Lib\Sub\C as CI` here.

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
 * @psalm-import-type Items from \Lib\Sub\C as CI
 * @psalm-import-type Items from \Lib\Sub\I as II
 * @psalm-import-type Items from \Lib\Sub\T as TI
 * @psalm-import-type Items from \Lib\Sub\E as EI
 */
class User {
    /** @param CI $i */
    public function c($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i);
        echo 1;
    }
    /** @param II $i */
    public function i($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i);
        echo 1;
    }
    /** @param TI $i */
    public function t($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i);
        echo 1;
    }
    /** @param EI $i */
    public function e($i): void {
        assertType('array<int, Lib\\Sub\\Item>', $i);
        echo 1;
    }
}

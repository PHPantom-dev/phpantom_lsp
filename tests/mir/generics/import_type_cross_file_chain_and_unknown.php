<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/import_type_cross_file_chain_and_unknown.phpt. See README.md.
//
// Imports chain through intermediate classes (A from B, B from C), mutual
// imports don't loop, and an alias the source lacks degrades to mixed.

// c.php
namespace N;

/** @psalm-type Id = int */
class C {}

// b.php
namespace N;

/**
 * @psalm-import-type Id from C
 * @psalm-import-type Back from A
 */
class B {}

// a.php
namespace N;

use function PHPStan\Testing\assertType;

/**
 * @psalm-import-type Id from B
 * @psalm-import-type Missing from C
 * @psalm-type Back = string
 */
class A {
    /** @param Id $id */
    public function id($id): void {
        assertType('int', $id);
        echo 1;
    }

    /** @param Missing $m */
    public function missing($m): void {
        assertType('mixed', $m); // SKIP An imported type alias the source class lacks is read as a class name (PHPantom gives `Missing`)
        echo 1;
    }
}

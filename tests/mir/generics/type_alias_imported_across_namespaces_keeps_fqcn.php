<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/type_alias_imported_across_namespaces_keeps_fqcn.phpt. See README.md.
//
// A @psalm-import-type alias whose body names a class resolved in the
// defining file's namespace keeps that class when used from a different
// namespace.

// contract.php
namespace Lib\Contract;

interface Item {}

// repo.php
namespace Lib\Repo;

use Lib\Contract\Item;

/** @psalm-type Row = array{item: Item, tags: list<Item>} */
class Rows {}

// svc.php
namespace App\Service;

use function PHPStan\Testing\assertType;

/** @psalm-import-type Row from \Lib\Repo\Rows */
class Svc {
    /** @param Row $r */
    public function run(array $r): void {
        assertType('array{item: Lib\\Contract\\Item, tags: list<Lib\\Contract\\Item>}', $r);
        echo 1;
    }
}

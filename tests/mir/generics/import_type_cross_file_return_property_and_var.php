<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/import_type_cross_file_return_property_and_var.phpt. See README.md.
//
// A cross-file imported alias is expanded in return types, property types
// and `@var` annotations, and honours the `as` rename.

// repo.php
namespace Core\Repository;

/** @psalm-type Row = array{id: int, name: string} */
class Rows {}

// svc.php
namespace Core\Service;

use function PHPStan\Testing\assertType;

use Core\Repository\Rows;

/** @psalm-import-type Row as CatalogRow from Rows */
class Svc {
    /** @var CatalogRow */
    public array $row = ['id' => 1, 'name' => 'x'];

    /** @return CatalogRow */
    public function make(): array { return ['id' => 1, 'name' => 'x']; }

    public function run(): void {
        $made = $this->make();
        assertType('array{id: int, name: string}', $made); // SKIP `@psalm-import-type` with `as` or a fully qualified source class is not resolved (PHPantom gives `array`)
        echo 1;
        $prop = $this->row;
        assertType('array{id: int, name: string}', $prop); // SKIP `@psalm-import-type` with `as` or a fully qualified source class is not resolved (PHPantom gives `array`)
        echo 1;
        /** @var CatalogRow $local */
        $local = $GLOBALS['x'];
        assertType('array{id: int, name: string}', $local); // SKIP `@psalm-import-type` with `as` or a fully qualified source class is not resolved (PHPantom gives `CatalogRow`)
        echo 1;
    }
}

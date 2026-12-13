<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/type_alias_body_imported_class_other_declarations.phpt. See README.md.
//
// Alias bodies naming an imported class keep their FQCN on functions,
// methods, interfaces, traits, enums, template bounds and @throws.

// contract.php
namespace Lib\Contract;

interface Item {}
class Failure extends \Exception {}

// consumer.php
namespace App\Core;

use function PHPStan\Testing\assertType;

use Lib\Contract\Failure;
use Lib\Contract\Item;

/**
 * @psalm-type Row = array{item: Item}
 * @param Row $r
 */
function viaFunction(array $r): void {
    assertType('array{item: Lib\\Contract\\Item}', $r);
    echo 1;
}

/** @psalm-type Row = array{item: Item} */
interface I {
    /** @param Row $r */
    public function m(array $r): void;
}

/** @psalm-type Row = array{item: Item} */
trait T {
    /** @param Row $r */
    public function m(array $r): void {
        assertType('array{item: Lib\\Contract\\Item}', $r);
        echo 1;
    }
}

/** @psalm-type Row = array{item: Item} */
enum E {
    case A;

    /** @param Row $r */
    public function m(array $r): void {
        assertType('array{item: Lib\\Contract\\Item}', $r);
        echo 1;
    }
}

/**
 * @psalm-type Row = array{item: Item}
 * @psalm-type Err = Failure
 * @template TRow of Row
 */
class C {
    /**
     * @psalm-type Local = list<Item>
     * @param Local $l
     * @throws Err
     */
    public function m(array $l): void {
        assertType('list<Lib\\Contract\\Item>', $l); // SKIP T89: `@phpstan-type` and `@phpstan-import-type` above a function or method (PHPantom gives `array`)
        echo 1;
        throw new Failure();
    }
}

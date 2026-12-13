<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/inline_var_closure_signature_resolves_imports.phpt. See README.md.
//
// Names in Closure(...)/callable(...) signatures of an inline @var resolve
// through use imports

// lib.php
namespace Lib;
class Row {}
class Other {}

// app.php
namespace App\Svc;

use function PHPStan\Testing\assertType;

use Lib\Row;
use Lib\Other;
use Lib\Row as Aliased;

function run(callable $c): void {
    /** @var \Closure(Row): Other $ret */
    $ret = $c;
    $a = $ret(new Row());
    assertType('Lib\\Other', $a);
    echo 1;

    /** @var \Closure(Aliased): list<Other> $nested */
    $nested = $c;
    $b = $nested(new Row());
    assertType('list<Lib\\Other>', $b);
    echo 1;

    /** @var callable(Row): Other $cb */
    $cb = $c;
    $d = $cb(new Row());
    assertType('Lib\\Other', $d);
    echo 1;

    /** @var Other|(\Closure(Row): Row) $union */
    $union = $c;
    assertType('Lib\\Other|Closure(Lib\\Row): Lib\\Row', $union); // SKIP A union of a callable type and its own `Closure` class keeps both (PHPantom gives `Other|Closure|Closure(Row): Row`)
    echo 1;
}

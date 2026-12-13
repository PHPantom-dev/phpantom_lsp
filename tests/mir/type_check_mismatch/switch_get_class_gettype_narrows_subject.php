<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/switch_get_class_gettype_narrows_subject.phpt. See README.md.
//
// `switch (get_class($x))`, `switch ($x::class)` and `switch (gettype($x))`
// narrow `$x` inside each case to the type its label names, including a body
// reached from several stacked labels.

namespace MirSwitchGetClassGettypeNarrowsSubject;

use function PHPStan\Testing\assertType;

final class Foo { public function fooOnly(): string { return 'foo'; } }
final class Bar { public function barOnly(): string { return 'bar'; } }
final class Baz {}

function byGetClass(Foo|Bar $x): void {
    switch (get_class($x)) {
        case Foo::class:
            echo $x->fooOnly();
            break;
        case Bar::class:
            echo $x->barOnly();
            break;
    }
}

function byClassConst(Foo|Bar|Baz $x): void {
    switch ($x::class) {
        case Foo::class:
        case Bar::class:
            assertType('Foo|Bar', $x);
            $_ = $x;
            break;
    }
}

function byGettype(int|string $x): void {
    switch (gettype($x)) {
        case 'integer':
            assertType('int', $x);
            $_ = $x;
            break;
    }
}

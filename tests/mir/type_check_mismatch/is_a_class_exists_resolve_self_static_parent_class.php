<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_a_class_exists_resolve_self_static_parent_class.phpt. See README.md.
//
// `self::class` / `static::class` / `parent::class` must resolve as the
// class-name argument to is_a()/is_subclass_of()/class_exists() — the shared
// extract_class_fqcn_from_expr explicitly excluded self/static/parent
// instead of resolving them via the caller's own known FQCNs, unlike its
// sibling extract_class_name.

namespace MirIsAClassExistsResolveSelfStaticParentClass;

use function PHPStan\Testing\assertType;

class Animal {}

class Dog extends Animal {
    public function checkSelf($x): void {
        if (is_a($x, self::class)) {
            assertType('Dog', $x);
            $_ = 1;
        }
    }

    public function checkStatic($x): void {
        if (is_a($x, static::class)) {
            assertType('static(Dog)', $x); // mir says `Dog`.
            $_ = 1;
        }
    }
}

class Puppy extends Dog {
    public function checkParent($x): void {
        if (is_subclass_of($x, parent::class)) {
            assertType('Dog|class-string<Dog>', $x); // SKIP `parent::class` passed to `is_subclass_of()` is not resolved (PHPantom gives `Dog|class-string<parent>`; mir says `Dog`)
            $_ = 1;
        }
    }
}

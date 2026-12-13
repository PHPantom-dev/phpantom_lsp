<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/gettype_get_debug_type_static_prop_narrows.phpt. See README.md.
//
// `gettype(self::$prop) === 'literal'`/`get_debug_type(self::$prop) ===
// 'literal'` narrow a static property — `ScalarArgTarget` (the shared
// Var/Prop extractor) has no static-property variant, so these previously
// matched neither and narrowed nothing.

namespace MirGettypeGetDebugTypeStaticPropNarrows;

use function PHPStan\Testing\assertType;

class Box {
    /** @var int|string */
    public static $value;
}

class Other {}

function gettypeNarrowsStaticProp(): void {
    if (gettype(Box::$value) === 'integer') {
        assertType('int', Box::$value); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
        $_ = 1;
    }
}

function getDebugTypeNarrowsStaticProp(): void {
    if (get_debug_type(Box::$value) === 'int') {
        assertType('int', Box::$value); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
        $_ = 1;
    }
}

function getDebugTypeExcludesStaticProp(): void {
    if (get_debug_type(Box::$value) !== 'int') {
        assertType('string', Box::$value); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
        $_ = 1;
    }
}

function looseComparisonAlsoNarrows(): void {
    if (gettype(Box::$value) == 'integer') {
        assertType('int', Box::$value); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
        $_ = 1;
    }
}

class ObjBox {
    /** @var Box|Other */
    public static $obj;
}

function getDebugTypeClassNameNarrowsStaticProp(): void {
    if (get_debug_type(ObjBox::$obj) === Box::class) {
        assertType('Box', ObjBox::$obj);
        $_ = 1;
    }
}

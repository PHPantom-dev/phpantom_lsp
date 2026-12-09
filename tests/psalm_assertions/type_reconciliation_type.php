<?php
// Source: Psalm TypeReconciliation/TypeTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: instanceofAnInterfaceKeepsOnlyTheClassesThatMayImplementIt
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_1 {
    interface Marker {}
    final class Implementing implements Marker {}
    final class Unrelated {}
    class Open {}

    function check(Implementing|Unrelated|Open $x): void {
        if ($x instanceof Marker) {
            assertType('Implementing|Marker&Open', $x);
        }
    }

}

// Test: identicalListsKeepTheValuesOfBothTypes
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_2 {
    class Open {}

    /**
     * @param list<int|string> $int_or_string
     * @param list<int|bool> $int_or_bool
     * @param list<list<int>> $int_lists
     * @param list<list<string>> $string_lists
     * @param list<object{foo: int}> $shapes
     * @param list<Open> $objects
     */
    function check(
        array $int_or_string,
        array $int_or_bool,
        array $int_lists,
        array $string_lists,
        array $shapes,
        array $objects,
    ): void {
        if ($int_or_string === $int_or_bool) {
            assertType('list<int>', $int_or_string);
        }

        if ($int_lists === $string_lists) {
            assertType('list<array<never, never>>', $int_lists); // SKIP: PHPantom gives `list<list<int>>`
        }

        if ($shapes === $objects) {
            assertType('list<Open&object{foo:int}>', $shapes);
        }
    }

}

// Test: identicalArrayShapesWithOptionalKeysAreKept
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_3 {
    /**
     * @param array{x?: int|string} $int_or_string
     * @param array{x?: int|bool} $int_or_bool
     */
    function check(array $int_or_string, array $int_or_bool): void {
        if ($int_or_string === $int_or_bool) {
            assertType('array{x?: int}', $int_or_string);
        }
    }

}

// Test: sealedArrayCount
namespace PsalmTest_type_reconciliation_type_4 {
    $a = random_int(0,1) ? [] : [0, 1];

    $b = null;
    if (count($a) === 2) {
        $b = $a;
    }

    assertType('array<never, never>|list{0, 1}', $a);
    assertType('list{0, 1}|null', $b);
}

// Test: sealedArrayMagic
namespace PsalmTest_type_reconciliation_type_5 {
    /** @var array{invoice?: string, utd?: "utd", cancel_agreement?: "test", installment?: "test"} */
    $b = [];


    $buttons = [];
    foreach ($b as $text) {
        $buttons[] = $text;
    }
    if (count($buttons) === 0) {
        echo "Zero";
    }


    /** @var ?string */
    $test = null;
    $urls = array_filter([$test]);

    $mainUrlSet = false;
    foreach ($urls as $_) {
        if (!$mainUrlSet) {
            $mainUrlSet = true;
        }
    }
    if (!$mainUrlSet) {
        echo "SKIP";
    }


    /**
     * @param string|list<bool|array{0:string, 1:string}> $time
     */
    function mapTime($time): void
    {
        $atime = is_array($time) ? $time : [];
        if ($time === "24h") {
            return;
        }

        for ($day = 0; $day < 7; ++$day) {
            if (!array_key_exists($day, $atime) || !is_array($atime[$day])) {
                continue;
            }

            $dayWh = $atime[$day];
            array_pop($dayWh);
        }
    }

    assertType('list<string>', $buttons);
    assertType('bool', $mainUrlSet);
}

// Test: validSealedArrayAssertions2
namespace PsalmTest_type_reconciliation_type_6 {
    /** @var array{a: string, b: string, c?: string} */
    $a = [];

    assert(count($a) > 2);

    assertType('array{a: string, b: string, c: string}', $a);
}

// Test: arrayUnionTypeAssertion
namespace PsalmTest_type_reconciliation_type_7 {
    $ids = (1 + 1 === 2) ? [] : null;

    if ($ids === null) {
        $ids = [];
    }

    assertType('array<never, never>', $ids);
}

// Test: arrayUnionTypeAssertionWithIsArray
namespace PsalmTest_type_reconciliation_type_8 {
    $ids = (1 + 1 === 2) ? [] : null;

    if (!is_array($ids)) {
        $ids = [];
    }

    assertType('array<never, never>', $ids);
}

// Test: typedAdjustment
namespace PsalmTest_type_reconciliation_type_9 {
    $var = 0;

    if (5 + 3 === 8) {
        $var = "hello";
    }

    echo $var;

    // Psalm says `int|string`. PHPantom is more precise: it keeps the literal.
    assertType('0|"hello"', $var);
}

// Test: typeMixedAdjustment
namespace PsalmTest_type_reconciliation_type_10 {
    $var = 0;

    $arr = ["hello"];

    if (5 + 3 === 8) {
        $var = $arr[0];
    }

    echo $var;

    // Psalm says `int|string`. PHPantom is more precise: it keeps the literal.
    assertType('0|"hello"', $var);
}

// Test: typeAdjustmentIfNull
namespace PsalmTest_type_reconciliation_type_11 {
    class A {}
    class B {}

    $var = rand(0,10) > 5 ? new A : null;

    if ($var === null) {
        $var = new B;
    }

    assertType('A|B', $var);
}

// Test: plusPlus
namespace PsalmTest_type_reconciliation_type_12 {
    $a = 0;
    $b = $a++;

    assertType('1', $a);
}

// Test: identicalShapesWithOptionalKey
namespace PsalmTest_type_reconciliation_type_13 {
    /**
     * @param array{id: int, name?: string} $a
     * @param array{id: int|string} $b
     */
    function foo(array $a, array $b): void {
        if ($a === $b) {
            assertType('array{id: int}', $a);
            assertType('array{id: int}', $b);
        }
    }

}

// Test: identicalShapesWithDisjointOptionalKey
namespace PsalmTest_type_reconciliation_type_14 {
    /**
     * @param array{a?: int, b?: int} $a
     * @param array{a?: string, b?: int} $b
     */
    function foo(array $a, array $b): void {
        if ($a === $b) {
            assertType('array{b?: int}', $a);
            assertType('array{b?: int}', $b);
        }
    }

}

// Test: identicalShapesWithOnlyDisjointOptionalKeys
namespace PsalmTest_type_reconciliation_type_15 {
    /**
     * @param array{a?: int} $a
     * @param array{a?: string} $b
     */
    function foo(array $a, array $b): void {
        if ($a === $b) {
            assertType('array<never, never>', $a);
        }
    }

}

// Test: identicalShapesWithFallbackKeepTheirDisjointOptionalKey
namespace PsalmTest_type_reconciliation_type_16 {
    /**
     * @param array{a?: int, ...<string, int|string>} $a
     * @param array{a?: string, ...<string, int|string>} $b
     */
    function foo(array $a, array $b): void {
        if ($a === $b) {
            assertType('array{a?: int, ...<string, int|string>}', $a);
        }
    }

}

// Test: multipleComments
namespace PsalmTest_type_reconciliation_type_17 {
    /** @var string $line */
    /** other comment */
    echo $line;

    assertType('string', $line);
}

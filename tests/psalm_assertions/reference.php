<?php
// Source: Psalm ReferenceTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: referenceAssignmentToNonReferenceCountsAsUse
namespace PsalmTest_reference_1 {
    $b = &$a;
    $b = 2;
    echo $a;

    assertType('2', $b);
    assertType('2', $a);
}

// Test: updateReferencedTypes
namespace PsalmTest_reference_2 {
    $a = 1;
    $b = &$a;
    $b = 2;
    $c = 3;
    $b = &$c;
    $b = 4;

    assertType('2', $a);
    assertType('4', $b);
    assertType('4', $c);
}

// Test: changingReferencedVariableChangesReference
namespace PsalmTest_reference_3 {
    $a = 1;
    $b = &$a;
    $a = 2;

    assertType('2', $a);
    assertType('2', $b);
}

// Test: unsetReference
namespace PsalmTest_reference_4 {
    $a = 1;
    $b = &$a;
    $b = 2;
    unset($b);
    $b = 3;

    assertType('2', $a);
    assertType('3', $b);
}

// Test: recursiveReference
namespace PsalmTest_reference_5 {
    $a = 1;
    $b = &$a;
    $a = &$b;
    $b = 2;

    assertType('2', $a);
    assertType('2', $b);
}

// Test: referenceToReference
namespace PsalmTest_reference_6 {
    $a = 1;
    $b = &$a;
    $c = &$b;
    $c = 2;
    $d = 3;
    $b = &$d;

    assertType('2', $a);
    assertType('3', $b);
    assertType('2', $c);
    assertType('3', $d);
}

// Test: referenceToNewVariableInitializesNull
namespace PsalmTest_reference_7 {
    $b = &$a;

    assertType('null', $a);
    assertType('null', $b);
}

// Test: referenceToProperty
namespace PsalmTest_reference_8 {
    class Foo
    {
        public string $bar = "";
    }

    $foo = new Foo();
    $bar = &$foo->bar;

    $foo->bar = "bar";

    assertType('\'bar\'', $bar);
}

// Test: allowDocblockTypingOtherVariable
namespace PsalmTest_reference_9 {
    $a = 1;
    /** @var string $a */
    $b = &$a;

    assertType('string', $b);
}

// Test: referenceToArrayVariableOffsetDoesntCrashWhenOffsetVariableChangesDueToReconciliation
namespace PsalmTest_reference_10 {
    $a = "a";
    $b = false;
    $doesNotMatter = ["a" => ["id" => 1]];
    $reference = &$doesNotMatter[$a];
    /** @psalm-suppress TypeDoesNotContainType */
    $result = ($a === "not-a" && ($b || false));

    assertType('array{id: 1}', $reference);
}

// Test: multipleReferencesToArrayVariableOffsetThatChangesDueToReconciliation
namespace PsalmTest_reference_11 {
    $a = "a";
    $b = false;
    $doesNotMatter = ["a" => ["id" => 1]];
    $reference1 = &$doesNotMatter[$a];
    $reference2 = &$doesNotMatter[$a];
    /** @psalm-suppress TypeDoesNotContainType */
    $result = ($a === "not-a" && ($b || false));
    $reference1["id"] = 2;

    assertType('array{id: 2}', $reference1);
    assertType('array{id: 2}', $reference2);
}

// Test: arrayItemPassedByReferenceHasItsKeyEvaluatedOnce
namespace PsalmTest_reference_12 {
    $a = [[3, 1], [2, 4]];
    $i = 0;
    sort($a[$i++]);
    $j = $i;

    assertType('1', $j);
}

// Test: arrayItemPassedByReferenceHasItsNestedKeysEvaluatedOnce
namespace PsalmTest_reference_13 {
    $a = [[[3, 1]], [[2, 4]]];
    $i = 0;
    $j = 0;
    sort($a[$i++][$j++]);
    $k = $i;
    $l = $j;

    assertType('1', $k);
    assertType('1', $l);
}

// Test: propertyItemPassedByReferenceHasItsKeyEvaluatedOnce
namespace PsalmTest_reference_14 {
    final class Box {
        /** @var list<list<int>> */
        public array $items = [[2, 1]];

        /** @var list<list<int>> */
        public static array $all = [[2, 1]];
    }

    $b = new Box();
    $i = 0;
    sort($b->items[$i++]);
    $j = $i;

    $k = 0;
    sort(Box::$all[$k++]);
    $l = $k;

    assertType('1', $j);
    assertType('1', $l);
}

// Test: keyAssignedInAnArrayItemPassedByReferenceIsAssignedOnce
namespace PsalmTest_reference_15 {
    $a = [[3, 1], [2, 4], [6, 5]];
    $x = 0;
    sort($a[$x = $x + 1]);

    assertType('1', $x);
}

// Test: arrayItemPushedToHasItsKeyEvaluatedOnce
namespace PsalmTest_reference_16 {
    $a = [[1], [2]];
    $i = 0;
    array_push($a[$i++], 5, 6);
    $j = $i;

    assertType('1', $j);
}

// Test: arrayItemPassedByReferenceToAnArrayFunctionHasItsKeyEvaluatedOnce
namespace PsalmTest_reference_17 {
    $a = [[3, 1], [2, 4]];
    $i = 0;
    natsort($a[$i++]);
    $k = 0;
    array_splice($a[$k++], 0, 1);
    $m = 0;
    usort($a[$m++], fn(int $x, int $y): int => $x <=> $y);

    assertType('1', $i);
    assertType('1', $k);
    assertType('1', $m);
}

// Test: writeThroughReferenceToNestedOffsetChangesEveryArrayHoldingIt
namespace PsalmTest_reference_18 {
    $a = ["k" => ["x" => 1]];
    $r = &$a["k"]["x"];
    $r = "s";

    assertType('array{k: array{x: \'s\'}}', $a);
}

// Test: writeThroughReferenceToReferenceToOffsetChangesArrayType
namespace PsalmTest_reference_19 {
    $a = ["x" => 1];
    $r = &$a["x"];
    $s = &$r;
    $s = "s";

    assertType('array{x: \'s\'}', $a);
}

// Test: writeThroughReferenceToListItemKeepsList
namespace PsalmTest_reference_20 {
    $l = [1, 2, 3];
    $r = &$l[1];
    $r = "two";

    assertType('list{1, \'two\', 3}', $l);
}

// Test: compoundAssignmentAndIncrementThroughReferenceToOffsetChangeArrayType
namespace PsalmTest_reference_21 {
    $a = ["x" => "a", "y" => 1];
    $r = &$a["x"];
    $r .= "b";
    $s = &$a["y"];
    $s++;

    assertType('array{x: \'ab\', y: 2}', $a);
}

// Test: writeThroughReferenceToOffsetAfterArrayIsReassigned
namespace PsalmTest_reference_22 {
    $a = ["x" => 1];
    $r = &$a["x"];
    $a = ["x" => 2];
    $r = "s";

    assertType('array{x: 2}', $a);
    assertType('\'s\'', $r);
}

// Test: writeThroughReferenceToOffsetHoldingAnArrayAccess
namespace PsalmTest_reference_23 {
    $a = ["o" => new \ArrayObject([1])];
    $r = &$a["o"];
    $r = 5;

    assertType('array{o: 5}', $a);
}

// Test: referenceAssignedToArrayItemAddsTheKey
namespace PsalmTest_reference_24 {
    /** @var array<string, int|null> */
    $arr = [];
    $k = k();

    function k(): string {
        return "k";
    }
    $out = [];
    $out["a"] = &$arr[$k];

    assertType('array{a: int|null}', $out);
}

// Test: writeToArrayItemBoundByReferenceChangesBothArrays
namespace PsalmTest_reference_25 {
    $x = 1;
    $out = [];
    $out["a"] = &$x;
    $out["a"] = "s";

    assertType('\'s\'', $x); // SKIP: PHPantom gives `1`
    assertType('array{a: \'s\'}', $out);
}

// Test: rebindingArrayItemDoesNotWriteWhatItWasBoundTo
namespace PsalmTest_reference_26 {
    $x = 1;
    $y = 2;
    $out = [];
    $out["a"] = &$x;
    $out["a"] = &$y;
    $out["a"] = "s";

    assertType('1', $x);
    assertType('\'s\'', $y); // SKIP: PHPantom gives `2`
    assertType('array{a: \'s\'}', $out);
}

// Test: writeThroughReferenceToKnownItemOfArrayHoldingMixedKeepsItsType
namespace PsalmTest_reference_27 {
    /** @var array{x: int, y: mixed} */
    $a = ["x" => 1, "y" => 2];
    $r = &$a["x"];
    $r = "s";

    assertType('array{x: \'s\', y: mixed}', $a);
}

// Test: catchIntoReferenceToOffsetChangesArrayType
namespace PsalmTest_reference_28 {
    $a = ["x" => 1];
    $r = &$a["x"];
    try {
        throw new \Exception();
    } catch (\Exception $r) {}

    assertType('array{x: Exception}', $a);
}

// Test: variableAReferenceIsBoundToKeepsItsTypeWhenTheVariableIsReboundInALoop
// Requires PHP 8.0
namespace PsalmTest_reference_29 {
    /** @param mixed $value */
    function accessible($value): bool {
        return is_array($value) || $value instanceof \ArrayAccess;
    }

    /**
     * @param array<array-key, mixed> $array
     * @param list<string> $keys
     */
    function forget(array &$array, array $keys): void {
        $original = &$array;

        foreach ($keys as $key) {
            $array = &$original;
            assertType('array<array-key, mixed>', $array);

            $parts = explode(".", $key);

            while (count($parts) > 1) {
                $part = array_shift($parts);

                if (isset($array[$part]) && accessible($array[$part])) {
                    $array = &$array[$part];
                } else {
                    continue 2;
                }
            }

            assertType('array<array-key, mixed>', $original);
            unset($array[(string) array_shift($parts)]);
        }
    }

}

// Test: assignmentThroughAReferenceForgetsTheOffsetsOfTheReferencedArray
// Requires PHP 8.0
namespace PsalmTest_reference_30 {
    /** @param array<string, mixed> $a */
    function f(array $a, string $k): void {
        $r = &$a;
        if (is_int($a[$k])) {
            $r = [$k => "s"];
            $u = $a[$k];
            assertType('\'s\'', $u);
        }
    }

    final class O {
        public ?int $p = null;
    }

    function g(O $o, bool $c): void {
        $r = &$o;
        if ($o->p !== null) {
            if ($c) {
                $r = new O();
            }
            $t = $o->p;
            assertType('int|null', $t);
        }
    }

}

// Test: referenceToAnItemStaysBoundAfterAnIfAssertingOnTheArray
namespace PsalmTest_reference_31 {
    $a = rand(0, 1) ? ["x" => 1] : ["x" => 1, "y" => 2];
    $r = &$a["x"];

    if (isset($a["y"])) {
        echo 1;
    }

    $r = "s";

    assertType('\'s\'', $a['x']);
}

// Test: referenceToAnItemStaysBoundAfterAnElseifAssertingOnTheArray
namespace PsalmTest_reference_32 {
    $a = rand(0, 1) ? ["x" => 1] : ["x" => 1, "y" => 2];
    $r = &$a["x"];

    if (rand(0, 1)) {
        echo 1;
    } elseif (isset($a["y"])) {
        echo 2;
    }

    $r = "s";

    assertType('\'s\'', $a['x']);
}

// Test: referenceToAnItemStaysBoundAfterAnElseAssertingOnTheArray
namespace PsalmTest_reference_33 {
    $a = rand(0, 1) ? ["x" => 1] : ["x" => 1, "y" => 2];
    $r = &$a["x"];

    if (!isset($a["y"])) {
        echo 1;
    } else {
        echo 2;
    }

    $r = "s";

    assertType('\'s\'', $a['x']);
}

// Test: returnedReferenceAssignmentRespectsNamedVarAnnotation
// Requires PHP 8.0
namespace PsalmTest_reference_34 {
    function &getUnionReference(): int|string {
        /** @var string $value */
        static $value = 'text';
        return $value;
    }

    function useNarrowedReturnedReference(): void {
        /** @var string $reference */
        $reference = &getUnionReference();
        assertType('string', $reference);
        echo strlen($reference);
    }

}

// Test: referenceToOffsetOfPossiblyNullTypedArray
namespace PsalmTest_reference_35 {
    /** @return array<string, int>|null */
    function get(): ?array {
        return rand(0, 1) ? ["a" => 1] : null;
    }

    $a = get();
    $r = &$a["k"];

    assertType('array<string, int>', $a); // SKIP: PHPantom gives `array<string, int>|null`
    assertType('int|null', $r);
}

// Test: referenceToMissingKeyOfShape
namespace PsalmTest_reference_36 {
    $a = ["x" => 1];
    $r = &$a["y"];

    assertType('null', $r);
}

// Test: referenceToOptionalKeyIsCreatedAsNull
namespace PsalmTest_reference_37 {
    /** @return array{x?: int} */
    function get(): array {
        return rand(0, 1) ? ["x" => 1] : [];
    }

    $a = get();
    $r = &$a["x"];

    assertType('int|null', $r);
}

// Test: referenceToNestedOffsetOfPossiblyNullItem
namespace PsalmTest_reference_38 {
    /** @return array{k?: array{l: int}|null} */
    function get(): array {
        return [];
    }

    $a = get();
    $r = &$a["k"]["l"];

    assertType('int|null', $r);
}

// Test: referenceToDefinedKeyKeepsTheShape
namespace PsalmTest_reference_39 {
    $a = ["x" => 1];
    $r = &$a["x"];

    assertType('array{x: 1}', $a);
}

// Test: referenceToListItemKeepsTheList
namespace PsalmTest_reference_40 {
    /** @return list<int> */
    function get(): array {
        return [];
    }

    $l = get();
    $r = &$l[0];

    assertType('list<int>', $l);
}

// Test: referenceToOffsetOfPossiblyNullArrayInABranch
namespace PsalmTest_reference_41 {
    /** @return array<string, int>|null */
    function get(): ?array {
        return null;
    }

    $a = get();
    if (rand(0, 1)) {
        $r = &$a["k"];
    }

    assertType('array<string, int>|null', $a);
}

// Test: writeThroughAReferenceInAnIfIsCombinedAfterIt
namespace PsalmTest_reference_42 {
    $w = 1;
    $v = &$w;
    if (rand(0, 1)) {
        $v = "a";
    }

    assertType('\'a\'|1', $w);
}

// Test: writeAfterLoopLeavesArrayAssignedSinceUnchanged
namespace PsalmTest_reference_43 {
    /** @var list<string> */
    $keys = [];
    $x = 1;
    $out = [];
    foreach ($keys as $k) {
        $out[$k] = &$x;
    }
    $out = ["a" => 5];
    $x = "z";

    assertType('array{a: 5}', $out);
}

// Test: writeAfterLoopLeavesArrayUnsetAndAssignedSinceUnchanged
namespace PsalmTest_reference_44 {
    /** @var list<string> */
    $keys = [];
    $x = 1;
    $out = [];
    foreach ($keys as $k) {
        $out[$k] = &$x;
    }
    unset($out);
    $out = ["b" => 5];
    $x = "z";

    assertType('array{b: 5}', $out);
}

// Test: writeAfterLoopToVariableBoundToItemLeavesArrayAssignedSinceUnchanged
namespace PsalmTest_reference_45 {
    /** @var list<string> */
    $keys = [];
    $out = ["a" => 1];
    $r = 0;
    foreach ($keys as $_k) {
        $r = &$out["a"];
    }
    $out = ["a" => 7];
    /** @psalm-suppress ReferenceReusedFromConfusingScope */
    $r = "z";

    assertType('array{a: 7}', $out);
}

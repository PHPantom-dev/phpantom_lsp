<?php
// Source: Psalm DisjointArrayShapesTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: unionOfShapesIsKeptApart
namespace PsalmTest_disjoint_array_shapes_1 {
    /** @return array{a: int}|array{b: string} */
    function f(): array {
        return ["a" => 1];
    }

    $x = f();

    assertType('array{a: int}|array{b: string}', $x);
}

// Test: shapesBesideTheEmptyArrayAreKeptApart
namespace PsalmTest_disjoint_array_shapes_2 {
    /** @return array<never, never>|array{b: 1, t: "b"}|array{c: 1, t: "c"} */
    function g(): array { return []; }

    $y = g();

    assertType('array<never, never>|array{b: 1, t: \'b\'}|array{c: 1, t: \'c\'}', $y);
}

// Test: shapeBesideTheEmptyArrayIsKeptApart
namespace PsalmTest_disjoint_array_shapes_3 {
    /** @return array{a: int, b: string}|array{} */
    function g(): array { return []; }

    $y = g();

    assertType('array<never, never>|array{a: int, b: string}', $y);
}

// Test: shapeIsNotEmptyAfterTruthiness
namespace PsalmTest_disjoint_array_shapes_4 {
    /** @param array{a: int, b: string}|array{} $x */
    function f(array $x): string {
        if ($x) {
            assertType('array{a: int, b: string}', $x);
            return $x["b"] . $x["a"];
        }

        return "";
    }

}

// Test: shapeIsNotEmptyAfterComparisonsWithTheEmptyArray
namespace PsalmTest_disjoint_array_shapes_5 {
    /** @param array{a: int, b: string}|array{} $x */
    function f(array $x): void {
        if ($x !== []) {
            assertType('array{a: int, b: string}', $x);
        }
        if (count($x) > 0) {
            assertType('array{a: int, b: string}', $x);
        }
        if (!empty($x)) {
            assertType('array{a: int, b: string}', $x);
        }
        if ($x === []) {
            return;
        }
        assertType('array{a: int, b: string}', $x);
    }

}

// Test: keyOfAShapeBesideTheEmptyArrayPicksTheShape
namespace PsalmTest_disjoint_array_shapes_6 {
    /** @param array{a: int, b: string}|array{} $x */
    function f(array $x): void {
        if (isset($x["a"])) {
            assertType('array{a: int, b: string}', $x);
        } else {
            assertType('array<never, never>', $x);
        }
        if (array_key_exists("b", $x)) {
            assertType('array{a: int, b: string}', $x);
        }
    }

}

// Test: shapeBesideTheEmptyArrayIsInferredFromBranches
namespace PsalmTest_disjoint_array_shapes_7 {
    function f(bool $c): array {
        return $c ? ["a" => 1, "b" => "x"] : [];
    }

    $x = rand(0, 1) ? ["a" => 1, "b" => "x"] : [];

    assertType('array<never, never>|array{a: 1, b: \'x\'}', $x);
}

// Test: shapeThatMayBeEmptyHoldsTheEmptyArray
namespace PsalmTest_disjoint_array_shapes_8 {
    /** @return array{a?: int}|array{b: string}|array{} */
    function g(): array { return []; }

    $y = g();

    assertType('array{a?: int}|array{b: string}', $y);
}

// Test: emptyArrayAssignedFirstStaysBesideTheShapes
namespace PsalmTest_disjoint_array_shapes_9 {
    $x = [];
    if (rand(0, 1)) {
        $x = ["a" => 1, "b" => "x"];
    } elseif (rand(0, 1)) {
        $x = ["c" => true];
    }

    assertType('array<never, never>|array{a: 1, b: \'x\'}|array{c: true}', $x);
}

// Test: unionsOfShapesBesideTheEmptyArrayAreCombinedShapeByShape
namespace PsalmTest_disjoint_array_shapes_10 {
    /** @var array{a: int, b: string}|array{c: int, d: int}|array{} $x */
    $x = [];
    /** @var array{e: int, f: int}|array{c: int, d: int}|array{} $y */
    $y = [];
    $m = rand(0, 1) ? $x : $y;
    $l = [];
    $l[] = $x;

    assertType('array<never, never>|array{a: int, b: string}|array{c: int, d: int}|array{e: int, f: int}', $m);
    assertType('list{array<never, never>|array{a: int, b: string}|array{c: int, d: int}}', $l);
}

// Test: templateKeepsTheShapeBesideTheEmptyArray
namespace PsalmTest_disjoint_array_shapes_11 {
    /**
     * @template T
     * @param T $x
     * @return T
     */
    function id($x) { return $x; }

    /** @return array{a: int, b: string}|array{} */
    function g(): array { return []; }

    $y = id(g());

    assertType('array<never, never>|array{a: int, b: string}', $y);
}

// Test: templateInAShapeBesideTheEmptyArrayIsReplaced
namespace PsalmTest_disjoint_array_shapes_12 {
    /**
     * @template T
     * @param T $v
     * @return array{a: T, b: string}|array{}
     */
    function wrap($v): array {
        return rand(0, 1) ? ["a" => $v, "b" => "x"] : [];
    }

    $y = wrap(1);

    assertType('array<never, never>|array{a: 1, b: string}', $y);
}

// Test: shapeOfListKeysIsNotHeldByTheListOfThem
namespace PsalmTest_disjoint_array_shapes_13 {
    /** @return list{int, string}|array{0: int, 1: string}|array{a: bool} */
    function f(): array {
        return [1, "x"];
    }

    /** @return array{0: int, 1: string}|list{int, string}|array{a: bool} */
    function g(): array {
        return [1, "x"];
    }

    $x = f();
    $y = g();

    assertType('array{0: int, 1: string}|array{a: bool}', $x);
    assertType('array{0: int, 1: string}|array{a: bool}', $y);
}

// Test: branchesAssigningDifferentShapesAreKeptApart
namespace PsalmTest_disjoint_array_shapes_14 {
    $x = rand(0, 1) ? ["a" => 1] : ["b" => "x"];

    assertType('array{a: 1}|array{b: \'x\'}', $x);
}

// Test: shapesOfAFunctionTemplateAreKeptApart
namespace PsalmTest_disjoint_array_shapes_15 {
    /**
     * @template T
     * @param T $v
     * @return array{ok: true, value: T}|array{ok: false, error: string}
     */
    function wrap($v): array {
        return ["ok" => true, "value" => $v];
    }

    $r = wrap(5);
    $v = $r["ok"] ? $r["value"] : $r["error"];

    assertType('array{ok: true, value: 5}|array{ok: false, error: string}', $r); // Psalm says `array{error: string, ok: false}|array{ok: true, value: 5}`; the same shapes, in the order written
    assertType('5|string', $v);
}

// Test: shapesOfAClassTemplateAreKeptApart
// Requires PHP 8.0
namespace PsalmTest_disjoint_array_shapes_16 {
    /** @template T */
    final class Res {
        /** @param T $v */
        public function __construct(private $v) {}

        /** @return array{ok: true, value: T}|array{ok: false, error: string} */
        public function get(): array {
            return ["ok" => true, "value" => $this->v];
        }
    }

    /** @param Res<int> $res */
    function f(Res $res): int {
        $r = $res->get();
        assertType('array{ok: true, value: int}|array{ok: false, error: string}', $r);
        return $r["ok"] ? $r["value"] : 0;
    }

}

// Test: shapesOfATemplateOfAParentClassAreKeptApart
namespace PsalmTest_disjoint_array_shapes_17 {
    /** @template R */
    abstract class Base {
        /** @var R */
        public $res;

        /** @param R $res */
        public function __construct($res) {
            $this->res = $res;
        }

        /** @return R */
        public function get() {
            return $this->res;
        }
    }

    /**
     * @template T
     * @extends Base<array{ok: true, value: T}|array{ok: false, error: string}>
     */
    abstract class Child extends Base {}

    /** @extends Child<int> */
    final class IntChild extends Child {}

    /** @param Child<int> $c */
    function f(Child $c): int {
        $r = $c->get();
        assertType('array{ok: true, value: int}|array{ok: false, error: string}', $r);
        $p = $c->res;
        assertType('array{ok: true, value: int}|array{ok: false, error: string}', $p);
        return $r["ok"] ? $r["value"] : 0;
    }

    function g(IntChild $c): int {
        $r = $c->get();
        assertType('array{ok: true, value: int}|array{ok: false, error: string}', $r);
        return $r["ok"] ? $r["value"] : 0;
    }

}

// Test: shapesThatBecomeTheSameOnceTemplatesAreReplacedAreOneShape
namespace PsalmTest_disjoint_array_shapes_18 {
    /**
     * @template T
     * @param T $v
     * @return array{a: T, b: int}|array{a: int, b: T}
     */
    function f($v): array {
        return ["a" => $v, "b" => 1];
    }

    function i(): int {
        return 1;
    }

    $r = f(i());

    assertType('array{a: int, b: int}', $r);
}

// Test: templateIsInferredFromAUnionOfShapesPassedToAUnionOfShapes
namespace PsalmTest_disjoint_array_shapes_19 {
    /**
     * @template T
     * @param array{ok: true, value: T}|array{ok: false, error: string} $r
     * @return T|null
     */
    function unwrap(array $r) {
        return $r["ok"] ? $r["value"] : null;
    }

    /** @return array{ok: true, value: int}|array{ok: false, error: string} */
    function get(): array {
        return ["ok" => true, "value" => 1];
    }

    $a = unwrap(get());

    assertType('int|null', $a);
}

// Test: templateOfOneShapeIsNotInferredFromTheOtherShapesOfTheArgument
namespace PsalmTest_disjoint_array_shapes_20 {
    /**
     * @template T
     * @param array{k: "x", a: T}|array{k: "y", a: int} $x
     * @return T
     */
    function bound(array $x) {
        /** @var T */
        return $x["a"];
    }

    /** @return array{k: "x", a: string}|array{k: "y", a: int} */
    function get(): array {
        return ["k" => "x", "a" => "s"];
    }

    $t = bound(get());

    assertType('string', $t);
}

// Test: countedShapeWithOnlyOptionalKeysHasOneOfThem
namespace PsalmTest_disjoint_array_shapes_21 {
    /** @return array{a?: int, b?: string} */
    function f(): array {
        return [];
    }

    $x = f();
    $k = null;
    $n = null;
    if (count($x) > 0) {
        $k = array_key_first($x);
        $n = count($x);
    }

    assertType('\'a\'|\'b\'|null', $k);
}

// Test: exactCountOfTheRequiredKeysRemovesTheOptionalOnes
namespace PsalmTest_disjoint_array_shapes_22 {
    /** @return array{a: int, b?: int, c?: int} */
    function f(): array {
        return ["a" => 1];
    }

    $x = f();
    $y = null;
    if (count($x) === 1) {
        $y = $x;
    }

    assertType('array{a: int}|null', $y);
}

// Test: exactCountOfAListWithOptionalItemsRemovesTheItemsAfterIt
namespace PsalmTest_disjoint_array_shapes_23 {
    /** @return list{0: int, 1?: int, 2?: int} */
    function f(): array {
        return [1];
    }

    $x = f();
    $y = null;
    if (count($x) === 2) {
        $y = $x;
    }

    assertType('list{int, int}|null', $y);
}

// Test: exactCountPicksTheShapesWithThatManyItems
namespace PsalmTest_disjoint_array_shapes_24 {
    /** @return array{a: int}|array{b: int, c?: int}|array{d: int, e: int} */
    function f(): array {
        return ["a" => 1];
    }

    $x = f();
    $y = null;
    if (count($x) === 2) {
        $y = $x;
    }

    assertType('array{b: int, c: int}|array{d: int, e: int}|null', $y);
}

// Test: filteredListIsNonEmptyAfterNotEmpty
namespace PsalmTest_disjoint_array_shapes_25 {
    function maybeSomething(): ?int {
        return rand(0, 1) ? 234 : null;
    }

    $a = array_filter([maybeSomething(), maybeSomething()]);
    $m = null;
    if (!empty($a)) {
        $m = min($a);
    }

    assertType('int|null', $m);
}

// Test: writeToANewLiteralOffsetWritesItInEachShape
namespace PsalmTest_disjoint_array_shapes_26 {
    /** @return array{a: int}|array{b: string} */
    function f(): array {
        return ["a" => 1];
    }

    $x = f();
    $x["c"] = 1;

    assertType('array{a: int, c: 1}|array{b: string, c: 1}', $x);
}

// Test: shapesMadeTheSameByAWriteAreOneShape
namespace PsalmTest_disjoint_array_shapes_27 {
    /** @return array{t: "a", v: int}|array{t: "b", v: int} */
    function f(): array {
        return ["t" => "a", "v" => 1];
    }

    $x = f();
    $x["t"] = "c";

    assertType('array{t: \'c\', v: int}', $x);
}

// Test: writeToAnIntOffsetWritesItInEachList
namespace PsalmTest_disjoint_array_shapes_28 {
    /** @return list{int}|list{string, string} */
    function f(): array {
        return [1];
    }

    $x = f();
    $x[2] = "z";

    assertType('array{0: int, 2: \'z\'}|list{string, string, \'z\'}', $x);
}

// Test: writeToAnIntOffsetOfOneListAddsItToTheOthers
namespace PsalmTest_disjoint_array_shapes_29 {
    /** @return list{int}|list{string, string, string} */
    function f(): array {
        return [1];
    }

    $x = f();
    $x[1] = "z";

    assertType('list{int, \'z\'}|list{string, \'z\', string}', $x);
}

// Test: unsetOfALiteralOffsetRemovesItFromEachShape
namespace PsalmTest_disjoint_array_shapes_30 {
    /** @return array{a: int, c: int}|array{b: string, c: string} */
    function f(): array {
        return ["a" => 1, "c" => 1];
    }

    $x = f();
    unset($x["c"]);

    assertType('array{a: int}|array{b: string}', $x);
}

// Test: unsetOfALiteralOffsetOfAnItemKeepsItsShapesApart
namespace PsalmTest_disjoint_array_shapes_31 {
    /** @return array{a: int, c: int}|array{b: string, c: string} */
    function f(): array {
        return ["a" => 1, "c" => 1];
    }

    $x = ["k" => f()];
    unset($x["k"]["c"]);

    assertType('array{k: array{a: int}|array{b: string}}', $x);
}

// Test: arrayMergeOfAnUnpackedListOfKnownLengthMergesEachItem
namespace PsalmTest_disjoint_array_shapes_32 {
    /** @return list{array{b: int}, array{c: int}} */
    function f(): array {
        return [["b" => 1], ["c" => 1]];
    }

    $m = array_merge(...f());

    assertType('array{b: int, c: int}', $m);
}

// Test: plusAddsOnlyTheItemsPastTheEndOfEachList
namespace PsalmTest_disjoint_array_shapes_33 {
    /** @return list{"pipe", "r"}|list{"file", string, "w"} */
    function f(): array {
        return ["pipe", "r"];
    }

    $m = f() + [5, 6, 7, 8];

    assertType('array{0: \'file\', 1: string, 2: \'w\', 3: 8}|array{0: \'pipe\', 1: \'r\', 2: 7, 3: 8}', $m);
}

// Test: templateOfAUnionOfShapesIsStillInferredFromTheArgument
namespace PsalmTest_disjoint_array_shapes_34 {
    /**
     * @template T
     * @param array{type: "a", a: T}|array{type: "b", b: string} $x
     * @return T|null
     */
    function f(array $x) {
        return $x["type"] === "a" ? $x["a"] : null;
    }

    $r = f(["type" => "a", "a" => 1]);

    assertType('1|null', $r);
}

// Test: notIssetAsOneAlternativeKeepsTheShapeWithTheOffset
namespace PsalmTest_disjoint_array_shapes_35 {
    /** @return array{a: int, tag: 1}|array{b: string, tag: 2} */
    function f(): array {
        return ["b" => "", "tag" => 2];
    }

    $x = f();
    $y = null;
    if (!isset($x["a"]) || $x["a"] === 1) {
        $y = $x;
    }

    assertType('array{a: 1, tag: 1}|array{b: string, tag: 2}|null', $y);
}

// Test: negatedIssetAndComparisonKeepsTheShapeWithTheOffset
namespace PsalmTest_disjoint_array_shapes_36 {
    /** @return array{a: int, tag: 1}|array{b: string, tag: 2} */
    function f(): array {
        return ["b" => "", "tag" => 2];
    }

    $x = f();
    if (isset($x["a"]) && $x["a"] !== 1) {
        exit;
    }

    assertType('array{a: 1, tag: 1}|array{b: string, tag: 2}', $x);
}

// Test: keyDoesNotExistAsOneAlternativeKeepsTheShapeWithTheOffset
namespace PsalmTest_disjoint_array_shapes_37 {
    /** @return array{a: int, tag: 1}|array{b: string, tag: 2} */
    function f(): array {
        return ["b" => "", "tag" => 2];
    }

    $x = f();
    $y = null;
    if (!array_key_exists("a", $x) || $x["a"] === 1) {
        $y = $x;
    }

    assertType('array{a: 1, tag: 1}|array{b: string, tag: 2}|null', $y);
}

// Test: unionOfShapesReturnedByAClosureIsInParentheses
namespace PsalmTest_disjoint_array_shapes_38 {
    /** @return \Closure():(array{a: int}|array{b: string}) */
    function f(): \Closure {
        return static fn(): array => ["a" => 1];
    }

    $c = f();

    assertType('Closure():(array{a: int}|array{b: string})', $c);
}

// Test: itemsWrittenKeyByKeyInALoopAreOneShape
namespace PsalmTest_disjoint_array_shapes_39 {
    /** @var list<array{k: string, c: string, t: string, u: bool}> $rows */
    $rows = [];
    $ary = [];
    foreach ($rows as $row) {
        $ary[$row["k"]]["a"] = $row["c"];
        $ary[$row["k"]]["b"] = $row["u"];
        $ary[$row["k"]]["c"] = $row["t"];
    }

    foreach ($ary as $data) {
    }

    assertType('array<string, array{a: string, b: bool, c: string}>', $ary);
}

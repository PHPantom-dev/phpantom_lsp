<?php
// Source: Psalm TypeReconciliation/IssetTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: isset
namespace PsalmTest_type_reconciliation_isset_1 {
    $a = isset($b) ? $b : null;

    assertType('mixed|null', $a);
}

// Test: nullCoalesce
namespace PsalmTest_type_reconciliation_isset_2 {
    $a = $b ?? null;

    // PHPantom is more precise than Psalm here: `$b` is never assigned, so the coalesce always yields `null`.
    assertType('null', $a);
}

// Test: nullCoalesceWithGoodVariable
namespace PsalmTest_type_reconciliation_isset_3 {
    $b = rand(0, 10) > 5 ? "hello" : null;
    $a = $b ?? null;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"hello"|null', $a);
}

// Test: issetKeyedOffset
namespace PsalmTest_type_reconciliation_isset_4 {
    function getArray() : array {
        return [];
    }

    $foo = getArray();

    if (!isset($foo["a"])) {
        $foo["a"] = "hello";
    }

    // Psalm says `mixed|string`. Neither path leaves the entry `null`: one
    // passed `isset()` and the other wrote a string.
    assertType('mixed~null', $foo['a']);
}

// Test: nullCoalesceKeyedOffset
namespace PsalmTest_type_reconciliation_isset_5 {
    function getArray() : array {
        return [];
    }

    $foo = getArray();

    $foo["a"] = $foo["a"] ?? "hello";

    assertType('mixed|string', $foo['a']);
}

// Test: issetWithCalculatedKeyAndEqualComparison
namespace PsalmTest_type_reconciliation_isset_6 {
    /** @var array<string, string> $array */
    $array = [];

    function sameString(string $string): string {
        return $string;
    }

    if (isset($array[sameString("key")]) === false) {
        throw new \LogicException("No such key");
    }
    $value = $array[sameString("key")];

    assertType('string', $value);
}

// Test: offsetOfAnUnsealedShapeThatExistsWhereIssetIsFalseIsDefined
namespace PsalmTest_type_reconciliation_isset_7 {
    /** @var array{a: string, ...<array-key, mixed>} */
    $a = ['a' => 'x'];
    if (isset($a['b']) || !array_key_exists('b', $a)) {
        exit;
    }
    $b = $a['b'];

    assertType('array{a: string, b: null, ...<array-key, mixed>}', $a); // SKIP: PHPantom gives `array{a: string, b: mixed, ...}`
    assertType('null', $b);
}

// Test: negatedIssetAlternativeKeepsLiteralUnionKeys
namespace PsalmTest_type_reconciliation_isset_8 {
    /** @return array<string, int|string|null> */
    function getArray(): array {
        return [];
    }

    /** @return "first"|"second" */
    function getKey(): string {
        return "first";
    }

    $a = getArray();
    $key = getKey();

    if (isset($a[$key]) && !is_string($a[$key])) {
        throw new \LogicException();
    }

    assertType('array<string, int|null|string>', $a);
}

// Test: negatedIssetAlternativeKeepsRequiredOffset
namespace PsalmTest_type_reconciliation_isset_9 {
    /** @return array{k: int|string} */
    function getArray(): array {
        return ["k" => 1];
    }

    $a = getArray();

    if (isset($a["k"]) && is_int($a["k"])) {
        throw new \LogicException();
    }

    assertType('array{k: string}', $a);
}

// Test: negatedIssetKeepsNonNullableArrayValues
namespace PsalmTest_type_reconciliation_isset_10 {
    /** @return array<string, int> */
    function getArray(): array {
        return [];
    }

    $a = getArray();

    if (isset($a["k"])) {
        throw new \LogicException();
    }

    assertType('array<string, int>', $a);
}

// Test: negatedIssetKeepsListOffsets
namespace PsalmTest_type_reconciliation_isset_11 {
    /** @return list<int|string|null> */
    function getList(): array {
        return [];
    }

    $l = getList();

    if (isset($l[3]) && is_int($l[3])) {
        throw new \LogicException();
    }

    assertType('list<int|null|string>', $l);
}

// Test: negatedIssetKeepsNestedOffsets
namespace PsalmTest_type_reconciliation_isset_12 {
    /** @return array<string, array<string, mixed>> */
    function getArray(): array {
        return [];
    }

    $a = getArray();

    if (isset($a["x"]["k"]) && !is_string($a["x"]["k"])) {
        throw new \LogicException();
    }

    assertType('array<string, array<string, mixed>>', $a);
}

// Test: nullCoalesceOnAnyExpression
namespace PsalmTest_type_reconciliation_isset_13 {
    final class S {
        public const NOTHING = null;
    }

    /** @return int|null */
    function maybe() {
        return null;
    }

    $from_null = null ?? 1;
    $from_class_constant = S::NOTHING ?? 2;
    $from_operation = (rand(0, 1) ? maybe() : null) ?? 3;

    assertType('1', $from_null);
    assertType('2', $from_class_constant);
    assertType('int', $from_operation);
}

// Test: coalesceToNullComparedWithNullNarrowsTheCoalescedOffset
namespace PsalmTest_type_reconciliation_isset_14 {
    final class Item {
        public function getName(): string {
            return "x";
        }
    }

    /** @param array<string, Item> $data */
    function repeated(array $data): string {
        if (($data["item"] ?? null) !== null) {
            return ($data["item"] ?? null)->getName();
        }
        return "";
    }

    /** @param array<string, Item> $data */
    function negated(array $data): string {
        if (($data["item"] ?? null) === null) {
            return "";
        }
        return $data["item"]->getName();
    }

    /** @var array<string, Item> $data */
    $data = [];
    $item = ($data["item"] ?? null) !== null ? ($data["item"] ?? null) : new Item();

    assertType('Item', $item);
}

// Test: isTypeCheckOfACoalesceToNullNarrowsAPossiblyUndefinedVariable
namespace PsalmTest_type_reconciliation_isset_15 {
    /** @return int|string */
    function f() {
        return 1;
    }
    if (rand(0, 1)) {
        $a = f();
    }
    $string = is_string($a ?? null) ? $a : "";

    assertType('string', $string);
}

// Test: isStringCheckOfACoalesceToNullInALoopKeepsTheValueTypeOfTheArray
namespace PsalmTest_type_reconciliation_isset_16 {
    /** @return list<int> */
    function getValues(): array {
        return [1];
    }
    function getKey(): string {
        return "a";
    }
    $key = getKey();
    $attributes = [];
    foreach (getValues() as $_) {
        if (is_string($attributes[$key] ?? null)) {
            $previous = $attributes[$key];
            $attributes[$key] = $previous;
        } else {
            $attributes[$key] = "a";
        }
    }

    assertType('array<string, \'a\'>', $attributes);
}

// Test: isNullCheckOfACoalesceToNullIsNotIsset
namespace PsalmTest_type_reconciliation_isset_17 {
    /** @return int|string */
    function f() {
        return 1;
    }
    if (rand(0, 1)) {
        $a = f();
    }
    $value = is_null($a ?? null) ? 0 : $a;

    assertType('int|string', $value);
}

// Test: coalesceOfASetNonNullVariableIsTheVariable
namespace PsalmTest_type_reconciliation_isset_18 {
    function f(?int $i): ?int {
        return $i;
    }
    $i = f(1);
    $result = $i !== null ? ($i ?? "never") : 0;

    assertType('int', $result);
}

// Test: nullsafeCallCoalescedWithAFalsyValueKeepsTheReceiverNullableWhereItIsFalsy
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_isset_19 {
    final class A {
        public function m(): bool {
            return rand() > 0;
        }
    }

    function f(?A $a): void {
        if ($a?->m() ?? false) {
            assertType('A', $a);
        } else {
            assertType('A|null', $a);
        }

        if (!($a?->m() ?? false)) {
            assertType('A|null', $a);
        } else {
            assertType('A', $a); // SKIP: PHPantom gives `?A`
        }
    }

}

// Test: nullsafePropertyCoalescedWithAFalsyValueKeepsTheReceiverNullableWhereItIsFalsy
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_isset_20 {
    final class A {
        public bool $p = true;
    }

    function f(?A $a): void {
        if ($a?->p ?? false) {
            assertType('A', $a);
        } else {
            assertType('A|null', $a);
        }

        if (!($a?->p ?? false)) {
            assertType('A|null', $a);
        } else {
            assertType('A', $a); // SKIP: PHPantom gives `?A`
        }
    }

}

// Test: nullsafeCallCoalescedWithATruthyStringKeepsTheReceiverNullable
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_isset_21 {
    final class A {
        public function name(): string {
            return 'a';
        }
    }

    function f(?A $a): void {
        if ($a?->name() ?? 'x') {
            assertType('A|null', $a);
        } else {
            assertType('A|null', $a);
        }
    }

}

// Test: ternaryAfterIssetAndTypeCheckOfAnOffsetOfMixed
namespace PsalmTest_type_reconciliation_isset_22 {
    /** @var mixed $array */
    $array = json_decode("{}", true);

    $text = isset($array["text"]) && is_string($array["text"]) ? $array["text"] : "";
    $number = isset($array["n"]) && is_int($array["n"]) ? $array["n"] : 0;

    /** @var mixed $other */
    $other = [];
    $kept = isset($other["text"]) ? $other["text"] : "";

    assertType('string', $text);
    assertType('int', $number);
    assertType('\'\'|mixed', $kept); // SKIP: PHPantom gives `mixed~null`
}

// Test: coalesceOnAnEmptyArrayGivesTheDefault
namespace PsalmTest_type_reconciliation_isset_23 {
    $a = [];
    $b = $a["x"] ?? 5;

    assertType('5', $b);
}

// Test: coalesceAssignmentFillsAnEmptyArrayInALoop
namespace PsalmTest_type_reconciliation_isset_24 {
    /** @param list<string> $keys */
    function f(array $keys): void {
        $a = [];
        foreach ($keys as $k) {
            $a[$k] ??= 1;
        }
        assertType('array<string, 1>', $a);
    }

}

// Test: typeOfAnArrayAfterAnUnsetOfTheOffsetAnIssetChecked
namespace PsalmTest_type_reconciliation_isset_25 {
    /** @var non-empty-array<string, int> $data */
    $data = ["a" => 1];

    /** @var string $key */
    $key = "a";

    if (isset($data[$key])) {
        unset($data[$key]);
    }

    $after = $data;

    assertType('array<string, int>', $after);
}

// Test: issetOfSeveralVariablesDoesNotNarrowThemOutsideACondition
namespace PsalmTest_type_reconciliation_isset_26 {
    $b = rand(0, 1) ? 1 : null;
    $r = isset($b, $_GET[$b]);

    assertType('1|null', $b);
    assertType('bool', $r);
}

// Test: coalesceKeepsTheTypeOfTheArrayItReads
namespace PsalmTest_type_reconciliation_isset_27 {
    /** @return list<mixed> */
    function getList(): array {
        return [];
    }

    $l = getList();
    $x = $l[0]["w"] ?? false;
    $w = $l[0]["w"];

    assertType('list<mixed>', $l);
}

// Test: ternaryCombinesANarrowingWithAnAssignmentOfAnotherType
namespace PsalmTest_type_reconciliation_isset_28 {
    $a = rand(0, 1) ? null : 1;
    $a === null ? 0 : ($a = "s");

    assertType('\'s\'|null', $a);
}

// Test: issetTernaryKeepsTheTypeOfTheArrayItReads
namespace PsalmTest_type_reconciliation_isset_29 {
    /** @return list<mixed> */
    function getList(): array {
        return [];
    }

    $l = getList();
    $x = isset($l[0]["w"]) ? $l[0]["w"] : false;
    $w = $l[0]["w"];

    assertType('list<mixed>', $l);
}

// Test: issetAndTernaryKeepsTheTypeOfTheArrayItReads
namespace PsalmTest_type_reconciliation_isset_30 {
    /** @return list<mixed> */
    function getList(): array {
        return [];
    }

    $l = getList();
    $x = isset($l[0]["w"]) && $l[0]["w"] !== "" ? 1 : 2;
    $w = $l[0]["w"];

    assertType('list<mixed>', $l);
}

// Test: negatedIssetTernaryKeepsTheTypeOfTheArrayItReads
namespace PsalmTest_type_reconciliation_isset_31 {
    /** @return list<mixed> */
    function getList(): array {
        return [];
    }

    $l = getList();
    $x = !isset($l[0]["w"]) ? false : $l[0]["w"];
    $w = $l[0]["w"];

    assertType('list<mixed>', $l);
}

// Test: ternaryCombinesANarrowingWithAnAssignmentInTheOtherBranch
namespace PsalmTest_type_reconciliation_isset_32 {
    $a = rand(0, 1) ? null : 1;
    $a === null ? $a = 5 : $a;

    assertType('1|5', $a);
}

// Test: ternaryKeepsAnAssignmentOfItsCondition
namespace PsalmTest_type_reconciliation_isset_33 {
    $x = rand(0, 1) ? null : 1;
    $y = 1;
    $r = (isset($x) && ($y = "a")) ? 1 : 2;

    assertType('\'a\'|1', $y);
}

// Test: ternaryCombinesTheAssignmentsOfBothBranches
namespace PsalmTest_type_reconciliation_isset_34 {
    $a = 1;
    $b = 1;
    rand(0, 1) ? ($a = "x") : ($a = 2.0);
    $r = rand(0, 1) ? ($b = "x") : 0;

    assertType('\'x\'|float(2)', $a); // SKIP: PHPantom gives `"x"|2.0`
    assertType('\'x\'|1', $b);
}

// Test: variableAssignedInTheCallOnTheLeftOfACoalesceInALoopHasTheAssignedType
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_isset_35 {
    function f(int $n): ?int {
        return $n ?: null;
    }

    function whileCoalesce(): void {
        $x = "a";
        while (rand(0, 1)) {
            $r = f($x = 5) ?? 0;
            assertType('5', $x);
            echo $x, $r;
        }
    }

    function forCoalesce(): void {
        $x = "a";
        for ($i = 0; $i < 3; $i++) {
            $r = f($x = $i) ?? 0;

            echo $x, $r;
        }
    }

}

// Test: variableAssignedInTheCallOnTheLeftOfACoalesceLosesTheClausesOfItsOldValue
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_isset_36 {
    function g(?int $n): ?int {
        return $n === 0 ? null : $n;
    }

    function staleClause(?int $x, ?int $y): void {
        if ($x !== null || $y !== null) {
            $r = g($x = null) ?? 0;
            if ($y === null) {
                assertType('null', $x);
                echo $r;
            }
        }
    }

}

// Test: assignmentOnTheLeftOfACoalesce
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_isset_37 {
    function coalesceAssignment(?string $x, ?string $y): string {
        $r = ($x ??= $y) ?? "d";
        assertType('null|string', $x);
        return $r;
    }

    function assignment(?string $x, ?string $y): string {
        return ($x = $y) ?? "d";
    }

    function assignmentOfAnArray(?array $a, ?string $y): string {
        return ($a = ["k" => $y])["k"] ?? "d";
    }

    function coalesceAssignmentOrThrow(?string $x, ?string $y): string {
        ($x ??= $y) ?? throw new \Exception();
        return $x;
    }

}

// Test: objectAssignedInTheCallOnTheLeftOfACoalesceLosesTheTypesOfItsOldProperties
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_isset_38 {
    final class O {
        public ?int $p = null;
    }

    function g(O $o): ?int {
        return $o->p;
    }

    function objDesc(O $o, O $o2): void {
        $o->p = 5;
        $r = g($o = $o2) ?? 0;
        $p = $o->p;
        assertType('?int', $p);
        echo $p, $r;
    }

}

// Test: comparisonOfAnItemWithAUnionKeyKeepsTheTypesOfItemsOfOtherTypes
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_isset_39 {
    /**
     * @param array{a: int, b: string} $p
     * @param 'a'|'b' $key
     */
    function comparison(array $p, string $key): int {
        if ($p[$key] === $p[$key]) {
            assertType('array{a: int, b: string}', $p);
            return 1;
        }

        return 0;
    }

    /**
     * @param array{a: int, b: string} $p
     * @param 'a'|'b' $key
     */
    function issetOf(array $p, string $key): void {
        if (isset($p[$key])) {
            assertType('array{a: int, b: string}', $p);
        }
    }

    /**
     * @param array{a: int, b: string} $p
     * @param 'a'|'b' $key
     */
    function isInt(array $p, string $key): void {
        if (is_int($p[$key])) {
            assertType('array{a: int, b: string}', $p);
        }
    }

}

// Test: comparisonOfAnItemWithAUnionKeyKeepsTheOtherItemsDefined
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_isset_40 {
    /**
     * @param array{asd: int, qwe: int} $p
     * @param 'asd'|'qwe' $key
     */
    function comparison(array $p, string $key): int {
        if ($p[$key] < 0) {
            assertType('array{asd: int, qwe: int}', $p);
            return 1;
        }

        assertType('array{asd: int, qwe: int}', $p);
        return 0;
    }

    /**
     * @param array{asd: int, qwe: int} $p
     * @param list<'asd'|'qwe'> $keys
     */
    function loop(array $p, array $keys): int {
        $negatives = 0;
        foreach ($keys as $key) {
            if ($p[$key] < 0) {
                ++$negatives;
            }
        }

        return $negatives;
    }

    /**
     * @param array{asd?: int, qwe?: int} $p
     * @param 'asd'|'qwe' $key
     */
    function optional(array $p, string $key): void {
        if (isset($p[$key])) {
            assertType('array{asd?: int, qwe?: int}', $p);
        }
    }

}

// Test: issetOnListOffsetDefinesTheOffsetsBeforeIt
namespace PsalmTest_type_reconciliation_isset_41 {
    /**
     * @param list<int> $a
     * @param list<int|null> $b
     * @param list{0?: string, 1?: string, 2?: string} $c
     * @param list<object> $d
     * @param 1|2 $k
     */
    function f(array $a, array $b, array $c, array $d, int $k): void {
        if (isset($a[1])) {
            assertType('list{int, int, ...<int>}', $a);
        } else {
            assertType('list<int>', $a);
        }

        if (isset($b[1])) {
            assertType('list{int|null, int, ...<int|null>}', $b); // SKIP: PHPantom gives `list{int|null, int|null, ...<int|null>}`
        }

        if (isset($c[2])) {
            assertType('list{string, string, string}', $c); // SKIP: PHPantom gives `list{0?: string, 1?: string, 2: string}`
        }

        if (!empty($d[2])) {
            assertType('list{object, object, object, ...<object>}', $d);
        }

        if (isset($a[$k])) {
            assertType('list{0: int, 1: int, 2?: int, ...<int>}', $a); // SKIP: PHPantom gives `non-empty-list<int>`
        }

        if (isset($a[0])) {
            assertType('list{int, ...<int>}', $a);
        }
    }

}

// Test: nullsafeCallCoalescedWithAnEmptyStringOrAZeroKeepsTheReceiverNullableWhereItIsFalsy
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_isset_42 {
    final class A {
        public function name(): string {
            return 'a';
        }

        public function ratio(): float {
            return 0.5;
        }

        /** @return list<int> */
        public function items(): array {
            return [1];
        }
    }

    function emptyString(?A $a): void {
        if ($a?->name() ?? '') {
            assertType('A', $a); // SKIP: PHPantom gives `?A`
        } else {
            assertType('A|null', $a);
        }
    }

    function zeroString(?A $a): void {
        if ($a?->name() ?? '0') {
            assertType('A', $a); // SKIP: PHPantom gives `?A`
        } else {
            assertType('A|null', $a);
        }
    }

    function zeroFloat(?A $a): void {
        if ($a?->ratio() ?? 0.0) {
            assertType('A', $a); // SKIP: PHPantom gives `?A`
        } else {
            assertType('A|null', $a);
        }
    }

    function emptyArray(?A $a): void {
        if ($a?->items() ?? []) {
            assertType('A', $a); // SKIP: PHPantom gives `?A`
        } else {
            assertType('A|null', $a);
        }
    }

}

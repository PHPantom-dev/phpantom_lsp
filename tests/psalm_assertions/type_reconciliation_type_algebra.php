<?php
// Source: Psalm TypeReconciliation/TypeAlgebraTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: falsyStoredConditionNarrowsToItsNegation
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_1 {
    final class Node {}
    final class Leaf {}

    function takesNode(Node $n): void {}
    function takesLeaf(Leaf $l): void {}

    function earlyReturn(?Node $initial): void {
        $missing = $initial === null;
        if ($missing) {
            return;
        }
        takesNode($initial);
    }

    function negatedFlag(?Node $initial): void {
        $missing = $initial === null;
        if (!$missing) {
            takesNode($initial);
        }
    }

    function elseOfAnInstanceofFlag(Node|Leaf $n): void {
        $is_node = $n instanceof Node;
        if ($is_node) {
            takesNode($n);
        } else {
            takesLeaf($n);
        }
    }

    function orFlag(?Node $a, ?Node $b): void {
        $either = $a === null || $b === null;
        if ($either) {
            return;
        }
        takesNode($a);
        takesNode($b);
    }

    function andFlag(?Node $a, ?Node $b): void {
        $both = $a !== null && $b !== null;
        if (!$both) {
            assertType('Node|null', $a);
            return;
        }
        takesNode($a);
    }

}

// Test: notIdenticalKeepsNullOfBothOperandsWhereTheyDiffer
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_2 {
    function f(int|null $a, string|null $b): void {
        if ($a !== $b) {
            assertType('int|null', $a);
            assertType('null|string', $b);
        } else {
            assertType('int|null', $a); // SKIP: PHPantom gives `null`
            assertType('null|string', $b); // SKIP: PHPantom gives `null`
        }
    }

}

// Test: notIdenticalKeepsFalseOfBothOperandsWhereTheyDiffer
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_3 {
    function f(array|false $a, string|false $b): void {
        if ($a !== $b) {
            assertType('false|string', $b);
        }
    }

}

// Test: notIdenticalKeepsNullOfAScalarWhereTheyDiffer
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_4 {
    /**
     * @param 'int'|'string' $scalar
     * @param 'int'|'string'|null $other
     */
    function f($scalar, $other): void {
        if ($scalar !== $other) {
            assertType('\'int\'|\'string\'|null', $other);
        }
    }

}

// Test: assertionOfADocblockNotIdenticalIsNotNegated
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_5 {
    /** @psalm-assert-if-true !=string $x */
    function notStr(mixed $x): bool {
        return !is_string($x);
    }

    function g(int|string|null $x): void {
        if (!notStr($x)) {
            assertType('int|null|string', $x);
        }
    }

}

// Test: notIdenticalToAnArrayKeepsTheNonArrayOfTheOtherOperand
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_6 {
    /** @param bool|list<string> $skip */
    function k($skip): void {
        if (is_array($skip) && ['*'] !== $skip) {
        } else {
            assertType('bool|list{\'*\'}', $skip);
        }

        if (!is_array($skip) || ['*'] === $skip) {
            assertType('bool|list{\'*\'}', $skip);
        }
    }

}

// Test: notIdenticalKeepsTheArrayKeyOfAVariableComparedWithANullableString
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_7 {
    /** @param array-key $dir */
    function t($dir, ?string $skip): void {
        if ($dir !== $skip) {
            assertType('array-key', $dir);
        }
    }

}

// Test: notIdenticalOfAnOrChainGivesTheOperandsTheTypeOfTheComparedValues
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_8 {
    /** @param array<string, mixed> $metadata */
    function check(array $metadata, string $command): string {
        $version = $metadata["version"] ?? null;
        $metadataCommand = $metadata["command"] ?? null;
        $reason = $metadata["reason"] ?? null;

        if ($version !== 1 || $metadataCommand !== $command || $reason !== "OK") {
            throw new \Exception("unexpected");
        }

        assertType('1', $version);
        assertType('string', $metadataCommand);
        assertType('"OK"', $reason);
        return $metadataCommand;
    }

}

// Test: notIdenticalOfAFalsableValueKeepsTheNarrowingToFalse
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_9 {
    function eqFalse(string|false|null $a): string {
        if ($a === false) {

            return "no";
        }

        assertType('string|null', $a);
        return (string) $a;
    }

    function sameFalsable(string|false $a, string|false $b): string {
        if ($a !== $b) {
            return "different";
        }

        assertType('false|string', $a);
        return "same";
    }

}

// Test: notIdenticalToAStringVariableThenExitingGivesTheString
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_10 {
    /** @param mixed $b */
    function f(string $a, $b): string {
        if ($b !== $a) {
            throw new \Exception("not equal");
        }

        assertType('string', $b);

        return $b;
    }

}

// Test: notIdenticalWithTheTypedVariableOnTheLeftGivesTheString
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_11 {
    /** @param mixed $b */
    function f(string $a, $b): string {
        if ($a !== $b) {
            throw new \Exception("not equal");
        }

        assertType('string', $b);

        return $b;
    }

}

// Test: notIdenticalOfTwoUnionsKeepsTheUnion
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_12 {
    function f(int|string $a, int|string $b): int|string {
        if ($a !== $b) {
            return 0;
        }

        assertType('int|string', $a);
        assertType('int|string', $b);

        return $b;
    }

}

// Test: notIdenticalElseBranchOfAnUnrelatedPairIsUnchanged
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_type_algebra_13 {
    function f(string $a, string $b): string {
        if ($a !== $b) {
            return $a;
        }

        assertType('string', $b);

        return $b;
    }

}

// Test: isAAndItsNegationAreDifferentConditions
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_14 {
    final class A {}
    function f(object $a, ?int $b): void {
        if (!is_a($a, A::class) && $b === null) {
            return;
        }
        if (is_a($a, A::class)) {
            assertType('int|null', $b);
            echo "is_a";
        }
    }

}

// Test: isAIsStillTheNegationOfNotIsA
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_15 {
    final class A {}
    function f(object $a, ?int $b): void {
        if (is_a($a, A::class) && $b === null) {
            return;
        }
        if (is_a($a, A::class)) {
            assertType('int', $b);
            echo "is_a";
        }
    }

}

// Test: definedAndItsNegationAreDifferentConditions
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_16 {
    function f(?int $b): void {
        if (!defined("FOO") && $b === null) {
            return;
        }
        if (defined("FOO")) {
            assertType('int|null', $b);
            echo "defined";
        }
    }

}

// Test: definedIsStillTheNegationOfNotDefined
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_17 {
    function f(?int $b): void {
        if (defined("FOO") && $b === null) {
            return;
        }
        if (defined("FOO")) {
            assertType('int', $b);
            echo "defined";
        }
    }

}

// Test: notIssetIsNotItsOwnNegation
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_18 {
    /** @param array<string, int> $arr */
    function f(array $arr, bool $x, bool $y): void {
        if ((!isset($arr["k"]) || $x) && (!isset($arr["k"]) || $y) && ($x || $y)) {
            echo "if";
        } else {
            assertType('array<string, int>', $arr);
            echo "else";
        }
    }

}

// Test: inArrayOfAnotherArrayOfTheSameTypeIsADifferentCondition
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_19 {
    /**
     * @param list<string> $allowed
     * @param list<string> $other
     */
    function f(string $a, array $allowed, array $other, ?int $b): void {
        if (in_array($a, $allowed, true) && $b === null) {
            return;
        }
        if (in_array($a, $other, true)) {
            assertType('int|null', $b);
            echo "in";
        }
    }

}

// Test: comparisonWithAValueThatChangedIsForgotten
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_20 {
    final class C {
        public string $p = "";

        public function change(): void {
            $this->p = "other";
        }

        public function f(string $x, ?int $b): void {
            if ($x === $this->p || $b !== null) {
                $this->change();
                if ($x !== $this->p) {
                    assertType('int|null', $b);
                    echo 1;
                }
            }
        }
    }

    /** @param list<string> $arr */
    function inArray(string $a, array $arr, ?int $b): void {
        if (in_array($a, $arr, true) || $b !== null) {
            $arr[] = "q";
            if (!in_array($a, $arr, true)) {
                assertType('int|null', $b);
                echo 1;
            }
        }
    }

    function reassigned(string $x, string $y, string $z, ?int $b): void {
        if ($x === $y || $b !== null) {
            $y = $z;
            if ($x !== $y) {
                assertType('int|null', $b);
                echo 1;
            }
        }
    }

    function reassignedInABranch(string $x, string $y, ?int $b, bool $c): void {
        if ($x === $y || $b !== null) {
            if ($c) {
                $y = "a";
            }
            if ($x !== $y) {
                assertType('int|null', $b);
                echo 1;
            }
        }
    }

}

// Test: inArrayOfTheSameArrayIsTheSameCondition
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_21 {
    /** @param list<string> $allowed */
    function f(string $a, array $allowed, ?int $b): void {
        if (in_array($a, $allowed, true) && $b === null) {
            return;
        }
        if (in_array($a, $allowed, true)) {
            assertType('int', $b);
            echo "in";
        }
    }

}

// Test: identicalToOneOfTwoArraysOfDifferentShapesKeepsBoth
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_22 {
    /**
     * @param array{id: int} $row
     * @param array{error: string} $failure
     */
    function f(array $x, array $row, array $failure): void {
        if ($x === $row || $x === $failure) {
            assertType('array{error: string}|array{id: int}', $x);
            echo "identical";
        }
    }

}

// Test: notIdenticalToAnotherStringIsNotTheNegationOfIdentical
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_23 {
    function f(string $a, string $b, string $c, ?int $n): void {
        if ($a === $b && ($a !== $c || $n !== null)) {
            assertType('int|null', $n);
            echo "identical";
        }
    }

}

// Test: notIdenticalToAnotherCallIsNotTheNegationOfIdentical
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_24 {
    function getString(): string {
        return "";
    }
    function f(string $a, ?int $n): void {
        if ($a === getString() && ($a !== getString() || $n !== null)) {
            assertType('int|null', $n);
            echo "identical";
        }
    }

}

// Test: notLooselyEqualToAnotherObjectIsNotTheNegationOfLooselyEqual
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_25 {
    final class A {}
    function f(A $a, A $b, A $c, ?int $n): void {
        if ($a == $b && ($a != $c || $n !== null)) {
            assertType('int|null', $n);
            echo "equal";
        }
    }

}

// Test: longStringLiteralsSharingTheirStartAreNotEachOthersNegation
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_26 {
    const ONE = "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-one";
    const TWO = "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-two";
    function f(string $x, bool $y): void {
        if (($x === ONE || $x !== TWO) && $y) {
            echo "if";
        } else {
            assertType('bool', $y);
            echo "else";
        }
    }

}

// Test: assertedLongStringLiteralsSharingTheirStartAreNotEachOthersNegation
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_27 {
    /** @psalm-assert-if-true "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-one" $x */
    function isOne(string $x): bool {
        return $x === "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-one";
    }
    /** @psalm-assert-if-true "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-two" $x */
    function isTwo(string $x): bool {
        return $x === "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-two";
    }
    function f(string $x, ?int $b): void {
        if (isOne($x) || $b !== null) {
            if (!isTwo($x)) {
                assertType('int|null', $b);
                echo "not two";
            }
        }
    }

}

// Test: anAssertedLongStringLiteralIsTheNegationOfItself
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_28 {
    /** @psalm-assert-if-true "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-one" $x */
    function isOne(string $x): bool {
        return $x === "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-one";
    }
    /** @psalm-assert-if-true "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-two" $x */
    function isTwo(string $x): bool {
        return $x === "https://example.org/api/v2/organisations/acme/projects/psalm/reports/2026/quarterly/summary-two";
    }
    function f(string $x, ?int $b): void {
        if (isOne($x) || $b !== null) {
            if (!isOne($x)) {
                assertType('int', $b);
                echo "not one";
            }
        }
    }

}

// Test: anAssignedTypeCheckOrAnotherConditionDoesNotNarrow
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_29 {
    function f(mixed $x, bool $y): void {
        if (($ok = is_int($x)) || $y) {
            assertType('mixed', $x);
            echo $ok ? "yes" : "no";
        }
    }

}

// Test: theElseOfAnAndWithAnOperandThatAssertsNothingWhenFalseDoesNotNarrowTheOtherOperand
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_30 {
    function f(?int $userId, ?string $filter, string $name): void {
        if ($userId !== null && ($filter === null || !str_contains($name, $filter))) {
            echo "if";
        } else {
            assertType('int|null', $userId);
            if ($userId !== null) {
                assertType('string', $filter);
                echo "reached";
            }
        }
    }

}

// Test: anEarlyReturnOnAnOrWithAnOperandThatAssertsNothingWhenFalseStillNarrows
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_31 {
    function f(?string $filter, string $name): void {
        if ($filter === null || !str_contains($name, $filter)) {
            return;
        }
        assertType('string', $filter);
        echo $filter;
    }

}

// Test: theElseOfAConditionComparedToFalseDoesNotAssertWhatItsNegationLeftOut
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_32 {
    function f(?int $a, string $s, string $t): void {
        if (($a === null || !($s === $t)) === false) {
            echo "if";
        } else {
            assertType('int|null', $a);
            echo "else";
        }
    }

}

// Test: pastAnEarlyReturnOnAnOrComparedToFalseItsNonLiteralEqualityIsKept
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_33 {
    function f(?int $a, string $b, string $c): void {
        if (($a === null || $b === $c) === false) {
            return;
        }
        assertType('int|null', $a);
        echo "past";
    }

}

// Test: theElseOfAnOrWithANonLiteralEqualityStillNarrowsTheOtherOperand
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_34 {
    function f(?int $a, string $b, string $c): void {
        if ($a === null || $b === $c) {
            assertType('int|null', $a);
            echo "if";
        } else {
            assertType('int', $a);
            echo "else";
        }
    }

}

// Test: theNegationOfAConjunctionDoesNotDependOnTheOrderOfItsOperands
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_35 {
    function f(int|string|null $a, bool $x): void {
        if ((is_int($a) || is_string($a)) && (!is_int($a) || $x)) {
            echo "if";
        } else {
            assertType('int|null', $a);
            echo "else";
        }
    }

    function swapped(int|string|null $a, bool $x): void {
        if ((!is_int($a) || $x) && (is_int($a) || is_string($a))) {
            echo "if";
        } else {
            assertType('int|null', $a);
            echo "else";
        }
    }

}

// Test: longOrAndAndChainsNarrowLikeShortOnes
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_36 {
    function orChain(string $s): string {
        if ($s === "a" || $s === "b" || $s === "c" || $s === "d" || $s === "e" || $s === "f") {
            assertType('"a"|"b"|"c"|"d"|"e"|"f"', $s);
            return $s;
        }

        assertType('string', $s);
        return "";
    }

    function earlyReturnOnAnOrChain(?int $a, ?string $b, mixed $c): int {
        if ($a === null || $b === null || !is_string($c) || $c === "" || $a < 0 || $b === "x") {
            return 0;
        }


        assertType('string', $b);

        return $a;
    }

    function andChain(?int $a, ?string $b, mixed $c): int {
        if ($a !== null && $b !== null && is_string($c) && $c !== "" && $a >= 0 && $b !== "x") {


            return $a;
        }

        return 0;
    }

    function andInADeepOrChain(int|string|null $a, int|string|null $b): void {
        if ($a === 1 || $a === 2 || $a === 3 || $a === 4 || (is_string($a) && $b !== null) || $a === 5) {
            assertType('1|2|3|4|5|string', $a);
            echo "if";
        } else {
            echo "else";
        }
    }

    function elseifAfterAnOrChain(string $s): int {
        if ($s === "a") {
            return 1;
        } elseif ($s === "b" || $s === "c" || $s === "d" || $s === "e" || $s === "f") {
            assertType('"b"|"c"|"d"|"e"|"f"', $s);
            return 2;
        }

        return 3;
    }

}

// Test: anOrChainInALoopIsAnalysedWithTheTypesOfEachPass
namespace PsalmTest_type_reconciliation_type_algebra_37 {
    /** @param list<int> $list */
    function f(array $list): void {
        $x = null;
        $y = null;
        foreach ($list as $v) {
            if ($x === null || $y === null || $v === 1 || $v === 2 || $v === 3) {
                assertType('1|null', $x);
                echo "if";
            } else {
                assertType('1', $x);
                assertType('"y"', $y);
                echo "else";
            }
            $x = 1;
            if ($v > 5) {
                $y = "y";
            }
        }
    }

}

// Test: anOrChainOfASwitchInALoopIsAnalysedWithTheTypesOfEachPass
namespace PsalmTest_type_reconciliation_type_algebra_38 {
    /** @param list<int> $list */
    function f(array $list): void {
        $y = 1;
        foreach ($list as $v) {
            switch ($v) {
                default:
                    if ($v === $y || $v === 7 || $v === 8 || $v === 9) {
                        assertType('1|2|7|8|9', $v);
                        echo "a";
                    }
            }
            $y = 2;
        }
    }

}

// Test: longOrChainsExcludingLiteralsNarrowEachOperand
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_39 {
    /** @param "a"|"b"|"c"|"d"|"e"|"f"|"g" $s */
    function literals(string $s): void {
        if ($s === "a" || $s === "b" || $s === "c" || $s === "d" || $s === "e") {
            assertType('"a"|"b"|"c"|"d"|"e"', $s);
            echo "if";
        } else {
            assertType('"f"|"g"', $s);
            echo "else";
        }
    }

    /** @param 1|2|3|4|5|6 $i */
    function ints(int $i): void {
        if ($i === 1 || $i === 2 || $i === 3 || $i === 4 || $i === 5) {
            assertType('1|2|3|4|5', $i);
            echo "if";
        } else {
            assertType('6', $i);
            echo "else";
        }
    }

    /** @param "a"|"b"|"c"|"d"|"e"|"f"|"g" $s */
    function assignedInTheChain(string $s): void {
        if ($s === "a" || $s === "b" || ($t = $s) === "c" || $s === "d" || $t === "e") {
            echo "if";
        } else {
            assertType('"c"|"e"|"f"|"g"', $s); // SKIP: PHPantom gives `"e"|"f"|"g"`
            assertType('"d"|"f"|"g"', $t);
            echo "else";
        }
    }

    /**
     * @param "a"|"b"|"c"|"d"|"e"|"f"|"g" $s
     * @param "x"|"y"|"z" $o
     */
    function reassignedInTheChain(string $s, string $o): void {
        if ($s === "a" || $s === "b" || $s === "c" || ($s = $o) === "y" || $s === "z") {
            echo "if";
        } else {
            assertType('"x"', $s);
            echo "else";
        }
    }

    /** @param "a"|"b"|"c"|"d"|"e"|"f"|"g" $s */
    function withAnAnd(string $s, bool $b): void {
        if ($s === "a" || $s === "b" || ($s === "c" && $b) || $s === "d" || $s === "e") {
            echo "if";
        } else {
            assertType('"c"|"f"|"g"', $s);
            echo "else";
        }
    }

    /** @param "a"|"b"|"c"|"d"|"e"|"f"|"g" $s */
    function twoVariables(string $s, string $u): void {
        if ($s === "a" || $u === "a" || $s === "b" || $u === "b" || $s === "c" || $u === "c") {
            echo "if";
        } else {
            assertType('"d"|"e"|"f"|"g"', $s);
            echo "else";
        }
    }

    /** @param "a"|"b"|"c"|"d"|"e"|"f"|"g" $s */
    function byReference(string $s): void {
        $r = &$s;
        if ($s === "a" || $s === "b" || $s === "c" || $s === "d" || $s === "e") {
            echo "if";
        } else {
            assertType('"f"|"g"', $r);
            echo "else";
        }
    }

    /** @param list<"a"|"b"|"c"|"d"|"e"> $l */
    function inALoop(array $l): void {
        foreach ($l as $s) {
            while ($s === "a" || $s === "b" || $s === "c" || $s === "d") {
                $s = $s === "a" ? "e" : "a";
            }
            assertType('"e"', $s);
            echo $s;
        }
    }

}

// Test: anOrAssigningAVariableOnTheRightDoesNotAssertItsNewValueWhereTheLeftIsTrue
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_40 {
    function load(?int $x): ?int {
        return $x;
    }

    function f(?int $a, ?int $p): void {
        if ($a === null || ($a = load($p)) !== null) {
            assertType('int|null', $a);
            echo "if";
        }
    }

}

// Test: pastAnEarlyReturnOnAnOrAssigningAVariableOnTheRightItsNewValueIsNarrowed
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_41 {
    function load(?int $x): ?int {
        return $x;
    }

    function f(?int $a, ?int $p): void {
        if ($a === null || ($a = load($p)) === null) {
            return;
        }
        assertType('int', $a);
        echo $a;
    }

}

// Test: theElseOfAnAndWithAnOrTooComplexToCombineDoesNotNarrowTheOtherOperand
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_42 {
    function g(): bool {
        return rand(0, 1) === 1;
    }

    function f(?int $y): void {
        if ($y !== null
            && (
                (g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g())
                || (g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g())
                || (g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g())
                || (g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g() && g())
                || g()
            )
        ) {
            assertType('int', $y);
            echo "if";
        } else {
            assertType('int|null', $y);
            echo "else";
        }
    }

}

// Test: aDoWhileConditionWithTooManyPartlyNegatableClausesIsAnalyzed
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_type_algebra_43 {
    function f(
        ?int $q,
        bool $a,
        bool $b,
        bool $c,
        bool $d,
        bool $e,
        bool $f,
        bool $g,
        bool $h,
        string $name
    ): void {
        do {
            echo "body";
        } while ($q !== null
            && (($a && $b && $c && $d) || ($e && $f && $g && $h) || !trait_exists($name, false))
        );
        assertType('int|null', $q);
        echo "after";
    }

}

// Test: anIfConditionReassigningAVariableKeepsOnlyTheClausesOfItsNewValue
namespace PsalmTest_type_reconciliation_type_algebra_44 {
    function f(?int $min, ?int $other): void {
        $r = $other !== null;

        if ($r = $min !== null) {
            assertType('int', $min); // SKIP: PHPantom gives `?int`
            echo $min;
            assertType('int|null', $other);
            echo (int) $other;
        }
    }

}

// Test: anElseifConditionReassigningAVariableKeepsOnlyTheClausesOfItsNewValue
namespace PsalmTest_type_reconciliation_type_algebra_45 {
    function f(?int $min, ?int $other, bool $b): void {
        $r = $other !== null;

        if ($b) {
            echo 1;
        } elseif ($r = $min !== null) {
            assertType('int', $min); // SKIP: PHPantom gives `?int`
            echo $min;
            assertType('int|null', $other);
            echo (int) $other;
        }
    }

}

// Test: anIfConditionAssigningAVariableOnTheRightOfAnAndKeepsOnlyTheClausesOfItsNewValue
namespace PsalmTest_type_reconciliation_type_algebra_46 {
    function f(?int $min, ?int $other): void {
        $r = $other !== null;

        if (rand(0, 1) && ($r = $min !== null)) {
            assertType('int|null', $other);
            echo (int) $other;
        }
    }

}

// Test: theElseOfAnElseifAssigningOnTheRightOfAnOrHasNoClausesOfTheOldValue
namespace PsalmTest_type_reconciliation_type_algebra_47 {
    function load(?int $x): ?int {
        return $x;
    }

    function f(?int $a, ?int $p, bool $z): void {
        if ($z) {
        } elseif ($a === null || ($a = load($p))) {
        } else {
            assertType('0|null', $a);
            echo 1;
        }
    }

}

// Test: aWhileLoopAssigningOnTheRightOfAnOrIsLeftWithoutClausesOfTheOldValue
namespace PsalmTest_type_reconciliation_type_algebra_48 {
    function load(?int $x): ?int {
        return $x;
    }

    function f(?int $a, ?int $p): void {
        while ($a === null || ($a = load($p))) {
            return;
        }

        assertType('0|null', $a);
        echo 1;
    }

}

// Test: aWhileLoopAssigningOnTheRightOfAnAndIsLeftWhereEitherSideIsFalse
namespace PsalmTest_type_reconciliation_type_algebra_49 {
    function nextOrNull(int $v): ?int {
        return $v > 5 ? null : $v + 1;
    }

    function f(?int $a): void {
        while ($a !== null && ($a = nextOrNull($a)) !== null) {
            echo 1;
        }

        assertType('null', $a);
        echo 1;
    }

}

// Test: aDoWhileLoopAssigningOnTheRightOfAnAndIsLeftWhereTheLeftSideIsFalse
namespace PsalmTest_type_reconciliation_type_algebra_50 {
    function nextOrNull(int $v): ?int {
        return $v > 5 ? null : $v + 1;
    }

    function f(?int $a): void {
        do {
            echo 1;
        } while ($a !== null && ($a = nextOrNull($a)) === null);

        assertType('int|null', $a);
        echo 1;
    }

}

// Test: theDefaultOfASwitchTrueCaseAssigningOnTheRightOfAnAndIsWhereTheLeftSideIsFalse
namespace PsalmTest_type_reconciliation_type_algebra_51 {
    function nextOrNull(int $v): ?int {
        return $v > 5 ? null : $v + 1;
    }

    function f(?int $a): void {
        switch (true) {
            case $a !== null && ($a = nextOrNull($a)) === null:
                break;
            default:
                assertType('int|null', $a);
                echo 1;
        }
    }

}

// Test: aNegatedOrAssigningOnItsRightIsFalseWhereEitherSideIsTrue
namespace PsalmTest_type_reconciliation_type_algebra_52 {
    function load(int $x): ?int {
        return $x > 5 ? null : $x;
    }

    function f(?int $a): void {
        if (!($a === null || ($a = load(0)) === 0)) {
        } else {
            assertType('0|null', $a);
            echo 1;
        }
    }

}

// Test: anAndAssigningOnItsRightIdenticalToFalseIsWhereTheLeftSideIsFalse
namespace PsalmTest_type_reconciliation_type_algebra_53 {
    function nextOrNull(int $v): ?int {
        return $v > 5 ? null : $v + 1;
    }

    function f(?int $a): void {
        if (($a !== null && ($a = nextOrNull($a)) === null) === false) {
            assertType('int|null', $a);
            echo 1;
        }
    }

}

// Test: aFalsyAssertionOfAnAndAssigningOnItsRightHoldsWhereTheLeftSideIsFalse
namespace PsalmTest_type_reconciliation_type_algebra_54 {
    function nextOrNull(int $v): ?int {
        return $v > 5 ? null : $v + 1;
    }

    /**
     * @param mixed $v
     * @psalm-assert falsy $v
     */
    function assertFalsy($v): void {}

    function f(?int $a): void {
        assertFalsy($a !== null && ($a = nextOrNull($a)) === null);

        assertType('int|null', $a);
        echo 1;
    }

}

// Test: theElseAfterAnElseifReassigningAVariableHasNoNegatedClausesOfItsOldValue
namespace PsalmTest_type_reconciliation_type_algebra_55 {
    function load(): ?int {
        return null;
    }

    function f(?int $a): void {
        if ($a === null) {
        } elseif ($a = load()) {
        } else {
            assertType('0|null', $a);
            echo 1;
        }
    }

}

// Test: anArgumentPassedByValueOnTheRightOfAnAndKeepsWhatTheLeftSideTestedOfIt
namespace PsalmTest_type_reconciliation_type_algebra_56 {
    function positive(int $v): bool {
        return $v > 0;
    }

    function f(?int $x, array $a): void {
        if ($x !== null && positive($x)) {
            assertType('int', $x);
            echo 1;
        }

        if ($a !== [] && count($a) > 1) {

            echo 1;
        }
    }

}

// Test: theNegationOfAConditionPoppingAnArrayOnTheRightKeepsBothValues
namespace PsalmTest_type_reconciliation_type_algebra_57 {
    /** @param list<int> $a */
    function f(array $a): void {
        if ($a === [] || array_pop($a) === 0) {
            return;
        }

        assertType('list<int>', $a);
        echo 1;
    }

}

// Test: anAssertFunctionReassigningAParameterAssertsNothingOfItsArgumentFromThere
namespace PsalmTest_type_reconciliation_type_algebra_58 {
    function load(?int $x): ?int {
        return $x;
    }

    function assertLoaded(?int $a, ?int $p): void {
        if ($a === null && ($a = load($p)) === null) {
            throw new \Exception("null");
        }
    }

    function assertBoth(?int $a, ?int $p): void {
        if ($a === null) {
            throw new \Exception("null");
        }

        if (($a = load($p)) === null) {
            throw new \Exception("null");
        }
    }

    function f(?int $a, ?int $b, ?int $p): void {
        assertLoaded($a, $p);
        assertType('int|null', $a);
        echo 1;

        assertBoth($b, $p);
        assertType('int', $b); // SKIP: PHPantom gives `?int`
        echo 1;
    }

}

// Test: aDoubleNegationIsTheConditionItself
namespace PsalmTest_type_reconciliation_type_algebra_59 {
    function f(?int $a): void {
        if (!!$a) {
            echo 1;
        } else {
            assertType('0|null', $a);
            echo 1;
        }
    }

}

// Test: aFailedTraitExistsCheckWithoutAutoloadKeepsATraitString
namespace PsalmTest_type_reconciliation_type_algebra_60 {
    /** @param trait-string $t */
    function a(string $t): void {
        if (!trait_exists($t, false)) {
            assertType('trait-string', $t);
            echo $t;
        }
    }

}

// Test: aTraitExistsCheckWithoutAutoloadKeepsATraitStringAfterAnEarlyReturn
namespace PsalmTest_type_reconciliation_type_algebra_61 {
    /** @param trait-string $t */
    function b(string $t): void {
        if (trait_exists($t, false)) {
            return;
        }

        assertType('trait-string', $t);
        echo $t;
    }

}

// Test: anIfConditionAssigningAVariableHasNoClausesOfItsOldValueFromAnEnclosingIf
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_62 {
    final class A {}

    function loadNext(): ?A {
        return null;
    }

    function f(?A $a, ?A $b, bool $c): void {
        if ($a || $b) {
            if ($c && !($a = loadNext())) {
                assertType('A|null', $b);
                echo get_debug_type($b);
            }
        }
    }

}

// Test: twoClausesThatAreNotReconcilableAreBothKeptOfOneCondition
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_63 {
    function f(?string $a, ?string $b, string $haystack): void {
        if (($a === null || !str_contains($haystack, $a))
            && ($b === null || !str_contains($haystack, $b))
        ) {
            echo "if";
        } else {
            assertType('null|string', $b);
            echo get_debug_type($b);
        }
    }

}

// Test: simplifyingThreeClausesDoesNotMakeAUnitClauseOfAReducedOne
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_64 {
    function f(mixed $a, mixed $x, mixed $y): void {
        if ((is_int($a) || is_int($x) || is_int($y))
            && (!is_int($a) || is_int($x) || is_int($y))
            && (is_int($a) || !is_int($x) || is_int($y))
        ) {
            assertType('mixed', $y);
            echo get_debug_type($y);
        }
    }

}

// Test: aClauseIsNotTheResolventOfTwoClausesThatClashOnTwoVariables
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_65 {
    function f(mixed $a, mixed $b, mixed $x, mixed $y): void {
        if ((is_int($a) || is_int($b) || is_int($x))
            && (!is_int($a) || !is_int($b) || is_int($y))
            && (is_int($x) || is_int($y))
        ) {
            echo "if";
        } elseif (is_int($a)) {
            assertType('mixed', $b);
            echo get_debug_type($b);
        }
    }

}

// Test: twoClausesAreNotRedundantBecauseOfEachOther
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_66 {
    function f(?int $p, ?int $u, ?int $v): void {
        if (($v !== null || $p !== null)
            && ($v === null || $u !== null)
            && ($p !== null || $u !== null)
            && ($u === null || $v !== null)
        ) {
            echo "if";
        } else {
            if ($u === null) {
                assertType('int|null', $v);
                echo get_debug_type($v);
            }
        }
    }

}

// Test: aContradictionOfAConditionDoesNotNarrowTheOtherConjunctsInTheElse
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_67 {
    function f(?int $a, bool $b): void {
        /** @psalm-suppress TypeDoesNotContainType */
        if ($a === null && $a !== null && $b) {
            echo "unreachable";
        } else {
            assertType('bool', $b);
            echo var_export($b, true);
        }
    }

}

// Test: aContradictionAfterTheOtherConjunctsDoesNotNarrowThemInTheElse
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_68 {
    function f(?int $a, bool $b): void {
        /** @psalm-suppress TypeDoesNotContainNull */
        if ($b && $a !== null && $a === null) {
            echo "unreachable";
        } elseif ($a === null) {
            assertType('bool', $b);
            echo var_export($b, true);
        }
    }

}

// Test: aClauseThatIsNotReconcilableIsNotAParentOfAResolvent
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_69 {
    function f(?int $a, ?int $x, ?int $y, string $s, string $t): void {
        if (($a !== null || $x !== null || !($s === $t))
            && ($a === null || $y !== null)
            && ($x !== null || $y !== null)
        ) {
            echo "if";
        } else {
            assertType('int|null', $a);
            echo get_debug_type($a);
        }
    }

}

// Test: twoClausesAreNotRedundantBecauseOfEachOtherWhenTheLaterOneIsReduced
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_70 {
    function f(?int $p, ?int $u, ?int $v): void {
        if (($u === null || $v !== null)
            && ($v === null || $u !== null)
            && ($p !== null || $u !== null)
            && ($v !== null || $p !== null)
        ) {
            echo "if";
        } elseif ($u === null) {
            assertType('int|null', $v);
            echo get_debug_type($v);
        }
    }

}

// Test: aClauseThatIsNotReconcilableIsNotTheLaterParentOfAResolvent
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_71 {
    function f(?int $a, ?int $x, ?int $y, string $s, string $t): void {
        if (($a === null || $y !== null)
            && ($a !== null || $x !== null || !($s === $t))
            && ($x !== null || $y !== null)
        ) {
            echo "if";
        } else {
            assertType('int|null', $a);
            echo get_debug_type($a);
        }
    }

}

// Test: coalesceAssignmentInConditionNarrowsTheVariable
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_72 {
    function make(): ?object { return null; }

    function negated(?object $s): object {
        if (!($s ??= make())) {
            exit;
        }

        return $s;
    }

    function branches(?object $s): void {
        if ($s ??= make()) {
            assertType('object', $s);
        } else {
            assertType('null', $s);
        }
    }

    /** @param array{k?: object|null} $arr */
    function arrayItem(array $arr): object {
        if (!($arr['k'] ??= make())) {
            exit;
        }

        return $arr['k'];
    }

    final class Holder {
        private ?object $item = null;
        public ?self $child = null;

        public function item(): object {
            if (!($this->item ??= make())) {
                throw new \Exception();
            }

            return $this->item;
        }

        public function untracked(): void {
            if ($this->self()->child ??= null) {
                echo 1;
            }
        }

        public function self(): self {
            return $this;
        }
    }

}

// Test: coalesceAssignmentOnTheRightOfAndKeepsTheAssignmentAfterTheIf
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_73 {
    final class A {}

    function make(): ?A {
        return rand(0, 1) ? new A() : null;
    }

    /** @param list<string> $names */
    function export(array $names): void {
        $class = null;

        foreach ($names as $name) {
            if ($name === 'self' && $class ??= make()) {
                echo get_class($class);
            }
        }

        assertType('A|null', $class);
    }

}

// Test: coalesceAssignmentComparedWithNullNarrowsTheVariable
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_74 {
    function make(): ?object { return null; }

    function notIdentical(?string $x, ?string $y): void {
        if (null !== ($x ??= $y)) {
            assertType('string', $x);
        } else {
            assertType('null', $x);
        }
    }

    function identicalEarlyReturn(?string $x, ?string $y): string {
        if (($x ??= $y) === null) {
            assertType('null', $x);
            return '';
        }

        return $x;
    }

    function notEqual(?object $x): object {
        if (($x ??= make()) != null) {
            return $x;
        }

        throw new \Exception();
    }

    function inOr(?string $x, ?string $y): bool {
        return null === ($x ??= $y) || strlen($x) > 1;
    }

    function inAnd(?string $x, ?string $y): bool {
        return null !== ($x ??= $y) && strlen($x) > 1;
    }

    /** @param array{k?: object|null} $arr */
    function arrayItem(array $arr): object {
        if (null === ($arr['k'] ??= make())) {
            exit;
        }

        return $arr['k'];
    }

    final class Holder {
        private ?object $item = null;

        public function item(): object {
            if (null !== ($this->item ??= make())) {
                return $this->item;
            }

            throw new \Exception();
        }
    }

}

// Test: coalesceAssignmentComparedWithAValueNarrowsTheVariable
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_75 {
    function identical(?string $x, ?string $y): void {
        if ('a' === ($x ??= $y)) {
            assertType('\'a\'', $x);
        }
    }

    function typeCheck(int|string|null $x, ?string $y): void {
        if (is_string($x ??= $y)) {
            assertType('string', $x);
        }
    }

}

// Test: coalesceAssignmentComparedWithNullForgetsTheOldValue
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_76 {
    function f(?string $x, ?string $y, bool $b): string {
        if ($x !== null && $b) {
            echo $x;
        } elseif (null !== ($x ??= $y)) {
            return $x;
        }

        return '';
    }

    function g(?string $x, ?string $y): string {
        if (($x === null || $x === 'a') && null !== ($x ??= $y)) {
            assertType('string', $x);
            return $x;
        }

        return '';
    }

}

// Test: nullsafeCallFalsyResultDoesNotNarrowReceiver
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_77 {
    final class Box
    {
        public function get(): ?string { return null; }
        public function name(): string { return ''; }
    }

    function makeBox(): ?Box { return null; }

    function plain(?Box $box): void {
        if ($box?->get()) {
            assertType('Box', $box);
        } else {
            assertType('Box|null', $box);
        }
        assertType('Box|null', $box);
    }

    function negated(?Box $box): void {
        if (!$box?->get()) {
            assertType('Box|null', $box);
        } else {
            assertType('Box', $box);
        }
    }

    function assigned(?Box $box): void {
        if ($value = $box?->get()) {
            echo $value;
            assertType('Box', $box); // SKIP: PHPantom gives `?Box`
        } else {
            assertType('Box|null', $box);
        }
        assertType('Box|null', $box);
    }

    function elvis(?Box $box): string {
        return $box?->get() ?: $box?->name() ?? "";
    }

    function conjunction(?Box $box): void {
        if ($box?->get() && $box->name()) {
            echo 1;
        }
    }

    function untracked(): void {
        if (makeBox()?->get()) {
            echo 1;
        } else {
            echo 2;
        }
    }

}

// Test: nullsafeCallComparedToBoolLiteral
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_78 {
    final class Box
    {
        public function check(): bool { return (bool) rand(0, 1); }
        public function other(): bool { return (bool) rand(0, 1); }
    }
    function identicalFalse(?Box $box): void {
        if ($box?->check() === false) {
            assertType('Box', $box);
        } else {
            assertType('Box|null', $box);
        }
    }
    function identicalFalseLiteralOnLeft(?Box $box): void {
        if (false === $box?->check()) {
            assertType('Box', $box);
        }
    }
    function identicalTrue(?Box $box): void {
        if ($box?->check() === true) {
            assertType('Box', $box);
        } else {
            assertType('Box|null', $box);
        }
    }
    function notIdenticalFalse(?Box $box): void {
        if ($box?->check() !== false) {
            assertType('Box|null', $box);
        } else {
            assertType('Box', $box);
        }
    }
    function notIdenticalTrue(?Box $box): void {
        if ($box?->check() !== true) {
            assertType('Box|null', $box);
        } else {
            assertType('Box', $box);
        }
    }

}

// Test: variableReassignedOnTheRightOfAndKeepsItsNewNarrowing
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_type_algebra_79 {
    final class A
    {
        public function foo(): int { return rand(0, 1); }
        public function ofoo(): ?int { return rand(0, 1) ? 1 : null; }
    }
    function call(A $a): void {
        $r = $a->ofoo();
        if ($r !== null && ($r = $a->ofoo()) !== null) {
            assertType('int', $r);
        }
    }
    function truthyCall(A $a, ?int $s): void {
        $r = $s;
        if ($r && ($r = $a->ofoo())) {
        }
    }
    function nullsafeCall(?A $a, ?int $s): void {
        $r = $s;
        if ($r && ($r = $a?->foo())) {
        }
    }
    function nestedAnd(?A $a, ?int $s): void {
        $r = $s;
        if ($r && $a && ($r = $a->ofoo())) {
        }
    }
    function otherVariableStaysNarrowed(A $a, ?int $s): void {
        if ($s && ($r = $a->ofoo())) {
        }
    }

}

// Test: offsetKnownFromTheConditionIsForgottenWhenTheArrayIsReassignedAndThenAnOffsetIsWritten
namespace PsalmTest_type_reconciliation_type_algebra_80 {
    $a = ["test" => rand(0, 1) ? null : "x"];

    if ($a["test"] === null) {
        $a = ["test" => ""];
        $a["other"] = 1;
    }

    $var = $a["test"];

    assertType('\'\'|\'x\'', $var);
}

// Test: offsetKnownFromTheConditionIsForgottenWhenTheArrayIsReassignedAndThenUnioned
namespace PsalmTest_type_reconciliation_type_algebra_81 {
    $a = ["test" => rand(0, 1) ? null : "x"];

    if ($a["test"] === null) {
        $a = ["test" => ""];
        $a += ["other" => 1];
    }

    $var = $a["test"];

    assertType('\'\'|\'x\'', $var);
}

// Test: offsetReadWithAKeyTheRightSideOfAnArrayUnionAssignsIsNotKept
namespace PsalmTest_type_reconciliation_type_algebra_82 {
    /** @param array{1: int, 2: string} $a */
    function f(array $a): string {
        $k = 1;
        $_v = $a[$k];
        $a += [$k = 2];
        $w = $a[$k];
        assertType('string', $w);

        return $w;
    }

}

// Test: offsetKnownBeforeAnArrayUnionIsNotKeptWhenItsRightSideAssignsTheArray
namespace PsalmTest_type_reconciliation_type_algebra_83 {
    final class O {
        public ?int $p = null;
    }

    function f(O $o, O $o2): ?int {
        $a = ["o" => $o];

        if ($a["o"]->p === null) {
            return 0;
        }

        $a += ($a = ["o" => $o2]);
        $v = $a["o"]->p;
        assertType('int|null', $v);

        return $v;
    }

}

// Test: referenceToAnOffsetIsDetachedWhenEveryBranchReassignsTheArray
namespace PsalmTest_type_reconciliation_type_algebra_84 {
    $a = ["x" => 1];
    $r = &$a["x"];

    if (rand(0, 1)) {
        $a = ["x" => 2];
        $_v = $a["x"];
    } else {
        $a = ["x" => 3];
        $_v = $a["x"];
    }

    $s = $r;
    assertType('1', $s);

}

// Test: referenceToAnOffsetFollowsWhatEveryBranchWritesToIt
namespace PsalmTest_type_reconciliation_type_algebra_85 {
    $a = ["x" => 1];
    $r = &$a["x"];

    if (rand(0, 1)) {
        $a["x"] = 2;
    } else {
        $a["x"] = 3;
    }

    $s = $r;
    assertType('2|3', $s);

}

// Test: referenceToAnOffsetIsDetachedWhenOneBranchReassignsTheArray
namespace PsalmTest_type_reconciliation_type_algebra_86 {
    $a = ["x" => 1];
    $r = &$a["x"];

    if (rand(0, 1)) {
        $a = ["x" => 2];
        $_v = $a["x"];
    } else {
        $_v = $a["x"];
    }

    $s = $r;
    assertType('1', $s);

}

// Test: offsetBoundByReferenceIsDetachedWhenEveryBranchReassignsTheArray
namespace PsalmTest_type_reconciliation_type_algebra_87 {
    $y = 1;
    $a = [];
    $a["x"] = &$y;

    if (rand(0, 1)) {
        $a = ["x" => 2];
        $_v = $a["x"];
    } else {
        $a = ["x" => 3];
        $_v = $a["x"];
    }

    $s = $y;
    assertType('1', $s);

}

// Test: referenceToAnOffsetEveryBranchBindsAgainFollowsTheNewOffset
namespace PsalmTest_type_reconciliation_type_algebra_88 {
    $a = ["x" => 1];
    $r = &$a["x"];

    if (rand(0, 1)) {
        $a = ["x" => 2];
        $r = &$a["x"];
    } else {
        $a = ["x" => 3];
        $r = &$a["x"];
    }

    $a["x"] = 7;
    $s = $r;
    assertType('7', $s);

}

// Test: referenceToAPropertyIsDetachedWhenABranchReassignsTheObject
namespace PsalmTest_type_reconciliation_type_algebra_89 {
    final class O {
        public int $p = 1;
    }

    function f(O $o): void {
        $o->p = 1;
        $r = &$o->p;

        if (rand(0, 1)) {
            $o = new O();
            $o->p = 2;
        } else {
            $o->p = 3;
        }

        $s = $r;
        assertType('1|3', $s);
    }

}

// Test: offsetKnownFromTheConditionIsKeptWhenTheArrayIsOnlyUnioned
namespace PsalmTest_type_reconciliation_type_algebra_90 {
    $a = ["test" => rand(0, 1) ? null : "x"];

    if ($a["test"] === null) {
        $a += ["other" => 1];
    }

    $var = $a["test"];

    assertType('\'x\'|null', $var);
}

// Test: offsetKnownFromTheConditionIsForgottenWhenTheArrayIsReassigned
namespace PsalmTest_type_reconciliation_type_algebra_91 {
    $dummy = ["test" => ""];
    $a = ["test" => rand(0, 1) ? null : "x"];

    if ($a["test"] === null) {
        $a = $dummy;
    }

    $var = $a["test"];

    assertType('\'\'|\'x\'', $var);
}

// Test: offsetKnownFromTheConditionIsForgottenWhenTheArrayIsReassignedInAnElseIf
namespace PsalmTest_type_reconciliation_type_algebra_92 {
    $a = ["test" => rand(0, 1) ? null : "x"];

    if (rand(0, 1)) {
    } elseif ($a["test"] === null) {
        $a = ["test" => ""];
    }

    $var = $a["test"];

    assertType('\'\'|\'x\'|null', $var);
}

// Test: offsetKnownFromTheConditionIsForgottenWhenTheArrayIsReassignedInTheElse
namespace PsalmTest_type_reconciliation_type_algebra_93 {
    $a = ["test" => rand(0, 1) ? null : "x"];

    if ($a["test"] !== null) {
    } else {
        $a = ["test" => ""];
    }

    $var = $a["test"];

    assertType('\'\'|\'x\'', $var);
}

// Test: offsetKnownFromTheConditionIsForgottenWhenTheArrayIsReassignedInANestedIf
namespace PsalmTest_type_reconciliation_type_algebra_94 {
    $a = ["test" => rand(0, 1) ? null : "x"];

    if ($a["test"] === null) {
        if (rand(0, 1)) {
            $a = ["test" => ""];
        }
    }

    $var = $a["test"];

    assertType('\'\'|\'x\'|null', $var);
}

// Test: offsetKnownFromTheConditionIsForgottenWhenTheArrayIsReassignedInALoop
namespace PsalmTest_type_reconciliation_type_algebra_95 {
    /** @param list<int> $xs */
    function f(array $xs): string {
        $a = ["test" => rand(0, 1) ? null : "x"];

        if ($a["test"] === null) {
            foreach ($xs as $_) {
                $a = ["test" => ""];
            }
        }

        $var = $a["test"];
        assertType('""|"x"|null', $var);

        return (string) $var;
    }

}

// Test: arrayIsReplacedWhenTheConditionOnAnOffsetAlwaysHolds
namespace PsalmTest_type_reconciliation_type_algebra_96 {
    $dummy = ["test" => ""];

    $a = ["test" => null];

    if ($a["test"] === null) {
        $a = $dummy;
    }
    $var = $a["test"];

    assertType('array{test: \'\'}', $a);
    assertType('\'\'', $var);
}

// Test: offsetIsStillSetWhenTheConditionOnItAlwaysHolds
namespace PsalmTest_type_reconciliation_type_algebra_97 {
    /** @param array{test: null} $a */
    function f(array $a): void {
        if ($a["test"] === null) {
            echo "x";
        }
        assertType('array{test: null}', $a);
    }

}

// Test: offsetIsStillSetWhenTheConditionOnItNeverHolds
namespace PsalmTest_type_reconciliation_type_algebra_98 {
    /** @param array{test: int} $a */
    function f(array $a): void {
        if (is_string($a["test"])) {
            echo "x";
        }
        assertType('array{test: int}', $a);
    }

}

// Test: offsetIsWrittenWhenTheConditionOnItAlwaysHolds
namespace PsalmTest_type_reconciliation_type_algebra_99 {
    /** @param array{test: null} $a */
    function f(array $a): void {
        if ($a["test"] === null) {
            $a["test"] = "";
        }
        assertType('array{test: \'\'}', $a);
    }

}

// Test: nestedArrayIsReplacedWhenTheConditionOnItsOffsetAlwaysHolds
namespace PsalmTest_type_reconciliation_type_algebra_100 {
    /** @param array{x: array{test: null}, y: int} $a */
    function f(array $a): void {
        if ($a["x"]["test"] === null) {
            $a = ["x" => ["test" => ""], "y" => 1];
        }
        assertType('array{x: array{test: \'\'}, y: 1}', $a);
    }

}

// Test: listIsReplacedWhenTheConditionOnAnOffsetAlwaysHolds
namespace PsalmTest_type_reconciliation_type_algebra_101 {
    /** @param list{null, int} $a */
    function f(array $a): void {
        if ($a[0] === null) {
            $a = [1, 2];
        }
        assertType('list{1, 2}', $a);
    }

}

// Test: unsealedArrayIsReplacedWhenTheConditionOnAnOffsetAlwaysHolds
namespace PsalmTest_type_reconciliation_type_algebra_102 {
    /** @param array{test: null, ...<string, int>} $a */
    function f(array $a): void {
        if ($a["test"] === null) {
            $a = ["test" => ""];
        }
        assertType('array{test: \'\'}', $a);
    }

}

// Test: otherTypesOfAUnionAreKeptWhenTheArrayCannotBeTheValue
namespace PsalmTest_type_reconciliation_type_algebra_103 {
    /** @param array{test: null}|string $a */
    function f($a): void {
        if (is_array($a) && $a["test"] !== null) {
            assertType('never', $a);
            return;
        }
        assertType('array{test: null}|string', $a);
    }

}

// Test: coalescedOffsetOfAnArrayThatCannotBeIsTheDefault
namespace PsalmTest_type_reconciliation_type_algebra_104 {
    /** @param array{t: null} $a */
    function f(array $a): void {
        if ($a["t"] !== null) {
            $q = $a["o"] ?? "d";
            assertType('"d"', $q);
        }
    }

}

// Test: coalescedOffsetOfAVariableThatCannotBeIsTheDefault
namespace PsalmTest_type_reconciliation_type_algebra_105 {
    function f(): void {
        $a = null;

        if ($a !== null) {
            $q = $a["o"] ?? "d";
            assertType('"d"', $q);
        }
    }

}

// Test: listIsKeptWhenAnOffsetIsWrittenWhereItCannotBe
namespace PsalmTest_type_reconciliation_type_algebra_106 {
    /** @param list{null, int} $a */
    function f(array $a): void {
        if ($a[0] !== null) {
            $a[2] = 1;
        }
        assertType('list{null, int}', $a);
    }

}

// Test: arrayIsKeptWhenOffsetsAreWrittenWhereItCannotBe
namespace PsalmTest_type_reconciliation_type_algebra_107 {
    /** @param array{test: null} $a */
    function f(array $a): void {
        if ($a["test"] !== null) {
            $a["other"] = 1;
            $a["x"]["y"] = 2;
        }
        assertType('array{test: null}', $a);
    }

}

// Test: arrayIsKeptWhenAnOffsetOfAnItemIsWrittenWhereTheItemCannotBe
namespace PsalmTest_type_reconciliation_type_algebra_108 {
    /**
     * @param non-empty-array<int<0, max>, list{"", int}> $t
     * @param int<0, max> $i
     */
    function f(array $t, int $i): void {
        if ($t[$i][0] !== "") {
            $t[$i][0] = "g";
        }
        $item = $t[$i];

        // Psalm takes `$t[$i]` to be there. Where it is not, `$t[$i][0]` is
        // `null`, the check holds, and the write runs.
        assertType('array{""|"g", int}', $item);
    }

}

// Test: offsetOfAnEmptyArrayIsCreatedByAWriteToItsItem
namespace PsalmTest_type_reconciliation_type_algebra_109 {
    function f(): void {
        $a = [];
        if (isset($a["k"])) {}
        $a["k"]["y"] = 1;
        assertType('array{k: array{y: 1}}', $a);
    }

}

// Test: variableIsKeptWhenAnOffsetIsWrittenWhereItCannotBe
namespace PsalmTest_type_reconciliation_type_algebra_110 {
    /** @param array{x: int} $a */
    function f(array $a): void {
        if (!is_array($a)) {
            $a["y"] = 1;
        }
        assertType('array{x: int}', $a);
    }

}

// Test: offsetKnownFromTheConditionIsKeptWhenTheArrayIsNotReassigned
namespace PsalmTest_type_reconciliation_type_algebra_111 {
    $a = ["test" => rand(0, 1) ? null : "x"];

    if ($a["test"] === null) {
        $a["other"] = 1;
    }

    $var = $a["test"];

    assertType('\'x\'|null', $var);
}

<?php
// Source: Psalm TypeReconciliation/AssignmentInConditionalTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: assertVarRedefinedInOpWithOr
namespace PsalmTest_type_reconciliation_assignment_in_conditional_1 {
    class O {
        public function foo() : bool { return true; }
    }

    /** @var mixed */
    $value = $_GET["foo"];

    $a = !is_string($value) || (($value = rand(0, 1) ? new O : null) === null) || $value->foo();

    assertType('bool', $a);
}

// Test: variableAssignedInThePossiblySkippedOperandOfAnAndHasItsType
// Requires PHP 8.3
namespace PsalmTest_type_reconciliation_assignment_in_conditional_2 {
    function check(string $s): bool {
        return $s === "b";
    }

    $enabled = (bool) rand(0, 1);
    $matches = $enabled && check($captured = "b");

    assertType('\'b\'', $captured);
}

// Test: variableAssignedBeforeABreakInTheElseIsNotTypedByTheIf
namespace PsalmTest_type_reconciliation_assignment_in_conditional_3 {
    /** @return list<string> */
    function getList(): array {
        return [];
    }

    if (rand(0, 1)) {
        $found = 1;
    } else {
        foreach (getList() as $item) {
            $found = $item;
            break;
        }
    }

    $b = $found ?? null;

    assertType('1|null|string', $b);
}

// Test: assignmentInTheRightOperandOfAndInAnIfKeepsTheEarlierType
namespace PsalmTest_type_reconciliation_assignment_in_conditional_4 {
    function fetch(): ?float {
        return rand(0, 1) ? 1.5 : null;
    }

    function check(bool $enabled): void {
        $value = 0;
        if ($enabled && null !== ($value = fetch())) {
            echo "found";
        }

        assertType('0|float|null', $value);
    }

}

// Test: assignmentInTheRightOperandOfAndInAnIfIsNarrowedInTheBody
namespace PsalmTest_type_reconciliation_assignment_in_conditional_5 {
    function fetch(): ?float {
        return rand(0, 1) ? 1.5 : null;
    }

    function check(bool $enabled): void {
        $value = 0;
        if ($enabled && null !== ($value = fetch())) {
            assertType('float', $value);
        }
    }

}

// Test: definedInOrRHSOfElseIfWithoutElse
namespace PsalmTest_type_reconciliation_assignment_in_conditional_6 {
    function find(string $k): ?string {
        return $k === "" ? null : $k;
    }

    function f(string $k, bool $skip): string {
        if ($skip) {
            return "";
        } elseif ($k === "" || ($v = find($k)) === null) {
            return "";
        }

        assertType('string', $v);
        return $v;
    }

    function g(string $k, bool $skip): string {
        $v = null;
        if ($skip) {
            return "";
        } elseif ($k === "" || ($v = find($k)) === null) {
            return "";
        }

        assertType('string', $v);
        return $v;
    }

}

// Test: assignmentInRightOperandOfAndOfAnElseifOrALogicalAndKeepsThePreviousValueWhereTheLeftOneIsFalse
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_assignment_in_conditional_7 {
    function fresh(): ?string {
        return null;
    }

    function elseifBranch(bool $flag, ?string $name): void {
        if ($flag) {
            echo "flag";
        } elseif (null === $name && null !== ($name = fresh())) {
            echo "assigned";
        } else {
            assertType('null|string', $name);
            echo "else";
        }
    }

    function logicalAnd(?string $name): void {
        if (null === $name and null !== ($name = fresh())) {
            return;
        }

        assertType('null|string', $name);
        echo "after";
    }

}

// Test: assignmentInRightOperandOfAndKeepsThePreviousValueWhereTheLeftOneIsFalse
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_assignment_in_conditional_8 {
    function fresh(): ?string {
        return null;
    }

    function elseBranch(?string $name): void {
        if (null === $name && null !== $name = fresh()) {
            echo "assigned";
        } else {
            assertType('null|string', $name);
            echo "else";
        }
    }

    function afterIf(?string $name): void {
        if (null === $name && null !== $name = fresh()) {
            return;
        }

        assertType('null|string', $name);
        echo "after";
    }

    function ternary(?string $name): string {
        $result = null === $name && null !== ($name = fresh()) ? "assigned" : $name;
        assertType('null|string', $name);

        return (string) $result;
    }

}

// Test: variableAssignedInRightXorOperandIsSetInIf
namespace PsalmTest_type_reconciliation_assignment_in_conditional_9 {
    function f(?string $s, bool $c): void {
        if ($c xor ($t = $s) !== null) {
            assertType('string|null', $t);
            echo $t;
        }
    }

}

// Test: variableAssignedInXorOperandsIsSetInElseAndAfterIf
namespace PsalmTest_type_reconciliation_assignment_in_conditional_10 {
    function f(?string $s, ?int $i, bool $c): void {
        if ($c xor ($t = $s) !== null) {
        } else {
            assertType('string|null', $t);
        }

        if (($a = $s) === null xor ($b = $i) === null) {
        } elseif ($c xor ($u = $s) !== null) {
            assertType('string|null', $u);
        }

        assertType('string|null', $t);
        assertType('string|null', $a);
        assertType('int|null', $b);
    }

}

// Test: variableReassignedInXorOperandHasItsNewTypeInIf
namespace PsalmTest_type_reconciliation_assignment_in_conditional_11 {
    function f(?string $s, bool $c): void {
        $t = 1;

        if ($c xor ($t = $s) !== null) {
            assertType('string|null', $t);
        }

        assertType('string|null', $t);
    }

}

// Test: variablesAssignedInXorOperandsAreNotNarrowedAfterAnIfThatLeaves
namespace PsalmTest_type_reconciliation_assignment_in_conditional_12 {
    function f(?string $s, bool $c): void {
        if ($c xor ($t = $s) !== null) {
            return;
        }

        assertType('string|null', $t);
    }

    function g(?string $s, ?int $i): void {
        if (($a = $s) === null xor ($b = $i) === null) {
            return;
        }

        assertType('string|null', $a);
        assertType('int|null', $b);
    }

}

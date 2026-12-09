<?php
// Source: Psalm TypeReconciliation/RedundantConditionTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: ignoreIssueAndAssign
namespace PsalmTest_type_reconciliation_redundant_condition_1 {
    function foo(): \stdClass {
        return new \stdClass;
    }

    $b = null;

    foreach ([0, 1] as $i) {
        $a = foo();

        if (!empty($a)) {
            $b = $a;
        }
    }

    assertType('null|stdClass', $b);
}

// Test: notIdenticalToAVariableOfSeveralLiteralsDoesNotExcludeThem
namespace PsalmTest_type_reconciliation_redundant_condition_2 {
    /** @param 1|2|3|5 $old */
    function changeType(int $new, int $old): bool {
        if ($new === $old) {
            return true;
        }
        if (!in_array($new, [2, 3, 5], true)) {
            return false;
        }
        return true;
    }

    /** @param 1|2 $old */
    function same(int $new, int $old): int {
        if ($new !== $old) {
            return 0;
        }
        assertType('1|2', $new);
        return $new;
    }

}

// Test: longElseIfChainNarrowsToTheValuesLeft
namespace PsalmTest_type_reconciliation_redundant_condition_3 {
    function foo(int $i) : string {
        $s = ["a", "b", "c", "d", "e", "f"][abs($i) % 6];
        if ($s === "a") {
            return "1";
        } elseif ($s === "b") {
            return "2";
        } elseif ($s === "c") {
            return "3";
        } elseif ($s === "d") {
            return "4";
        }
        assertType('"e"|"f"', $s);
        return $s;
    }

    function bar(string $s) : string {
        if ($s === "a") {
            return "1";
        } elseif ($s === "b") {
            return "2";
        } elseif ($s === "c") {
            return "3";
        } elseif ($s === "d") {
            return "4";
        } elseif ($s !== "e") {
            return $s;
        }
        assertType('"e"', $s);
        return $s;
    }

}

// Test: propertyThatAPrivateMethodOfTheMethodCalledWritesHasItsDeclaredTypeAfterTheCall
namespace PsalmTest_type_reconciliation_redundant_condition_4 {
    final class Counter {
        public int $n = 1;

        public function resetIndirect(): void {
            $this->doReset();
        }

        private function doReset(): void {
            $this->n = 0;
        }
    }

    $c = new Counter();
    $c->n = 1;
    $c->resetIndirect();
    $n = $c->n;

    assertType('int', $n);
}

// Test: propertyOfAnObjectCastFromAnArrayThatACallWritesIsNotTheTypeItWasCreatedWith
namespace PsalmTest_type_reconciliation_redundant_condition_5 {
    function write(\stdClass $s): void {
        $s->r = "x";
    }

    function writeItem(\stdClass $s): void {
        $s->items[] = "x";
    }

    $s = (object) ["r" => [], "items" => [], "m" => 0];
    write($s);
    writeItem($s);
    $r = $s->r;
    $items = $s->items;
    $m = $s->m;

    assertType('mixed', $r);
    assertType('mixed', $items);
    assertType('0', $m); // SKIP: PHPantom gives no type
}

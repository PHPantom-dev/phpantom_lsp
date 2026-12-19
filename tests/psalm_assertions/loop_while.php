<?php
// Source: Psalm Loop/WhileTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: whileVar
namespace PsalmTest_loop_while_1 {
    $worked = false;

    while (rand(0,100) === 10) {
        $worked = true;
    }

    assertType('bool', $worked);
}

// Test: objectValueWithTwoTypes
namespace PsalmTest_loop_while_2 {
    class B {}
    class A {
        /** @var A|B */
        public $parent;

        public function __construct() {
            $this->parent = rand(0, 1) ? new A() : new B();
        }
    }

    function makeA(): A {
        return new A();
    }

    $a = makeA();

    while ($a instanceof A) {
        $a = $a->parent;
    }

    assertType('B', $a);
}

// Test: objectValueWithInstanceofProperty
namespace PsalmTest_loop_while_3 {
    class B {}
    class A {
        /** @var A|B */
        public $parent;

        public function __construct() {
            $this->parent = rand(0, 1) ? new A() : new B();
        }
    }

    function makeA(): A {
        return new A();
    }

    $a = makeA();

    while ($a->parent instanceof A) {
        $a = $a->parent;
    }

    $b = $a->parent;

    assertType('A', $a);
    assertType('A|B', $b);
}

// Test: objectValueNullable
namespace PsalmTest_loop_while_4 {
    class A {
        /** @var ?A */
        public $parent;

        public function __construct() {
            $this->parent = rand(0, 1) ? new A() : null;
        }
    }

    function makeA(): A {
        return new A();
    }

    $a = makeA();

    while ($a) {
        $a = $a->parent;
    }

    assertType('null', $a);
}

// Test: objectValueWithAnd
namespace PsalmTest_loop_while_5 {
    class A {
        /** @var ?A */
        public $parent;

        public function __construct() {
            $this->parent = rand(0, 1) ? new A() : null;
        }
    }

    function makeA(): A {
        return new A();
    }

    $a = makeA();

    while ($a && rand(0, 10) > 5) {
        $a = $a->parent;
    }

    assertType('A|null', $a);
}

// Test: whileTrueWithBreak
namespace PsalmTest_loop_while_6 {
    while (true) {
        $a = "hello";
        break;
    }
    while (1) {
        $b = 5;
        break;
    }

    // PHPantom is more precise than Psalm here: the single assignment
    // reaching each break keeps its literal value.
    assertType('\'hello\'', $a);
    assertType('5', $b);
}

// Test: whileWithNotEmptyCheck
namespace PsalmTest_loop_while_7 {
    class A {
      /** @var A|null */
      public $a;

      public function __construct() {
        $this->a = rand(0, 1) ? new A : null;
      }
    }

    function takesA(A $a): void {}

    $a = new A();
    while ($a) {
      takesA($a);
      $a = $a->a;
    };

    assertType('null', $a);
}

// Test: compoundAssignmentInTheConditionIsNarrowedByIt
namespace PsalmTest_loop_while_8 {
    $try = 8;
    while (($try += 1) < 10) {
        echo $try;
    }
    $afterLoop = $try;

    $s = (string) rand(0, 1);
    $concatenated = ($s .= "a") === "1a" ? $s : "other";

    assertType('10', $afterLoop);
    assertType('\'1a\'|\'other\'', $concatenated);
}

// Test: assignmentInsideACompoundAssignmentIsFollowedByTheLoop
namespace PsalmTest_loop_while_9 {
    $a = null;
    $b = null;
    $c = null;
    $s = "";
    while (rand(0, 1)) {
        $c = $b;
        $s .= ($b = $a) ? "x" : "y";
        $a = 1;
    }

    assertType('1|null', $c);
}

// Test: assignmentInsideTheOffsetOfAnIncrementIsFollowedByTheLoop
namespace PsalmTest_loop_while_10 {
    $a = null;
    $b = null;
    $c = null;
    $counts = [0, 0];
    while (rand(0, 1)) {
        $c = $b;
        $counts[($b = $a) ? 1 : 0]++;
        $a = 1;
    }

    assertType('1|null', $c);
}

// Test: variableAssignedInALoopOverARangeStartBelowTheEndIsDefined
namespace PsalmTest_loop_while_11 {
    $try = rand(0, 5);
    while (++$try < 10) {
        $name = "thing";
    }

    assertType('\'thing\'', $name);
}

// Test: whileChainOfPropertyAssignmentsCarriesTheTypeToTheFirstOne
// Requires PHP 8.0
namespace PsalmTest_loop_while_12 {
    final class P {
        public static int|string $first = 0;
        public static int|string $second = 0;

        public int|string $a = 0;
        public int|string $b = 0;
    }

    $p = new P();
    $p->a = 0;
    $p->b = 0;
    P::$first = 0;
    P::$second = 0;
    $c = 0;

    while (rand(0, 1)) {
        $z = 1;
        $p->a = $p->b;
        $p->b = $c;
        P::$first = P::$second;
        P::$second = $c;
        $c = "s";
    }

    $a = $p->a;
    $first = P::$first;

    assertType('\'s\'|0', $a);
    assertType('\'s\'|0', $first);
}

// Test: whileChainOfPropertiesNotInScopeBeforeTheLoopKeepsTheirDeclaredType
// Requires PHP 8.0
namespace PsalmTest_loop_while_13 {
    final class P {
        public static int|string $first = 0;
        public static int|string $second = 0;

        public int|string $a = 0;
        public int|string $b = 0;
    }

    function f(P $p): void {
        $c = 0;

        while (rand(0, 1)) {
            $p->a = $p->b;
            $p->b = $c;
            P::$first = P::$second;
            P::$second = $c;
            $c = "s";
        }

        $a = $p->a;
        $first = P::$first;
        assertType('int|string', $a);
        assertType('int|string', $first);
    }

}

// Test: whileVariableBoundByReferenceInTheConditionIsDefinedAfterTheLoop
namespace PsalmTest_loop_while_14 {
    /** @param array<string, ?int> $arr */
    function f(array $arr, string $k): void {
        while (($v = &$arr[$k]) !== null) {
            $arr[$k] = null;
        }
        assertType('null', $v);
    }

}

// Test: whileVariableBoundByReferenceInTheConditionOfALoopLeftByABreakIsDefinedAfterTheLoop
namespace PsalmTest_loop_while_15 {
    /** @param array<string, ?int> $arr */
    function f(array $arr, string $k): void {
        while (($v = &$arr[$k]) !== null) {
            if (rand(0, 1)) {
                break;
            }
            $arr[$k] = null;
        }
        assertType('int|null', $v);
    }

}

// Test: whileChainThroughAReferenceIsAnalysedUntilItReachesTheFirst
namespace PsalmTest_loop_while_16 {
    function f(): void {
        $a = 0;
        $b = 0;
        $c = 0;
        while (rand(0, 1)) {
            $z = 1;
            $a = $b;
            $r = &$c;
            $b = $r;
            $c = "s";
        }
        assertType('0|\'s\'', $a);
    }

}

// Test: whileChainNotStartingAtTheFirstAssignmentIsAnalysedUntilItReachesTheFirst
namespace PsalmTest_loop_while_17 {
    function f(): void {
        $a = 0;
        $b = 0;
        $c = 0;
        while (rand(0, 1)) {
            $z = 1;
            $a = $b;
            $b = $c;
            $c = "s";
        }
        assertType('0|\'s\'', $a);
    }

}

// Test: whileChainThroughACoalescingAssignmentIsAnalysedUntilItReachesTheFirst
namespace PsalmTest_loop_while_18 {
    function f(): void {
        $a = rand(0, 1) ? 0 : null;
        $b = 0;
        $c = 0;
        while (rand(0, 1)) {
            $a ??= $b;
            $b = $c;
            $c = "s";
        }
        assertType('0|\'s\'|null', $a);
    }

}

// Test: whileChainReadAfterAConditionalAssignmentIsAnalysedUntilItReachesTheFirst
namespace PsalmTest_loop_while_19 {
    function f(): void {
        $a = 0;
        $b = 0;
        $c = 0;
        while (rand(0, 1)) {
            if (rand(0, 1)) {
                $b = 1;
            }
            $a = $b;
            $b = $c;
            $c = "s";
        }
        assertType('0|1|\'s\'', $a);
    }

}

// Test: whileBodyStartingWithAForeachIsAnalysedUntilTheLastAssignmentReachesTheFirst
namespace PsalmTest_loop_while_20 {
    /** @param list<int> $arr */
    function f(array $arr): void {
        $a = 0;
        $b = 0;
        $c = 0;
        while (rand(0, 1)) {
            foreach ($arr as $_v) {}
            $a = $b;
            $b = $c;
            $c = "s";
        }
        assertType('0|\'s\'', $a);
    }

}

// Test: whileBodyStartingWithAStaticDeclarationIsAnalysedUntilTheLastAssignmentReachesTheFirst
namespace PsalmTest_loop_while_21 {
    /** @param list<int> $arr */
    function f(array $arr): void {
        $a = 0;
        $b = 0;
        $c = 0;
        while (rand(0, 1)) {
            static $s = 1;
            $a = $b;
            $b = $c;
            $c = "s";
        }
        assertType('0|\'s\'', $a);
    }

}

// Test: whileBodyStartingWithAReferenceAssignmentIsAnalysedUntilTheLastAssignmentReachesTheFirst
namespace PsalmTest_loop_while_22 {
    /** @param list<int> $arr */
    function f(array $arr): void {
        $a = 0;
        $b = 0;
        $c = 0;
        while (rand(0, 1)) {
            $r = &$arr[0];
            $a = $b;
            $b = $c;
            $c = "s";
        }
        assertType('0|\'s\'', $a);
    }

}

// Test: nestedWhileInnerLoopUnsettingAVariableOfTheOuterOne
namespace PsalmTest_loop_while_23 {
    function f(): ?int {
        $x = 1;
        while (rand(0, 1)) {
            while (rand(0, 1)) {
                if (rand(0, 1)) {
                    unset($x);
                } else {
                    $x = 2;
                }
            }
        }
        $y = $x ?? null;
        assertType('1|2|null', $y);
        return $y;
    }

}

// Test: nestedWhileInnerLoopWithABreak
namespace PsalmTest_loop_while_24 {
    function f(): array {
        $out = [];
        while (rand(0, 1)) {
            while (rand(0, 1)) {
                $v = rand(0, 1) ? "a" : 1;
                if (rand(0, 1)) {
                    break;
                }
                $out[] = $v;
            }
            $out[] = $v ?? null;
        }
        assertType('list<"a"|1|null>', $out);
        return $out;
    }

}

// Test: whileNotOfAnAssertingCallEvaluatedOnceNarrowsWhereTheLoopIsLeft
// Requires PHP 8.0
namespace PsalmTest_loop_while_25 {
    /** @psalm-assert-if-true int $x */
    function isFive(mixed $x): bool {
        return $x === 5;
    }

    function f(int|string $x): void {
        while (!isFive($x)) {
            echo "x";
        }
        assertType('int', $x);
    }

}

// Test: whileLiteralIntsAssignedInTheLoopAreNotWidened
namespace PsalmTest_loop_while_26 {
    function f(): int {
        $state = 0;
        while (rand(0, 1)) {
            if ($state === 0) {
                $state = 1;
            } elseif ($state === 1) {
                $state = 2;
            }
        }
        assertType('0|1|2', $state);
        return $state;
    }

}

// Test: whileTrueVariableIsWhatTheBreaksLeave
namespace PsalmTest_loop_while_27 {
    function continued(): void {
        while (true) {
            $x = rand(0, 1) ? "s" : null;
            if ($x === null) {
                continue;
            }
            if (rand(0, 1)) {
                break;
            }
        }
        assertType('"s"', $x);
    }

    function endOfTheBody(): void {
        while (true) {
            $x = 1.5;
            if (rand(0, 1)) {
                $x = 1;
                break;
            }
            $x = "s";
        }
        assertType('1', $x);
    }

    function breakOutOfASwitch(): void {
        while (true) {
            $x = rand(0, 1) ? "a" : 5;
            switch ($x) {
                case "a":
                    break;
                default:
                    break 2;
            }
        }
        assertType('5', $x);
    }

    function breakTwoOutOfAnInnerLoop(): void {
        while (true) {
            $x = "outer";
            foreach ([1, 2] as $v) {
                if ($v === 2) {
                    $x = $v;
                    break 2;
                }
            }
            if (rand(0, 1)) {
                continue;
            }
            $x = null;
            break;
        }
        // Psalm says `2|null`. PHPantom is more precise: the `foreach` over `[1, 2]` always
        // reaches 2 and leaves by `break 2`, so the code after it never runs.
        assertType('2', $x);
    }

}

// Test: whileTrueVariableDefinedBeforeTheLoopIsWhatTheBreaksLeave
namespace PsalmTest_loop_while_28 {
    function continued(): void {
        $x = 1;
        while (true) {
            $x = rand(0, 1) ? "s" : null;
            if ($x === null) {
                continue;
            }
            if (rand(0, 1)) {
                break;
            }
        }
        assertType('"s"', $x);
    }

    function narrowedBeforeTheBreak(): void {
        $x = rand(0, 1) ? null : 1;
        while (true) {
            if ($x !== null) {
                break;
            }
            $x = rand(0, 1) ? null : 2;
        }
        assertType('1|2', $x);
    }

    function unsetAtABreak(): void {
        $x = 1;
        while (true) {
            if (rand(0, 1)) {
                unset($x);
                break;
            }
            $x = 2;
            break;
        }
        if (isset($x)) {
            assertType('2', $x);
        }
    }

}

// Test: whileTrueBreakThroughAFinallyKeepsWhatTheFinallyAssigns
namespace PsalmTest_loop_while_29 {
    function finallyInTheLoop(): void {
        while (true) {
            try {
                $x = 1;
                break;
            } finally {
                $x = "f";
            }
        }
        // Psalm says `"f"|1`. PHPantom is more precise: the `finally` block runs on the way
        // out of the `break` and assigns last.
        assertType('"f"', $x);
    }

    function finallyAroundTheLoop(): void {
        try {
            while (true) {
                $x = rand(0, 1) ? "s" : null;
                if ($x === null) {
                    continue;
                }
                break;
            }
            assertType('"s"', $x);
        } finally {
            echo "done";
        }
    }

}

// Test: mixedConditionVariableOfAWhileLoopIsNotNonEmptyAfterIt
// Requires PHP 8.0
namespace PsalmTest_loop_while_30 {
    function check(mixed $w): void {
        $j = 0;
        while ($j < 3 && $w) {
            $j++;
        }

        $after = $w;
        assertType('mixed', $after);
    }

}

// Test: variableDefinedBeforeTheLoopAndAssignedInTheConditionHasWhatTheConditionLeaves
namespace PsalmTest_loop_while_31 {
    $result = 1;
    while ($result = random_int(0, 6)) {
        echo "again";
    }

    assertType('0', $result);
}

// Test: variableAssignedInACastConditionIsDefinedAfterTheLoop
namespace PsalmTest_loop_while_32 {
    $a = 1;
    while ((bool) ($a = random_int(0, 6))) {
        echo "again";
    }

    while ((bool) ($b = random_int(0, 6))) {
        echo "again";
    }

    assertType('0', $a);
    assertType('0', $b);
}

// Test: variableAssignedInANegatedWhileConditionIsWhatTheConditionLeavesOfItAfterTheLoop
// Requires PHP 8.2
namespace PsalmTest_loop_while_33 {
    /** @return Slot|false */
    function acquire() {
        return rand(0, 1) ? new Slot() : false;
    }

    final class Slot {
        public function use(): void {}
    }

    function nextLine(): string|false {
        return false;
    }

    while (!($slot = acquire())) {
        usleep(10);
    }

    $slot->use();

    while (($line = nextLine()) !== false) {
        echo $line;
    }

    while (!($other = acquire())) {
        if (rand(0, 1)) {
            break;
        }
    }

    assertType('Slot', $slot);
    assertType('Slot|false', $other);
}

// Test: variableAssignedInTheBodyOfALoopThatPreIncrementsAnInitialLiteral
namespace PsalmTest_loop_while_34 {
    $try = 0;
    while (++$try < 10) {
        $fname = "thing";
    }
    echo $fname;

    assertType('\'thing\'', $fname);
}

// Test: issetOfVariableUnsetAndReassignedInLoop
namespace PsalmTest_loop_while_35 {
    class A {
        public function noop(): void {
            echo 1;
        }
    }

    $a = new A();
    while (rand(0, 1)) {
        $a->noop();
        unset($a);
        $a = new A();
    }
    $b = $a;

    assertType('A', $b);
}

// Test: whileLoopNeverEnteredKeepsThePreLoopValues
namespace PsalmTest_loop_while_36 {
    $b = rand(0, 1) ? null : rand(0, 10);
    while ($b) {
        $b--;
    }

    assertType('0|null', $b);
}

// Test: whileLoopNeverEnteredKeepsThePreLoopFalsyStrings
namespace PsalmTest_loop_while_37 {
    function getString(): ?string {
        return rand(0, 1) ? null : (string) rand();
    }

    $s = getString();
    while ($s) {
        $s = null;
    }

    assertType('\'\'|\'0\'|null', $s);
}

// Test: whileLoopAlwaysEnteredGetsTheNegatedCondition
namespace PsalmTest_loop_while_38 {
    $a = null;
    while ($a === null) {
        $a = rand(0, 1) ? 1 : null;
    }

    assertType('1', $a);
}

// Test: whileWhoseConditionHoldsOnEntryRunsAtLeastOnce
// Requires PHP 8.0
namespace PsalmTest_loop_while_39 {
    final class Link {
        public function __construct(public Link|string $inner) {}
    }

    /** @param non-empty-list<Link> $links */
    function take(array $links): void {}

    function f(Link|string $value): void {
        if ($value instanceof Link) {
            $stack = [];
            while ($value instanceof Link) {
                $stack[] = $value;
                $value = $value->inner;
            }
            take($stack);
        }
    }

    function nullable(?int $x): void {
        if ($x !== null) {
            $seen = [];
            while ($x !== null) {
                $seen[] = $x;
                $x = rand(0, 1) ? null : $x + 1;
            }

        }
    }

    function bothOperandsHold(?int $x, ?int $y): void {
        if ($x !== null && $y !== null) {
            $seen = [];
            while ($x !== null && $y !== null) {
                $seen[] = $x;
                $x = rand(0, 1) ? null : $x + 1;
                $y = rand(0, 1) ? null : $y;
            }

        }
    }

    function oneOperandMayNotHold(Link|string $value, bool $flag): void {
        if ($value instanceof Link) {
            $stack = [];
            while ($flag && $value instanceof Link) {
                $stack[] = $value;
                $value = $value->inner;
            }
            assertType('list<Link>', $stack);
        }
    }

    function notEntered(Link|string $value): void {
        $stack = [];
        while ($value instanceof Link) {
            $stack[] = $value;
            $value = $value->inner;
        }
        assertType('list<Link>', $stack);
    }

}

// Test: whileWithACallInItsConditionMayNotRunEvenIfTheOtherOperandHolds
namespace PsalmTest_loop_while_40 {
    function foo(): bool {
        return (bool) rand(0, 1);
    }

    function f(?int $x): void {
        if ($x !== null) {
            $seen = [];
            while ($x !== null && foo()) {
                $seen[] = $x;
                $x = null;
            }
            assertType('list<int>', $seen);
        }
    }

}

// Test: whileThatAssignsInItsConditionMayNotRun
namespace PsalmTest_loop_while_41 {
    function next_val(): ?int {
        return rand(0, 1) ? 1 : null;
    }

    function f(?int $n): void {
        if ($n !== null) {
            $seen = [];
            while (($n = next_val()) !== null) {
                $seen[] = $n;
            }
            assertType('list<int>', $seen);
        }
    }

}

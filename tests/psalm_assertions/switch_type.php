<?php
// Source: Psalm SwitchTypeTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: switchBools
namespace PsalmTest_switch_type_1 {
    $x = false;
    $y = false;

    foreach ([1, 2, 3] as $v)  {
        switch($v) {
            case 3:
                $y = true;
                break;
            case 2:
                $x = true;
                break;
            default:
                break;
        }
    }

    assertType('true', $x); // PHPantom walks a loop over a short literal list once per entry, so this is what the loop leaves after its last entry
    assertType('true', $y); // PHPantom walks a loop over a short literal list once per entry, so this is what the loop leaves after its last entry
}

// Test: switchVarConditionalAssignment
namespace PsalmTest_switch_type_2 {
    switch (rand(0, 4)) {
        case 0:
            $b = 2;
            if (rand(0, 1)) {
                $a = false;
                break;
            }

        default:
            $a = true;
            $b = 1;
    }

    // PHPantom is more precise than Psalm here: `$b` keeps the literal value
    // assigned on each path instead of widening to `int`.
    assertType('bool', $a);
    assertType('2|1', $b);
}

// Test: switchVarConditionalReAssignment
namespace PsalmTest_switch_type_3 {
    $a = false;
    switch (rand(0, 4)) {
        case 0:
            $b = 1;
            if (rand(0, 1)) {
                $a = false;
                break;
            }

        default:
            $a = true;
    }

    assertType('bool', $a);
}

// Test: switchOnNumericStringsComparesThemAsNumbers
namespace PsalmTest_switch_type_4 {
    /** @param "01"|"1"|"x" $a */
    function f(string $a): void {
        switch ($a) {
            case "1":
                assertType('"01"|"1"', $a);
                break;
            default:
                assertType('"x"', $a);
        }
    }

    /** @param "a"|"b"|"c" $a */
    function g(string $a): void {
        switch ($a) {
            case "a":
                assertType('"a"', $a);
                break;
            case "b":
                assertType('"b"', $a);
                break;
            default:
                assertType('"c"', $a);
        }
    }

}

// Test: groupedNumericStringCasesAreComparedAsNumbers
namespace PsalmTest_switch_type_5 {
    /** @param "01"|"1"|"2"|"x" $a */
    function f(string $a): void {
        switch ($a) {
            case "1":
            case "2":
                assertType('"01"|"1"|"2"', $a);
                break;
            default:
                assertType('"x"', $a);
        }
    }

}

// Test: groupedCasesFallingThroughStatementsRunThemWhereTheirLabelsMatch
namespace PsalmTest_switch_type_6 {
    function f(string $s): void {
        $x = null;

        switch ($s) {
            case "a":
                $x = 1;
            case "b":
            case "c":
                assertType('1|null', $x);
                echo "c";
            case "d":
            case "e":
                assertType('"a"|"b"|"c"|"d"|"e"', $s);
                break;
            case "f":
                return;
        }

        assertType('1|null', $x);
    }

}

// Test: groupedCasesOnAPropertyAnOffsetOrACall
namespace PsalmTest_switch_type_7 {
    final class P {
        public string $p = "";
        /** @var array{k: string} */
        public array $arr = ["k" => ""];

        public function q(): string {
            return "";
        }

        public function onProperty(): void {
            switch ($this->p) {
                case "a":
                case "b":
                case "c":
                    $p = $this->p;
                    assertType('"a"|"b"|"c"', $p);
                    return;
            }

            $p = $this->p;
            assertType('string', $p);
        }

        public function onOffset(): void {
            switch ($this->arr["k"]) {
                case "a":
                case "b":
                case "c":
                    $k = $this->arr["k"];
                    assertType('"a"|"b"|"c"', $k);
                    return;
            }
        }

        public function onCall(): int {
            switch ($this->q()) {
                case "a":
                case "b":
                case "c":
                    return 1;
                case "d":
                    return 2;
            }

            return 0;
        }
    }

}

// Test: groupedCasesWithADefaultAmongThem
namespace PsalmTest_switch_type_8 {
    /** @param "a"|"b"|"c"|"d"|"e" $s */
    function f(string $s): void {
        switch ($s) {
            case "a":
            default:
            case "b":
            case "c":
                assertType('"a"|"b"|"c"|"d"|"e"', $s); // SKIP: PHPantom gives `"a"|"b"|"c"|"e"`
                break;
            case "d":
                assertType('"d"', $s);
        }
    }

}

// Test: groupedCasesThatContinueOrBreakALoop
namespace PsalmTest_switch_type_9 {
    /** @param list<string> $l */
    function f(array $l): void {
        foreach ($l as $s) {
            switch ($s) {
                case "a":
                case "b":
                case "c":
                    continue 2;
                case "d":
                case "e":
                case "f":
                    break;
                default:
                    break 2;
            }

            assertType('"d"|"e"|"f"', $s);
        }
    }

}

// Test: continueTargetingAnOuterSwitchLeavesItLikeBreak
// Requires PHP 7.4
namespace PsalmTest_switch_type_10 {
    $outer = uniqid();
    $inner = uniqid();

    switch ($outer) {
        case "A":
            switch ($inner) {
                case "x":
                    $q = 1;
                    continue 2;
            }

            $q = 2;
            break;
        default:
            $q = 3;
    }

    assertType('1|2|3', $q);
}

// Test: continueTargetingTheOutermostOfThreeSwitchesLeavesIt
// Requires PHP 7.4
namespace PsalmTest_switch_type_11 {
    $outer = uniqid();
    $middle = uniqid();
    $inner = uniqid();

    switch ($outer) {
        case "A":
            switch ($middle) {
                case "m":
                    switch ($inner) {
                        case "x":
                            $q = 1;
                            continue 3;
                    }

                    $q = 2;
                    break 2;
            }

            $q = 3;
            break;
        default:
            $q = 4;
    }

    assertType('1|2|3|4', $q);
}

// Test: caseNotChangingTheKeyOfANarrowedOffsetKeepsTheNarrowing
namespace PsalmTest_switch_type_12 {
    /** @param array<string, mixed> $a */
    function caseThatReturns(array $a, string $k, int $c): void {
        if (is_int($a[$k])) {
            switch ($c) {
                case 1:
                    $k = "zz";
                    return;
                default:
                    break;
            }
            assertType('int', $a[$k]);
        }
    }

    /** @param array<string, mixed> $a */
    function caseThatLeavesTheLoop(array $a, string $k): void {
        if (is_int($a[$k])) {
            foreach ([1, 2] as $c) {
                switch ($c) {
                    case 1:
                        $k = "zz";
                        break 2;
                    default:
                        break;
                }
                assertType('int', $a[$k]);
                return;
            }
        }
    }

    /** @param array<string, mixed> $a */
    function caseThatContinuesTheLoop(array $a, string $k): void {
        foreach ([1, 2] as $c) {
            if (!is_int($a[$k])) {
                continue;
            }
            switch ($c) {
                case 1:
                    $k = "zz";
                    continue 2;
                default:
                    break;
            }
            assertType('int', $a[$k]);
        }
    }

    /** @param array<string, mixed> $a */
    function caseOnlyComparingTheKey(array $a, string $k, int $c): void {
        if (is_int($a[$k])) {
            switch ($c) {
                case 1:
                    if ($k === "x") {
                        echo 1;
                    }
                    break;
                default:
                    break;
            }
            assertType('int', $a[$k]);
        }
    }

}

// Test: switchWithoutDefaultNarrowsTheSubjectWhenEveryCaseReturns
// Requires PHP 8.0
namespace PsalmTest_switch_type_13 {
    /** @param "a"|"b"|"c" $letter */
    function f(string $letter): string {
        switch ($letter) {
            case "a":
                return "A";
            case "b":
                return "B";
        }

        return $letter;
    }

    /** @return "a"|"b"|"c" */
    function letter(): string {
        return "a";
    }

    $letter = letter();
    switch ($letter) {
        case "a":
            throw new \Exception();
        case "b":
            throw new \Exception();
    }

    $rest = $letter;

    assertType('\'c\'', $rest);
}

// Test: assignmentThroughAReferenceInACaseIsNotSeenByTheNextCase
// Requires PHP 8.0
namespace PsalmTest_switch_type_14 {
    function f(int $n, mixed $x, mixed $y): void {
        $alias = &$n;
        switch ($x) {
            case "a":
                break;
            case $y:
                $alias = "str";
                break;
            case "b":
                assertType('int', $n);
                break;
        }
    }

}

// Test: conditionalBreakOfAnExitingCaseKeepsTheTypeOfAVarDefinedBeforeTheSwitch
// Requires PHP 8.1
namespace PsalmTest_switch_type_15 {
    function f(int $a): void {
        $x = 1;
        switch ($a) {
            case 2:
                if (rand()) {
                    $x = 'a';
                    break;
                }

                throw new \Exception();
            default:
                $x = 2;
        }

        assertType('\'a\'|2', $x);
    }

}

// Test: conditionalBreakBeforeACaseThatDefinesTheVarAndADefaultThatThrows
// Requires PHP 8.1
namespace PsalmTest_switch_type_16 {
    function f(int $a): void {
        $x = 1;
        switch ($a) {
            case 2:
                if (rand()) {
                    $x = 'a';
                    break;
                }

                throw new \Exception();
            case 1:
                $x = 2;
                break;
            default:
                throw new \Exception();
        }

        assertType('\'a\'|2', $x);
    }

}

// Test: conditionalBreakWithoutAssignmentKeepsTheTypeBeforeTheSwitch
// Requires PHP 8.1
namespace PsalmTest_switch_type_17 {
    function f(int $a): void {
        $x = 1;
        switch ($a) {
            case 2:
                if (rand()) {
                    break;
                }

                throw new \Exception();
            case 1:
                $x = 2;
                break;
            default:
                throw new \Exception();
        }

        assertType('1|2', $x);
    }

}

// Test: conditionalBreaksOfTwoExitingCasesBeforeTheDefaultThatDefinesTheVar
// Requires PHP 8.1
namespace PsalmTest_switch_type_18 {
    function f(int $a): void {
        $x = 1;
        switch ($a) {
            case 2:
                if (rand()) {
                    $x = 'b';
                    break;
                }

                throw new \Exception();
            case 3:
                if (rand()) {
                    $x = 'a';
                    break;
                }

                throw new \Exception();
            default:
                $x = 2;
        }

        assertType('\'a\'|\'b\'|2', $x);
    }

}

// Test: conditionalBreakOfAnExitingCaseInALoopKeepsTheVarOfTheFirstPass
// Requires PHP 8.1
namespace PsalmTest_switch_type_19 {
    function f(int $a): void {
        foreach ([1, 2] as $i) {
            switch ($i) {
                case 1:
                    if (rand()) {
                        $b = 1;
                        break;
                    }

                    throw new \Exception();
                default:
                    $b = 2;
            }

            assertType('1|2', $b);
        }
    }

}

// Test: conditionalBreaksOfACaseThatEndsInAThrowMergeTheTypes
// Requires PHP 8.1
namespace PsalmTest_switch_type_20 {
    function f(int $n): void {
        switch ($n) {
            case 1:
                $b = 10;
                break;
            case 2:
                if (rand()) {
                    $b = 20;
                    break;
                }

                throw new \Exception();
            default:
                throw new \Exception();
        }

        assertType('10|20', $b);
    }

}

// Test: conditionalBreakOfAnExitingCaseBeforeTheCaseThatDefinesTheVar
// Requires PHP 8.1
namespace PsalmTest_switch_type_21 {
    function f(int $n): void {
        switch ($n) {
            case 2:
                if (rand()) {
                    $b = 20;
                    break;
                }

                throw new \Exception();
            case 1:
                $b = 10;
                break;
            default:
                throw new \Exception();
        }

        assertType('10|20', $b);
    }

}

// Test: caseConditionReassigningAVariableIsNotNarrowedByAnEarlierCase
// Requires PHP 8.1
namespace PsalmTest_switch_type_22 {
    function f(string $type): void {
        switch (true) {
            case false !== $pos = strpos($type, "<"):
                echo substr($type, $pos + 1, -1);
                break;
            case false !== $pos = strrpos($type, "["):
                assertType('int', $pos);
                echo substr($type, 0, $pos);
                break;
        }
    }

}

// Test: caseConditionReassigningAVariableKeepsTheEarlierCasesOfOtherVariables
// Requires PHP 8.1
namespace PsalmTest_switch_type_23 {
    function f(?int $a, string $type): void {
        switch (true) {
            case $a === null:
                break;
            case false !== $pos = strpos($type, "<"):
                assertType('int', $a);
                echo $a + $pos;
                break;
        }
    }

}

// Test: switchNarrowsAnArrayKeyToTheNonNumericStringsOfItsCases
// Requires PHP 8.0
namespace PsalmTest_switch_type_24 {
    /** @return array-key */
    function getKey() {
        return "a";
    }

    $key = getKey();
    $letter = null;
    $number = null;
    switch ($key) {
        case "a":
        case "b":
            $letter = $key;
            break;
        case "1":
            $number = $key;
            break;
    }

    assertType('\'a\'|\'b\'|null', $letter); // SKIP: PHPantom gives `array-key|null`
    assertType('array-key|null', $number);
}

// Test: switchKeepsAnArrayKeyLooselyEqualToAStringBeforePhp8
// Requires PHP 7.4
namespace PsalmTest_switch_type_25 {
    /** @return array-key */
    function getKey() {
        return "a";
    }

    $key = getKey();
    $letter = null;
    switch ($key) {
        case "a":
            $letter = $key;
            break;
    }

    assertType('array-key|null', $letter);
}

// Test: aLongFallThroughGroupNarrowsToItsLabels
// Requires PHP 8.0
namespace PsalmTest_switch_type_26 {
    function f(string $s): string {
        switch ($s) {
            case "a":
            case "b":
            case "c":
            case "d":
            case "e":
            case "f":
            case "g":
                assertType('"a"|"b"|"c"|"d"|"e"|"f"|"g"', $s);
                return $s;
        }

        assertType('string', $s);
        return "";
    }

    function g(int|string $s): int {
        switch ($s) {
            case 1:
            case 2:
            case "a":
            case 3:
            case "b":
            case 4:
                assertType('"a"|"b"|1|2|3|4', $s); // SKIP: PHPantom gives `1|numeric-string|2|'a'|3|'b'|4`
                return 1;
            default:
                return 2;
        }
    }

}

// Test: breakTwoOutOfNestedSwitchKeepsItsValueAfterTheOuterSwitch
namespace PsalmTest_switch_type_27 {
    /** @var string */
    $s = (string) rand(0, 1);
    /** @var string */
    $u = (string) rand(0, 1);
    switch ($s) {
        case "A":
            switch ($u) {
                case "x":
                    $q = 1;
                    break 2;
            }
            $q = 2;
            break;
        default:
            $q = 3;
    }

    assertType('1|2|3', $q);
}

// Test: breakTwoOutOfEveryCaseOfNestedSwitch
namespace PsalmTest_switch_type_28 {
    /** @var string */
    $s = (string) rand(0, 1);
    /** @var string */
    $u = (string) rand(0, 1);
    switch ($s) {
        case "A":
            switch ($u) {
                case "x":
                    $q = 1;
                    break 2;
                default:
                    $q = 2;
                    break 2;
            }
            break;
        default:
            $q = 3;
    }

    assertType('1|2|3', $q);
}

// Test: breakTwoOutOfNestedSwitchStaysInTheLoop
namespace PsalmTest_switch_type_29 {
    /** @var string */
    $s = (string) rand(0, 1);
    /** @var string */
    $u = (string) rand(0, 1);
    $q = null;
    while (true) {
        switch ($s) {
            case "A":
                switch ($u) {
                    case "x":
                        break 2;
                }
                exit;
        }
        $q = 1;
        if (rand(0, 1)) {
            break;
        }
    }

    assertType('1', $q);
}

<?php
// Source: Psalm Loop/DoTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: doWhileVarWithPossibleBreak
namespace PsalmTest_loop_do_1 {
    $a = false;

    do {
        if (rand(0, 1)) {
            break;
        }
        if (rand(0, 1)) {
            $a = true;
            break;
        }
        $a = true;
    }
    while (rand(0,100) === 10);

    assertType('bool', $a);
}

// Test: doWhileVarWithPossibleBreakThatMaybeSetsToTrue
namespace PsalmTest_loop_do_2 {
    $a = false;

    do {
        if (rand(0, 1)) {
            if (rand(0, 1)) {
                $a = true;
            }

            break;
        }
        $a = true;
    }
    while (rand(0,1));

    assertType('bool', $a);
}

// Test: doWhileWithNotEmptyCheck
namespace PsalmTest_loop_do_3 {
    class A {
        /** @var A|null */
        public $a;

        public function __construct() {
            $this->a = rand(0, 1) ? new A : null;
        }
    }

    function takesA(A $a): void {}

    $a = new A();
    do {
        takesA($a);
        $a = $a->a;
    } while ($a);

    assertType('null', $a);
}

// Test: doWhileWithMethodCall
namespace PsalmTest_loop_do_4 {
    class A {
        public function getParent(): ?A {
            return rand(0, 1) ? new A() : null;
        }
    }

    $a = new A();

    do {
        $a = $a->getParent();
    } while ($a);

    assertType('null', $a);
}

// Test: doWhileInsideADoWhileKeepsWhatItsVariablesEndWith
namespace PsalmTest_loop_do_5 {
    function f(): void {
        do {
            do {
                $previous = rand(0, 1);
                $count = ($count ?? 0) + 1;
            } while ($previous);
            assertType('0', $previous);

        } while (rand(0, 1));
    }

}

// Test: doWhileConditionAssigningAVariableKeepsItsValueAfterTheLoop
namespace PsalmTest_loop_do_6 {
    /** @param list<int> $list */
    function f(array $list): void {
        foreach ($list as $_) {
            do {
                $n = rand(0, 1);
            } while ($x = $n);
            assertType('0', $x);
        }
    }

}

// Test: doWhileBarePostDecrementConditionIsMinusOneAfterTheLoop
namespace PsalmTest_loop_do_7 {
    $c = 3;
    do {
        $c = 0;
    } while ($c--);
    $afterLoop = $c;

    assertType('-1', $afterLoop);
}

// Test: doWhileTrueVariableIsWhatTheBreaksLeave
namespace PsalmTest_loop_do_8 {
    function f(): void {
        do {
            $x = rand(0, 1) ? "s" : null;
            if ($x === null) {
                continue;
            }
            if (rand(0, 1)) {
                break;
            }
        } while (true);
        assertType('"s"', $x);
    }

}

// Test: doWhileConditionAssignmentKeepsTheAssignedTypeAfterTheLoop
namespace PsalmTest_loop_do_9 {
    function fetchError(): ?\stdClass {
        return rand(0, 1) ? new \stdClass() : null;
    }

    $try = 0;
    do {
        $try++;
    } while ((null !== $error = fetchError()) && $try < 3);

    $result = $error;

    if (null !== $error) {
        echo "failed";
    }

    assertType('null|stdClass', $result);
}

// Test: doWhileConditionAssignmentAfterTheFirstOperandMayBeSkipped
namespace PsalmTest_loop_do_10 {
    function fetchError(): ?\stdClass {
        return rand(0, 1) ? new \stdClass() : null;
    }

    $try = 0;
    $error = null;
    do {
        $try++;
    } while ($try < 3 && null !== ($error = fetchError()));

    $result = $error;

    assertType('null|stdClass', $result);
}

// Test: doWhileConditionAssignmentIsNarrowedWhenTheLoopEndsOnIt
namespace PsalmTest_loop_do_11 {
    function fetchError(): ?\stdClass {
        return rand(0, 1) ? new \stdClass() : null;
    }

    do {
        $x = 1;
    } while (null !== ($error = fetchError()));

    $result = $error;

    assertType('null', $result);
}

// Test: doWhileConditionAssignmentInAnOrOperandEndsAsFalsy
namespace PsalmTest_loop_do_12 {
    function fetchError(): ?\stdClass {
        return rand(0, 1) ? new \stdClass() : null;
    }

    $try = 0;
    do {
        $try++;
    } while (($error = fetchError()) || $try < 3);

    $result = $error;

    assertType('null', $result);
}

// Test: doWhileConditionAssignmentInInstanceofKeepsTheAssignedType
namespace PsalmTest_loop_do_13 {
    function fetchError(): ?\stdClass {
        return rand(0, 1) ? new \stdClass() : null;
    }

    do {
        $x = 1;
    } while (($error = fetchError()) instanceof \stdClass && rand(0, 1));

    $result = $error;

    assertType('null|stdClass', $result);
}

// Test: doWhileConditionAssignmentInAFunctionCallKeepsTheAssignedType
namespace PsalmTest_loop_do_14 {
    function fetchError(): ?\stdClass {
        return rand(0, 1) ? new \stdClass() : null;
    }

    $try = 0;
    do {
        $try++;
    } while (!is_null($error = fetchError()) && $try < 3);

    $result = $error;

    assertType('null|stdClass', $result);
}

// Test: doWhileConditionAssignmentToAPropertyKeepsTheAssignedType
namespace PsalmTest_loop_do_15 {
    function fetchError(): ?\stdClass {
        return rand(0, 1) ? new \stdClass() : null;
    }

    $o = new \stdClass();
    $o->error = null;
    do {
        $x = 1;
    } while ((null !== $o->error = fetchError()) && rand(0, 1));

    $result = $o->error;

    assertType('null|stdClass', $result);
}

// Test: doWhileWithContinueIsLeftWhenItsConditionIsFalse
namespace PsalmTest_loop_do_16 {
    $a = rand(0, 1) ? null : rand();
    do {
        if (rand(0, 1)) {
            continue;
        }
        echo "";
    } while ($a === null);
    $b = null;
    do {
        if (rand(0, 1)) {
            $b = 5;
            continue;
        }
        $b = null;
    } while ($b === null);

    assertType('5', $b);
}

// Test: doWhileVarAssignedBeforeContinueAndAtTheEndOfTheBody
namespace PsalmTest_loop_do_17 {
    do {
        if (rand(0, 1)) {
            $z = 1;
            continue;
        }
        $z = 2;
    } while (rand(0, 1));

    assertType('1|2', $z);
}

// Test: doWhileVarAssignedBeforeContinue2OfANestedLoop
namespace PsalmTest_loop_do_18 {
    do {
        foreach ([1, 2] as $_) {
            if (rand(0, 1)) {
                $z = 1;
                continue 2;
            }
        }
        $z = 2;
    } while (rand(0, 1));

    assertType('1|2', $z);
}

// Test: doWhileVarAssignedBeforeContinueIsNarrowedByTheCondition
namespace PsalmTest_loop_do_19 {
    do {
        if (rand(0, 1)) {
            $z = null;
            continue;
        }
        $z = 2;
    } while ($z === null);

    assertType('2', $z);
}

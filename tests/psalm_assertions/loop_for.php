<?php
// Source: Psalm Loop/ForTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: falseToBoolInContinueAndBreak
namespace PsalmTest_loop_for_1 {
    $a = false;

    for ($i = 0; $i < 4; $i++) {
      $j = rand(0, 10);

      if ($j === 2) {
        $a = true;
        continue;
      }

      if ($j === 3) {
        $a = true;
        break;
      }
    }

    assertType('bool', $a);
}

// Test: whileTrueWithBreak
namespace PsalmTest_loop_for_2 {
    for (;;) {
        $a = "hello";
        break;
    }
    for (;;) {
        $b = 5;
        break;
    }

    // PHPantom is more precise than Psalm here: the single assignment
    // reaching each break keeps its literal value.
    assertType('\'hello\'', $a);
    assertType('5', $b);
}

// Test: forVariableBoundByReferenceInTheConditionIsDefinedAfterTheLoop
namespace PsalmTest_loop_for_3 {
    /** @param array<string, ?int> $arr */
    function f(array $arr, string $k): void {
        for (; ($v = &$arr[$k]) !== null;) {
            $arr[$k] = null;
        }
        assertType('null', $v);
    }

}

// Test: forChainReadByThePostExpressionAfterAContinueIsAnalysedUntilItReachesTheFirst
namespace PsalmTest_loop_for_4 {
    function f(): void {
        $a = 0;
        $b = 0;
        $c = 0;
        $d = 0;
        for (; rand(0, 1); $a = $b) {
            $z = 1;
            if (rand(0, 1)) {
                continue;
            }
            $b = $c;
            $c = $d;
            $d = "s";
        }
        assertType('0|\'s\'', $a);
    }

}

// Test: mixedConditionVariableOfAForLoopIsNotNonEmptyAfterIt
// Requires PHP 8.0
namespace PsalmTest_loop_for_5 {
    function check(mixed $m): void {
        for ($i = 0; $i < 3 && $m; $i++) {
        }

        $after = $m;
        assertType('mixed', $after);
    }

}

// Test: variableNarrowedAndReassignedByAnIfKeepsTheTypesOfBothBranches
// Requires PHP 8.1
namespace PsalmTest_loop_for_6 {
    function normalize(array|string|int $raw): array {
        if (!is_array($raw)) {
            $raw = [];
        }

        return $raw;
    }

    function toggle(): void {
        $flag = true;

        while (rand(0, 1)) {
            if ($flag) {
                $flag = false;
            } else {
                $flag = true;
            }
        }

        assertType('bool', $flag);
        echo 1;
    }

}

// Test: flagToggledByAnIfAndAnElseifKeepsBothValuesAfterTheLoop
namespace PsalmTest_loop_for_7 {
    function toggle(): void {
        $flag = false;

        for ($i = 0; $i < 10; $i++) {
            if ($flag) {
                $flag = false;
            } elseif ($i > 8) {
                $flag = true;
            }
        }

        assertType('bool', $flag);

        if ($flag) {
            echo "Flag set";
        }
    }

    class Config {}

    /** @param mixed $raw */
    function defaulted(?Config $config, $raw): void {
        if ($config === null) {
            $config = new Config();
        }

        assertType('Config', $config);

        if (!is_array($raw)) {
            $raw = [];
        }

    }

    function pick(bool $flag, int $i): void {
        if ($flag) {
            $flag = false;
        } elseif ($i > 8) {
            $flag = true;
        }

        assertType('bool', $flag);
    }

}

// Test: variableAssignedSeveralTimesInTheForConditionHasTheLastAssignedType
// Requires PHP 8.2
namespace PsalmTest_loop_for_8 {
    for (; $value = 42, $value = rand(0, 1) === 1;) {
        break;
    }

    assertType('bool', $value);
}

// Test: variableDefinedBeforeAForAndAssignedInALaterConditionHasWhatTheLastConditionLeaves
namespace PsalmTest_loop_for_9 {
    $value = "a";
    for (; print("x"), $value = random_int(0, 3);) {
        echo "again";
    }

    assertType('0', $value);
}

// Test: forLoopIsOnlyLeftByTheLastCondition
namespace PsalmTest_loop_for_10 {
    $a = rand(0, 1) ? null : rand();
    for (; rand(0, 1), $a !== null;) {
        echo "";
    }
    $n = rand();
    for ($i = 0, $j = 0; $i < 10, $j < $n; $i++, $j++) {
        echo "";
    }

    assertType('null', $a);
}

// Test: forVarAssignedBeforeContinueAndAtTheEndOfTheBody
namespace PsalmTest_loop_for_11 {
    for ($i = 0; $i < 10; $i++) {
        if (rand(0, 1)) {
            $z = 1;
            continue;
        }
        $z = 2;
    }

    assertType('1|2', $z);
}

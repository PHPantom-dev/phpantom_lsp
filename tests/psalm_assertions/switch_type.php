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


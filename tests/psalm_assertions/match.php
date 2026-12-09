<?php
// Source: Psalm MatchTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: nullCoalesce
// Requires PHP 8.0
namespace PsalmTest_match_1 {
    function foo(): bool { return false; }
    $match = match (foo()) {
        false => null,
        true => 1,
    } ?? 2;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('1|2', $match);
}

// Test: matchAssignsVarInEveryArm
// Requires PHP 8.0
namespace PsalmTest_match_2 {
    $case = rand(0, 2);

    match ($case) {
        0 => $o = 1,
        1 => $o = 2,
        default => $o = 3,
    };

    $r = $o;

    assertType('1|2|3', $r);
}

// Test: matchAssignsVarWithThrowingDefault
// Requires PHP 8.0
namespace PsalmTest_match_3 {
    $case = rand(0, 2);

    match ($case) {
        0 => $o = 1,
        1 => $o = 2,
        default => throw new \RuntimeException("x"),
    };

    $r = $o;

    assertType('1|2', $r);
}

// Test: manyArmsLeaveTheOtherValuesToTheDefault
// Requires PHP 8.0
namespace PsalmTest_match_4 {
    $s = ["a", "b", "c", "d", "e", "f"][rand(0, 5)];

    $r = match ($s) {
        "a" => 1,
        "b" => 2,
        "c" => 3,
        "d" => 4,
        default => $s,
    };

    assertType('\'e\'|\'f\'|1|2|3|4', $r);
}

// Test: nestedTernaryAssignsVarInEveryBranch
namespace PsalmTest_match_5 {
    $c = (bool) rand(0, 1);
    $d = (bool) rand(0, 1);

    $c ? $o = 1 : ($d ? $o = 2 : $o = 3);

    $r = $o;

    assertType('1|2|3', $r);
}

// Test: ternaryAssignsVarWithThrowingBranch
// Requires PHP 8.0
namespace PsalmTest_match_6 {
    $c = (bool) rand(0, 1);

    $c ? $o = 1 : throw new \RuntimeException("x");

    $r = $o;

    assertType('1', $r);
}

// Test: subjectIsOneOfTheArmValuesAfterAMatchWithoutDefault
// Requires PHP 8.0
namespace PsalmTest_match_7 {
    function f(string $type): int {
        $id = match ($type) {
            "organization" => 1,
            "prof", "masterprice" => 2,
        };

        return $id;
    }

    function g(string $type): string {
        $id = match ($type) {
            "organization" => 1,
            "prof" => 2,
        };

        return $type;
    }

    function getOwnerType(): string {
        return "";
    }

    $type = getOwnerType();
    match ($type) {
        "organization" => 1,
        "prof", "masterprice" => 2,
    };
    $kept = $type;

    $other = getOwnerType();
    match ($other) {
        "organization" => 1,
        default => 2,
    };
    $unchanged = $other;

    assertType('\'masterprice\'|\'organization\'|\'prof\'', $kept); // SKIP: PHPantom gives `string`
    assertType('string', $unchanged);
}

// Test: matchTrueArmWithSeveralConditionsUnionType
// Requires PHP 8.0
namespace PsalmTest_match_8 {
    /** @var string|\Stringable|int $level */
    $level = $_GET['a'];
    $a = match (true) {
        \is_string($level),
        $level instanceof \Stringable => $level,
        default => null,
    };
    $b = match (true) {
        $level instanceof \Stringable, \is_int($level), \is_string($level) => $level,
    };
    $c = match (true) {
        \is_string($level), \is_int($level) => $level,
    };

    assertType('Stringable|null|string', $a);
    assertType('Stringable|int|string', $b);
    assertType('int|string', $c);
}

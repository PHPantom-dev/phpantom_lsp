<?php
// Source: Psalm ListTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: simpleVars
namespace PsalmTest_list_1 {
    list($a, $b) = ["a", "b"];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"a"', $a);
    assertType('"b"', $b);
}

// Test: simpleVarsWithSeparateTypes
namespace PsalmTest_list_2 {
    list($a, $b) = ["a", 2];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"a"', $a);
    assertType('2', $b);
}

// Test: simpleVarsWithSeparateTypesInVar
namespace PsalmTest_list_3 {
    $bar = ["a", 2];
    list($a, $b) = $bar;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"a"', $a);
    assertType('2', $b);
}

// Test: mixedNestedAssignment
namespace PsalmTest_list_4 {
    /** @psalm-suppress MissingReturnType */
    function getMixed() {}

    /**
     * @psalm-suppress MixedArrayAccess
     * @psalm-suppress MixedAssignment
     */
    list($a, list($b, $c)) = getMixed();

    assertType('mixed', $a);
    assertType('mixed', $b);
    assertType('mixed', $c);
}

// Test: destructuringWithTrailingEmptyEntries
namespace PsalmTest_list_5 {
    ["a" => $a, ] = ["a" => 1];
    list("b" => $b, ) = ["b" => 2];
    [$c, , ] = [3, 4];

    assertType('1', $a);
    assertType('2', $b);
    assertType('3', $c);
}

// Test: destructureAKeyFromEachTypeOfAUnion
namespace PsalmTest_list_6 {
    /** @return array{author: int}|\ArrayObject<string, string> */
    function getComment() {
        return ["author" => 1];
    }

    ["author" => $author] = getComment();

    assertType('int|string', $author);
}

// Test: destructureAKeyFromTheFallbackOfAShape
namespace PsalmTest_list_7 {
    /** @return array{author: int, ...<string, string>} */
    function getComment(): array {
        return ["author" => 1];
    }

    ["author" => $author, "text" => $text] = getComment();

    assertType('int', $author);
    assertType('string', $text); // SKIP: PHPantom gives `int|string`
}

// Test: nestedDestructuringOfANullableShapeGivesNullToTheInnerItems
namespace PsalmTest_list_8 {
    /** @var list{list<int>}|null $s */
    $s = rand(0, 1) ? [[1]] : null;
    [[$a]] = $s;

    /** @var list{list{int, string}}|null $t */
    $t = rand(0, 1) ? [[1, "x"]] : null;
    [[$b, $c]] = $t;

    /** @var array{k: list{int}}|null $u */
    $u = rand(0, 1) ? ["k" => [1]] : null;
    ["k" => [$d]] = $u;

    assertType('int|null', $a);
    assertType('int|null', $b);
    assertType('null|string', $c);
    assertType('int|null', $d);
}

// Test: nestedDestructuringOfANullableListGivesNullToTheInnerItems
namespace PsalmTest_list_9 {
    /** @var list<list<int>>|null $s */
    $s = rand(0, 1) ? [[1]] : null;
    [[$a]] = $s;

    assertType('int|null', $a);
}

// Test: nestedDestructuringOfAShapeOrFalseGivesNullToTheInnerItems
namespace PsalmTest_list_10 {
    /** @var list{list{int}}|false $s */
    $s = rand(0, 1) ? [[1]] : false;
    [[$a]] = $s;

    assertType('int|null', $a);
}

// Test: nestedDestructuringOfANullableUntypedArray
namespace PsalmTest_list_11 {
    /** @var ?array $s */
    $s = rand(0, 1) ? [[1]] : null;
    [[$a]] = $s;

    /** @var list{mixed}|null $t */
    $t = rand(0, 1) ? [[1]] : null;
    [[$b]] = $t;

    assertType('mixed', $a);
    assertType('mixed', $b);
}

// Test: nestedDestructuringOfAShapeOrObjectGivesMixedToTheInnerItems
namespace PsalmTest_list_12 {
    /** @var list{list{int}}|object $s */
    $s = rand(0, 1) ? [[1]] : new \stdClass();
    [[$a]] = $s;

    assertType('mixed', $a);
}

// Test: nestedDestructuringOfATraversableArrayAccessTakesItsValues
namespace PsalmTest_list_13 {
    /** @var \ArrayIterator<int, list{string}> $s */
    $s = new \ArrayIterator([["x"]]);
    [[$a]] = $s;

    /** @var list{list{int}}|\ArrayIterator<int, list{string}> $t */
    $t = rand(0, 1) ? [[1]] : new \ArrayIterator([["x"]]);
    [[$b]] = $t;

    assertType('string', $a);
    assertType('int|string', $b);
}

// Test: unsealedShapeWithOneArgumentIsTheValueType
namespace PsalmTest_list_14 {
    /** @var array{a: int, ...<string>} $a */
    $a = ["a" => 1];

    assertType('array{a: int, ...<array-key, string>}', $a);
}

// Test: shapesWithoutFieldsCanBeOpen
namespace PsalmTest_list_15 {
    /** @var array{...} $a */
    $a = [];
    /** @var list{...} $b */
    $b = [];
    /** @var array{...<int, string>} $c */
    $c = [];
    /** @var list{...<string>} $d */
    $d = [];

    assertType('array<array-key, mixed>', $a);
    assertType('list<mixed>', $b);
    assertType('array<int, string>', $c);
    assertType('list<string>', $d);
}

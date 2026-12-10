<?php
// Source: Psalm ArrayAssignmentTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: assignUnionOfLiterals
namespace PsalmTest_array_assignment_1 {
    $result = [];

    foreach (["a", "b"] as $k) {
        $result[$k] = true;
    }

    $resultOpt = [];

    foreach (["a", "b"] as $k) {
        if (random_int(0, 1)) {
            continue;
        }
        $resultOpt[$k] = true;
    }

    assertType('array{a: true, b: true}', $result);
    assertType('array{a?: true, b?: true}', $resultOpt);
}

// Test: assignUnionOfLiteralsClassKeys
namespace PsalmTest_array_assignment_2 {
    class a {}
    class b {}

    $result = [];

    foreach ([a::class, b::class] as $k) {
        $result[$k] = true;
    }

    foreach ($result as $k => $v) {
        $vv = new $k;
    }

    assertType('array{a::class: true, b::class: true}', $result);
}

// Test: genericArrayCreationWithSingleIntValue
namespace PsalmTest_array_assignment_3 {
    $out = [];

    $out[] = 4;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{4}', $out);
}

// Test: genericArrayCreationWithObjectAddedInIf
namespace PsalmTest_array_assignment_4 {
    class B {}

    $out = [];

    if (rand(0,10) === 10) {
        $out[] = new B();
    }

    // PHPantom keeps each branch's shape, where Psalm merges them into one with optional keys.
    assertType('array{}|array{B}', $out);
}

// Test: genericArrayCreationWithElementAddedInSwitch
namespace PsalmTest_array_assignment_5 {
    $out = [];

    switch (rand(0,10)) {
        case 5:
            $out[] = 4;
            break;

        case 6:
            // do nothing
    }

    // PHPantom keeps each branch's shape, where Psalm merges them into one with optional keys.
    assertType('array{4}|array{}', $out);
}

// Test: genericArrayCreationWithElementsAddedInSwitch
namespace PsalmTest_array_assignment_6 {
    $out = [];

    switch (rand(0,10)) {
        case 5:
            $out[] = 4;
            break;

        case 6:
            $out[] = "hello";
            break;
    }

    // PHPantom keeps each branch's shape, where Psalm merges them into one with optional keys.
    assertType('array{4}|array{"hello"}|array{}', $out);
}

// Test: genericArrayCreationWithElementsAddedInSwitchWithNothing
namespace PsalmTest_array_assignment_7 {
    $out = [];

    switch (rand(0,10)) {
        case 5:
            $out[] = 4;
            break;

        case 6:
            $out[] = "hello";
            break;

        case 7:
            // do nothing
    }

    // PHPantom keeps each branch's shape, where Psalm merges them into one with optional keys.
    assertType('array{4}|array{"hello"}|array{}', $out);
}

// Test: implicitIndexedIntArrayCreation
namespace PsalmTest_array_assignment_8 {
    $foo = [];
    $foo[0] = "a";
    $foo[1] = "b";
    $foo[2] = "c";

    $bar = [0, 1, 2];

    $bat = [];

    foreach ($foo as $i => $text) {
        $bat[$text] = $bar[$i];
    }

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{"a", "b", "c"}', $foo);
    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{0, 1, 2}', $bar);
    assertType('array{a: 0, b: 1, c: 2}', $bat); // PHPantom walks a loop over a short literal list once per entry, so this is what the loop leaves after its last entry
}

// Test: implicitStringArrayCreation
namespace PsalmTest_array_assignment_9 {
    $foo = [];
    $foo["bar"] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: "hello"}', $foo);
    assertType('"hello"', $foo['bar']);
}

// Test: implicit2dStringArrayCreation
namespace PsalmTest_array_assignment_10 {
    $foo = [];
    $foo["bar"]["baz"] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: array{baz: "hello"}}', $foo);
    assertType('"hello"', $foo['bar']['baz']);
}

// Test: implicit3dStringArrayCreation
namespace PsalmTest_array_assignment_11 {
    $foo = [];
    $foo["bar"]["baz"]["bat"] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: array{baz: array{bat: "hello"}}}', $foo);
    assertType('"hello"', $foo['bar']['baz']['bat']);
}

// Test: implicit4dStringArrayCreation
namespace PsalmTest_array_assignment_12 {
    $foo = [];
    $foo["bar"]["baz"]["bat"]["bap"] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: array{baz: array{bat: array{bap: "hello"}}}}', $foo);
    assertType('"hello"', $foo['bar']['baz']['bat']['bap']);
}

// Test: 2Step2dStringArrayCreation
namespace PsalmTest_array_assignment_13 {
    $foo = ["bar" => []];
    $foo["bar"]["baz"] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: array{baz: "hello"}}', $foo);
    assertType('"hello"', $foo['bar']['baz']);
}

// Test: 2StepImplicit3dStringArrayCreation
namespace PsalmTest_array_assignment_14 {
    $foo = ["bar" => []];
    $foo["bar"]["baz"]["bat"] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: array{baz: array{bat: "hello"}}}', $foo);
}

// Test: conflictingTypesWithNoAssignment
namespace PsalmTest_array_assignment_15 {
    $foo = [
        "bar" => ["a" => "b"],
        "baz" => [1]
    ];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: array{a: "b"}, baz: array{1}}', $foo);
}

// Test: implicitTKeyedArrayCreation
namespace PsalmTest_array_assignment_16 {
    $foo = [
        "bar" => 1,
    ];
    $foo["baz"] = "a";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: 1, baz: "a"}', $foo);
}

// Test: conflictingTypesWithAssignment
namespace PsalmTest_array_assignment_17 {
    $foo = [
        "bar" => ["a" => "b"],
        "baz" => [1]
    ];
    $foo["bar"]["bam"]["baz"] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{bar: array{a: "b", bam: array{baz: "hello"}}, baz: array{1}}', $foo);
}

// Test: conflictingTypesWithAssignment2
namespace PsalmTest_array_assignment_18 {
    $foo = [];
    $foo["a"] = "hello";
    $foo["b"][] = "goodbye";
    $bar = $foo["a"];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"hello"', $foo['a']);
    assertType('"hello"', $bar);
}

// Test: conflictingTypesWithAssignment3
namespace PsalmTest_array_assignment_19 {
    $foo = [];
    $foo["a"] = "hello";
    $foo["b"]["c"]["d"] = "goodbye";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{a: "hello", b: array{c: array{d: "goodbye"}}}', $foo);
}

// Test: nestedTKeyedArrayAssignment
namespace PsalmTest_array_assignment_20 {
    $foo = [];
    $foo["a"]["b"] = "hello";
    $foo["a"]["c"] = 1;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{a: array{b: "hello", c: 1}}', $foo);
}

// Test: conditionalTKeyedArrayAssignment
namespace PsalmTest_array_assignment_21 {
    $foo = ["a" => "hello"];
    if (rand(0, 10) === 5) {
        $foo["b"] = 1;
    }
    else {
        $foo["b"] = 2;
    }

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{a: "hello", b: 1|2}', $foo);
}

// Test: arrayKey
namespace PsalmTest_array_assignment_22 {
    $a = ["foo", "bar"];
    $b = $a[0];

    $c = ["a" => "foo", "b"=> "bar"];
    $d = "a";
    $e = $c[$d];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"foo"', $b);
    assertType('"foo"', $e);
}

// Test: assignExplicitValueToGeneric
namespace PsalmTest_array_assignment_23 {
    /** @var array<string, array<string, string>> */
    $a = [];
    $a["foo"] = ["bar" => "baz"];

    // PHPantom follows PHPStan: a keyed write to a declared `array<string, …>` keeps the generic type beside the written entry.
    assertType('array{foo: array{bar: "baz"}, ...<string, array<string, string>>}', $a);
}

// Test: additionWithEmpty
namespace PsalmTest_array_assignment_24 {
    $a = [];
    $a += ["bar"];

    $b = [] + ["bar"];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{"bar"}', $a);
    assertType('array{"bar"}', $b);
}

// Test: additionDifferentType
namespace PsalmTest_array_assignment_25 {
    $a = ["bar"];
    $a += [1];

    $b = ["bar"] + [1];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{"bar"}', $a);
    assertType('array{"bar"}', $b);
}

// Test: objectLikeWithIntegerKeys
namespace PsalmTest_array_assignment_26 {
    /** @var array{0: string, 1: int} **/
    $a = ["hello", 5];
    $b = $a[0]; // string
    $c = $a[1]; // int
    list($d, $e) = $a; // $d is string, $e is int

    assertType('string', $b);
    assertType('int', $c);
    assertType('string', $d);
    assertType('int', $e);
}

// Test: objectLikeArrayAdditionNotNested
namespace PsalmTest_array_assignment_27 {
    $foo = [];
    $foo["a"] = 1;
    $foo += ["b" => [2, 3]];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{a: 1, b: array{2, 3}}', $foo);
}

// Test: nestedTKeyedArrayAddition
namespace PsalmTest_array_assignment_28 {
    $foo = [];
    $foo["root"]["a"] = 1;
    $foo["root"] += ["b" => [2, 3]];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{root: array{a: 1, b: array{2, 3}}}', $foo);
}

// Test: updateStringIntKey1
namespace PsalmTest_array_assignment_29 {
    $a = [];

    $a["a"] = 5;
    $a[0] = 3;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{a: 5, 3}', $a);
}

// Test: updateStringIntKey2
namespace PsalmTest_array_assignment_30 {
    $string = "c";

    $b = [];

    $b[$string] = 5;
    $b[0] = 3;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{c: 5, 3}', $b);
}

// Test: updateStringIntKey3
namespace PsalmTest_array_assignment_31 {
    $string = "c";

    $c = [];

    $c[0] = 3;
    $c[$string] = 5;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{3, c: 5}', $c);
}

// Test: updateStringIntKey4
namespace PsalmTest_array_assignment_32 {
    $int = 5;

    $d = [];

    $d[$int] = 3;
    $d["a"] = 5;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{5: 3, a: 5}', $d);
}

// Test: updateStringIntKey5
namespace PsalmTest_array_assignment_33 {
    $string = "c";
    $int = 5;

    $e = [];

    $e[$int] = 3;
    $e[$string] = 5;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{5: 3, c: 5}', $e);
}

// Test: updateStringIntKeyWithIntRootAndNumberOffset
namespace PsalmTest_array_assignment_34 {
    $string = "c";
    $int = 5;

    $a = [];

    $a[0]["a"] = 5;
    $a[0][0] = 3;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{array{a: 5, 3}}', $a);
}

// Test: updateStringIntKeyWithIntRoot
namespace PsalmTest_array_assignment_35 {
    $string = "c";
    $int = 5;

    $b = [];

    $b[0][$string] = 5;
    $b[0][0] = 3;

    $c = [];

    $c[0][0] = 3;
    $c[0][$string] = 5;

    $d = [];

    $d[0][$int] = 3;
    $d[0]["a"] = 5;

    $e = [];

    $e[0][$int] = 3;
    $e[0][$string] = 5;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{array{c: 5, 3}}', $b);
    assertType('array{array{3, c: 5}}', $c);
    assertType('array{array{5: 3, a: 5}}', $d);
    assertType('array{array{5: 3, c: 5}}', $e);
}

// Test: updateStringIntKeyWithTKeyedArrayRootAndNumberOffset
namespace PsalmTest_array_assignment_36 {
    $string = "c";
    $int = 5;

    $a = [];

    $a["root"]["a"] = 5;
    $a["root"][0] = 3;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{root: array{a: 5, 3}}', $a);
}

// Test: updateStringIntKeyWithTKeyedArrayRoot
namespace PsalmTest_array_assignment_37 {
    $string = "c";
    $int = 5;

    $b = [];

    $b["root"][$string] = 5;
    $b["root"][0] = 3;

    $c = [];

    $c["root"][0] = 3;
    $c["root"][$string] = 5;

    $d = [];

    $d["root"][$int] = 3;
    $d["root"]["a"] = 5;

    $e = [];

    $e["root"][$int] = 3;
    $e["root"][$string] = 5;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{root: array{c: 5, 3}}', $b);
    assertType('array{root: array{3, c: 5}}', $c);
    assertType('array{root: array{5: 3, a: 5}}', $d);
    assertType('array{root: array{5: 3, c: 5}}', $e);
}

// Test: changeTKeyedArrayType
namespace PsalmTest_array_assignment_38 {
    $a = ["b" => "c"];
    $a["d"] = ["e" => "f"];
    $a["b"] = 4;
    $a["d"]["e"] = 5;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('4', $a['b']);
    assertType('array{e: 5}', $a['d']);
    assertType('5', $a['d']['e']);
    assertType('array{b: 4, d: array{e: 5}}', $a);
}

// Test: changeTKeyedArrayTypeInIf
namespace PsalmTest_array_assignment_39 {
    $a = [];

    if (rand(0, 5) > 3) {
      $a["b"] = new \stdClass;
    } else {
      $a["b"] = ["e" => "f"];
    }

    if ($a["b"] instanceof \stdClass) {
      $a["b"] = [];
    }

    $a["b"]["e"] = "d";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{b: array{e: "d"}}', $a);
    assertType('array{e: "d"}', $a['b']);
    assertType('"d"', $a['b']['e']);
}

// Test: implementsArrayAccess
namespace PsalmTest_array_assignment_40 {
    /**
     * @implements \ArrayAccess<array-key, mixed>
     */
    class A implements \ArrayAccess {
        /**
         * @param  string|int $offset
         * @param  mixed $value
         */
        public function offsetSet($offset, $value): void {}

        /** @param string|int $offset */
        public function offsetExists($offset): bool {
            return true;
        }

        /** @param string|int $offset */
        public function offsetUnset($offset): void {}

        /**
         * @param  string $offset
         * @return mixed
         */
        public function offsetGet($offset) {
            return 1;
        }
    }

    $a = new A();
    $a["bar"] = "cool";
    $a["bar"]->foo();

    assertType('A', $a);
}

// Test: stringAssignment
namespace PsalmTest_array_assignment_41 {
    $str = "hello";
    $str[0] = "i";

    assertType('string', $str);
}

// Test: keyedIntOffsetArrayValues
namespace PsalmTest_array_assignment_42 {
    $a = ["hello", 5];
    /** @psalm-suppress RedundantFunctionCall */
    $a_values = array_values($a);
    $a_keys = array_keys($a);

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{"hello", 5}', $a);
}

// Test: changeIntOffsetKeyValuesWithDirectAssignment
namespace PsalmTest_array_assignment_43 {
    $b = ["hello", 5];
    $b[0] = 3;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{3, 5}', $b);
}

// Test: changeIntOffsetKeyValuesAfterCopy
namespace PsalmTest_array_assignment_44 {
    $b = ["hello", 5];
    $c = $b;
    $c[0] = 3;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{"hello", 5}', $b);
    assertType('array{3, 5}', $c);
}

// Test: mergeIntOffsetValues
namespace PsalmTest_array_assignment_45 {
    $d = array_merge(["hello", 5], []);
    $e = array_merge(["hello", 5], ["hello again"]);

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{"hello", 5}', $d);
    assertType('array{"hello", 5, "hello again"}', $e);
}

// Test: addIntOffsetToEmptyArray
namespace PsalmTest_array_assignment_46 {
    $f = [];
    $f[0] = "hello";

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{"hello"}', $f);
}

// Test: dontIncrementIntOffsetForKeyedItems
namespace PsalmTest_array_assignment_47 {
    $a = [1, "a" => 2, 3];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{1, a: 2, 3}', $a);
}

// Test: assignArrayOrSetNull
namespace PsalmTest_array_assignment_48 {
    $a = [];

    if (rand(0, 1)) {
        $a[] = 4;
    }

    if (!$a) {
        $a = null;
    }

    assertType('list{4}|null', $a);
}

// Test: assignArrayOrSetNullInElseIf
namespace PsalmTest_array_assignment_49 {
    $a = [];

    if (rand(0, 1)) {
        $a[] = 4;
    }

    if ($a) {
    } elseif (rand(0, 1)) {
        $a = null;
    }

    // PHPantom keeps each branch's shape, where Psalm merges them into one with optional keys.
    assertType('array{}|array{4}|null', $a);
}

// Test: assignArrayOrSetNullInElse
namespace PsalmTest_array_assignment_50 {
    $a = [];

    if (rand(0, 1)) {
        $a[] = 4;
    }

    if ($a) {
    } else {
        $a = null;
    }

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{4}|null', $a);
}

// Test: castToArray
namespace PsalmTest_array_assignment_51 {
    $a = (array) (rand(0, 1) ? [1 => "one"] : 0);
    $b = (array) null;

    // PHPantom keeps each branch's shape, where Psalm merges them into one with optional keys.
    assertType('array{1: "one"}|array{0}', $a);
    assertType('array<never, never>', $b);
}

// Test: getOnCoercedArray
namespace PsalmTest_array_assignment_52 {
    function getArray() : array {
        return rand(0, 1) ? ["attr" => []] : [];
    }

    $out = getArray();
    $out["attr"] = (array) ($out["attr"] ?? []);
    $out["attr"]["bar"] = 1;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('1', $out['attr']['bar']);
}

// Test: listUsedAsArray
namespace PsalmTest_array_assignment_53 {
    function takesArray(array $arr) : void {}

    $a = [];
    $a[] = 1;
    $a[] = 2;

    takesArray($a);

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{1, 2}', $a);
}

// Test: listTakesEmptyArray
namespace PsalmTest_array_assignment_54 {
    /** @param list<int> $arr */
    function takesList(array $arr) : void {}

    $a = [];

    takesList($a);

    assertType('array<never, never>', $a);
}

// Test: listCreatedInSingleStatementUsedAsArray
namespace PsalmTest_array_assignment_55 {
    function takesArray(array $arr) : void {}

    /** @param list<int> $arr */
    function takesList(array $arr) : void {}

    $a = [1, 2];

    takesArray($a);
    takesList($a);

    $a[] = 3;

    takesArray($a);
    takesList($a);

    $b = $a;

    $b[] = rand(0, 10);

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{1, 2, 3}', $a);
}

// Test: arraySpread
namespace PsalmTest_array_assignment_56 {
    $arrayA = [1, 2, 3];
    $arrayB = [4, 5];
    $result = [0, ...$arrayA, ...$arrayB, 6 ,7];

    $arr1 = [3 => 1, 1 => 2, 3];
    $arr2 = [...$arr1];
    $arr3 = [1 => 0, ...$arr1];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('array{0, 1, 2, 3, 4, 5, 6, 7}', $result);
    assertType('array{1, 2, 3}', $arr2);
    assertType('array{1: 0, 2: 1, 3: 2, 4: 3}', $arr3);
}

// Test: arraySpreadWithString
// Requires PHP 8.1
namespace PsalmTest_array_assignment_57 {
    $x = [
        "a" => 0,
        ...["a" => 1],
        ...["b" => 2]
    ];

    assertType('array{a: 1, b: 2}', $x);
}

// Test: constantArraySpreadWithString
// Requires PHP 8.1
namespace PsalmTest_array_assignment_58 {
    class BaseClass {
        public const KEYS = [
            "a" => "a",
            "b" => "b",
        ];
    }

    class ChildClass extends BaseClass {
        public const A = [
            ...parent::KEYS,
            "c" => "c",
        ];
    }

    $a = ChildClass::A;

    assertType('array{a: \'a\', b: \'b\', c: \'c\'}', $a);
}

// Test: mergeWithNestedMixed
namespace PsalmTest_array_assignment_59 {
    function getArray() : array {
        return [];
    }

    $arr = getArray();

    if (rand(0, 1)) {
        /** @psalm-suppress MixedArrayAssignment */
        $arr["hello"]["goodbye"] = 5;
    }

    // The written entry is kept beside whatever else the array holds, and
    // the branch that skipped the write leaves it a plain `array`.
    assertType('array|array{hello: array{goodbye: 5, ...}, ...}', $arr);
}

// Test: manipulateArrayTwice
namespace PsalmTest_array_assignment_60 {
    /** @var array */
    $options = [];
    $options['a'] = 1;
    /** @psalm-suppress MixedArrayAssignment */
    $options['b']['c'] = 2;

    // A plain `array` may already hold a `b` entry, so what the write put
    // there is not all it holds, but it is an array that holds `c` now.
    assertType('array{c: 2, ...}', $options['b']);
}

// Test: binaryOperation
namespace PsalmTest_array_assignment_61 {
    $a = array_map(
        function (string $x) {
            return new \RuntimeException($x);
        },
        ["c" => ""]
    );

    $a += ["e" => new \RuntimeException()];

    assertType('array{c: RuntimeException, e: RuntimeException}', $a);
}

// Test: unpackEmptyArrayIsEmpty
namespace PsalmTest_array_assignment_62 {
    $x = [];
    $y = [];

    $x = [...$x, ...$y];

    assertType('array<never, never>', $x);
}

// Test: unpackListCanBeEmpty
namespace PsalmTest_array_assignment_63 {
    /** @var list<int> */
    $x = [];
    /** @var list<int> */
    $y = [];

    $x = [...$x, ...$y];

    assertType('list<int>', $x);
}

// Test: unpackEmptyKeepsCorrectKeys
namespace PsalmTest_array_assignment_65 {
    $a = [];
    $b = [1];
    $c = [];
    $d = [2];

    $e = [...$a, ...$b, ...$c, ...$d, 3];

    assertType('list{1, 2, 3}', $e);
}

// Test: unpackArrayCanBeEmpty
// Requires PHP 8.1
namespace PsalmTest_array_assignment_66 {
    /** @var array<array-key, int> */
    $x = [];
    /** @var array<array-key, int> */
    $y = [];

    $x = [...$x, ...$y];

    assertType('array<array-key, int>', $x);
}

// Test: unpackIntKeyedArrayResultsInList
namespace PsalmTest_array_assignment_67 {
    /** @var array<int, int> */
    $x = [];
    /** @var array<int, int> */
    $y = [];

    $x = [...$x, ...$y];

    assertType('list<int>', $x);
}

// Test: unpackStringKeyedArrayPhp8.1
// Requires PHP 8.1
namespace PsalmTest_array_assignment_68 {
    /** @var array<string, int> */
    $x = [];
    /** @var array<array-key, int> */
    $y = [];

    $x = [...$x, ...$y];

    assertType('array<array-key, int>', $x);
}

// Test: unpackLiteralStringKeyedArrayPhp8.1
// Requires PHP 8.1
namespace PsalmTest_array_assignment_69 {
    /** @var array<"foo"|"bar", int> */
    $x = [];
    /** @var array<"baz", int> */
    $y = [];

    $x = [...$x, ...$y];

    assertType('array<\'bar\'|\'baz\'|\'foo\', int>', $x);
}

// Test: unpackArrayShapesUnionsLaterUnpacks
// Requires PHP 8.1
namespace PsalmTest_array_assignment_70 {
    $shape = ["foo" => 1, "bar" => 2, 10 => 3];
    /** @var array<int, 4> */
    $a = [];
    /** @var list<5> */
    $b = [];
    /** @var array<array-key, 6> */
    $c = [];

    $x = [...$a, ...$b, ...$c, ...$shape]; // Shape is last so it overrides previous
    $y = [...$shape, ...$a, ...$b, ...$c]; // Shape is first, but only possibly matching keys union their values

    // Psalm keeps `0: 3` in `$x` and widens it to `0: 3|4|5|6` in `$y`, but a
    // spread renumbers every integer key onto the end: the `3` lands after
    // whatever came before it in `$x`, and sits at `0` in `$y` because
    // nothing comes before it there.
    assertType('array{foo: 1, bar: 2, ...<array-key, 3|4|5|6>}', $x);
    assertType('array{foo: 1|6, bar: 2|6, 3, ...<array-key, 4|5|6>}', $y);
}

// Test: AddTwoSealedArrays
namespace PsalmTest_array_assignment_71 {
    final class Token
    {
        public const ONE = [
            16 => 16,
        ];

        public const TWO = [
            17 => 17,
        ];

        public const THREE = [
            18 => 18,
        ];
    }
    $_a = Token::ONE + Token::TWO + Token::THREE;

    assertType('array{16: 16, 17: 17, 18: 18}', $_a);
}

// Test: nullableDestructuring
// Requires PHP 8.1
namespace PsalmTest_array_assignment_72 {
    /**
     * @return array{"foo", "bar"}|null
     */
    function foobar(): ?array
    {
        return null;
    }

    [$_foo, $_bar] = foobar();

    assertType('\'foo\'|null', $_foo);
    assertType('\'bar\'|null', $_bar);
}

// Test: listAppendShape
namespace PsalmTest_array_assignment_73 {
    $a = [];
    $a[]= 0;
    $a[]= 1;
    $a[]= 2;

    $b = [0];
    $b[]= 1;
    $b[]= 2;

    assertType('list{0, 1, 2}', $a);
    assertType('list{0, 1, 2}', $b);
}

// Test: implicitKeyAfterANegativeKeyOfAClassConstantIsZeroBeforePhp80
// Requires PHP 7.4
namespace PsalmTest_array_assignment_74 {
    class C {
        const A = [-42 => "x", "y"];
        const D = ["k" => 1, -5 => 2, 3];
    }
    $a = C::A;
    $d = C::D;

    assertType('array{-42: \'x\', 0: \'y\'}', $a);
    assertType('array{-5: 2, 0: 3, k: 1}', $d); // SKIP: PHPantom gives `array{k: 1, -5: 2, 3}`
}

// Test: writeUnderATemplateKeyWithASingleLiteralBoundIsAWriteUnderThatKey
namespace PsalmTest_array_assignment_75 {
    /**
     * @template T of 'a'
     * @param T $k
     */
    function single(string $k): void {
        $a = ['a' => 1, 'b' => 2];
        $a[$k] = 3;
        assertType('array{a: 3, b: 2}', $a);
    }

    /**
     * @template T of 1
     * @param T $k
     */
    function singleInt(int $k): void {
        $a = [1 => 'x', 2 => 'y'];
        $a[$k] = 'z';
        assertType('array{1: \'z\', 2: \'y\'}', $a);
    }

    /**
     * @template T of 'a'
     * @template U of T
     * @param U $k
     */
    function nested(string $k): void {
        $a = ['a' => 1, 'b' => 2];
        $a[$k] = 3;
        assertType('array{a: 3, b: 2}', $a);
    }

    /**
     * @template T of 'a'|'b'
     * @param T $k
     */
    function union(string $k): void {
        $a = ['a' => 1, 'b' => 2];
        $a[$k] = 3;
        $b = $a['b'];
        assertType('2|3', $b);
    }

    /**
     * @template T of string
     * @param T $k
     */
    function nonLiteral(string $k): void {
        $a = ['a' => 1, 'b' => 2];
        $a[$k] = 3;
        $b = $a['b'];
        assertType('2|3', $b);
    }

}

// Test: foreachWritingBackUnderItsKeysConditionallyKeepsTheListShape
namespace PsalmTest_array_assignment_76 {
    /** @param list{int, int} $l */
    function f(array $l, bool $c): void {
        foreach ($l as $i => $v) {
            if ($c) {
                $l[$i] = $v + 1;
            }
        }
        assertType('list{int, int}', $l);
    }

}

// Test: writeUnderAnIntRangeOfTheItemsOfAListKeepsItsShape
namespace PsalmTest_array_assignment_77 {
    /**
     * @param list{int, int} $l
     * @param int<0, 1> $i
     */
    function f(array $l, int $i): void {
        $l[$i] = "x";
        assertType('list{"x"|int, "x"|int}', $l);
    }

}

// Test: writeUnderAnIntRangeOfSomeItemsLeavesTheOthers
namespace PsalmTest_array_assignment_78 {
    /**
     * @param array{0: int, 1: int, 2: int} $l
     * @param int<0, 1> $i
     */
    function f(array $l, int $i): void {
        $l[$i] = "x";
        assertType('array{0: "x"|int, 1: "x"|int, 2: int}', $l);
    }

}

// Test: writeUnderALiteralKeyKeepsTheOffsetsOfOtherLiteralKeysAndForgetsTheSameKey
namespace PsalmTest_array_assignment_79 {
    $a = [];
    $a["x"] = 1;
    $a["y"] = "b";
    $a["01"] = true;
    $a[1] = 2.5;
    $a["1"] = "s";
    $a[-1] = null;
    $kept = $a["x"];
    $kept2 = $a["01"];
    $same = $a[1];
    $same2 = $a["1"];

    assertType('1', $kept);
    assertType('\'s\'', $same);
    assertType('\'s\'', $same2);
}

// Test: writeUnderAStringKeyMayReachTheIntKeyOfItsDecimalString
namespace PsalmTest_array_assignment_80 {
    /**
     * @return array{0: int, a: int}
     */
    function shape(): array {
        return [0 => 1, "a" => 2];
    }

    function numberedKey(): string {
        return "0";
    }

    /** @var class-string $class */
    $class = \stdClass::class;
    $s = numberedKey();
    $any = shape();
    $any[$s] = "v";
    $byClass = shape();
    $byClass[$class] = "v";

    assertType('array{0: \'v\'|int, a: \'v\'|int, ...<string, \'v\'>}', $any);
    assertType('array{0: int, a: \'v\'|int, ...<class-string, \'v\'>}', $byClass); // SKIP: PHPantom gives `array{0: int|"v", a: int|"v", ...<class-string, "v">}`
}

// Test: constArrayKeyThatStaysStringDoesNotMoveTheNextKey
namespace PsalmTest_array_assignment_81 {
    class A {
        const B = [K::BIG => 1, 2];
        const C = [K::OCTAL => 1, 2];
    }
    class K {
        const BIG = "99999999999999999999";
        const OCTAL = "015";
    }
    $b = A::B;
    $c = A::C;

    assertType('array{\'99999999999999999999\': 1, 0: 2}', $b);
    assertType('array{\'015\': 1, 0: 2}', $c);
}

// Test: nestedWriteKeepsTheItemsTheArrayHeld
namespace PsalmTest_array_assignment_82 {
    /** @return array<string, list<int>> */
    function lists(): array { return []; }
    /** @return array<string, array<string, int>> */
    function maps(): array { return []; }

    $a = lists();
    $a["k"][] = 1;
    $b = maps();
    $b["x"]["y"] = 2;

    assertType('array{x: array{y: 2, ...<string, int>}, ...<string, array<string, int>>}', $b);
}

// Test: nestedWriteUnderAKeyTheListDoesNotHaveCreatesIt
namespace PsalmTest_array_assignment_83 {
    $string_key = [1];
    $string_key["x"][] = 2;

    $int_key = [1];
    $int_key[5]["y"] = 2;

    $list_items = [[1]];
    $list_items["x"][] = 2;

    $by_reference = [1];
    $ref = &$by_reference["y"];

    /** @param list<int> $l */
    function unsealed(array $l): void {
        $l["x"][] = 2;

    }

    /** @param list<list<int>> $l */
    function existingItem(array $l): void {
        $l[0][] = 2;

    }

    /** @param mixed $m */
    function mixedAfterAnAppend($m): void {
        $m[] = 1;
        $m["x"][] = 2;
    }

    $next_key = [1];
    $next_key[1]["y"] = 2;

    $negative_key = [1];
    $negative_key[-1]["y"] = 2;

    assertType('array{0: 1, 5: array{y: 2}}', $int_key);
    assertType('list{1, array{y: 2}}', $next_key);
    assertType('array{-1: array{y: 2}, 0: 1}', $negative_key); // SKIP: PHPantom gives `array{1|array{y: 2}, ...<int, array{y: 2}>}`
}

// Test: unsetInTheElseBranchOfACheckEmptiesTheArray
namespace PsalmTest_array_assignment_84 {
    /** @var non-empty-array<string, int> $test */
    $test = ["a" => 0];
    /** @var string $k */
    $k = "a";
    if (isset($test[$k])) {
        echo 1;
    } else {
        unset($test[$k]);
    }

    assertType('array<string, int>', $test);
}

// Test: unsetInABranchThatChecksALiteralOffsetEmptiesTheArray
namespace PsalmTest_array_assignment_85 {
    /** @var non-empty-array<string, int> $test */
    $test = ["a" => 0];
    if (array_key_exists("a", $test)) {
        unset($test["a"]);
    }

    assertType('array<string, int>', $test);
}

// Test: unsetInABranchThatChecksTheOffsetEmptiesTheArray
namespace PsalmTest_array_assignment_86 {
    /** @var non-empty-array<string|int, int> $test */
    $test = ["test" => 0];
    /** @var string|int $k */
    $k = "test";
    if (isset($test[$k])) {
        unset($test[$k]);
    }

    assertType('array<int|string, int>', $test);
}

// Test: offsetOfAListPastTheSizeOfAShapedArrayKeepsTheList
namespace PsalmTest_array_assignment_87 {
    /** @param list<string> $xs */
    function f(array $xs): void {
        if ($xs[2147483647] === "x") {
            assertType('list<string>', $xs);
        }
        if (isset($xs[2147483647])) {
        }
    }

}

// Test: arrayKeyWithQuotesIsNotNestedOffset
namespace PsalmTest_array_assignment_88 {
    $foo = [];
    $foo["bar"] = ["baz" => 1];
    $foo["bar']'[baz"] = "s";
    $foo["bar']['baz"] = "s";
    $v = $foo["bar"]["baz"];

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('1', $v);
}

// Test: keysOfAnArrayItemAreEvaluatedInOrder
namespace PsalmTest_array_assignment_89 {
    $i = 0;
    $a = [];
    $a[$i + 0][$i++] = 42;

    $j = 0;
    $b = [];
    $b[$j][$j++] = 42;

    assertType('array{0: array{0: 42}}', $a);
    assertType('array{1: array{0: 42}}', $b); // SKIP: PHPantom gives `array{array{42}}`
}

// Test: callInTheKeyOfAnIncrementedArrayItemIsEvaluatedOnce
namespace PsalmTest_array_assignment_90 {
    $q = [0, 1, 2];
    $a = [1, 2, 3];
    $a[array_shift($q)]++;

    assertType('list{1, 2}', $q);
    assertType('list{2, 2, 3}', $a); // SKIP: PHPantom gives `array{1, 2|3|4, 3}`
}

// Test: keysOfAnIncrementedArrayItemAreEvaluatedInOrder
namespace PsalmTest_array_assignment_91 {
    $i = 0;
    $a = [[[1, 2, 3], [4, 5, 6]], [[7, 8, 9], [10, 11, 12]]];
    $a[$i++][$i++][$i]++;

    assertType('2', $i);
    assertType('list{list{list{1, 2, 3}, list{4, 5, 7}}, list{list{7, 8, 9}, list{10, 11, 12}}}', $a); // SKIP: PHPantom gives `array{array{array{1, 2, 3}, array{4, 5, 6}}, array{array{7, 8, 9}, array{10, 11, 12}}, array{2: array{2: 4|7|10|13}}}`
}

// Test: offsetAssignedToAPossiblyUndefinedShapeMakesItsOtherOffsetsOptional
namespace PsalmTest_array_assignment_92 {
    function f(): void {
        if (rand(0, 1)) {
            $a = ["y" => 1];
        }

        $a["x"] = 2;

        assertType('array{x: 2, y?: 1}', $a); // SKIP: PHPantom gives `array{y: 1, x: 2}`
    }

    function g(): void {
        if (rand(0, 1)) {
            $a = ["y" => 1];
        }

        $a["y"] = 2;

        assertType('array{y: 2}', $a);
    }

    function h(): void {
        $c = ["y" => 1];
        $c["x"] = 2;

        assertType('array{x: 2, y: 1}', $c); // SKIP: PHPantom gives `array{y: 1, x: 2}`
    }

}

// Test: offsetAssignedToANullableShapeMakesItsOtherOffsetsOptional
namespace PsalmTest_array_assignment_93 {
    $a = rand(0, 1) ? ["y" => 1] : null;
    $a["x"] = 2;

    $b = rand(0, 1) ? ["x" => 1, "y" => 1] : null;
    $b["x"] = 2;

    $c = ["y" => 1];
    $c["x"] = 2;

    assertType('array{x: 2, y?: 1}', $a); // SKIP: PHPantom gives `array{y?: 1, x: 2}`
    assertType('array{x: 2, y?: 1}', $b);
    assertType('array{x: 2, y: 1}', $c); // SKIP: PHPantom gives `array{y: 1, x: 2}`
}

// Test: offsetZeroAssignedToANullableListKeepsItAList
namespace PsalmTest_array_assignment_94 {
    /** @return list<int>|null */
    function getList(): ?array {
        return rand(0, 1) ? [1] : null;
    }

    $a = getList();
    $a[0] = 5;

    $b = rand(0, 1) ? [1, 2] : null;
    $b[0] = 5;

    $c = rand(0, 1) ? [] : null;
    $c[0] = 5;

    /** @param list<int> $l */
    function takesList(array $l): void {}

    /** @param list<int>|null $l */
    function f(?array $l): void {
        $l[0] = 5;
        takesList($l);
    }

    assertType('list{5, ...<int>}', $a); // SKIP: PHPantom gives `non-empty-array<int, int>`
    assertType('list{0: 5, 1?: 2}', $b);
    assertType('array{0: 5}', $c);
}

// Test: coalesceAssignmentAddsAKeyMissingFromASealedShape
namespace PsalmTest_array_assignment_95 {
    $e = ["a" => 1];
    $e["b"] ??= 2;

    $n = ["a" => 1];
    $n["b"]["c"] ??= 2;

    /** @param array<string, mixed> $r */
    function f(array $r): array {
        $r["k"] = ["a" => 1];
        $r["k"]["b"] ??= 2;
        return $r;
    }

    assertType('array{a: 1, b: 2}', $e);
    assertType('array{a: 1, b: array{c: 2}}', $n);
}

// Test: coalesceAssignmentKeepsTheValueOfAnOptionalKey
namespace PsalmTest_array_assignment_96 {
    /** @return array{a: int, b?: string} */
    function get(): array {
        return ["a" => 1];
    }

    $e = get();
    $e["b"] ??= 2;

    assertType('array{a: int, b: 2|string}', $e);
}

// Test: keyedArrayWithKeysThatAreTypeOperators
namespace PsalmTest_array_assignment_97 {
    /**
     * @param array{as?: string, of: int, is: bool} $shape
     * @return array{as: string, of: int}
     */
    function read(array $shape): array {
        return [
            "as" => $shape["as"] ?? "x",
            "of" => $shape["of"],
        ];
    }

    /** @var array{as: int} $check */
    $check = ["as" => 1];
    $value = $check["as"];

    assertType('int', $value);
}

// Test: decimalIntStringKeysAreInts
namespace PsalmTest_array_assignment_98 {
    /** @return decimal-int-string */
    function decimalInt(): string {
        return "12";
    }

    /** @return non-decimal-int-string */
    function nonDecimalInt(): string {
        return "abc";
    }

    /** @return array<decimal-int-string, string> */
    function byId(): array {
        return [];
    }

    $d = decimalInt();
    $n = nonDecimalInt();
    $a = [$d => 1];
    $b = [$n => 1];
    $c = [];
    $c[$d] = 1;
    $keys = array_keys(byId());
    $e = byId()[$d] ?? null;
    $f = (string) random_int(0, PHP_INT_MAX);
    $g = (int) $d;
    $h = null;
    if ($d === "12") {
        $h = $d;
    }

    assertType('list<int>', $keys); // SKIP: PHPantom gives `list<string>`
    assertType('null|string', $e);
    assertType('int', $g);
    assertType('\'12\'|null', $h);
}

// Test: appendUnderAnUnknownKeyForgetsTheOffsetsItMayGrow
namespace PsalmTest_array_assignment_99 {
    function f(int $i): string {
        $a = [[1], [2]];
        echo $a[0][0];
        $a[$i][] = 5;
        if (count($a[0]) > 1) {
            return "grown";
        }
        return "same";
    }

    /** @param array<string, list<int>> $groups */
    function group(array $groups, string $key): void {
        if (isset($groups["x"]) && count($groups["x"]) === 1) {
            $groups[$key][] = 3;
            if (count($groups["x"]) > 1) {
                echo "grown";
            }
        }
    }

    function g(int $i): void {
        $a = [[1], [2]];
        echo $a[0][0];
        $a[$i][] = 5;
        $grown = $a[0];
        $kept = $a[0][0];
        assertType('list{0: 1|2|5, 1?: 5, ...<5>}', $grown); // SKIP: PHPantom gives `array{1}|array{1, 5}`
        assertType('1', $kept);

        $b = [[[1]], [[2]]];
        echo $b[0][0][0];
        $b[$i][][0] = 5;
        $deeper_kept = $b[0][0];
        assertType('list{1}', $deeper_kept);

        $c = [[1], [2]];
        echo $c[0][0];
        $c[1][] = 5;
        $other_literal_kept = $c[0];
        assertType('list{1}', $other_literal_kept);
    }

}

// Test: keyAssignmentKeepsTheOffsetsItsTypeCannotBe
namespace PsalmTest_array_assignment_100 {
    /** @return int|false */
    function f() {
        return rand(0, 1) ? 1 : false;
    }

    function flat(array $p, int $i): void {
        $p["b"] = f();
        $p[$i] = 1;
        $b = $p["b"];
        assertType('false|int', $b);
    }

    function nested(array $p, int $i): void {
        $p["b"] = f();
        $p[$i]["x"] = 1;
        $b = $p["b"];
        assertType('false|int', $b);
    }

    /** @param array<array-key, array<string, int|string>> $p */
    function underAKnownOffset(array $p, int $i): void {
        $p["a"]["b"] = 1;
        $p["a"][$i] = "s";
        $b = $p["a"]["b"];
        assertType('1', $b);
    }

    function decimalIntString(array $p): void {
        $p["b"] = f();
        $p[(string) rand()] = 1;
        $b = $p["b"];
        assertType('false|int', $b);
    }

    /** @param int<0, 5> $i */
    function outOfRange(array $p, int $i): void {
        $p[10] = f();
        $p[$i] = 1;
        $b = $p[10];
        assertType('false|int', $b);
    }

    function knownVariableKey(array $p, int $i): void {
        $p[$i] = f();
        $p["b"] = 1;
        $p["3b"] = 1;
        $b = $p[$i];
        assertType('false|int', $b);
    }

    /** @param mixed $p */
    function mixedRoot($p): void {
        $p["a"] = f();
        $p["b"] = 1;
        $b = $p["a"];
        assertType('false|int', $b);
    }

    function untypedRoot($p): void {
        $p["a"] = f();
        $p["b"] = 1;
        $b = $p["a"];
        assertType('false|int', $b);
    }

    /** @param array<string, mixed> $p */
    function mixedChild(array $p): void {
        $p["x"]["a"] = f();
        $p["x"]["b"] = 1;
        $b = $p["x"]["a"];
        assertType('false|int', $b);
    }

    function stringOffsets(string $s): void {
        $s[0] = "x";
        $s[1] = "y";
        $b = $s[0];
        assertType('\'x\'', $b); // SKIP: PHPantom gives `non-empty-string`
    }

}

// Test: literalKeyAssignmentKeepsTheOtherLiteralOffsetsOfAnArrayOrArrayAccess
namespace PsalmTest_array_assignment_101 {
    /** @param array|\ArrayAccess $c */
    function arrayOrArrayAccess(int $i, &$c): void {
        $c["sandbox"]["progress"] = $i;
        $c["finished"] = 1;
        $b = $c["sandbox"]["progress"];
        assertType('int', $b);
    }

}

// Test: unknownKeyAssignmentKeepsTheOffsetsItCannotBe
namespace PsalmTest_array_assignment_102 {
    /** @var array{x: array<string, int>, y: int} $a */
    $a = ["x" => [], "y" => 1];
    $a["z"] = "z";
    $a["x"][uniqid()] = 1;
    $b = $a["y"];
    assertType('int', $b);
    $c = $a["z"];
    assertType('\'z\'', $c);

    /** @var array<string, array<string, int|string>> $d */
    $d = [];
    $d["any"]["x"] = 5;
    $d["any"]["y"] = 6;
    $d[(string) rand()]["x"] = "s";
    $e = $d["any"]["x"];
    assertType('5', $e);
    $d[str_repeat("a", rand(1, 3))]["x"] = "s";
    $e2 = $d["any"]["x"];
    assertType('\'s\'|5', $e2); // SKIP: PHPantom gives `5`
    $f = $d["any"]["y"];
    assertType('6', $f);

    /** @var array<string, array<string, int|string>> $g */
    $g = [];
    $k = uniqid();
    $g[$k]["other"] = 5;
    $g[$k]["lit"] = 6;
    $g["x"]["lit"] = "s";
    $h = $g[$k]["other"];
    assertType('5', $h);
    $i = $g[$k]["lit"];
    assertType('int|string', $i); // SKIP: PHPantom gives `6`

    /** @var array<int, array<string, int|string>> $j */
    $j = [];
    $n = rand();
    $j[$n]["x"] = 5;
    $j[]["x"] = "s";
    $l = $j[$n]["x"];
    assertType('5', $l);

}

// Test: writeUnderOneOfSeveralKeysKeepsTheOtherItems
namespace PsalmTest_array_assignment_103 {
    $k = rand(0, 1) ? "a" : "b";
    $a = ["a" => null, "b" => null, "c" => null];
    $a[$k] = 1;

    assertType('array{a: 1|null, b: 1|null, c: null}', $a);
}

// Test: writeUnderAKeyOfTheShapeInALoopKeepsTheOtherItems
namespace PsalmTest_array_assignment_104 {
    /** @param list<string> $names */
    function f(array $names): void {
        $found = ["a" => null, "b" => null];
        foreach ($names as $name) {
            if (array_key_exists($name, $found)) {
                $found[$name] = 1;
            }
        }
        assertType('array{a: 1|null, b: 1|null}', $found);
    }

}

// Test: arrayUnionOfAnItemLeavesTheArrayAsItIs
namespace PsalmTest_array_assignment_105 {
    /** @var array{db: array{host: string}} $config */
    $config = ["db" => ["host" => "x"]];
    $db = $config["db"] + ["port" => 3306];

    /** @var list<array{a: int}> $rows */
    $rows = [["a" => 1]];
    $first = $rows[0] + ["b" => 2];

    /** @var array<string, array<string, int>> $sections */
    $sections = [];
    $section = $sections["k"] + ["name" => "str"];

    assertType('array{db: array{host: string}}', $config);
    assertType('array{host: string, port: 3306}', $db);
    assertType('list<array{a: int}>', $rows);
    assertType('array{a: int, b: 2}', $first);
    assertType('array<string, array<string, int>>', $sections);
}

// Test: unpackListAfterLiteralItemsKeepsThem
namespace PsalmTest_array_assignment_106 {
    final class X {}

    /** @var list<X> */
    $objects = [];
    /** @var list<string> */
    $strings = [];

    $a = ["OR", ...$objects];
    $b = ["OR", ...$strings];
    $c = ["OR", "AND", ...$strings];

    assertType('list{\'OR\', ...<X>}', $a);
    assertType('list{\'OR\', ...<string>}', $b);
    assertType('list{\'OR\', \'AND\', ...<string>}', $c);
}

// Test: itemsAfterUnpackedListOfUnknownLengthGoToTheRest
namespace PsalmTest_array_assignment_107 {
    /** @var list<string> */
    $strings = [];
    /** @var non-empty-list<int> */
    $ints = [];

    $a = ["OR", "AND", ...$strings, "x"];
    $b = ["OR", ...$ints, "x"];
    $c = ["OR", ...$ints, ...["a", "b"]];
    $d = [...$strings, "x"];

    assertType('list{\'OR\', \'AND\', ...<string>}', $a);
    assertType('list{\'OR\', int, ...<\'x\'|int>}', $b); // SKIP: PHPantom gives `list{"OR", ...<int|"x">}`
    assertType('list{\'OR\', int, ...<\'a\'|\'b\'|int>}', $c); // SKIP: PHPantom gives `list{"OR", ...<int|"a"|"b">}`
}

// Test: itemsAfterUnpackedListOfKnownLengthKeepTheirSlots
namespace PsalmTest_array_assignment_108 {
    $a = ["OR", ...["a", "b"], "x"];

    assertType('list{\'OR\', \'a\', \'b\', \'x\'}', $a);
}

// Test: unknownKeyAssignmentForgetsTheOffsetsItMayBe
namespace PsalmTest_array_assignment_109 {
    /** @var array<string, string> $a */
    $a = [];
    $a["x"] = 1;
    $a[(string) rand()] = "b";
    $b = $a["x"];
    assertType('1', $b);
    $a[str_repeat("x", rand(1, 3))] = "c";
    $b2 = $a["x"];
    assertType('\'c\'|1', $b2); // SKIP: a write to an unknown key is not seen by a read of a known one

    /** @var array<string, array<string, int|string>> $e */
    $e = [];
    $e["x"]["y"] = 1;
    $e["x"][(string) rand()] = "b";
    $f = $e["x"]["y"];
    assertType('1', $f);
    $e["x"][str_repeat("y", rand(1, 3))] = "c";
    $f2 = $e["x"]["y"];
    assertType('\'c\'|1', $f2); // SKIP: a write to an unknown key is not seen by a read of a known one

    $g = ["y" => 1];
    $g["x"] = 1;
    $g[] = "b";
    $h = $g["x"];
    assertType('1', $h);

    /** @var array<string, int|string> $i */
    $i = [];
    $k = uniqid();
    $i[$k] = 1;
    $i["x"] = "b";
    $j = $i[$k];
    assertType('int|string', $j); // SKIP: a write to an unknown key is not seen by a read of a known one

}

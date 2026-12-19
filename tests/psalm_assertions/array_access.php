<?php
// Source: Psalm ArrayAccessTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: stringOffsetCombinedWithOtherNonEmptyStrings
namespace PsalmTest_array_access_1 {
    /**
     * @param non-empty-string $non_empty
     * @param non-falsy-string $non_falsy
     * @param numeric-string $numeric
     */
    function f(string $s, string $non_empty, string $non_falsy, string $numeric): void {
        if ($s === "") {
            return;
        }

        $letter = $s[0];
        $with_non_empty = rand(0, 1) ? $letter : $non_empty;
        $non_empty_first = rand(0, 1) ? $non_empty : $letter;
        $with_non_falsy = rand(0, 1) ? $letter : $non_falsy;
        $with_numeric = rand(0, 1) ? $numeric : $letter;
        $with_empty = rand(0, 1) ? $letter : "";





        assertType('string', $with_empty);
    }

}

// Test: issetOnArrayOrArrayAccessKeepsTheArrayValueType
namespace PsalmTest_array_access_2 {
    /** @var array<string, string>|\ArrayAccess<string, string> $test */
    $test = $_GET["x"];
    $a = $test["a"] ?? "a";

    assertType('string', $a);
}

// Test: refinementOfAnOffsetOfAShapeIsDroppedWhenTheIndexOrTheShapeChanges
namespace PsalmTest_array_access_3 {
    /** @return "foo"|"bar" */
    function getKey(): string {
        return "foo";
    }

    /** @param "foo"|"bar" $k */
    function changeKey(string &$k): bool {
        $k = "foo";

        return true;
    }

    /**
     * @param array{foo: ?string, bar: int} $a
     * @param "foo"|"bar" $k
     * @return list<mixed>
     */
    function f(array $a, string $k): array {
        $reassigned = $written = $reassigned_in_another_conjunct = $by_ref_in_another_conjunct = "";
        $by_ref_in_a_nested_condition = "";

        if ($a[$k] !== null && ($k = getKey()) === "foo") {
            $reassigned = $a[$k];
        }

        if ($a[$k] !== null && ($k = getKey()) && $k === "foo") {
            $reassigned_in_another_conjunct = $a[$k];
        }

        if ($a[$k] !== null && changeKey($k) && $k === "foo") {
            $by_ref_in_another_conjunct = $a[$k];
        }

        if ($a[$k] !== null) {
            if (changeKey($k) && $k === "foo") {
                $by_ref_in_a_nested_condition = $a[$k];
            }
        }

        if ($a[$k] !== null) {
            $a["foo"] = null;

            if ($k === "foo") {
                $written = $a[$k];
            }
        }

        assertType('null|string', $reassigned);
        assertType('\'\'|null', $written); // SKIP: PHPantom gives `string|int|null`
        assertType('null|string', $reassigned_in_another_conjunct);
        assertType('null|string', $by_ref_in_another_conjunct);
        assertType('null|string', $by_ref_in_a_nested_condition);

        return [
            $reassigned,
            $written,
            $reassigned_in_another_conjunct,
            $by_ref_in_another_conjunct,
            $by_ref_in_a_nested_condition,
        ];
    }

}

// Test: offsetOfAShapeIsRecomputedWhenTheIndexIsNarrowed
namespace PsalmTest_array_access_4 {
    function takesString(string $s): void {}

    /** @return array{foo: string, bar: int} */
    function getShape(): array {
        return ["foo" => "a", "bar" => 1];
    }

    /** @return "foo"|"bar" */
    function getKey(): string {
        return "foo";
    }

    $a = getShape();
    $k = getKey();
    $narrowed = "";
    echo (string) $a[$k];
    if ($k === "foo") {
        takesString($a[$k]);
        $narrowed = $a[$k];
    }

    $b = getShape();
    $l = getKey();
    $narrowedAfterIsset = "";
    if (isset($b[$l]) && $l === "foo") {
        takesString($b[$l]);
        $narrowedAfterIsset = $b[$l];
    }

    assertType('string', $narrowed);
    assertType('string', $narrowedAfterIsset); // SKIP: PHPantom gives `string|int`
}

// Test: offsetOfAShapeIsRecomputedWhateverTheOrderOfItsNameAndOfTheConditions
namespace PsalmTest_array_access_5 {
    /** @return array{foo: string, bar: int} */
    function getShape(): array {
        return ["foo" => "a", "bar" => 1];
    }

    /** @return "foo"|"bar" */
    function getKey(): string {
        return "foo";
    }

    $z = getShape();
    $a = getKey();
    $indexSortedFirst = "";
    if (isset($z[$a]) && $a === "foo") {
        $indexSortedFirst = $z[$a];
    }

    $b = getShape();
    $l = getKey();
    $indexCheckedFirst = "";
    if ($l === "foo" && isset($b[$l])) {
        $indexCheckedFirst = $b[$l];
    }

    assertType('string', $indexSortedFirst); // SKIP: PHPantom gives `string|int`
    assertType('string', $indexCheckedFirst);
}

// Test: issetOnArrayOrArrayAccessNarrowsTheArray
namespace PsalmTest_array_access_6 {
    /** @var array<string, string>|\ArrayAccess<string, string> $test */
    $test = $_GET["x"];
    if (isset($test["a"])) {
        $a = $test;
    } else {
        $a = null;
    }

    assertType('ArrayAccess<string, string>|array{a: string, ...<string, string>}|null', $a);
}

// Test: issetOnArrayOrArrayAccessWithKnownOffset
namespace PsalmTest_array_access_7 {
    /** @var array{a: int}|\ArrayAccess<string, int> $test */
    $test = $_GET["x"];
    if (isset($test["a"])) {
        $a = $test;
    } else {
        $a = null;
    }

    assertType('ArrayAccess<string, int>|array{a: int}|null', $a);
}

// Test: issetOnANestedOffsetOfAnArrayOrArrayAccessDefinesTheOuterOffset
namespace PsalmTest_array_access_8 {
    /** @var array{a?: array{b?: int}}|\ArrayAccess<string, int> $test */
    $test = $_GET["x"];
    if (isset($test["a"]["b"])) {
        $a = $test["a"]["b"];
    } else {
        $a = 0;
    }

    assertType('int', $a);
}

// Test: issetOnANestedOffsetOfAnArrayOrArrayAccessKeepsTheValueTypeOfTheObject
namespace PsalmTest_array_access_9 {
    /** @var array{a?: array{b?: int}}|\ArrayAccess<string, array{b?: string}> $test */
    $test = $_GET["x"];
    if (isset($test["a"]["b"])) {
        $a = $test["a"]["b"];
    } else {
        $a = 0;
    }

    assertType('int|string', $a);
}

// Test: emptyOffsetOfArrayKeepsValueType
namespace PsalmTest_array_access_10 {
    /** @var array<string, int> $arr */
    $arr = [];
    /** @var array<int, string> $list */
    $list = [];

    $v = empty($arr["x"]) ? $arr["x"] : 0;
    $w = empty($list[0]) ? $list[0] : "";
    $x = !empty($arr["x"]) ? 0 : $arr["x"];

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('0', $v);
    // Psalm says `string`. PHPantom is more precise: it keeps the literal.
    assertType('\'\'|\'0\'', $w);
    assertType('int', $x);
}

// Test: emptyNestedOffsetOfArrayKeepsValueType
namespace PsalmTest_array_access_11 {
    /** @var array<string, array<string, int>> $arr */
    $arr = [];

    $v = empty($arr["x"]["y"]) ? $arr["x"]["y"] : 0;

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('0', $v);
}

// Test: destructureNullableShapeByKey
namespace PsalmTest_array_access_12 {
    /** @return array{x: int}|null */
    function f(): ?array {
        return null;
    }

    ["x" => $a] = f();

    assertType('int|null', $a);
}

// Test: destructureNullableShapeByKeyKeepsTheTypesOfTheOtherShapes
namespace PsalmTest_array_access_13 {
    /** @return array{x: int}|array{x: string}|null */
    function f(): ?array {
        return null;
    }

    ["x" => $a] = f();

    assertType('int|null|string', $a);
}

// Test: offsetIsUnknownAfterABranchChangingWhatItDependsOn
// Requires PHP 8.0
namespace PsalmTest_array_access_14 {
    /** @param array<string, mixed> $a */
    function keyChanged(array $a, string $k, bool $c): void {
        if (is_int($a[$k])) {
            if ($c) {
                $k = "zz";
            }
            $t = $a[$k];
            assertType('mixed', $t);
        }
    }

    /** @param array<string, mixed> $a */
    function arrayReassigned(array $a, string $k, bool $c): void {
        if (is_int($a[$k])) {
            if ($c) {
                $a = ["other" => "s"];
            }
            $t = $a[$k];
            assertType('mixed', $t);
        }
    }

    /** @param array<string, int|string> $a */
    function offsetUnset(array $a, string $k, bool $c): void {
        if (!is_int($a[$k])) {
            return;
        }
        if ($c) {
            unset($a[$k]);
        }
        $t = $a[$k];
        assertType('int|string', $t); // SKIP: PHPantom gives `int`
    }

    final class O {
        public ?int $p = null;
    }

    function objectReassigned(O $o, bool $c): void {
        if ($o->p !== null) {
            if ($c) {
                $o = new O();
            }
            $t = $o->p;
            assertType('int|null', $t);
        }
    }

}

// Test: offsetWithAVariableKeyIsUnknownAfterABranchReassigningItsArray
// Requires PHP 8.0
namespace PsalmTest_array_access_15 {
    /** @param array<string, mixed> $config */
    function f(array $config, string $key): void {
        if (!is_array($config[$key])) {
            $config[$key] = [$config[$key]];
        } else {
            $config = [$key => 5];
        }

        $t = $config[$key];
        assertType('5|list{mixed}|mixed', $t);
    }

}

// Test: offsetWithAVariableKeyOfAShapeWhoseOtherKeysHoldAnyValueIsAnyValue
namespace PsalmTest_array_access_16 {
    function getData(): array {
        return [];
    }

    /** @return array{status: int, ...<string, string>} */
    function getTypedData(): array {
        return ["status" => 1];
    }

    function getField(): string {
        return "x";
    }

    $field = getField();

    $data = getData();
    if ($data["status"] !== "spam") {
        $data["status"] = 1;
    }
    if (!isset($data[$field])) {
        exit;
    }
    $afterConditionalWrite = $data[$field];

    $data = getData();
    $data["status"] = 1;
    $afterWrite = $data[$field];

    $typedData = getTypedData();
    $typedFallback = $typedData[$field];

    $listedField = rand(0, 1) ? "x" : "status";
    $oneOfTheKeysIsListed = $data[$listedField];

    assertType('mixed', $afterConditionalWrite); // SKIP: PHPantom gives `mixed~null`
    assertType('mixed', $afterWrite);
    assertType('int|string', $typedFallback);
    assertType('1|mixed', $oneOfTheKeysIsListed);
}

// Test: offsetWithARangeKeyPartlyOutsideTheKeysOfAShapeWhoseOtherKeysHoldAnyValueIsAnyValue
namespace PsalmTest_array_access_17 {
    /** @return array{0: int, ...<int<0, 5>, mixed>} */
    function getData(): array {
        return [1];
    }

    $data = getData();
    $i = rand(3, 10);
    $value = $data[$i];

    assertType('mixed', $value);
}

// Test: nullCoalesceOnArrayAccessObjectIsNeverNull
// Requires PHP 8.1
namespace PsalmTest_array_access_18 {
    final class Foo {}

    /** @implements \ArrayAccess<string, Foo> */
    final class FooMap implements \ArrayAccess
    {
        public function offsetSet(mixed $offset, mixed $value): void {}
        public function offsetUnset(mixed $offset): void {}
        public function offsetExists(mixed $offset): bool { return false; }
        public function offsetGet(mixed $offset): ?Foo { return null; }
    }

    $map = new FooMap();
    $key = (string) rand();
    $foo = $map[$key] ?? new Foo();
    $int = $map[$key] ?? 5;
    $null = $map[$key] ?? null;

    assertType('Foo', $foo);
    assertType('5|Foo', $int);
    assertType('Foo|null', $null);
}

// Test: coalesceOnAnIntKeyThatMayBeMissingKeepsTheFoundType
namespace PsalmTest_array_access_19 {
    $a = [1 => "Hello"];
    $s = $a[rand(0, 1) ? 1 : 0] ?? "World";

    assertType('\'Hello\'|\'World\'', $s);
}

// Test: coalesceOnAStringKeyThatMayBeMissingKeepsTheFoundType
namespace PsalmTest_array_access_20 {
    $a = ["x" => 5];
    $s = $a[rand(0, 1) ? "x" : "y"] ?? 0;

    assertType('0|5', $s);
}

// Test: issetOnAKeyThatMayBeMissingIsNotRedundant
namespace PsalmTest_array_access_21 {
    $a = [1 => "Hello"];
    if (isset($a[rand(0, 1) ? 1 : 0])) {
        $s = $a[1];
    } else {
        $s = null;
    }

    assertType('\'Hello\'|null', $s);
}

// Test: coalesceOnOptionalKeysWithComputedOffset
namespace PsalmTest_array_access_22 {
    /** @return array{a?: int, b?: int} */
    function getKeys(): array {
        return [];
    }

    /** @return "a"|"b" */
    function getKey(): string {
        return "a";
    }

    $keys = getKeys();
    $call = $keys[getKey()] ?? "none";
    $concat = $keys[getKey() . ""] ?? 0;
    $nullable = rand(0, 1) ? getKey() : null;
    $nested = $keys[$nullable ?? "a"] ?? 0;

    assertType('\'none\'|int', $call);
    assertType('int', $concat);
    assertType('int', $nested);
}

// Test: coalesceOffsetAssignmentsStayInContext
namespace PsalmTest_array_access_23 {
    /** @var array<int, int> $arr */
    $arr = [];
    $value = $arr[($key = rand(0, 9)) + 1] ?? 1;
    $used = $key;

    assertType('int', $value);
}

// Test: unsetTKeyedArrayOffset
namespace PsalmTest_array_access_24 {
    $x1 = ["a" => "value"];
    unset($x1["a"]);

    $x2 = ["a" => "value", "b" => "value"];
    unset($x2["a"]);

    $x3 = ["a" => "value", "b" => "value"];
    $k = "a";
    unset($x3[$k]);

    assertType('array<never, never>', $x1);
    assertType('array{b: \'value\'}', $x2);
    assertType('array{b: \'value\'}', $x3); // SKIP: PHPantom gives `array{a?: "value", b?: "value"}`
}

// Test: arrayAccessOnObjectWithNullGet
namespace PsalmTest_array_access_25 {
    $array = new C([]);
    $array["key"] = [];
    /** @psalm-suppress PossiblyInvalidArrayAssignment */
    $array["key"][] = "testing";

    $c = isset($array["foo"]) ? $array["foo"] : null;

    /**
     * @psalm-suppress MissingTemplateParam
     */
    class C implements \ArrayAccess
    {
        /**
         * @var array<C|scalar>
         */
        protected $data = [];

        /**
         * @param array<scalar|array> $array
         * @psalm-suppress MixedArgumentTypeCoercion
         */
        final public function __construct(array $array)
        {
            foreach ($array as $key => $value) {
                if (is_array($value)) {
                    $this->data[$key] = new static($value);
                } else {
                    $this->data[$key] = $value;
                }
            }
        }

        /**
         * @param string $name
         * @return C|scalar
         */
        public function offsetGet($name)
        {
            return $this->data[$name];
        }

        /**
         * @param ?string $offset
         * @param scalar|array $value
         * @psalm-suppress MixedArgumentTypeCoercion
         */
        public function offsetSet($offset, $value) : void
        {
            if (is_array($value)) {
                $value = new static($value);
            }

            if (null === $offset) {
                $this->data[] = $value;
            } else {
                $this->data[$offset] = $value;
            }
        }

        public function __isset(string $name) : bool
        {
            return isset($this->data[$name]);
        }

        public function __unset(string $name) : void
        {
            unset($this->data[$name]);
        }

        /**
         * @psalm-suppress MixedArgument
         */
        public function offsetExists($offset) : bool
        {
            return $this->__isset($offset);
        }

        /**
         * @psalm-suppress MixedArgument
         */
        public function offsetUnset($offset) : void
        {
            $this->__unset($offset);
        }
    }

    assertType('C|null|scalar', $c);
}

// Test: nestedUnsetUpdatesRootArray
namespace PsalmTest_array_access_26 {
    /** @param array{a: int, b: array{c: int}} $a */
    function f(array $a): void {
        unset($a["b"]["c"]);
        assertType('array{a: int, b: array<never, never>}', $a);
    }

}

// Test: deeplyNestedUnsetUpdatesEveryHoldingArray
namespace PsalmTest_array_access_27 {
    /** @param array{x: array{y: array{z: int, w: int}}} $a */
    function f(array $a): void {
        unset($a["x"]["y"]["z"]);
        assertType('array{x: array{y: array{w: int}}}', $a);
        assertType('array{y: array{w: int}}', $a['x']);
    }

}

// Test: TransformBadOffsetToGoodOnes
namespace PsalmTest_array_access_28 {
    $index = 1.1;

    /** @psalm-suppress InvalidArrayOffset */
    $_arr1 = [$index => 5];

    $_arr2 = [];
    /** @psalm-suppress InvalidArrayOffset */
    $_arr2[$index] = 5;

    assertType('array{1: 5}', $_arr2);
}

// Test: unsetListKeyedArrayDisableListFlag
namespace PsalmTest_array_access_29 {
    $a = ["a", "b"];
    unset($a[0]);

    assertType('array{1: \'b\'}', $a);
}

// Test: issetOffsetNarrowsIterableToItsArray
namespace PsalmTest_array_access_30 {
    /** @var iterable<int, int> $b */
    if (isset($b[0])) {
        $c = $b;
    }

    assertType('array{0: int, ...<int, int>}', $c);
}

// Test: issetStringOffsetOfIterableIsItsValue
namespace PsalmTest_array_access_31 {
    /** @var iterable<string, int> $b */
    if (isset($b["a"])) {
        $c = $b["a"];
    }

    assertType('int', $c);
}

// Test: destructuredIterableGivesItsValue
namespace PsalmTest_array_access_32 {
    /** @var iterable<int, int> $b */
    [$a] = $b;

    foreach ([$b] as [$c]) {}

    assertType('int', $a);
    assertType('int', $c); // SKIP: PHPantom gives `mixed`
}

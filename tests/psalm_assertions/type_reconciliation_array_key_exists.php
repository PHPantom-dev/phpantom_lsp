<?php
// Source: Psalm TypeReconciliation/ArrayKeyExistsTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: arrayKeyExistsOfAStringInAnArrayOfIntKeysNarrowsItToTheKeysAsStrings
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_array_key_exists_1 {
    final class Codes {
        public const MAP = ["AA" => "971", "BB" => "972"];
    }

    function lookup(string $zip): string {
        $prefix = substr($zip, 0, 3);
        $flipped = array_flip(Codes::MAP);

        if (array_key_exists($prefix, $flipped)) {
            assertType('"971"|"972"', $prefix);
            return $flipped[$prefix];
        }

        return "XX";
    }

    function ofInts(string|int $key): string {
        $items = [971 => "x", 972 => "y"];

        if (array_key_exists($key, $items)) {
            assertType('"971"|"972"|971|972', $key);
            return $items[$key];
        }

        return "z";
    }

}

// Test: negatedKeyCheckKeepsWhatTheOtherOffsetsOfAnArrayHold
namespace PsalmTest_type_reconciliation_array_key_exists_2 {
    function f(array $options): string {
        if (!isset($options["b"]) || !is_string($options["b"])) {
            return "";
        }
        if (isset($options["a"])) {
            return "a";
        } else {
            assertType('string', $options['b']);
            return $options["b"];
        }
    }

    /** @param array<string, int|string> $options */
    function g(array $options): string {
        $options["b"] = "x";
        if (!array_key_exists("a", $options)) {
            assertType('\'x\'', $options['b']);
            return $options["b"];
        }
        return "";
    }

}

// Test: negatedIssetRemovesAShapeThatAlwaysHasTheKey
namespace PsalmTest_type_reconciliation_array_key_exists_3 {
    /** @param int|array{retry_in: int} $foo */
    function f($foo): void {
        if (isset($foo["retry_in"])) {
            return;
        }
        assertType('int', $foo);
    }

    /** @param int|array{retry_in: int, ...<string, string>} $foo */
    function withFallback($foo): void {
        if (!isset($foo["retry_in"])) {
            assertType('int', $foo); // SKIP: PHPantom gives `int|array{retry_in: int, ...<string, string>}`
        }
    }

    /** @param string|list{int, int} $foo */
    function ofList($foo): void {
        if (!isset($foo[1])) {
            assertType('string', $foo);
        }
    }

    final class C {
        /** @var int|array{retry_in: int} */
        public $p = 1;

        public function m(): void {
            if (!isset($this->p["retry_in"])) {
                assertType('int', $this->p); // SKIP: PHPantom gives `int|array{retry_in: int}`
            }
        }
    }

}

// Test: negatedIssetKeepsAShapeWhoseKeyMayBeNull
namespace PsalmTest_type_reconciliation_array_key_exists_4 {
    /** @param int|array{retry_in: ?int} $foo */
    function nullable($foo): void {
        if (!isset($foo["retry_in"])) {
            assertType('array{retry_in: int|null}|int', $foo);
        }
    }

    /** @param int|array{retry_in: mixed} $foo */
    function ofMixed($foo): void {
        if (!isset($foo["retry_in"])) {
            assertType('array{retry_in: mixed}|int', $foo);
        }
    }

    /**
     * @template T of ?int
     * @param int|array{retry_in: T} $foo
     */
    function ofNullableTemplate($foo): int {
        if (!isset($foo["retry_in"]) && is_array($foo)) {
            return 0;
        }
        return 1;
    }

}

// Test: negatedIssetRemovesAShapeWithAKeyOfANonNullTemplate
namespace PsalmTest_type_reconciliation_array_key_exists_5 {
    /**
     * @template T of int
     * @param int|array{retry_in: T} $foo
     */
    function f($foo): void {
        if (!isset($foo["retry_in"])) {
            assertType('int', $foo);
        }
    }

}

// Test: negatedIssetOfAMagicPropertyOffsetKeepsItsShape
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_array_key_exists_6 {
    /** @property int|array{retry_in: int} $p */
    final class Bag {
        public function __get(string $name): mixed {
            return ["retry_in" => 1];
        }

        public function __isset(string $name): bool {
            return false;
        }
    }

    function f(Bag $bag): void {
        if (!isset($bag->p["retry_in"])) {
            assertType('array{retry_in: int}|int', $bag->p);
        }
    }

}

// Test: negatedIssetOfANestedOffsetKeepsTheOuterShape
namespace PsalmTest_type_reconciliation_array_key_exists_7 {
    /** @param array{a: int|array{b: int}} $foo */
    function f(array $foo): void {
        if (!isset($foo["a"]["b"])) {
            assertType('array{a: array{b: int}|int}', $foo);
        }
    }

}

// Test: arrayKeyExistsOfASingleLiteralKeyRequiresIt
namespace PsalmTest_type_reconciliation_array_key_exists_8 {
    /**
     * @param array{foo?: "hello", bar?: "world"} $optionalKeys
     * @param "foo" $key
     */
    function stringKey(array $optionalKeys, string $key): void {
        if (array_key_exists($key, $optionalKeys)) {
            assertType('array{bar?: \'world\', foo: \'hello\'}', $optionalKeys); // SKIP: PHPantom gives `array{foo: "hello", bar?: "world"}`
        }
    }

    /**
     * @param array{1?: "a", 2?: "b"} $optionalKeys
     * @param 2 $key
     */
    function intKey(array $optionalKeys, int $key): void {
        if (array_key_exists($key, $optionalKeys)) {
            assertType('array{1?: \'a\', 2: \'b\'}', $optionalKeys);
        }
    }

}

// Test: arrayKeyExistsOfAKeyASealedShapeDoesNotListDoesNotAddItAfterTheIf
namespace PsalmTest_type_reconciliation_array_key_exists_9 {
    function g(): array { return []; }

    /** @var array{foo: string} $a */
    $a = g();
    if (array_key_exists("bar", $a) && is_string($a["bar"])) {}
    $after = $a;

    assertType('array{foo: string}', $after);
}

// Test: arrayKeyExistsRemovesNullFromANullableArray
namespace PsalmTest_type_reconciliation_array_key_exists_10 {
    /** @return array<string, list<string>>|null */
    function config(): ?array {
        return random_int(0, 1) === 1 ? ["SN" => ["a"]] : null;
    }

    function hasSn(string $sn): bool {
        $cfg = config();
        /** @psalm-suppress PossiblyNullArgument */
        if (array_key_exists("SN", $cfg)) {
            assertType('array{SN: list<string>, ...<string, list<string>>}', $cfg);
            return in_array($sn, $cfg["SN"], true);
        }

        return false;
    }

}

// Test: arrayKeyExistsRemovesFalseAndNullFromTheArray
namespace PsalmTest_type_reconciliation_array_key_exists_11 {
    /**
     * @param array{SN?: int}|false|null $cfg
     * @psalm-suppress PossiblyNullArgument
     * @psalm-suppress PossiblyFalseArgument
     */
    function f($cfg): void {
        if (key_exists("SN", $cfg)) {
            assertType('array{SN: int}', $cfg);
        }
    }

}

// Test: arrayKeyExistsRemovesNullFromANestedArrayAndAPropertyArray
namespace PsalmTest_type_reconciliation_array_key_exists_12 {
    /**
     * @param array{a?: array<string, int>|null} $x
     * @psalm-suppress PossiblyUndefinedArrayOffset
     * @psalm-suppress PossiblyNullArgument
     */
    function f(array $x): void {
        if (array_key_exists("SN", $x["a"])) {
            assertType('array{a: array{SN: int, ...<string, int>}}', $x); // SKIP: PHPantom gives `array{a?: array<string, int>|null}`
        }
    }

    final class C {
        /** @var array<string, int>|null */
        public ?array $p = null;

        /** @psalm-suppress PossiblyNullArgument */
        public function m(): void {
            if (array_key_exists("SN", $this->p)) {
                assertType('array{SN: int, ...<string, int>}', $this->p);
            }
        }
    }

}

// Test: arrayKeyExistsKeepsAnArrayAccessOfAKnownTypeBeforePhp8
// Requires PHP 7.4
namespace PsalmTest_type_reconciliation_array_key_exists_13 {
    /**
     * @param array<string, int>|\ArrayAccess<string, int> $a
     */
    function f($a): void {
        if (array_key_exists("k", $a)) {
            assertType('ArrayAccess<string, int>|array{k: int, ...<string, int>}', $a);
        }
    }

}

// Test: arrayKeyExistsRemovesNullAfterANegatedCheck
namespace PsalmTest_type_reconciliation_array_key_exists_14 {
    /**
     * @param array<string, int>|null $a
     * @psalm-suppress PossiblyNullArgument
     */
    function f(?array $a): int {
        if (!array_key_exists("x", $a)) {
            return 0;
        }

        assertType('array{x: int, ...<string, int>}', $a);
        return $a["x"];
    }

    /**
     * @param array<string, int>|null $a
     * @psalm-suppress PossiblyNullArgument
     */
    function g(?array $a): int {
        if (!array_key_exists("x", $a)) {
            return 0;
        } else {
            assertType('array{x: int, ...<string, int>}', $a);
            return $a["x"];
        }
    }

}

// Test: arrayKeyExistsAfterNegatedIssetOfAnOptionalNullableKeyLeavesNull
namespace PsalmTest_type_reconciliation_array_key_exists_15 {
    /** @param array{b?: ?string} $a */
    function f(array $a): void {
        if (!isset($a["b"]) && array_key_exists("b", $a)) {
            assertType('array{b: null}', $a); // SKIP: PHPantom gives `array{b: ?string}`
            $b = $a["b"];
            assertType('null', $b);
        }
    }

    /** @param array{b?: ?string} $a */
    function g(array $a): void {
        if (array_key_exists("b", $a) && !isset($a["b"])) {
            $b = $a["b"];
            assertType('null', $b);
        }
    }

    /** @param array{x: array{b?: ?int}} $a */
    function j(array $a): void {
        if (!isset($a["x"]["b"]) && array_key_exists("b", $a["x"])) {
            $b = $a["x"]["b"];
            assertType('null', $b);
        }
    }

    /** @param array{b?: ?string} $a */
    function i(array $a): void {
        if (isset($a["b"]) || !array_key_exists("b", $a)) {
            return;
        }

        $b = $a["b"];
        assertType('null', $b);
    }

    /** @param array{b?: ?string} $a */
    function k(array $a): void {
        if (!isset($a["b"])) {
            assertType('array{b?: null}', $a); // SKIP: PHPantom gives `array{b?: ?string}`
        }
    }

    /** @param array{b?: ?string} $a */
    function l(array $a): void {
        if (!isset($a["b"]) || $a["b"] === "ok") {
            if (array_key_exists("b", $a)) {
                $x = $a["b"];
                assertType('\'ok\'|null', $x);
            }
        }
    }

}

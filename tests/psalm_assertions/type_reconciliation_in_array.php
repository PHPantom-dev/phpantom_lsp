<?php
// Source: Psalm TypeReconciliation/InArrayTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: stringCastOfAScalarFoundInAListWithANumber
namespace PsalmTest_type_reconciliation_in_array_1 {
    /** @return string|int|null */
    function value() {
        return null;
    }

    $value = value();
    $found = in_array((string) $value, ["ls", "1"], true) ? $value : "none";

    assertType('int|null|string', $found);
}

// Test: negatedInArrayOfLiteralListOrCall
namespace PsalmTest_type_reconciliation_in_array_2 {
    final class A {
        public const NAMES = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l'];
    }

    function known(string $s): bool {
        return $s !== '';
    }

    function getName(): string {
        return '';
    }

    $name = getName();

    if (!in_array($name, A::NAMES, true) || !known($name)) {
        exit;
    }

    assertType('\'a\'|\'b\'|\'c\'|\'d\'|\'e\'|\'f\'|\'g\'|\'h\'|\'i\'|\'j\'|\'k\'|\'l\'', $name);
}

// Test: inArrayNullStrictNarrowsArrayValueType
namespace PsalmTest_type_reconciliation_in_array_3 {
    /**
     * @param array<string|null> $arr
     * @param list<string|null> $list
     * @param non-empty-list<string|null> $nonEmptyList
     * @param non-empty-array<int, string|null> $nonEmptyArr
     */
    function test(array $arr, array $list, array $nonEmptyList, array $nonEmptyArr): void {
        if (in_array(null, $arr, true)) {

            echo count($arr);
            return;
        }
        assertType('array<array-key, string>', $arr);

        if (in_array(null, $list, true)) {

            echo count($list);
            return;
        }
        assertType('list<string>', $list);

        if (!in_array(null, $nonEmptyList, true)) {

            echo count($nonEmptyList);
        }

        if (!in_array(null, $nonEmptyArr, true)) {

            echo count($nonEmptyArr);
        }
    }

}

// Test: inArrayBoolNeedlesNarrowArray
namespace PsalmTest_type_reconciliation_in_array_4 {
    /**
     * @param array<string|false> $strictFalse
     * @param array<string|false|null> $looseFalse
     * @param list<bool> $strictTrue
     * @param list<bool> $looseTrue
     */
    function test(array $strictFalse, array $looseFalse, array $strictTrue, array $looseTrue): void {
        if (!in_array(false, $strictFalse, true)) {
            assertType('array<array-key, string>', $strictFalse);
            echo count($strictFalse);
        }

        if (!in_array(false, $looseFalse)) {

            echo count($looseFalse);
        }

        if (!in_array(true, $strictTrue, true)) {
            assertType('list<false>', $strictTrue);
            echo count($strictTrue);
        }

        if (!in_array(true, $looseTrue)) {
            echo count($looseTrue);
        }
    }

}

// Test: inArrayTrueNonStrictKeepsEnumInArray
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_in_array_5 {
    enum Suit {
        case Hearts;
        case Spades;
    }

    /**
     * @param list<Suit|bool> $items
     * @param list<callable> $callbacks
     * @param non-empty-list<callable|false> $nonEmptyCallbacks
     * @param list<iterable> $iterables
     */
    function test(array $items, array $callbacks, array $nonEmptyCallbacks, array $iterables): void {
        if (!in_array(true, $items)) {
            assertType('list<false>', $items); // SKIP: PHPantom gives `list<Suit|bool>`
            echo count($items);
        }

        if (!in_array(true, $callbacks)) {
            assertType('array<never, never>', $callbacks); // SKIP: PHPantom gives `list<callable>`
            echo count($callbacks);
        }

        if (!in_array(true, $nonEmptyCallbacks)) {

            echo count($nonEmptyCallbacks);
        }

        if (!in_array(true, $iterables)) {
            assertType('list<iterable<mixed, mixed>>', $iterables);
            echo count($iterables);
        }
    }

}

// Test: inArrayNonStrictPositivePreservesLooseMatches
// Requires PHP 7.4
namespace PsalmTest_type_reconciliation_in_array_6 {
    /**
     * @param list<0> $zeros
     * @param list<1> $ones
     * @param list<0.0> $zeroFloats
     * @param list<\SimpleXMLElement> $xmls
     * @param list<object> $objects
     * @param array{a: 0, b?: string} $shape
     */
    function test(
        array $zeros,
        array $ones,
        array $zeroFloats,
        array $xmls,
        array $objects,
        array $shape
    ): void {
        if (in_array("00", $zeros)) {

            echo count($zeros);
        }

        if (in_array("foo", $zeros)) {

            echo count($zeros);
        }

        if (in_array("1.0", $ones)) {

            echo count($ones);
        }

        if (in_array("0.0", $zeroFloats)) {

            echo count($zeroFloats);
        }

        if (in_array(0, $xmls)) {

            echo count($xmls);
        }

        if (in_array(0, $objects)) {

            echo count($objects);
        }

        if (in_array("00", $shape)) {
            assertType('array{a: 0, b?: string}', $shape);
            echo $shape["a"];
        }
    }

}

// Test: inArrayLiteralAndEnumCaseNarrowArray
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_in_array_7 {
    enum Suit {
        case Hearts;
        case Spades;
    }

    /**
     * @param list<string> $strings
     * @param list<"a"|"b"> $literals
     * @param list<int<0, max>> $ints
     * @param list<Suit> $suits
     */
    function test(array $strings, array $literals, array $ints, array $suits): void {
        if (!in_array("", $strings, true)) {

            echo count($strings);
        }

        if (!in_array("a", $literals, true)) {
            assertType('list<"b">', $literals);
            echo count($literals);
        }

        if (!in_array(0, $ints, true)) {

            echo count($ints);
        }

        if (!in_array(Suit::Hearts, $suits, true)) {
            assertType('list<Suit::Spades>', $suits);
            echo count($suits);
        }
    }

}

// Test: inArrayNarrowsArrayShapeAndEmptyResult
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_in_array_8 {
    /**
     * @param array{a: string|null, b?: null} $shape
     * @param array{a: string, b?: string|null} $shapePositive
     * @param array<null> $onlyNulls
     * @param list<null> $onlyNullList
     * @param list<"0"|null> $zeroOrNull
     */
    function test(
        array $shape,
        array $shapePositive,
        array $onlyNulls,
        array $onlyNullList,
        array $zeroOrNull,
    ): void {
        if (!in_array(null, $shape, true)) {
            assertType('array{a: string}', $shape);
            echo $shape["a"];
        }

        if (in_array(null, $shapePositive, true)) {
            assertType('array{a: string, b: null}', $shapePositive); // SKIP: PHPantom gives `array{a: string, b?: string|null}`
            echo $shapePositive["a"];
        }

        if (!in_array(null, $onlyNulls, true)) {
            assertType('array<never, never>', $onlyNulls);
            echo count($onlyNulls);
        }

        if (!in_array(null, $onlyNullList, true)) {
            assertType('array<never, never>', $onlyNullList);
            echo count($onlyNullList);
        }

        if (!in_array(null, $zeroOrNull)) {
            assertType('list<"0">', $zeroOrNull); // SKIP: PHPantom gives `list<"0"|null>`
            echo count($zeroOrNull);
        }
    }

}

// Test: inArrayCompoundNamedArgsAndVariableNeedle
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_in_array_9 {
    /**
     * @param list<string|false|null> $a
     * @param list<string|null> $b
     * @param list<string|null> $c
     */
    function test(array $a, array $b, array $c): void {
        if (in_array(null, $a, true) || in_array(false, $a, true)) {
            return;
        }
        assertType('list<string>', $a);

        if (!in_array(haystack: $b, needle: null, strict: true)) {
            assertType('list<string>', $b); // SKIP: PHPantom gives `list<string|null>`
            echo count($b);
        }

        $needle = null;
        if (!in_array($needle, $c, true)) {
            assertType('list<string>', $c);
            echo count($c);
        }
    }

}

// Test: inArrayDoesNotOverNarrowWhenNeedleNotSingletonOrStrictUnknown
namespace PsalmTest_type_reconciliation_in_array_10 {
    /**
     * @param list<string|null> $a
     * @param list<string|null> $b
     * @param list<float> $c
     */
    function test(array $a, array $b, array $c, bool $strict, ?string $needle): void {
        if (!in_array(null, $a, $strict)) {
            assertType('list<null|string>', $a);
            echo count($a);
        }

        if (!in_array($needle, $b, true)) {
            assertType('list<null|string>', $b);
            echo count($b);
        }

        if (!in_array(NAN, $c, true)) {
            assertType('list<float>', $c);
            echo count($c);
        }
    }

}

// Test: inArrayMultiLiteralNeedleDoesNotNarrowHaystack
namespace PsalmTest_type_reconciliation_in_array_11 {
    /**
     * @param 'a'|'b' $x
     * @param list<'a'|'b'> $arr
     */
    function f(string $x, array $arr): void {
        if (!in_array($x, $arr, true)) {
            assertType('list<\'a\'|\'b\'>', $arr);
            echo count($arr);
        }
    }

}

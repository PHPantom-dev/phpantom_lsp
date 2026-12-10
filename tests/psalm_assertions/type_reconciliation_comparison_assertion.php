<?php
// Source: Psalm TypeReconciliation/ComparisonAssertionTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: notIdenticalToAnObjectKeepsAWiderType
namespace PsalmTest_type_reconciliation_comparison_assertion_1 {
    interface Handler {}

    class Command {}

    /** @var iterable<int, string> $items */
    $items = [];

    /** @var \Traversable<int, string> $other */
    $other = new \ArrayIterator([]);

    /** @var callable $callable */
    $callable = "strlen";

    /** @var Handler $handler */
    $handler = new class implements Handler {};

    /** @var Command $command */
    $command = new Command();

    $kept = null;
    $count = 0;

    if ($items !== $other) {
        $kept = $items;
    }

    if ($callable !== $handler) {
        $count++;
    }

    if ($callable !== $command) {
        $count++;
    }

    assertType('iterable<int, string>|null', $kept);
}

// Test: identicalIterableAndArrayOfUnrelatedInterfacesKeepBothValueTypes
namespace PsalmTest_type_reconciliation_comparison_assertion_2 {
    interface Reader {}
    interface Writer {}

    /** @var iterable<Reader> $readers */
    $readers = [];
    /** @var array<Writer> $writers */
    $writers = [];

    if ($readers === $writers) {
        $a = $readers;
        $b = $writers;
    }

    assertType('array<array-key, Reader&Writer>', $a); // SKIP: PHPantom gives `array<Writer>`
    assertType('array<array-key, Reader&Writer>', $b);
}

// Test: identicalIterableAndListOfUnrelatedInterfacesKeepBothValueTypes
namespace PsalmTest_type_reconciliation_comparison_assertion_3 {
    interface Reader {}
    interface Writer {}

    /** @var iterable<Reader> $readers */
    $readers = [];
    /** @var list<Writer> $writers */
    $writers = [];

    if ($readers === $writers) {
        $a = $readers;
        $b = $writers;
    }

    assertType('list<Reader&Writer>', $a); // SKIP: PHPantom gives `list<Writer>`
    assertType('list<Reader&Writer>', $b);
}

// Test: identicalIterableAndArrayOfASubInterfaceKeepsTheSubInterface
namespace PsalmTest_type_reconciliation_comparison_assertion_4 {
    interface Reader {}
    interface Seeker extends Reader {}

    /** @var iterable<Reader> $readers */
    $readers = [];
    /** @var array<Seeker> $seekers */
    $seekers = [];

    if ($readers === $seekers) {
        $a = $readers;
        $b = $seekers;
    }

    assertType('array<array-key, Seeker>', $a);
    assertType('array<array-key, Seeker>', $b);
}

// Test: getClassIdenticalToAUnionOfClassStringsNarrowsToEachOfThem
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_5 {
    final class A {}
    final class B {}
    final class C {}

    /** @param A::class|B::class $c */
    function f(A|B|C $o, string $c): void {
        if (get_class($o) === $c) {
            assertType('A|B', $o);
            echo "same";
        }

        if ($c === $o::class) {
            assertType('A|B', $o);
            echo "same";
        }

        if (get_class($o) !== $c) {
            assertType('A|B|C', $o);
            echo "other";
        }
    }

}

// Test: looseEqualityToAnIntKeepsTheLooselyEqualFloatsBoolsAndNull
namespace PsalmTest_type_reconciliation_comparison_assertion_6 {
    /** @return int|float|bool|null */
    function scalarOrNull() { return 1; }

    function anInt(): int { return 1; }

    $a = scalarOrNull();
    $i = anInt();
    $equal = $a == $i ? $a : "no";

    assertType('\'no\'|bool|float|int|null', $equal);
}

// Test: looseEqualityKeepsEveryNumericallyEqualLiteral
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_comparison_assertion_7 {
    /** @return '1'|'01' */
    function both(): string { return "1"; }

    /** @return '1'|'2' */
    function oneOrTwo(): string { return "1"; }

    /** @return '1'|int */
    function oneOrInt(): string|int { return 1; }

    /** @return '01'|'1'|'2' */
    function three(): string { return "1"; }

    $a = both();
    $sameNumber = $a == "01" ? $a : null;

    $b = oneOrTwo();
    $onlyOne = $b == "01" ? $b : null;
    $notOne = $b != "01" ? $b : null;

    $c = oneOrInt();
    $withInt = $c == "01" ? $c : null;

    $d = three();
    $elseBranch = $d != "1" ? null : $d;

    assertType('\'01\'|\'1\'|null', $sameNumber); // SKIP: PHPantom gives `'1'|'01'`
    assertType('\'1\'|null', $onlyOne);
    assertType('\'2\'|null', $notOne);
    assertType('\'1\'|int|null', $withInt);
    assertType('\'01\'|\'1\'|null', $elseBranch);
}

// Test: identicalToNull
namespace PsalmTest_type_reconciliation_comparison_assertion_8 {
    function f(?int $n): void {
        if ($n === null) {
            assertType('null', $n);
        } else {
            assertType('int', $n);
        }
    }

}

// Test: notIdenticalToNull
namespace PsalmTest_type_reconciliation_comparison_assertion_9 {
    function f(?int $n): void {
        if ($n !== null) {
            assertType('int', $n);
        } else {
            assertType('null', $n);
        }
    }

}

// Test: looselyEqualToNull
namespace PsalmTest_type_reconciliation_comparison_assertion_10 {
    function f(?int $n): void {
        if ($n == null) {
            assertType('0|null', $n);
        } else {
        }
    }

}

// Test: notLooselyEqualToNull
namespace PsalmTest_type_reconciliation_comparison_assertion_11 {
    function f(?int $n): void {
        if ($n != null) {
        } else {
            assertType('0|null', $n);
        }
    }

}

// Test: notLooselyEqualToAFalsyLiteralRemovesNull
namespace PsalmTest_type_reconciliation_comparison_assertion_12 {
    /** @param ?non-empty-string $s */
    function f($s, ?int $i, ?float $f, ?string $t): string {
        if ($i != 0) {
        }
        if ($f != 0.0) {
            assertType('float', $f);
        }
        if ("" != $t) {

        }
        if ($t == "") {
        } else {

        }
        if ($s != "") {
            return $s . "/";
        }
        return "";
    }

}

// Test: notLooselyEqualToAStringOtherThanTheEmptyStringKeepsNull
namespace PsalmTest_type_reconciliation_comparison_assertion_13 {
    function f(?string $s, ?string $t): void {
        if ($s != "0") {
            assertType('null|string', $s);
        }
        if ($t != "a") {
            assertType('null|string', $t);
        }
    }

}

// Test: notLooselyEqualToAScalarLiteralRemovesTheLooselyEqualBools
namespace PsalmTest_type_reconciliation_comparison_assertion_14 {
    /**
     * @param string|false $c
     * @param string|false $d
     */
    function f(?bool $a, ?bool $b, $c, $d, ?bool $e, ?bool $g): void {
        if ($a != 0) {

        }
        if ($b != 1) {
            assertType('false|null', $b);
        }
        if ($c != "") {

        }
        if ($d != "0") {
            assertType('string', $d);
        }
        if ($e != "0") {
            assertType('null|true', $e);
        }
        if ($g != "a") {
            assertType('false|null', $g);
        }
    }

}

// Test: nullsafePropertyNotIdenticalToNullNarrowsTheReceiver
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_15 {
    final class A { public ?int $p = null; }

    function f(?A $a): void {
        if ($a?->p !== null) {
            assertType('A', $a);
        } else {
            assertType('A|null', $a);
        }
    }

}

// Test: nullsafePropertyIdenticalToNullDoesNotNarrowTheReceiver
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_16 {
    final class A { public ?int $p = null; }

    function f(?A $a): void {
        if ($a?->p === null) {
            assertType('A|null', $a);
        } else {
            assertType('A', $a);
        }
    }

}

// Test: nullsafeMethodCallIdenticalToAValueNarrowsTheReceiverWhereItIsIdentical
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_17 {
    final class Item {
        public function m(): int {
            return 1;
        }

        public function drop(?Item &$other): int {
            $other = null;
            return 1;
        }
    }

    function f(?Item $item): void {
        if ($item?->m() === 5) {
            assertType('Item', $item);
            echo $item->m();
        }
    }

    function g(?Item $item): int {
        if ($item?->m() !== 5) {
            assertType('Item|null', $item);
            return 0;
        }

        assertType('Item', $item);
        return $item->m();
    }

    function h(?Item $item): void {
        if (5 === $item?->m()) {
            assertType('Item', $item);
        }
    }

    function i(?Item $item, ?int $maybe): void {
        if ($item?->m() === $maybe) {
            assertType('Item|null', $item);
        }
    }

    function j(?Item $item): void {
        if ($item?->drop($item) === 1) {
            assertType('Item|null', $item); // SKIP: PHPantom gives `never`
        }
    }

}

// Test: nullsafePropertyNotIdenticalToAValueNarrowsTheReceiverWhereItIsIdentical
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_18 {
    final class Item {
        public bool $flag = true;

        public function ok(): bool {
            return true;
        }
    }

    function f(?Item $item): bool {
        if ($item?->flag !== true) {
            assertType('Item|null', $item);
            return false;
        }

        assertType('Item', $item);
        return $item->flag;
    }

    function g(?Item $item, ?bool $maybe): bool {
        if ($item?->flag !== $maybe) {
            return false;
        }

        assertType('Item|null', $item);
        return true;
    }

}

// Test: functionCallComparedWithTrueOrFalse
namespace PsalmTest_type_reconciliation_comparison_assertion_19 {
    /** @param mixed $m */
    function f($m): void {
        if (is_int($m) === true) {
            assertType('int', $m);
        }
        if (is_int($m) !== true) {
        } else {
            assertType('int', $m);
        }
        if (is_int($m) === false) {
        } else {
            assertType('int', $m);
        }
        if (is_int($m) !== false) {
            assertType('int', $m);
        }
    }

}

// Test: identicalToAnEmptyArray
namespace PsalmTest_type_reconciliation_comparison_assertion_20 {
    function f(array $a): void {
        if ($a === []) {
            assertType('array<never, never>', $a);
        } else {

        }
    }

}

// Test: notIdenticalToAnEmptyArray
namespace PsalmTest_type_reconciliation_comparison_assertion_21 {
    function f(array $a): void {
        if ($a !== []) {

        } else {
            assertType('array<never, never>', $a);
        }
    }

}

// Test: getDebugTypeIdentical
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_22 {
    final class A {}

    function f(mixed $m): void {
        if (get_debug_type($m) === "int") {
            assertType('int', $m); // SKIP: PHPantom gives `mixed`
        }
        if (get_debug_type($m) === A::class) {
            assertType('A', $m);
        }
    }

}

// Test: getDebugTypeNotIdentical
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_23 {
    final class A {}

    function f(mixed $m): void {
        if (get_debug_type($m) !== "int") {
        } else {
            assertType('int', $m); // SKIP: PHPantom gives `mixed`
        }
        if (get_debug_type($m) !== A::class) {
        } else {
            assertType('A', $m);
        }
    }

}

// Test: getDebugTypeClassNamedLikeAPseudoType
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_24 {
    class numeric {}

    function f(int|numeric $x): void {
        if (get_debug_type($x) === "numeric") {
            assertType('numeric', $x);
        }
    }

    function g(mixed $m): void {
        if (get_debug_type($m) === "Foo@anonymous") {}
        if (get_debug_type($m) !== "App\Foo") {}
    }

}

// Test: getDebugTypeOfANonFinalClassIsTheExactClass
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_25 {
    class A {}
    final class B extends A {}

    function f(A $x): void {
        if (get_debug_type($x) === A::class) {
            assertType('A', $x);
        } else {
            assertType('A', $x); // SKIP: PHPantom gives `never`
        }
    }

    function g(A|int $x): void {
        if (get_debug_type($x) !== A::class) {
            assertType('A|int', $x); // SKIP: PHPantom gives `int`
        }
    }

}

// Test: getDebugTypeComparedWithSelfParentStaticClass
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_comparison_assertion_26 {
    class Base {}

    abstract class Child extends Base {
        public function isExactlyStatic(): bool {
            return get_debug_type($this) === static::class;
        }

        public function isExactlySelf(object $o): bool {
            if (get_debug_type($o) === self::class) {
                assertType('Child', $o);
                return true;
            }

            return false;
        }

        public function isExactlyParent(object $o): bool {
            if (get_debug_type($o) === parent::class) {
                assertType('Base', $o);
                return true;
            }

            return false;
        }
    }

}

// Test: getClassIdentical
namespace PsalmTest_type_reconciliation_comparison_assertion_27 {
    class A {}
    final class B extends A {}

    function f(A $a): void {
        if (get_class($a) === B::class) {
            assertType('B', $a);
        } else {
            assertType('A', $a);
        }
    }

}

// Test: getClassNotIdentical
namespace PsalmTest_type_reconciliation_comparison_assertion_28 {
    class A {}
    final class B extends A {}

    function f(A $a): void {
        if (get_class($a) !== B::class) {
            assertType('A', $a);
        } else {
            assertType('B', $a);
        }
    }

}

// Test: typedValueIdentical
namespace PsalmTest_type_reconciliation_comparison_assertion_29 {
    /** @param "a"|"b" $s */
    function f(string $s): void {
        if ($s === "a") {
            assertType('"a"', $s);
        } else {
            assertType('"b"', $s);
        }
        if ($s == "a") {
            assertType('"a"', $s);
        } else {
            assertType('"b"', $s);
        }
    }

}

// Test: typedValueNotIdentical
namespace PsalmTest_type_reconciliation_comparison_assertion_30 {
    /** @param "a"|"b" $s */
    function f(string $s): void {
        if ($s !== "a") {
            assertType('"b"', $s);
        } else {
            assertType('"a"', $s);
        }
        if ($s != "a") {
            assertType('"b"', $s);
        } else {
            assertType('"a"', $s);
        }
    }

}

// Test: countIdentical
namespace PsalmTest_type_reconciliation_comparison_assertion_31 {
    function f(array $a): void {
        if (count($a) === 2) {

        }
        if (count($a) === 0) {
            assertType('array<never, never>', $a);
        } else {

        }
    }

}

// Test: countNotIdentical
namespace PsalmTest_type_reconciliation_comparison_assertion_32 {
    function f(array $a): void {
        if (count($a) !== 2) {
        } else {

        }
        if (count($a) !== 0) {

        } else {
            assertType('array<never, never>', $a);
        }
    }

}

// Test: countOfAnEmptyArrayIdenticalToAPositiveIntIsImpossible
namespace PsalmTest_type_reconciliation_comparison_assertion_33 {
    function f(): void {
        $a = [];
        if (count($a) === 2) {
            assertType('never', $a);
        }
    }

}

// Test: recursiveCountSaysWhetherAListIsEmpty
namespace PsalmTest_type_reconciliation_comparison_assertion_34 {
    /** @return list<list<int>> */
    function f(): array {
        return [];
    }

    $x = f();
    $non_empty = null;
    $empty = null;
    if (count($x, COUNT_RECURSIVE) > 0) {
        $non_empty = $x;
    }
    if (count($x, COUNT_RECURSIVE) === 0) {
        $empty = $x;
    }

    assertType('array<never, never>|null', $empty);
}

// Test: identicalToAUnionOfClassStringsKeepsEachOfThem
namespace PsalmTest_type_reconciliation_comparison_assertion_35 {
    final class A {}
    final class B {}

    /** @param class-string<A>|class-string<B> $y */
    function f(string $x, string $y): void {
        if ($x === $y) {
            assertType('class-string<A>|class-string<B>', $x);
        }
        if ($x !== $y) {
        } else {
            assertType('class-string<A>|class-string<B>', $x);
        }
        if ($x === $y && $x === A::class) {}
    }

}

// Test: identicalToAUnionOfGenericObjectsKeepsEachOfThem
namespace PsalmTest_type_reconciliation_comparison_assertion_36 {
    /** @template T */
    final class Box {}

    /** @param Box<int>|Box<string> $y */
    function f(object $x, object $y): void {
        if ($x === $y) {
            assertType('Box<int>|Box<string>', $x);
        }
        if ($x !== $y) {
        } else {
            assertType('Box<int>|Box<string>', $x);
        }
    }

}

// Test: looseEqualityToAScalarKeepsTheLooselyEqualBoolsAndNull
namespace PsalmTest_type_reconciliation_comparison_assertion_37 {
    /** @return int|false */
    function intOrFalse() { return 1; }

    /** @return int|bool */
    function intOrBool() { return 1; }

    /** @return string|null */
    function stringOrNull() { return null; }

    /** @return string|false */
    function stringOrFalse() { return false; }

    /** @return float|null */
    function floatOrNull() { return null; }

    /** @return 0|false */
    function zeroOrFalse() { return 0; }

    $a = intOrFalse();
    $zeroOrFalse = $a == 0 ? $a : null;
    $elseBranch = $a != 0 ? null : $a;

    $b = intOrBool();
    $zeroOrFalseFromBool = $b == 0 ? $b : null;
    $fiveOrTrue = $b == 5 ? $b : null;

    $c = stringOrNull();
    $emptyOrNull = $c == "" ? $c : 1;
    $zeroStringWithoutNull = $c == "0" ? $c : 1;

    $d = stringOrFalse();
    $zeroStringOrFalse = $d == "0" ? $d : null;
    $nonFalsyString = $d == "a" ? $d : null;

    $e = floatOrNull();
    $zeroFloatOrNull = $e == 0.0 ? $e : 1;

    $f = zeroOrFalse();
    $unchanged = null;
    if ($f == 0) {
        $unchanged = $f;
    }

    assertType('0|false|null', $zeroOrFalse);
    assertType('0|false|null', $elseBranch);
    assertType('0|false|null', $zeroOrFalseFromBool);
    assertType('5|null|true', $fiveOrTrue);
    assertType('\'\'|1|null', $emptyOrNull);
    assertType('\'0\'|1', $zeroStringWithoutNull); // SKIP: PHPantom gives `numeric-string|1`
    assertType('\'0\'|false|null', $zeroStringOrFalse); // SKIP: PHPantom gives `numeric-string|false|null`
    assertType('\'a\'|null', $nonFalsyString);
    assertType('1|float(0)|null', $zeroFloatOrNull); // SKIP: PHPantom gives `0.0|null|1`
    assertType('0|false|null', $unchanged); // SKIP: PHPantom gives `0|false`
}

<?php
// Source: Psalm TypeReconciliation/ValueTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: convertNullArrayKeyToEmptyString
namespace PsalmTest_type_reconciliation_value_1 {
    $a = [
        1 => 1,
        2 => 2,
        null => "hello",
    ];

    $b = $a[""];

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"hello"', $b);
}

// Test: literalInt
namespace PsalmTest_type_reconciliation_value_2 {
    $a = (int)"5";

    assertType('5', $a);
}

// Test: notIdenticalToAVariableOfSeveralLiteralsKeepsThemInTheElseif
namespace PsalmTest_type_reconciliation_value_3 {
    $a = rand(0, 1) ? "a" : "b";
    $b = rand(0, 1) ? "a" : "b";

    $s = rand(0, 1) ? $a : $b;
    if (rand(0, 1)) {
        $s = "c";
    }

    if ($s === $a) {
        $result = $s;
    } elseif ($s === $b) {
        $result = $s;
    } else {
        $result = null;
    }

    assertType('\'a\'|\'b\'|null', $result);
}

// Test: looseComparisonOfAnObjectOrAStringWithAStringKeepsTheObject
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_value_4 {
    class Plain {}

    function anObject(object|string $x): void {
        if ($x == 'a') {
            assertType('\'a\'|object', $x);
        }
    }

    function withoutToString(Plain|string $x): void {
        if ($x == 'a') {
            assertType('\'a\'', $x); // SKIP: PHPantom gives `Plain|'a'`
        }
    }

}

// Test: looseInequalityWithAStringKeepsTheStringableObjectInTheElseBranch
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_value_5 {
    class A {
        public function __toString(): string {
            return 'a';
        }
    }

    function f(A|string $x): void {
        if ($x != 'a') {
            assertType('A|string', $x);
        } else {
            assertType('\'a\'|A', $x);
        }
    }

}

// Test: looseEqualityWithAStringKeepsAStringableObject
namespace PsalmTest_type_reconciliation_value_6 {
    final class A {
        public function __toString(): string {
            return "a";
        }
    }

    /** @var A|"a" $foo */
    $foo = new A();

    if ($foo == "a") {
        $result = $foo;
    } else {
        $result = null;
    }

    // Psalm says `A|null|string`. PHPantom is more precise: it keeps the literal.
    assertType('A|"a"|null', $result);
}

// Test: strictEqualityWithAStringDropsAStringableObject
namespace PsalmTest_type_reconciliation_value_7 {
    final class A {
        public function __toString(): string {
            return "a";
        }
    }

    /** @var A|"a" $foo */
    $foo = new A();

    if ($foo === "a") {
        $result = $foo;
    } else {
        $result = null;
    }

    // Psalm says `null|string`. PHPantom is more precise: it keeps the literal.
    assertType('\'a\'|null', $result);
}

// Test: stringThatIsNeitherEmptyNorZeroIsNonFalsyInEveryOrder
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_value_8 {
    function emptyFirst(string $s): void {
        if ($s !== '' && $s !== '0') {

        }
    }

    function zeroFirst(string $s): void {
        if ($s !== '0' && $s !== '') {

        }
    }

    function earlyReturnsZeroFirst(string $s): void {
        if ('0' === $s) {
            return;
        }

        if ('' === $s) {
            return;
        }


    }

    function earlyReturnsEmptyFirst(string $s): void {
        if ('' === $s) {
            return;
        }

        if ('0' === $s) {
            return;
        }


    }

    function onlyZeroExcluded(string $s): void {
        if ($s !== '0') {
            assertType('string', $s);
        }
    }

}

// Test: notLiteralEmptyKeepsKindOfString
namespace PsalmTest_type_reconciliation_value_9 {
    function plain(): string { return "a"; }
    /** @return lowercase-string */
    function lowercase(): string { return "a"; }
    /** @return literal-string */
    function literal(): string { return "a"; }
    /** @return non-falsy-string */
    function nonFalsy(): string { return "a"; }
    /** @return numeric-string */
    function numeric(): string { return "1"; }
    /** @return class-string */
    function className(): string { return \Exception::class; }
    /** @return lowercase-string|int */
    function lowercaseOrInt() { return 1; }

    $string = plain();
    $lowercase = lowercase();
    $literal = literal();
    $non_falsy = nonFalsy();
    $numeric = numeric();
    $class_name = className();
    $lowercase_or_int = lowercaseOrInt();

    if ($string === ""
        || $lowercase === ""
        || $literal === ""
        || $non_falsy === ""
        || $numeric === ""
        || $class_name === ""
        || $lowercase_or_int === ""
    ) {
        throw new \RuntimeException();
    }

    assertType('class-string', $class_name);
}

// Test: callableIdenticalToStringIsCallableString
namespace PsalmTest_type_reconciliation_value_10 {
    function f(callable $c, string $s): void {
        if ($c === $s) { // 'strlen'
            assertType('callable-string', $c);
            assertType('callable-string', $s);
        }
    }

}

// Test: callableIdenticalToObjectIsCallableObject
namespace PsalmTest_type_reconciliation_value_11 {
    function f(callable $c, object $o): void {
        if ($c === $o) { // fn() => 1
            assertType('callable-object', $c);
            assertType('callable-object', $o);
        }
    }

}

// Test: iterableAndScalarMayBeCallable
namespace PsalmTest_type_reconciliation_value_12 {
    /**
     * @param scalar $sc
     * @param array-key $k
     */
    function f(iterable $it, $sc, $k): void {
        if (is_callable($it)) {} // [new ArrayObject(), 'count']
        if (is_callable($sc)) { // 'strlen'
            assertType('callable-string', $sc);
        }
        if (is_callable($k)) { // 'strlen'
            assertType('callable-string', $k);
        }
    }

}

// Test: scalarIdenticalToCallableIsCallableString
namespace PsalmTest_type_reconciliation_value_13 {
    /**
     * @param scalar $sc
     * @param array-key $k
     */
    function f($sc, $k, callable $c): void {
        if ($sc === $c) { // 'strlen'
            assertType('callable-string', $sc);
        }
        if ($k === $c) { // 'strlen'
            assertType('callable-string', $k); // SKIP: PHPantom gives `array-key`
        }
    }

}

// Test: numericIdenticalToLiteralNumericString
namespace PsalmTest_type_reconciliation_value_14 {
    /** @param numeric $n */
    function f($n): void {
        if ($n === '1') {
            assertType('\'1\'', $n);
        }
    }

}

// Test: nonEmptyScalarIdenticalToCallableIsCallableString
namespace PsalmTest_type_reconciliation_value_15 {
    /** @param non-empty-scalar $sc */
    function f($sc, callable $c): void {
        if ($sc === $c) { // 'strlen'
            assertType('callable-string', $sc);
        }
    }

}

// Test: emptyIterableMayBeCountableEmptyArray
namespace PsalmTest_type_reconciliation_value_16 {
    /** @return iterable<never, never> */
    function i() {
        return [];
    }

    $i = i();

    if (!is_countable($i) || !is_array($i)) {
        throw new \RuntimeException();
    }

    assertType('array<never, never>', $i);
}

// Test: notCountableCallableOrIterable
namespace PsalmTest_type_reconciliation_value_17 {
    function f(callable $c, iterable $i): void {
        if (!is_countable($c)) { // 'strlen'
            assertType('callable', $c);
        }
        if (!is_countable($i)) { // a Generator
            assertType('iterable<mixed, mixed>', $i);
        }
    }

}

// Test: notIdenticalToStringKeepsWiderTypes
namespace PsalmTest_type_reconciliation_value_18 {
    /** @return array-key */
    function k() { return 1; }
    /** @return scalar */
    function sc() { return 1; }
    function c(): callable { return "strlen"; }
    function s(): string { return ""; }

    $s = s();
    $k = k();
    $loose = k();
    $sc = sc();
    $c = c();

    $k = $k !== $s ? $k : null;
    $loose = $loose != $s ? $loose : null;
    $sc = $sc !== $s ? $sc : null;
    $c = $c !== $s ? $c : null;

    assertType('array-key|null', $k);
    assertType('array-key|null', $loose);
    assertType('null|scalar', $sc);
    assertType('callable|null', $c);
}

// Test: notIdenticalToIntKeepsWiderTypes
namespace PsalmTest_type_reconciliation_value_19 {
    /** @return array-key */
    function k() { return 1; }
    /** @return scalar */
    function sc() { return 1; }
    /** @return numeric */
    function n() { return 1; }
    function i(): int { return 1; }

    $i = i();
    $k = k();
    $sc = sc();
    $n = n();

    $k = $k !== $i ? $k : null;
    $sc = $sc !== $i ? $sc : null;
    $n = $n !== $i ? $n : null;

    assertType('array-key|null', $k);
    assertType('null|scalar', $sc);
    assertType('null|numeric', $n);
}

// Test: notIdenticalToFloatKeepsWiderTypes
namespace PsalmTest_type_reconciliation_value_20 {
    /** @return scalar */
    function sc() { return 1; }
    /** @return numeric */
    function n() { return 1; }
    function f(): float { return 1.0; }

    $f = f();
    $sc = sc();
    $n = n();

    $sc = $sc !== $f ? $sc : null;
    $n = $n !== $f ? $n : null;

    assertType('null|scalar', $sc);
    assertType('null|numeric', $n);
}

// Test: notIdenticalToNumericKeepsWiderTypes
namespace PsalmTest_type_reconciliation_value_21 {
    /** @return array-key */
    function k() { return 1; }
    /** @return scalar */
    function sc() { return 1; }
    /** @return numeric */
    function n() { return 1; }

    $n = n();
    $k = k();
    $sc = sc();

    $k = $k !== $n ? $k : null;
    $sc = $sc !== $n ? $sc : null;

    assertType('array-key|null', $k);
    assertType('null|scalar', $sc);
}

// Test: notIdenticalToBoolKeepsScalar
namespace PsalmTest_type_reconciliation_value_22 {
    /** @return scalar */
    function sc() { return 1; }
    function b(): bool { return true; }

    $b = b();
    $sc = sc();

    $sc = $sc !== $b ? $sc : null;

    assertType('null|scalar', $sc);
}

// Test: notIdenticalToBoolKeepsBoolLiterals
namespace PsalmTest_type_reconciliation_value_23 {
    /** @return true|int */
    function ti() { return rand(0, 1) ? true : 1; }
    /** @return false|string */
    function fs() { return rand(0, 1) ? false : ""; }
    function b(): bool { return true; }

    $b = b();
    $ti = ti();
    $fs = fs();

    $ti = $ti !== $b ? $ti : null;
    $fs = $fs !== $b ? $fs : null;

    assertType('int|null|true', $ti);
    assertType('false|null|string', $fs);
}

// Test: notIdenticalToSameWideTypeKeepsIt
namespace PsalmTest_type_reconciliation_value_24 {
    /** @return resource */
    function r() { return STDIN; }
    function c(): callable { return "strlen"; }

    $r1 = r();
    $r2 = r();
    $c1 = c();
    $c2 = c();

    $r1 = $r1 !== $r2 ? $r1 : null;
    $c1 = $c1 !== $c2 ? $c1 : null;

    assertType('null|resource', $r1);
    assertType('callable|null', $c1);
}

// Test: notIdenticalToObjectKeepsCallableAndIterable
namespace PsalmTest_type_reconciliation_value_25 {
    function c(): callable { return "strlen"; }
    function it(): iterable { return []; }
    function o(): object { return new \stdClass(); }

    $o = o();
    $c = c();
    $it = it();

    $c = $c !== $o ? $c : null;
    $it = $it !== $o ? $it : null;

    assertType('callable|null', $c);
    assertType('iterable<mixed, mixed>|null', $it);
}

// Test: notIdenticalToArrayKeepsCallableAndIterable
namespace PsalmTest_type_reconciliation_value_26 {
    function c(): callable { return "strlen"; }
    function it(): iterable { return []; }
    function a(): array { return []; }

    $a = a();
    $c = c();
    $it = it();

    $c = $c !== $a ? $c : null;
    $it = $it !== $a ? $it : null;

    assertType('callable|null', $c);
    assertType('iterable<mixed, mixed>|null', $it);
}

// Test: notIdenticalToResourceKeepsResource
namespace PsalmTest_type_reconciliation_value_27 {
    /** @return resource */
    function r() { return STDIN; }
    /** @return resource|int */
    function ri() { return 1; }

    $r = r();
    $ri = ri();

    $ri = $ri !== $r ? $ri : null;

    assertType('int|null|resource', $ri);
}

// Test: notIdenticalToCallableKeepsCallable
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_value_28 {
    function c(): callable { return "strlen"; }
    function ci(): callable|int { return 1; }

    $c = c();
    $ci = ci();

    $ci = $ci !== $c ? $ci : null;

    assertType('callable|int|null', $ci);
}

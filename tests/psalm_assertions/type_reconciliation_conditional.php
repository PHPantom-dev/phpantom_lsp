<?php
// Source: Psalm TypeReconciliation/ConditionalTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: arrayAssignmentPropagation
namespace PsalmTest_type_reconciliation_conditional_1 {
    $dummy = ["test" => 123];

    /** @var array{test: ?int} */
    $a = ["test" => null];

    if ($a["test"] === null) {
        $a = $dummy;
    }
    $var = $a["test"];

    assertType('int', $var);
}

// Test: notInstanceof
namespace PsalmTest_type_reconciliation_conditional_2 {
    class A { }

    class B extends A { }

    $a = new A();

    $out = null;

    if ($a instanceof B) {
        // do something
    }
    else {
        $out = $a;
    }

    assertType('A|null', $out);
}

// Test: notInstanceOfProperty
namespace PsalmTest_type_reconciliation_conditional_3 {
    class B { }

    class C extends B { }

    class A {
        /** @var B */
        public $foo;

        public function __construct() {
            $this->foo = new B();
        }
    }

    $a = new A();

    $out = null;

    if ($a->foo instanceof C) {
        // do something
    }
    else {
        $out = $a->foo;
    }

    assertType('B|null', $out);
}

// Test: notInstanceOfPropertyElseif
namespace PsalmTest_type_reconciliation_conditional_4 {
    class B { }

    class C extends B { }

    class A {
        /** @var string|B */
        public $foo = "";
    }

    $a = new A();

    $out = null;

    if (is_string($a->foo)) {

    }
    elseif ($a->foo instanceof C) {
        // do something
    }
    else {
        $out = $a->foo;
    }

    assertType('B|null', $out);
}

// Test: typeRefinementWithIsNumericOnIntOrString
namespace PsalmTest_type_reconciliation_conditional_5 {
    $a = rand(0, 5) > 4 ? "hello" : 5;

    if (is_numeric($a)) {
      exit;
    }

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"hello"', $a);
}

// Test: typeRefinementWithStringOrTrue
namespace PsalmTest_type_reconciliation_conditional_6 {
    $a = rand(0, 5) > 4 ? "hello" : true;

    if (is_bool($a)) {
      exit;
    }

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"hello"', $a);
}

// Test: ignoreNullCheckAndMaintainNullValue
namespace PsalmTest_type_reconciliation_conditional_7 {
    $a = null;
    if ($a !== null) { }
    $b = $a;

    assertType('null', $b);
}

// Test: ignoreNullCheckAndMaintainNullableValue
namespace PsalmTest_type_reconciliation_conditional_8 {
    $a = rand(0, 1) ? 5 : null;
    if ($a !== null) { }
    $b = $a;

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('null|5', $b);
}

// Test: nullableIntReplacement
namespace PsalmTest_type_reconciliation_conditional_9 {
    $a = rand(0, 1) ? 5 : null;

    $b = (bool)rand(0, 1);

    if ($b || $a !== null) {
        $a = 3;
    }

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('null|3', $a);
}

// Test: isArrayOnArrayKeyOffset
namespace PsalmTest_type_reconciliation_conditional_10 {
    /** @var array{s:array<mixed, array<int, string>|string>} */
    $doc = [];

    if (!is_array($doc["s"]["t"])) {
        $doc["s"]["t"] = [$doc["s"]["t"]];
    }

    assertType('array<int, string>', $doc['s']['t']);
}

// Test: removeStringWithIsScalar
namespace PsalmTest_type_reconciliation_conditional_11 {
    $a = rand(0, 1) ? "hello" : null;

    if (is_scalar($a)) {
        exit;
    }

    assertType('null', $a);
}

// Test: removeNullWithIsScalar
namespace PsalmTest_type_reconciliation_conditional_12 {
    $a = rand(0, 1) ? "hello" : null;

    if (!is_scalar($a)) {
        exit;
    }

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"hello"', $a);
}

// Test: scalarToBool
namespace PsalmTest_type_reconciliation_conditional_13 {
    /** @var scalar */
    $s = 1;

    if (is_bool($s)) {}
    if (!is_bool($s)) {}

    assertType('scalar', $s);
}

// Test: scalarToString
namespace PsalmTest_type_reconciliation_conditional_14 {
    /** @var scalar */
    $s = 1;

    if (is_string($s)) {}
    if (!is_string($s)) {}

    assertType('scalar', $s);
}

// Test: scalarToInt
namespace PsalmTest_type_reconciliation_conditional_15 {
    /** @var scalar */
    $s = 1;

    if (is_int($s)) {}
    if (!is_int($s)) {}

    assertType('scalar', $s);
}

// Test: scalarToFloat
namespace PsalmTest_type_reconciliation_conditional_16 {
    /** @var scalar */
    $s = 1;

    if (is_float($s)) {}
    if (!is_float($s)) {}

    assertType('scalar', $s);
}

// Test: classResolvesBackToSelfAfterComparison
namespace PsalmTest_type_reconciliation_conditional_17 {
    class A {}
    class B extends A {}
    function getA() : A {
      return new A();
    }

    $a = getA();
    if ($a instanceof B) {
        $a = new B;
    }

    assertType('A', $a);
}

// Test: strictIntFloatComparison
namespace PsalmTest_type_reconciliation_conditional_18 {
    /**
     * @psalm-suppress InvalidReturnType
     * @psalm-suppress MismatchingDocblockReturnType
     * @return ($bar is int ? list<int> : list<float>)
     */
    function foo($bar): string {}

    /** @var int */
    $baz = 1;
    $a = foo($baz);

    /** @var float */
    $baz = 1.;
    $b = foo($baz);

    /** @var int|float */
    $baz = 1;
    $c = foo($baz);

    assertType('list<int>', $a);
    assertType('list<float>', $b);
    // PHPantom resolves the conditional return for each member of the `int|float` argument, as PHPStan does, where Psalm merges the two lists.
    assertType('list<int>|list<float>', $c);
}

// Test: ternaryRedefineAllVars
namespace PsalmTest_type_reconciliation_conditional_19 {
    $_a = null;
    $b = rand(0,1) ? "" : "a";
    $b === "a" ? $_a = "Y" : $_a = "N";

    assertType('\'N\'|\'Y\'', $_a);
}

// Test: assertionsWorksBothWays
namespace PsalmTest_type_reconciliation_conditional_20 {
    $a = 2;
    $b = getPositiveInt();

    assert($a === $b);

    /** @return positive-int */
    function getPositiveInt(): int{
        return 2;
    }

    assertType('2', $a);
    assertType('2', $b);
}

// Test: hypotheticalElseDoesNotLeak
namespace PsalmTest_type_reconciliation_conditional_21 {
    $a = 1;
    /** @psalm-suppress RedundantCondition */
    if ($a !== null) {}

    assertType('1', $a);
}

// Test: ifDoesNotLeak
namespace PsalmTest_type_reconciliation_conditional_22 {
    $a = 1;
    /** @psalm-suppress TypeDoesNotContainNull */
    if ($a === null) {}

    assertType('1', $a);
}

// Test: ifElseDoesNotLeak
namespace PsalmTest_type_reconciliation_conditional_23 {
    $a = 1;
    /** @psalm-suppress TypeDoesNotContainNull */
    if ($a === null) {
    } else {
    }

    assertType('1', $a);
}

// Test: ifElseInvertedDoesNotLeak
namespace PsalmTest_type_reconciliation_conditional_24 {
    $a = 1;
    /** @psalm-suppress RedundantCondition */
    if ($a !== null) {
    } else {
    }

    assertType('1', $a);
}

// Test: short_circuited_conditional_test
namespace PsalmTest_type_reconciliation_conditional_25 {
    /** @var ?\stdClass $existing */
    $existing = null;

    /** @var bool $foo */
    $foo = true;

    if ($foo) {
    } elseif ($existing === null) {
        throw new \RuntimeException();
    }

    assertType('null|stdClass', $existing);
}

// Test: looseEqualityOfArraysOfDifferentValueTypesKeepsBoth
namespace PsalmTest_type_reconciliation_conditional_26 {
    /**
     * @param list<int> $li
     * @param list<string> $ls
     * @param array<string, float> $af
     */
    function f(array $li, array $ls, array $af): void {
        if ($li == $ls) {
            assertType('list<int>', $li);
            assertType('list<string>', $ls);
        }

        if ($af != $ls) {
            assertType('array<string, float>', $af);
        }
    }

    /**
     * @param list<list<int>> $lli
     * @param list<list<string>> $lls
     */
    function nested(array $lli, array $lls): void {
        if ($lli == $lls) {
            assertType('list<list<int>>', $lli);
        }
    }

    /**
     * @param list<int> $li
     * @param list<bool> $lb
     */
    function boolValues(array $li, array $lb): void {
        if ($li == $lb) {
            assertType('list<int>', $li);
        }
    }

}

// Test: identicalArraysOfUnrelatedInterfacesIntersectTheirValues
namespace PsalmTest_type_reconciliation_conditional_27 {
    interface A {}
    interface B {}

    /**
     * @param array<A> $x
     * @param array<B> $y
     */
    function f(array $x, array $y): void {
        if ($x === $y) {
            assertType('array<array-key, A&B>', $x);
            assertType('array<array-key, A&B>', $y);
        }
    }

    /**
     * @param list<A> $x
     * @param array<int, B> $y
     */
    function g(array $x, array $y): void {
        if ($x === $y) {
            assertType('list<A&B>', $x);
            assertType('list<A&B>', $y);
        }
    }

}

// Test: identicalArraysOfAnInterfaceAndItsImplementationKeepTheNarrower
namespace PsalmTest_type_reconciliation_conditional_28 {
    interface A {}
    final class C implements A {}

    /**
     * @param array<A> $x
     * @param array<C> $y
     */
    function f(array $x, array $y): void {
        if ($x === $y) {
            assertType('array<array-key, C>', $x);
            assertType('array<array-key, C>', $y);
        }
    }

}

// Test: negativeCountComparisonsDoNotNarrowTheArray
// Requires PHP 8.3
namespace PsalmTest_type_reconciliation_conditional_29 {
    final class Counts {
        private const NEG = -1;

        /** @param list<int> $a */
        public static function equalToMinusOne(array $a): int {
            if (count($a) === -1) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function looselyEqualToMinusOne(array $a): int {
            if (count($a) == -1) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function equalToANegativeConstant(array $a): int {
            if (count($a) === self::NEG) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function minusOneOnTheLeft(array $a): int {
            if (-1 === count($a)) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function smallerThanMinusOne(array $a): int {
            if (count($a) < -1) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function smallerThanANegativeConstant(array $a): int {
            if (count($a) < self::NEG) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function smallerThanZero(array $a): int {
            if (count($a) < 0) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function smallerOrEqualToANegativeConstant(array $a): int {
            if (count($a) <= self::NEG) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }

        /** @param list<int> $a */
        public static function greaterThanZeroOnTheLeft(array $a): int {
            if (0 > count($a)) {
                return 0;
            }

            assertType('list<int>', $a);
            return 0;
        }
    }

}

// Test: strlenComparedToAClassConstant
// Requires PHP 8.3
namespace PsalmTest_type_reconciliation_conditional_30 {
    final class Lengths {
        private const ZERO = 0;
        private const NEG = -1;

        public static function greater(string $s): void {
            if (strlen($s) > self::ZERO) {

            }
        }

        public static function equalToZero(string $s): void {
            if (strlen($s) === self::ZERO) {
                return;
            }


        }

        public static function zeroOnTheLeft(string $s): void {
            if (self::ZERO < strlen($s)) {

            }
        }

        public static function greaterThanANegativeConstant(string $s): void {
            if (strlen($s) > self::NEG) {
                assertType('string', $s);
            }
        }
    }

}

// Test: instanceofParentNarrowsToTheParentClass
namespace PsalmTest_type_reconciliation_conditional_31 {
    interface Shape {}

    class Box implements Shape {
        public function getSize(): int {
            return 1;
        }
    }

    final class TaggedBox extends Box {
        public function narrowed(Shape $shape): int {
            if ($shape instanceof parent) {
                assertType('Box', $shape);
                return $shape->getSize();
            }

            return 0;
        }

        public function negated(Shape $shape): int {
            if (!$shape instanceof parent) {
                return 0;
            }

            return $shape->getSize();
        }
    }

}

// Test: isAParentClassNarrowsToTheParentClass
namespace PsalmTest_type_reconciliation_conditional_32 {
    interface Shape {}

    class Box implements Shape {
        public function getSize(): int {
            return 1;
        }
    }

    final class TaggedBox extends Box {
        public function narrowed(Shape $shape): int {
            if (is_a($shape, parent::class)) {
                assertType('Box', $shape);
                return $shape->getSize();
            }

            return 0;
        }
    }

}

// Test: getClassComparedToAClassStringConstantNarrowsToItsBound
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_33 {
    final class Foo {}
    final class Bar {}

    final class Holder {
        /** @var class-string<Bar> */
        public const TYPE = Bar::class;

        public function check(Foo|Bar $x): void {
            if (get_class($x) === static::TYPE) {
                assertType('Bar', $x);
            }
        }
    }

}

// Test: classComparedToAClassStringOfANonFinalClassNarrowsOnlyWhereItIsTrue
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_34 {
    class Bar {}
    final class Sub extends Bar {}
    final class Foo {}

    /** @param class-string<Bar> $cs */
    function f(Bar $x, string $cs): void {
        if ($x::class === $cs) {
            assertType('Bar', $x);
            echo 1;
        }
    }

    /** @param class-string<Bar> $cs */
    function g(Bar|Foo $x, string $cs): void {
        if ($x::class === $cs) {
            assertType('Bar', $x);
            echo 1;
        } else {
            assertType('Bar|Foo', $x);
            echo 2;
        }
    }

}

// Test: classNotEqualToALiteralClassStringConstantNarrowsAfterAnEarlyReturn
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_35 {
    final class Holder {
        private const CLS = \stdClass::class;

        public function check(object $o): void {
            if ($o::class !== self::CLS) {
                return;
            }

            assertType('stdClass', $o);
            echo 1;
        }
    }

}

// Test: ifSkippedByAnotherOperandKeepsTheValuesThatSkipIt
namespace PsalmTest_type_reconciliation_conditional_36 {
    final class A {}

    function f(?A $a, bool $b): void {
        if ($b || $a === null) {
            if ($a !== null) {
                return;
            }
        }

        assertType('A|null', $a);
    }

    /** @param int|string|null $a */
    function g($a, bool $b): void {
        if ($a === null || (is_int($a) && $b)) {
            if ($a !== null) {
                return;
            }
        }

        assertType('int|null|string', $a);
    }

}

// Test: ifSkippedByAnotherOperandStillNarrowsWhatTheBodyAssigns
namespace PsalmTest_type_reconciliation_conditional_37 {
    final class A {}

    function f(?A $a, bool $force): A {
        if ($a === null || $force) {
            $a = new A();
        }

        assertType('A', $a);
        return $a;
    }

    function g(?A $a, bool $b): A {
        if ($b || $a === null) {
            return new A();
        }

        assertType('A', $a);
        return $a;
    }

    function h(?string $s): string {
        if ($s === null || $s === "") {
            $s = "a";
        }


        return $s;
    }

}

// Test: andOutsideTheConjunctsOfTheConditionDoesNotNarrowTheBody
namespace PsalmTest_type_reconciliation_conditional_38 {
    function f(?int $a, bool $d): void {
        if ($d xor ($a !== null && $a > 0)) {
            assertType('int|null', $a);
        }
    }

    function g(?int $p, ?string $q, bool $r): void {
        if (!($p === 0 && !($q !== null && $r))) {
            assertType('int|null', $p);
        }
    }

}

// Test: andConjunctsOfTheConditionNarrowTheBody
namespace PsalmTest_type_reconciliation_conditional_39 {
    function takesBool(bool $b): bool {
        return $b;
    }

    function f(?int $a, ?string $s, bool $c): void {
        if ($a !== null && $a > 0) {

        }

        if ($c && ($a !== null && $a > 0)) {

        }

        if (($t = $s) !== null && $c) {
            assertType('string', $t);
        }
    }

    function negatedOr(?string $s, bool $c): void {
        if (!(($t = $s) === null || $c)) {
            assertType('string', $t);
            echo $t;
        }
    }

    function doubleNegatedAnd(?string $s, bool $c): void {
        if (!!(($t = $s) !== null && $c)) {
            assertType('string', $t);
            echo $t;
        }
    }

    function comparedToTrue(bool $b, string $input): void {
        if (($b && ($s = $input)) === true) {

            echo $s;
        }

        if (true == ($b && ($t = $input))) {

            echo $t;
        }
    }

    function g(?int $a): void {
        if (takesBool($a !== null && $a > 0)) {
            assertType('int|null', $a);
        }
    }

}

// Test: leavingIfKeepsTheNarrowingsItsConditionLeaves
namespace PsalmTest_type_reconciliation_conditional_40 {
    final class A {
        /** @var int|null */
        public $foo = 1;

        /** @psalm-mutation-free */
        public function check(): bool {
            return true;
        }

        public function load(): bool {
            $this->foo = null;
            return true;
        }

        public function pureCall(bool $c): void {
            if ($this->foo === null) {
                return;
            }

            if (!$this->check() || $c) {
                return;
            }

            assertType('int', $this->foo);
        }

        public function assignment(?string $s): void {
            if ($this->foo === null) {
                return;
            }

            if (($t = $s) === null || !$this->load()) {
                return;
            }

            assertType('string', $t);
            echo $t;

            assertType('int|null', $this->foo); // SKIP: PHPantom gives `int`
        }
    }

}

// Test: ifWithAMixedVariableKeepsWhatItsBranchesAssign
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_41 {
    function takesInt(int $i): void {}

    function f(mixed $a, int $id): void {
        if (!is_null($a)) {
            echo 1;
        } else {
            $a = $id;
        }

        takesInt($a);
    }

    interface Job {}

    function make(): mixed {
        return null;
    }

    function worker(): void {
        if (!is_null($job = make())) {
            echo 1;
        }

        assertType('mixed', $job);
    }

}

// Test: notIterableDropsTheObjectsThatAreTraversable
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_42 {
    function f(\Throwable $e): void {
        if (rand(0, 1)) {
            /** @var \Throwable&\Traversable $e */
            $e = $e;
        }

        if (!is_iterable($e)) {
            assertType('Throwable', $e);
        }
    }

    function g(\Countable|\Traversable $c): void {
        if (!is_iterable($c)) {
            assertType('Countable', $c);
        }
    }

    function h(object $o): void {
        if (!is_iterable($o)) {
            assertType('object', $o);
        }
    }

}

// Test: notIterableOfOtherTypesKeepsTheTraversableObjectsOfOtherTypes
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_43 {
    /** @psalm-assert-if-true iterable<int, string> $x */
    function isStringIterable(mixed $x): bool {
        return is_iterable($x);
    }

    /** @param \Traversable<int, int>|int $v */
    function f($v): void {
        if (!isStringIterable($v)) {
            assertType('Traversable<int, int>|int', $v);
        }
    }

    /** @param \Generator<int, string>|int $v */
    function g($v): void {
        if (!isStringIterable($v)) {
            assertType('int', $v); // SKIP: PHPantom gives `Generator<int, string>|int`
        }
    }

}

// Test: mixedStaysMixedAfterAStackedTernaryOnItsType
namespace PsalmTest_type_reconciliation_conditional_44 {
    /** @var mixed $a */
    $a = 1;
    $result = is_array($a) ? 1 : (is_int($a) ? 2 : (is_callable($a) ? 3 : 4));
    $copy = $a;

    assertType('mixed', $copy);
}

// Test: mixedStaysMixedAfterAShortTernaryOnItsType
namespace PsalmTest_type_reconciliation_conditional_45 {
    /** @var mixed $a */
    $a = 1;
    $result = is_int($a) ?: 2;
    $copy = $a;

    assertType('mixed', $copy);
}

// Test: mixedStaysMixedAfterAnAssignedTernaryOnItsType
namespace PsalmTest_type_reconciliation_conditional_46 {
    /** @var mixed $a */
    $a = 1;
    $result = is_int($a) ? "int" : "other";
    $copy = $a;

    assertType('mixed', $copy);
}

// Test: mixedStaysMixedAfterATernaryOnItsTypeInAStatement
namespace PsalmTest_type_reconciliation_conditional_47 {
    /** @var mixed $a */
    $a = 1;
    is_array($a) ? true : false;
    $copy = $a;

    assertType('mixed', $copy);
}

// Test: identicalKeyedArraysOfOverlappingTypesNarrowTheArray
namespace PsalmTest_type_reconciliation_conditional_48 {
    $x = rand(0, 1);
    $b = (bool) rand(0, 1);
    $w = [$x, true];

    $narrowed = $w === [0, $b] ? $w : null;

    assertType('list{0, true}|null', $narrowed);
}

// Test: iterableInstanceOfGeneratorKeepsItsParams
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_49 {
    /** @return iterable<int, string> */
    function getIterable(): iterable {
        return [];
    }

    function narrow(): void {
        $positive = getIterable();
        $negative = getIterable();

        if (!$positive instanceof \Generator) {
            return;
        }

        if ($negative instanceof \Generator) {
            return;
        }

        assertType('Generator<int, string, mixed, mixed>', $positive); // SKIP: PHPantom gives `Generator`
        assertType('array<int, string>|Traversable<int, string>', $negative);
    }

}

// Test: identityOfANullsafeFetchSaysNothingOfTheReceiverWhereItIsFalse
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_conditional_50 {
    final readonly class A {
        public function __construct(public int $a, public int $b) {}
    }

    function earlyReturn(A $a1, ?A $a2): void {
        if ($a1->a === $a2?->a) {
            return;
        }

        assertType('A|null', $a2);
        echo 1;
    }

    function variable(int $x, ?A $a2): void {
        if ($x === $a2?->a) {
            echo 1;
        } else {
            assertType('A|null', $a2);
            echo 2;
        }
    }

    function literal(?A $a2): void {
        if ($a2?->a === 1) {
            echo 1;
        } else {
            assertType('A|null', $a2);
            echo 2;
        }
    }

}

// Test: nullsafeFetchIdenticalToABoolLiteralAssertsTheReceiverOnce
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_51 {
    final class Item {
        public bool $flag = true;
        public ?bool $maybe = null;
        public function isFlag(): bool { return $this->flag; }
    }

    function ternary(?Item $item): string {
        return $item?->flag === true ? 'y' : 'n';
    }

    function ifStatement(?Item $item): string {
        if ($item?->flag === true) {
            assertType('Item', $item);
            return 'y';
        }

        assertType('Item|null', $item);
        return 'n';
    }

    function reversed(?Item $item): string {
        if (true === $item?->flag) {
            return $item->isFlag() ? 'y' : 'n';
        }

        return 'n';
    }

    function nullableProperty(?Item $item): string {
        if ($item?->maybe === true) {
            return $item->isFlag() ? 'y' : 'n';
        }

        return 'n';
    }

    function looselyEqual(?Item $item): string {
        if ($item?->flag == true) {
            return $item->isFlag() ? 'y' : 'n';
        }

        return 'n';
    }

    function negated(?Item $item): string {
        if ($item?->flag !== true) {
            assertType('Item|null', $item);
            return 'n';
        }

        return 'y';
    }

    function method(?Item $item): string {
        if ($item?->isFlag() === true) {
            return $item->isFlag() ? 'y' : 'n';
        }

        return 'n';
    }

    function conjunction(?Item $item, bool $other): string {
        if ($other && $item?->flag === true) {
            return $item->isFlag() ? 'y' : 'n';
        }

        return 'n';
    }

    function disjunction(?Item $item, bool $other): string {
        if ($other || $item?->flag === true) {
            return 'y';
        }

        return 'n';
    }

    function loop(?Item $item): void {
        while ($item?->flag === true) {
            $item = null;
        }
    }

    function literal(?Item $item): string {
        if ($item?->maybe === false) {
            return $item->isFlag() ? 'y' : 'n';
        }

        return 'n';
    }

    function elseifOther(?Item $item, bool $b): string {
        if ($item?->flag === true) {
            return 'a';
        } elseif ($b) {
            return 'b';
        }

        return 'n';
    }

    function elseifSame(?Item $item): string {
        if ($item?->maybe === false) {
            return 'a';
        } elseif ($item?->flag === true) {
            return 'b';
        }

        return 'n';
    }

}

// Test: orredClausesOfOneVariableAreAllKept
namespace PsalmTest_type_reconciliation_conditional_52 {
    interface I1 {}
    interface I2 {}

    /** @param mixed $d */
    function f($d): string {
        if (!is_array($d) && (!$d instanceof I1 || !$d instanceof I2)) {
            throw new \Exception("array or I1&I2");
        }

        return is_array($d) ? "array" : get_class($d);
    }

    /** @var mixed $x */
    $x = null;

    if (is_string($x) || ($x instanceof I1 && $x instanceof I2)) {
        $result = $x;
    } else {
        $result = "";
    }

    assertType('I1&I2|string', $result);
}

// Test: decimalIntStringReconciliation
namespace PsalmTest_type_reconciliation_conditional_53 {
    /**
     * @param decimal-int-string $d
     * @param non-decimal-int-string $n
     */
    function f(string $d, string $n): void {
        $numeric = null;
        $digits = null;
        $falsy_decimal = null;
        $falsy_non_decimal = null;
        $asserted = null;
        if (is_numeric($n)) {
            $numeric = $n;
        }
        if (ctype_digit($n)) {
            $digits = $n;
        }
        if (!$d) {
            $falsy_decimal = $d;
        }
        if (!$n) {
            $falsy_non_decimal = $n;
        }
        if (assertNonEmpty($n)) {
            $asserted = $n;
        }


        assertType('"0"|null', $falsy_decimal);
        assertType('""|null', $falsy_non_decimal); // SKIP: PHPantom gives `null|''|'0'`

    }

    /** @psalm-assert-if-true non-empty-string $s */
    function assertNonEmpty(string $s): bool {
        return $s !== "";
    }

}

// Test: orWithAnAssignmentOnTheSideAssertingNothingWhenFalseForgetsWhatTheOtherSideTested
namespace PsalmTest_type_reconciliation_conditional_54 {
    /** @psalm-assert-if-true =non-empty-string $s */
    function isFilled(string $s, ?string $other): bool {
        return $s !== "";
    }

    function nextId(): ?string {
        return null;
    }

    function f(?string $id, string $name): ?string {
        if ($id === null || !isFilled($name, $id = nextId())) {
            return "";
        }
        assertType('null|string', $id);

        return $id;
    }

}

// Test: elseIfConditionAssignmentReachesTheBranchesAfterIt
namespace PsalmTest_type_reconciliation_conditional_55 {
    function configured(): ?string {
        return null;
    }

    function version(bool $cli, bool $env): string {
        if ($cli) {
            $version = "cli";
        } elseif (($version = configured()) !== null && $env) {
        } elseif ($env) {
            assertType('null', $version);
            return "";
        } else {
            assertType('null|string', $version);
        }
        return $version ?? "";
    }

}

// Test: elseIfConditionAssignmentReachesTheCodeAfterIt
namespace PsalmTest_type_reconciliation_conditional_56 {
    function configured(): ?string {
        return null;
    }

    function version(array $options, bool $cli, bool $env): ?string {
        if (isset($options["version"])) {
            $version = (string) $options["version"];
        } elseif (($version = configured()) !== null && $env) {
        }
        assertType('null|string', $version);

        if ($cli) {
            $source = "cli";
        } elseif (($source = configured()) !== null && $env) {
        }
        assertType('null|string', $source);

        return $version ?? $source;
    }

}

// Test: instanceofDoesNotTakeObjectsWithToStringFromStrings
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_57 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(public $value) {}

        public function __toString(): string {
            return "";
        }
    }

    /** @return Box<int>|string */
    function getBoxOrString() {
        return new Box(1);
    }

    $item = getBoxOrString();
    $box = $item instanceof Box ? $item : null;

    assertType('Box<int>|null', $box);
}

// Test: negatedInstanceofThisNarrowsInTheElseBranch
namespace PsalmTest_type_reconciliation_conditional_58 {
    interface Equatable {}

    class Money implements Equatable {
        public function check(Equatable $other): void {
            if (!$other instanceof $this) {
                assertType('Equatable', $other);
                return;
            } else {
                assertType('Money&static', $other); // SKIP: PHPantom gives `Equatable`
                return;
            }
        }
    }

}

// Test: isAAndInstanceofBetweenUndefinedAndOpenClass
namespace PsalmTest_type_reconciliation_conditional_59 {
    class KnownOpen {}

    function checkOpenWithMissing(KnownOpen $o): void {
        if (is_a($o, MissingFrankenHub::class)) {
            assertType('KnownOpen&MissingFrankenHub', $o); // SKIP: PHPantom gives `MissingFrankenHub`
            echo "a";
        }
    }

    function checkMissingWithOpen(MissingHubInterface $m): void {
        if ($m instanceof KnownOpen) {
            assertType('KnownOpen&MissingHubInterface', $m);
            echo "b";
        }
    }

}

// Test: instanceofClassAlreadyInUnionWithUndefinedClassDropsIntersection
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_60 {
    class KnownOpen {}
    final class FinalKnown {}

    function getExceptionFirst(): \RuntimeException|MissingDbalException {
        return new \RuntimeException();
    }

    function getUndefinedFirst(): MissingDbalException|\RuntimeException {
        return new \RuntimeException();
    }

    function getMissingPair(): MissingA|MissingB {
        /** @var MissingA */
        return new KnownOpen();
    }

    function getMissingWithOpen(): MissingA|KnownOpen {
        return new KnownOpen();
    }

    function getFinalWithOpen(): FinalKnown|KnownOpen {
        return new KnownOpen();
    }

    $e1 = getExceptionFirst();
    $narrowed1 = $e1 instanceof \RuntimeException ? $e1 : null;

    $e2 = getUndefinedFirst();
    $narrowed2 = $e2 instanceof \RuntimeException ? $e2 : null;

    $m = getMissingPair();
    $narrowed3 = $m instanceof MissingA ? $m : null;

    $x = getMissingWithOpen();
    $narrowed4 = $x instanceof MissingA ? $x : null;

    $y = getFinalWithOpen();
    $narrowed5 = $y instanceof MissingThing ? $y : null;

    assertType('RuntimeException|null', $narrowed1);
    assertType('RuntimeException|null', $narrowed2);
    assertType('MissingA|null', $narrowed3);
    assertType('MissingA|null', $narrowed4);
    assertType('KnownOpen&MissingThing|null', $narrowed5); // SKIP: PHPantom gives `MissingThing|null`
}

// Test: equalityAssertionOfANegatedCallHoldsWhereTheNegationIsFalse
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_61 {
    /** @psalm-assert-if-true =int $x */
    function isFive(mixed $x): bool {
        return $x === 5;
    }

    function returnIfNot(int|string $x): void {
        if (!isFive($x)) {
            return;
        }
        assertType('int', $x);
    }

    function elseOfNot(int|string $x): void {
        if (!isFive($x)) {
            assertType('int|string', $x);
        } else {
            assertType('int', $x);
        }
    }

    function returnIfNotOr(int|string $x, bool $b): void {
        if (!isFive($x) || $b) {
            return;
        }
        assertType('int', $x);
    }

    function returnIfNotAnd(int|string $x, bool $b): void {
        if (!(isFive($x) && $b)) {
            return;
        }
        assertType('int', $x);
    }

    function ternaryOfNot(int|string $x): void {
        $y = !isFive($x) ? 0 : $x;
        assertType('int', $y);
    }

    function whileNot(int|string $x): void {
        while (!isFive($x)) {
            $x = rand(0, 1) ? 1 : "a";
        }
        assertType('int', $x);
    }

    function returnIfFalse(int|string $x): void {
        if (isFive($x) === false) {
            return;
        }
        assertType('int', $x);
    }

    function returnIfFalseOnTheLeft(int|string $x): void {
        if (false === isFive($x)) {
            return;
        }
        assertType('int', $x);
    }

    function returnIfNotTrue(int|string $x, bool $b): void {
        if (isFive($x) !== true || $b) {
            return;
        }
        assertType('int', $x);
    }

    function returnIfLooselyFalse(int|string $x): void {
        if (isFive($x) == false) {
            return;
        }
        assertType('int', $x);
    }

    function matchTrue(int|string $x): int {
        return match (true) {
            !isFive($x) => 0,
            default => $x,
        };
    }

    function switchTrue(int|string $x): void {
        switch (true) {
            case !isFive($x):
                return;
            default:
                assertType('int', $x);
        }
    }

}

// Test: equalityAssertionOfANegatedCallInAnElseIfOnlyHoldsAfterIt
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_62 {
    /** @psalm-assert-if-true =int $x */
    function isFive(mixed $x): bool {
        return $x === 5;
    }

    function f(int|string $x, bool $b): void {
        if ($b) {
        } elseif (!isFive($x)) {
            return;
        }
        assertType('int|string', $x);
    }

    function g(int|string $x, bool $b): void {
        if ($b) {
            return;
        } elseif (!isFive($x)) {
            return;
        }
        assertType('int', $x);
    }

}

// Test: negatedReflectionClassChecksKeepTheirTypes
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_63 {
    interface I {}
    class P {}

    /** @param \ReflectionClass<object> $r */
    function implementsI(\ReflectionClass $r): void {
        if (!$r->implementsInterface(I::class)) {
            assertType('ReflectionClass<object>', $r);
            throw new \Exception();
        }
        assertType('ReflectionClass<I>', $r); // SKIP: PHPantom gives `ReflectionClass<object>`
    }

    /** @param \ReflectionClass<I> $r */
    function alreadyImplementsI(\ReflectionClass $r): void {
        if (!$r->implementsInterface(I::class)) {
            assertType('ReflectionClass<I>', $r);
        }
    }

    /** @param \ReflectionClass<P> $r */
    function alreadySubclassOfP(\ReflectionClass $r): void {
        if (!$r->isSubclassOf(P::class)) {
            assertType('ReflectionClass<P>', $r);
        }
    }

    /** @param \ReflectionClass<P> $r */
    function alreadyInstanceOfP(\ReflectionClass $r, P $p): void {
        if (!$r->isInstance($p)) {
            assertType('P', $p);
        }
    }

}

// Test: nonNullableValueIdenticalToNullIsNever
namespace PsalmTest_type_reconciliation_conditional_64 {
    function f(int $x): void {
        if ($x === null) {
            assertType('never', $x);
        }
    }

}

// Test: nullsafePropertyNotIdenticalToNull
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_65 {
    final class Box {
        public function __construct(public ?string $value) {}
    }

    function f(?Box $box): string {
        if ($box?->value !== null) {
            assertType('Box', $box);
            return $box->value;
        }

        assertType('Box|null', $box);
        return "";
    }

    function reversed(?Box $box): string {
        if (null !== $box?->value) {
            return $box->value;
        }

        return "";
    }

    function loose(?Box $box): string {
        if ($box?->value != null) {
            return $box->value;
        }

        return "";
    }

}

// Test: nullsafePropertyIdenticalToNull
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_66 {
    final class Box {
        public function __construct(public ?string $value) {}
    }

    function reversed(?Box $box): string {
        if (null === $box?->value) {
            return "";
        }

        return $box->value;
    }

    function loose(?Box $box): string {
        if ($box?->value == null) {
            return "";
        }

        return $box->value;
    }

    function elseBranch(?Box $box): string {
        if ($box?->value === null) {
            assertType('Box|null', $box);
            return "";
        } else {
            assertType('Box', $box);
            return $box->value;
        }
    }

    function ternary(?Box $box): string {
        return $box?->value === null ? "" : $box->value;
    }

    function andCondition(?Box $box, bool $flag): string {
        if ($flag && $box?->value !== null) {
            return $box->value;
        }

        return "";
    }

}

// Test: looseNullComparisonKeepsZeroString
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_67 {
    function notEqual(?string $s): void {
        if ($s != null) {

        } else {
            assertType('""|null', $s);
        }
    }

    function equal(?string $s): void {
        if ($s == null) {
            assertType('""|null', $s);
        } else {

        }
    }

    function reversed(?string $s): void {
        if (null != $s) {

        }
    }

    function notNullable(string $s): void {
        if ($s != null) {

        } else {
            assertType('""', $s);
        }
    }

    function union(int|string|null $s): void {
        if ($s != null) {

        } else {
            assertType('""|0|null', $s);
        }
    }

    function earlyExit(?string $s): string {
        if ($s == null) {
            return "";
        }


        return $s;
    }

    function assignment(?string $s): void {
        if (($t = $s) != null) {

        }
    }

    function negated(?string $s): void {
        if (!($s != null)) {
            assertType('""|null', $s); // SKIP: PHPantom gives `?string`
        }
    }

}

// Test: identicalToNullAssertIfTrueIsNotNegated
namespace PsalmTest_type_reconciliation_conditional_68 {
    final class Token {}

    final class Lexer {
        public ?Token $lookahead = null;

        /** @psalm-assert-if-true !=null $this->lookahead */
        public function isNextToken(int $type): bool {
            return $this->lookahead !== null && $type === 1;
        }
    }

    function f(Lexer $lexer): void {
        switch (true) {
            case $lexer->isNextToken(1):
                break;
            case $lexer->isNextToken(2):
                assertType('Token', $lexer->lookahead);
                break;
        }
    }

}

// Test: looseNullComparisonKeepsZeroStringInLoopsAndSwitch
namespace PsalmTest_type_reconciliation_conditional_69 {
    function loop(?string $s): void {
        while ($s != null) {

            break;
        }
    }

    function switchCase(?string $s): void {
        switch ($s) {
            case null:
                assertType('""|null', $s);
                break;
            default:

        }
    }

}

// Test: looseNullComparisonOfNumericString
namespace PsalmTest_type_reconciliation_conditional_70 {
    /** @param numeric-string|null $s */
    function f(?string $s): void {
        if ($s != null) {

        } else {
            assertType('null', $s);
        }
    }

}

// Test: looseNullComparisonWithZeroString
namespace PsalmTest_type_reconciliation_conditional_71 {
    /** @param "0"|null $s */
    function f(?string $s): void {
        if ($s != null) {
            assertType('"0"', $s);
        } else {
            assertType('null', $s);
        }
    }

}

// Test: looseNullComparisonOfNonStringsIsTruthiness
namespace PsalmTest_type_reconciliation_conditional_72 {
    function integer(?int $i): void {
        if ($i != null) {
        } else {
            assertType('0|null', $i);
        }
    }

    function boolean(?bool $b): void {
        if ($b != null) {

        } else {
            assertType('false|null', $b);
        }
    }

    function arr(?array $a): void {
        if ($a == null) {
            assertType('array<never, never>|null', $a);
        } else {

        }
    }

    function obj(?\stdClass $o): void {
        if ($o != null) {
            assertType('stdClass', $o);
        } else {
            assertType('null', $o);
        }
    }

    /** @param non-falsy-string|null $s */
    function nonFalsy(?string $s): void {
        if ($s != null) {

        } else {
            assertType('null', $s);
        }
    }

}

// Test: ctypeDigitNarrowsLiteralIntsToTheCharacterCodesAndTheDecimalDigits
namespace PsalmTest_type_reconciliation_conditional_73 {
    /** @var -5|5|48|57|58|255|256 */
    $int = 48;

    if (!ctype_digit($int)) {
        die;
    }

    /** @var int<-200, 300> */
    $range = 50;

    if (!ctype_digit($range)) {
        die;
    }

    assertType('48|57|256', $int);
}

// Test: mixedVarNotNarrowedAfterAndConditionWithInstanceof
namespace PsalmTest_type_reconciliation_conditional_74 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if ($u instanceof \Countable && !$u->count()) {
        $inside = $u;
    } else {
        $inside = null;
    }

    $after = $u;

    assertType('Countable|null', $inside);
    assertType('mixed', $after);
}

// Test: mixedVarNotNarrowedAfterAndConditionWithComparison
namespace PsalmTest_type_reconciliation_conditional_75 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if ($u instanceof \Countable && $u->count() > 0) {
        echo 1;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarWrittenByReferenceInIfStaysUnioned
namespace PsalmTest_type_reconciliation_conditional_76 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (rand(0, 1)) {
        preg_match("/a/", "a", $u);
    }

    $after = $u;

    assertType('array<array-key, string>|mixed', $after);
}

// Test: mixedVarAssignedInAndConditionStaysUnioned
namespace PsalmTest_type_reconciliation_conditional_77 {
    function accept(array $a): bool {
        return (bool) $a;
    }

    /** @var mixed $u */
    $u = $_GET["u"];

    if (rand(0, 1) && accept($u = [])) {
        echo 1;
    }

    $after = $u;

    assertType('array<never, never>|mixed', $after);
}

// Test: mixedVarNotNarrowedAfterAndConditionInElseif
namespace PsalmTest_type_reconciliation_conditional_78 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (rand(0, 1)) {
        echo 0;
    } elseif ($u instanceof \Countable && $u->count() > 0) {
        echo 1;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarAssignedInElseifBodyStaysUnioned
namespace PsalmTest_type_reconciliation_conditional_79 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (rand(0, 1)) {
        echo 0;
    } elseif ($u instanceof \Countable && rand(0, 1)) {
        $u = 5;
    }

    $after = $u;

    assertType('int|mixed', $after);
}

// Test: mixedVarWrittenAtANestedOffsetAfterIssetInAndConditionStaysMixed
namespace PsalmTest_type_reconciliation_conditional_80 {
    /** @var mixed $schema */
    $schema = $_GET["s"];

    if (isset($schema["primary key"]) && rand(0, 1)) {
        $schema["primary key"][rand(0, 5)] = 1;
    }

    $after = $schema;
    $checked = null;

    if (!empty($schema["primary key"])) {
        $checked = $schema;
    }

    assertType('mixed', $after);
    assertType('mixed|null', $checked);
}

// Test: mixedVarWrittenAtAnOffsetInIfStaysMixed
namespace PsalmTest_type_reconciliation_conditional_81 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (is_array($u)) {
        $u["a"] = 1;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarAppendedToInIfStaysMixed
namespace PsalmTest_type_reconciliation_conditional_82 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (is_array($u)) {
        $u[] = 1;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarWrittenAtAnOffsetInElseifStaysMixed
namespace PsalmTest_type_reconciliation_conditional_83 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (rand(0, 1)) {
        echo 0;
    } elseif (is_array($u) && rand(0, 1)) {
        $u["a"] = 1;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarWrittenAtAnOffsetInElseStaysMixed
namespace PsalmTest_type_reconciliation_conditional_84 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (!is_array($u) || rand(0, 1)) {
        echo 0;
    } else {
        $u["a"] = 1;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarWrittenAtAnOffsetInSwitchCaseStaysMixed
namespace PsalmTest_type_reconciliation_conditional_85 {
    /** @var mixed $u */
    $u = $_GET["u"];

    switch (true) {
        case is_array($u) && rand(0, 1):
            $u["a"] = 1;
            break;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarWrittenAtAnOffsetInLastSwitchCaseStaysMixed
namespace PsalmTest_type_reconciliation_conditional_86 {
    /** @var mixed $u */
    $u = $_GET["u"];

    switch (true) {
        case is_array($u) && rand(0, 1):
            $u["a"] = 1;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarWrittenAtAnOffsetInSwitchWithDefaultStaysMixed
namespace PsalmTest_type_reconciliation_conditional_87 {
    /** @var mixed $u */
    $u = $_GET["u"];

    switch (true) {
        case is_array($u) && rand(0, 1):
            $u["a"] = 1;
            break;
        default:
            echo 0;
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarAssignedInASwitchCaseStaysUnioned
namespace PsalmTest_type_reconciliation_conditional_88 {
    /** @var mixed $u */
    $u = $_GET["u"];

    switch (true) {
        case is_array($u) && rand(0, 1):
            $u["a"] = 1;
            break;
        case rand(0, 1):
            $u = 5;
            break;
    }

    $after = $u;

    assertType('5|array{a: 1, ...<array-key, mixed>}|mixed', $after);
}

// Test: mixedVarNarrowedOnTheRightOfAnOrStaysMixed
namespace PsalmTest_type_reconciliation_conditional_89 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (!is_array($u) || rand(0, 1)) {
        $in_if = $u;
    }

    $after = $u;

    assertType('mixed', $in_if);
    assertType('mixed', $after);
}

// Test: mixedVarNarrowedInALongOrConditionStaysMixed
namespace PsalmTest_type_reconciliation_conditional_90 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (!is_array($u) || rand(0, 1) || rand(0, 1) || rand(0, 1) || rand(0, 1)) {
        $in_if = $u;
    }

    $after = $u;

    assertType('mixed', $in_if);
    assertType('mixed', $after);
}

// Test: mixedVarAssignedOnTheRightOfAnOrStaysUnioned
namespace PsalmTest_type_reconciliation_conditional_91 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (rand(0, 1) || ($u = 5)) {
        $in_if = $u;
    }

    $after = $u;

    assertType('5|mixed', $in_if);
    assertType('5|mixed', $after);
}

// Test: mixedVarWrittenAtAnOffsetInATernaryBranchStaysMixed
namespace PsalmTest_type_reconciliation_conditional_92 {
    /** @var mixed $u */
    $u = $_GET["u"];

    is_array($u) && rand(0, 1) ? ($u["a"] = 1) : null;

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarWrittenAtAnOffsetInAMatchArmStaysMixed
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_93 {
    /** @var mixed $u */
    $u = $_GET["u"];

    match (true) {
        is_array($u) && rand(0, 1) => $u["a"] = 1,
        default => null,
    };

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedPropertyWrittenAtANestedOffsetAfterIssetInAndConditionStaysMixed
namespace PsalmTest_type_reconciliation_conditional_94 {
    final class K {
        /** @var mixed */
        public $p;
    }

    $k = new K();

    if (isset($k->p["pk"]) && rand(0, 1)) {
        $k->p["pk"][rand(0, 5)] = 1;
    }

    $after = $k->p;

    assertType('mixed', $after);
}

// Test: partlyMixedVarWrittenAtAnOffsetInIfKeepsItsOtherPart
namespace PsalmTest_type_reconciliation_conditional_95 {
    /** @var int|mixed $u */
    $u = $_GET["u"];

    if (is_array($u)) {
        $u["a"] = 1;
    }

    $after = $u;

    assertType('int|mixed', $after);
}

// Test: mixedVarAssignedInABlockNestedInTheBranchStaysUnioned
namespace PsalmTest_type_reconciliation_conditional_96 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (is_array($u)) {
        if (rand(0, 1)) {
            $u = 5;
        }
    }

    $after = $u;

    assertType('5|array<array-key, mixed>|mixed', $after);
}

// Test: mixedVarPassedByValueInTheBranchStaysMixed
namespace PsalmTest_type_reconciliation_conditional_97 {
    function takes(array $a): void {}

    /** @var mixed $u */
    $u = $_GET["u"];

    if (is_array($u)) {
        $u["a"] = count($u);

        if (rand(0, 1)) {
            takes($u);
        }
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarPassedByValueToAMethodInTheBranchStaysMixed
namespace PsalmTest_type_reconciliation_conditional_98 {
    final class Service {
        public function take(array $a): void {}
    }

    $service = new Service();

    /** @var mixed $u */
    $u = $_GET["u"];

    if (is_array($u)) {
        $u["a"] = 1;
        $service->take($u);
    }

    $after = $u;

    assertType('mixed', $after);
}

// Test: mixedVarPassedToACallInTheBranchStaysUnioned
namespace PsalmTest_type_reconciliation_conditional_99 {
    /** @var mixed $u */
    $u = $_GET["u"];

    if (is_array($u)) {
        $u["a"] = 1;
        preg_match("/a/", "a", $u);
    }

    $after = $u;

    assertType('array<array-key, string>|mixed', $after);
}

// Test: unionVarStillNarrowedAfterAndConditionWithInstanceof
namespace PsalmTest_type_reconciliation_conditional_100 {
    /** @var \Countable|string $u */
    $u = $_GET["u"];

    if ($u instanceof \Countable && !$u->count()) {
        $inside = $u;
    } else {
        $inside = null;
    }

    $after = $u;

    assertType('Countable|null', $inside);
    assertType('Countable|string', $after);
}

// Test: isArrayOrNegatedIssetGuardNarrowsAfterReturn
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_101 {
    function f(string|int|array $t, array $map): string {
        if (is_array($t) || !isset($map[(string) $t])) {
            return "";
        }

        return (string) $t;
    }

    /** @var string|int|array $t */
    $t = $_GET["t"];
    /** @var array $map */
    $map = [];
    if (is_array($t) || !isset($map[(string) $t])) {
        return;
    }
    $s = $t;

    assertType('int|string', $s);
}

// Test: classConstOnNonNameClassExprNarrows
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_102 {
    final class T {}
    final class Holder {
        public object $value;
        public function __construct() {
            $this->value = new T();
        }
    }
    $holder = new Holder();
    if ($holder->value::class === T::class) {
        $fromProp = $holder->value;
    } else {
        $fromProp = new T();
    }

    /** @var array{value: object} $box */
    $box = ["value" => new T()];
    if ($box["value"]::class === T::class) {
        $fromBox = $box["value"];
    } else {
        $fromBox = new T();
    }

    assertType('T', $fromProp);
    assertType('T', $fromBox);
}

// Test: classEqualToAClassConstantIsNotTheClassOfTheConstantFetch
namespace PsalmTest_type_reconciliation_conditional_103 {
    class Bar {}

    class Foo {
        /** @var class-string<Bar> */
        protected const TYPE = Bar::class;

        public function check(object $bar): void {
            assert($bar::class === static::TYPE);
            assertType('Bar', $bar);
        }

        public function checkSelf(object $bar): void {
            if (self::TYPE === $bar::class) {
                assertType('Bar', $bar);
            }
        }
    }

}

// Test: gettypeIntegerNarrowsBothWays
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_104 {
    function f(int|string $x): void {
        if (gettype($x) === "integer") {
            assertType('int', $x);
        } else {
            assertType('string', $x);
        }

        if (gettype($x) !== "integer") {
            assertType('string', $x);
        } else {
            assertType('int', $x);
        }
    }

}

// Test: gettypeDoubleNarrowsBothWays
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_105 {
    function f(float|string $x): void {
        if (gettype($x) === "double") {
            assertType('float', $x);
        } else {
            assertType('string', $x);
        }

        if (gettype($x) !== "double") {
            assertType('string', $x);
        } else {
            assertType('float', $x);
        }
    }

}

// Test: gettypeBooleanNarrowsBothWays
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_106 {
    function f(bool|string $x): void {
        if (gettype($x) === "boolean") {
            assertType('bool', $x);
        } else {
            assertType('string', $x);
        }

        if (gettype($x) !== "boolean") {
            assertType('string', $x);
        } else {
            assertType('bool', $x);
        }
    }

}

// Test: gettypeNullNarrowsBothWays
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_107 {
    function f(?string $x): void {
        if (gettype($x) === "NULL") {
            assertType('null', $x);
        } else {
            assertType('string', $x);
        }

        if (gettype($x) !== "NULL") {
            assertType('string', $x);
        } else {
            assertType('null', $x);
        }
    }

}

// Test: gettypeUnknownTypeDoesNotNarrow
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_108 {
    function f(int|string $x): void {
        if (gettype($x) === "unknown type") {
            assertType('int|string', $x);
        } else {
            assertType('int|string', $x);
        }

        if (gettype($x) !== "unknown type") {
            assertType('int|string', $x);
        } else {
            assertType('int|string', $x);
        }
    }

}

// Test: gettypeSwitchDefaultIsNarrowed
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_109 {
    function f(int|string|null $x): void {
        switch (gettype($x)) {
            case "integer":
                assertType('int', $x);
                break;
            case "NULL":
                assertType('null', $x);
                break;
            default:
                assertType('string', $x);
        }
    }

}

// Test: classNotEqualToAFinalClassExcludesIt
namespace PsalmTest_type_reconciliation_conditional_110 {
    final class A {}
    class B {}

    /** @var A|\stdClass $final */;
    if ($final::class === A::class) {
        $final_if = $final;
    } else {
        $final_else = $final;
    }

    /** @var A|\stdClass $by_get_class */;
    if (get_class($by_get_class) !== A::class) {
        $get_class_if = $by_get_class;
    }

    /** @var B|\stdClass $not_final */;
    if ($not_final::class === B::class) {
        $not_final_if = $not_final;
    } else {
        $not_final_else = $not_final;
    }

    assertType('stdClass', $final_else);
    assertType('stdClass', $get_class_if);
    assertType('B|stdClass', $not_final_else); // SKIP: PHPantom gives `stdClass`
}

// Test: classEqualToTheClassOfAnotherClassStillNarrows
namespace PsalmTest_type_reconciliation_conditional_111 {
    class Bar {}

    class Foo {
        public function check(object $bar): void {
            assert($bar::class === static::class);
            assertType('Foo', $bar); // SKIP: PHPantom gives `static(Foo)`
        }

        public function checkOther(object $bar): void {
            assert($bar::class === Bar::class);
            assertType('Bar', $bar);
        }
    }

}

// Test: sideEffectInTheOrConditionRunsOnceInTheElse
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_112 {
    /** @return list<string> */
    function getData(): array {
        return [];
    }

    function plain(): void {
        $i = 0;

        if ($i++ > 5 || !($d = getData())) {
            echo 1;
        } else {
            assertType('1', $i);
            echo count($d);
        }
    }

    function chained(bool $flag): void {
        $i = 0;

        if ($flag) {
            echo 0;
        } elseif ($i++ > 5 || !($d = getData())) {
            echo 1;
        } else {
            assertType('1', $i);
            echo count($d);
        }
    }

    /** @psalm-return 1 */
    function ternary(): int {
        $i = 0;

        return $i++ > 5 || !($d = getData()) ? 1 : $i;
    }

}

// Test: implicitElseNarrowsAVarTheIfAssigns
namespace PsalmTest_type_reconciliation_conditional_113 {
    /** @param int|string|null $v */
    function f($v): void {
        if (is_int($v)) {
            $v = (string) $v;
        }
        assertType('null|string', $v);
        echo "a";
    }

}

// Test: implicitElseOfALeavingIfNarrows
namespace PsalmTest_type_reconciliation_conditional_114 {
    function f(?string $s, bool $b): string {
        if ($b) {
            $s = null;
        }
        if ($s === null) {
            return "a";
        }
        assertType('string', $s);
        return $s;
    }

}

// Test: implicitElseDefinesAnOffsetTheIfAssigns
namespace PsalmTest_type_reconciliation_conditional_115 {
    /** @param array{a?: int} $arr */
    function f(array $arr): void {
        if (!isset($arr["a"])) {
            $arr["a"] = 0;
        }
        assertType('array{a: int}', $arr);
        echo "a";
    }

}

// Test: elseAfterElseifNarrowsByEveryCondition
namespace PsalmTest_type_reconciliation_conditional_116 {
    /** @param int|string|null $v */
    function f($v): void {
        if (is_int($v)) {
            echo "int";
        } elseif (is_string($v)) {
            echo "string";
        } else {
            assertType('null', $v);
            echo "null";
        }
    }

}

// Test: implicitElseAfterLeavingElseifNarrowsByEveryCondition
namespace PsalmTest_type_reconciliation_conditional_117 {
    /** @param int|string|null $v */
    function f($v): void {
        if (is_int($v)) {
            return;
        } elseif (is_string($v)) {
            return;
        }
        assertType('null', $v);
        echo "null";
    }

}

// Test: ternaryElseKnowsVarAssignedInNonNegatedOrCondition
namespace PsalmTest_type_reconciliation_conditional_118 {
    function getN(): ?int { return null; }
    function check(): bool { return true; }
    $r = (check() || ($d = getN())) ? 1 : $d;

    assertType('0|1|null', $r);
}

// Test: elseifOwnElseKnowsVarAssignedInNonNegatedOrCondition
namespace PsalmTest_type_reconciliation_conditional_119 {
    function getN(): ?int { return null; }
    function check(): bool { return true; }
    function run(bool $x): void {
        $r = 0;
        if ($x) {
            $r = 1;
        } elseif (check() || ($d = getN())) {
            $r = 2;
        } else {
            $r = $d;
        }
        assertType('0|1|2|null', $r);
    }

}

// Test: sideEffectOfTheRightSideOfAnOrRunsOnceInTheElse
namespace PsalmTest_type_reconciliation_conditional_120 {
    function plain(bool $flag): void {
        $i = 0;

        if ($flag || ($i = $i + 1) > rand()) {
            echo 1;
        } else {
            assertType('1', $i);
        }
    }

    /** @psalm-return 1 */
    function ternary(bool $flag): int {
        $i = 0;

        return $flag || ($i = $i + 1) > rand() ? 1 : $i;
    }

}

// Test: orWhoseLeftSideIsTrueKeepsWhatItTestedInTheIfBranch
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_121 {
    function narrow(int|string|null $x): void {
        if ($x === null || ($x = (rand() ? 0 : "a")) === 0) {
            assertType('0|null', $x);
        }
    }

}

// Test: orWhoseRightSideReassignsWhatTheLeftOneTestedTheSameWayKeepsTruthiness
namespace PsalmTest_type_reconciliation_conditional_122 {
    class A {}

    function getA(): ?A {
        return rand(0, 1) ? new A() : null;
    }

    /** @var A|null $handler */
    $handler = rand(0, 1) ? new A() : null;

    if ($handler || $handler = getA()) {
        $result = $handler;
    } else {
        $result = new A();
    }

    assertType('A', $result);
}

// Test: orWhoseRightSideAssignsAnotherVariableKeepsWhatTheLeftOneTested
namespace PsalmTest_type_reconciliation_conditional_123 {
    /** @var string|null $s */
    $s = null;

    if ($s === null || ($n = strlen($s)) > 5) {
        throw new \Exception();
    }

    assertType('string', $s);
}

// Test: intRangeNotIdenticalToMaxIntLiteralExcludesIt
namespace PsalmTest_type_reconciliation_conditional_124 {
    /** @param positive-int $x */
    function f(int $x): void {
        if ($x !== 9223372036854775807) {

        } else {
            assertType('9223372036854775807', $x);
        }
    }

}

// Test: variableAssignedByAnOperandOfFiveOredOnesIsDefinedWhereTheyAreFalse
namespace PsalmTest_type_reconciliation_conditional_125 {
    /** @return int|false */
    function strPos2() {
        return rand(0, 1) ? 1 : false;
    }

    if (rand(0, 1)
        || false === ($ns = strPos2())
        || rand(0, 1)
        || rand(0, 1)
        || rand(0, 1)
    ) {
        throw new \Exception();
    }

    assertType('int', $ns);
}

// Test: orWhoseBothSidesAssignTheSameVariableKeepsWhatTheLeftOneTested
namespace PsalmTest_type_reconciliation_conditional_126 {
    class A {}

    function getA(): ?A {
        return rand(0, 1) ? new A() : null;
    }

    $a = null;

    if (($a = getA()) || ($a = getA())) {
        $b = $a;
    } else {
        $b = new A();
    }

    assertType('A', $b);
}

// Test: andWhoseBothSidesAssignTheSameVariableKnowsOnlyTheRightValue
// Requires PHP 8.1
namespace PsalmTest_type_reconciliation_conditional_127 {
    interface A {}
    final class C {}

    function f1(): ?object {
        return null;
    }

    function f2(): ?C {
        return null;
    }

    function test(): void {
        if (($x = f1()) instanceof A && ($x = f2())) {
            assertType('C', $x);
        }
    }

}

// Test: orderComparisonWithStringLengthOnEitherSide
namespace PsalmTest_type_reconciliation_conditional_128 {
    function f(string $s): void {
        if (0 < strlen($s)) {

        } else {
            assertType('""', $s);
        }
        if (1 <= mb_strlen($s)) {

        } else {
            assertType('string', $s); // SKIP: PHPantom gives `''`
        }
        if (strlen($s) < 1) {
            assertType('""', $s);
        } else {

        }
        if (mb_strlen($s) <= 0) {
            assertType('string', $s); // SKIP: PHPantom gives `''`
        } else {

        }
        if (1 > strlen($s)) {
            assertType('""', $s);
        } else {

        }
        if (3 < strlen($s)) {

        } else {
            assertType('string', $s);
        }
    }

}

// Test: orderComparisonWithIntLiteralAndAWritingOperand
namespace PsalmTest_type_reconciliation_conditional_129 {
    function f(int $x, int $y): void {
        if ($x++ < 5) {

        } else {

        }
        if (5 <= $x--) {

        } else {

        }
        if ($y < ($y = 10)) {
            assertType('10', $y); // SKIP: PHPantom gives `never`
        }
        if (($y = 3) <= $y) {
            assertType('3', $y);
        }
    }

}

// Test: typeChecksOfAnEmptyOrNonEmptyScalarGiveTheExactPartsOfEachKind
// Requires PHP 8.2
namespace PsalmTest_type_reconciliation_conditional_130 {
    /** @param non-empty-scalar $v */
    function nonEmptyInt($v): void {
        if (!is_int($v)) {

        }
    }

    /** @param non-empty-scalar $v */
    function nonEmptyString($v): void {
        if (is_string($v)) {

        }
    }

    /** @param non-empty-scalar $v */
    function nonEmptyBool($v): void {
        if (is_bool($v)) {

        }
    }

    /** @param non-empty-scalar $v */
    function nonEmptyFloat($v): void {
        if (is_float($v)) {
            assertType('float', $v);
        }
    }

    /** @param non-empty-scalar $v */
    function nonEmptyNumeric($v): void {
        if (is_numeric($v)) {
            if (is_string($v)) {

            }

            if (is_float($v)) {
                assertType('float', $v);
            }
        } else {

        }
    }

    /** @param empty-scalar $v */
    function emptyInt($v): void {
        if (is_int($v)) {
            assertType('0', $v);
        } else {
            assertType('\'\'|\'0\'|false|0.0', $v);
        }
    }

    /** @param empty-scalar $v */
    function emptyString($v): void {
        if (is_string($v)) {
            assertType('\'\'|\'0\'', $v);
        } else {
            assertType('0|false|0.0', $v);
        }
    }

    /** @param empty-scalar $v */
    function emptyBool($v): void {
        if (is_bool($v)) {

        } else {
            assertType('\'\'|\'0\'|0|0.0', $v);
        }
    }

    /** @param empty-scalar $v */
    function emptyFloat($v): void {
        if (is_float($v)) {
            assertType('0.0', $v);
        } else {
            assertType('\'\'|\'0\'|0|false', $v);
        }
    }

    /** @param empty-scalar $v */
    function emptyNumeric($v): void {
        if (is_numeric($v)) {
            assertType('\'0\'|0|0.0', $v);
        } else {
            assertType('\'\'|false', $v);
        }
    }

}

// Test: looseEqualityWithAStringKeepsTheOtherScalars
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_131 {
    /** @param numeric $n */
    function f($n, string $s): void {
        if ($n == $s) {
            assertType('numeric', $n);
        }
    }

    function g(int|float|bool|null $x, string $s): void {
        if ($x == $s) {
            assertType('bool|float|int|null', $x);
        }
    }

}

// Test: looseEqualityWithAnIntFloatOrBoolKeepsTheOtherScalars
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_132 {
    /** @param numeric $n */
    function numericVsInt($n, int $i): void {
        if ($n == $i) {
            assertType('numeric', $n);
        }
    }

    /** @param numeric $n */
    function numericVsFloat($n, float $f): void {
        if ($n == $f) {
            assertType('numeric', $n);
        }
    }

    function intVsFloat(int $i, float $f): void {
        if ($i == $f) {
            assertType('int', $i);
        }
    }

    function nullableBoolVsFloat(?bool $b, float $f): void {
        if ($b == $f) {
            assertType('bool|null', $b);
        }
    }

    function calculatedIntVsFloat(int $i, float $f): void {
        $x = $i * 2;
        if ($x == $f) {
            assertType('int', $x);
        }
    }

    function scalarsVsBool(int|float|string|null $x, bool $b): void {
        if ($x == $b) {
            assertType('float|int|null|string', $x);
        }
    }

    /** @param positive-int $p */
    function scalarsVsPositiveInt(float|string|bool|null $x, int $p): void {
        if ($x == $p) {

        }
    }

}

// Test: looseEqualityWithAStringSubtypeKeepsTheOtherScalars
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_133 {
    /** @param non-empty-string $s */
    function floatVsNonEmptyString(float $f, string $s): void {
        if ($f == $s) {
            assertType('float', $f);
        }
    }

    /** @param lowercase-string $s */
    function floatVsLowercaseString(float $f, string $s): void {
        if ($f == $s) {
            assertType('float', $f);
        }
    }

    /** @param numeric-string $s */
    function floatVsNumericString(float $f, string $s): void {
        if ($f == $s) {
            assertType('float', $f);
        }
    }

    /**
     * @param numeric $n
     * @param non-empty-string $s
     */
    function numericVsNonEmptyString($n, string $s): void {
        if ($n == $s) {
            assertType('numeric', $n);
        }
    }

    /** @param non-empty-string $s */
    function nullableIntOrStringVsNonEmptyString(int|string|null $x, string $s): void {
        if ($x == $s) {

        }
    }

}

// Test: looseEqualityKeepsTheTemplatesWhoseBoundCanBeEqual
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_134 {
    /**
     * @template T of float|null
     * @param T $x
     */
    function floatTemplateVsString($x, string $s): void {
        if ($x == $s) {
            assertType('T', $x);
        }
    }

    /**
     * @template T of float
     * @param T $x
     */
    function floatTemplateVsInt($x, int $i): void {
        if ($x == $i) {
            assertType('T', $x);
        }
    }

    /**
     * @template T of int|null
     * @param T $x
     */
    function intTemplateVsFloat($x, float $f): void {
        if ($x == $f) {
            assertType('T', $x);
        }
    }

    /**
     * @template T of float
     * @param T $x
     * @param non-empty-string $s
     */
    function floatTemplateVsNonEmptyString($x, string $s): void {
        if ($x == $s) {
            assertType('T', $x);
        }
    }

    /**
     * @template T of int|bool
     * @param T $x
     */
    function templateVsBool($x, bool $b): void {
        if ($x == $b) {
            assertType('T', $x);
        }
    }

}

// Test: looseEqualityWithTrueOrFalseIsTruthiness
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_135 {
    function intVsTrue(int $x, bool $flag): void {
        if ($flag && $x == $flag) {
            assertType('int', $x);
        }
    }

    function scalarsVsFalse(string|int|null $x, bool $flag): void {
        if (!$flag && $x == $flag) {
            assertType('""|"0"|0|null', $x); // SKIP: PHPantom gives `string|int|null`
        }
    }

}

// Test: looseEqualityWithANonScalarKeepsBool
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_136 {
    function boolVsArray(bool $b, array $a): void {
        if ($b == $a) {
            assertType('bool', $b);
        }
    }

    function boolVsObject(bool $b, object $o): void {
        if ($b == $o) {
            assertType('bool', $b);
        }
    }

    function boolVsCallable(bool $b, callable $c): void {
        if ($b == $c) {
            assertType('bool', $b);
        }
    }

    function boolVsIterable(bool $b, iterable $i): void {
        if ($b == $i) {
            assertType('bool', $b);
        }
    }

    function boolOrIntVsArray(bool|int $b, array $a): void {
        if ($b == $a) {
            assertType('bool', $b); // SKIP: PHPantom gives `bool|int`
        }
    }

}

// Test: looseEqualityWithAStringKeepsStringableObjects
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_137 {
    function stringableVsString(\Stringable $o, string $s): void {
        if ($o == $s) {
            assertType('Stringable', $o);
        }
    }

    function stringableOrScalarVsString(\Stringable|int|array $o, string $s): void {
        if ($o == $s) {
            assertType('Stringable|int', $o); // SKIP: PHPantom gives `Stringable|int|array`
        }
    }

    function nullableStringableVsLiteral(?\Stringable $o): void {
        if ($o == "abc") {
            assertType('Stringable', $o);
        }
    }

    /** @param \Countable&\Stringable $o */
    function stringableIntersectionVsString(object $o, string $s): void {
        if ($o == $s) {
            assertType('Countable&Stringable', $o);
        }
    }

    function objectVsString(object $o, string $s): void {
        if ($o == $s) {
            assertType('object', $o);
        }
    }

    /**
     * @template T of \Stringable
     * @param T $o
     */
    function stringableTemplateVsString($o, string $s): void {
        if ($o == $s) {
            assertType('T', $o);
        }
    }

}

// Test: looseEqualityWithAnObjectKeepsBool
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_138 {
    function boolVsObject(bool $b, \stdClass $o): void {
        if ($b == $o) {
            assertType('bool', $b);
        }
    }

    function nullableBoolVsObject(?bool $b, \stdClass $o): void {
        if ($b == $o) {
            assertType('bool', $b); // SKIP: PHPantom gives `?bool`
        }
    }

    /** @param non-empty-string $s */
    function floatOrArrayVsNonEmptyString(float|array $x, string $s): void {
        if ($x == $s) {
            assertType('float', $x); // SKIP: PHPantom gives `float|array`
        }
    }

}

// Test: issetOfAnOffsetStoredInAVariableNarrowsAnArray
namespace PsalmTest_type_reconciliation_conditional_139 {
    /** @param array{a?: int} $p */
    function f(array $p): void {
        $has = isset($p["a"]);
        if ($has) {
            assertType('array{a: int}', $p);
        }
    }

}

// Test: gettypeOtherNamesNarrowBothWays
// Requires PHP 8.0
namespace PsalmTest_type_reconciliation_conditional_140 {
    /** @param array<int>|int $x */
    function arr($x): void {
        if (gettype($x) === "array") {
            assertType('array<array-key, int>', $x);
        } else {
            assertType('int', $x);
        }

        if (gettype($x) !== "array") {
            assertType('int', $x);
        } else {
            assertType('array<array-key, int>', $x);
        }
    }

    function str(int|string $x): void {
        if (gettype($x) === "string") {
            assertType('string', $x);
        } else {
            assertType('int', $x);
        }

        if (gettype($x) !== "string") {
            assertType('int', $x);
        } else {
            assertType('string', $x);
        }
    }

    function obj(\stdClass|int $x): void {
        if (gettype($x) === "object") {
            assertType('stdClass', $x);
        } else {
            assertType('int', $x);
        }

        if (gettype($x) !== "object") {
            assertType('int', $x);
        } else {
            assertType('stdClass', $x);
        }
    }

    /** @param resource|int $x */
    function res($x): void {
        if (gettype($x) === "resource") {
            assertType('resource', $x);
        } else {
            assertType('int', $x); // SKIP: PHPantom gives `resource|int`
        }

        if (gettype($x) !== "resource") {
            assertType('int', $x); // SKIP: PHPantom gives `resource|int`
        } else {
            assertType('resource', $x);
        }
    }

    /** @param closed-resource|int $x */
    function closedRes($x): void {
        if (gettype($x) === "resource (closed)") {

        } else {
            assertType('int', $x); // SKIP: PHPantom gives `closed-resource|int`
        }

        if (gettype($x) !== "resource (closed)") {
            assertType('int', $x); // SKIP: PHPantom gives `closed-resource|int`
        } else {

        }
    }

}

// Test: postStepComparedWithAnIntLiteralAssertsTheShiftedValue
namespace PsalmTest_type_reconciliation_conditional_141 {
    final class Counter {
        public int $n = 0;

        public function drain(): void {
            if ($this->n-- === 2) {
                assertType('1', $this->n); // SKIP: PHPantom gives `int`
            } else {
                assertType('int', $this->n);
            }
        }
    }

    function up(int $x): void {
        if ($x++ == 0) {
            assertType('1', $x); // SKIP: PHPantom gives `int`
        }
    }

    function notFinished(int $x): void {
        if ($x-- !== 0) {
            return;
        }
        assertType('-1', $x); // SKIP: PHPantom gives `int`
    }

    function float(float $f): void {
        if ($f-- === 0.0) {
            assertType('float', $f);
        }
    }

    function atTheLimit(int $x): void {
        if ($x++ === 9223372036854775807) {
            assertType('int', $x);
        }
    }

    function writtenByTheOtherOperand(int $i): void {
        if ($i++ !== ($i = 0)) {
            return;
        }
        assertType('0', $i);
    }

}

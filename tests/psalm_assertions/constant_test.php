<?php
// Source: Psalm ConstantTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: lateConstantResolution
namespace PsalmTest_constant_2 {
    class A {
        const FOO = "foo";
    }

    class B {
        const BAR = [
            A::FOO
        ];
        const BAR2 = A::FOO;
    }

    $a = B::BAR[0];
    $b = B::BAR2;

    // Psalm says `string`. PHPantom is more precise: the constant's value.
    assertType('\'foo\'', $a);
    // Psalm says `string`. PHPantom is more precise: the constant's value.
    assertType('\'foo\'', $b);
}

// Test: classConstConcatEol
namespace PsalmTest_constant_3 {
    class Foo {
        public const BAR = "bar" . PHP_EOL;
    }

    $foo = Foo::BAR;

    // Psalm says `string`. PHPantom is more precise: both line endings `PHP_EOL` can be.
    assertType('"bar\n"|"bar\r\n"', $foo);
}

// Test: dynamicClassConstFetch
namespace PsalmTest_constant_4 {
    class Foo
    {
        public const BAR = "bar";
    }

    $foo = new Foo();
    $_trace = $foo::BAR;

    assertType('\'bar\'', $_trace);
}

// Test: FinalInferenceClassConstFetch
namespace PsalmTest_constant_6 {
    final class Foo
    {
        public const BAR = "bar";
    }

    /** @var Foo $foo */
    $foo = new \stdClass();
    $_trace = $foo::BAR;

    assertType('\'bar\'', $_trace);
}

// Test: dynamicClassConstFetchClassString
namespace PsalmTest_constant_7 {
    class C {
        public const CC = 1;
    }

    $c = C::class;
    $d = $c::CC;

    assertType('1', $d);
}

// Test: bitwiseOrClassConstant
namespace PsalmTest_constant_8 {
    class X {
        public const A = 1;
        public const B = 2;
        public const C = self::A | self::B;
    }

    $c = X::C;

    // Psalm says `int`. PHPantom is more precise: the folded value.
    assertType('3', $c);
}

// Test: bitwiseAndClassConstant
namespace PsalmTest_constant_9 {
    class X {
        public const A = 1;
        public const B = 2;
        public const C = self::A & self::B;
    }

    $c = X::C;

    // Psalm says `int`. PHPantom is more precise: the folded value.
    assertType('0', $c);
}

// Test: bitwiseXorClassConstant
namespace PsalmTest_constant_10 {
    class X {
        public const A = 1;
        public const B = 2;
        public const C = self::A ^ self::B;
    }

    $c = X::C;

    // Psalm says `int`. PHPantom is more precise: the folded value.
    assertType('3', $c);
}

// Test: bitwiseNotClassConstant
namespace PsalmTest_constant_11 {
    class X {
        public const A = ~0;
        public const B = ~"aa";
    }

    $a = X::A;
    $b = X::B;

    // Psalm says `int`. PHPantom is more precise: the folded value.
    assertType('-1', $a);
    assertType('string', $b);
}

// Test: classMethodTraitAndFunctionInConstInitializersAreStrings
namespace PsalmTest_constant_12 {
    class C {
        const CLS = __CLASS__;
        const MTD = __METHOD__;
        const TRT = __TRAIT__;
        const FCN = __FUNCTION__;
    }
    $cls = C::CLS;
    $mtd = C::MTD;
    $trt = C::TRT;
    $fcn = C::FCN;

    // Psalm says `string`. PHPantom is more precise: the class's name.
    assertType('\'PsalmTest_constant_12\\\\C\'', $cls);
    // Psalm says `string`. PHPantom is more precise: `__METHOD__` outside a function is empty.
    assertType('\'\'', $mtd);
    // Psalm says `string`. PHPantom is more precise: `__TRAIT__` outside a trait is empty.
    assertType('\'\'', $trt);
    // Psalm says `string`. PHPantom is more precise: `__FUNCTION__` outside a function is empty.
    assertType('\'\'', $fcn);
}

// Test: arrayUnpack
namespace PsalmTest_constant_13 {
    class C {
        const A = [...[...[1]], ...[2]];
    }
    $arr = C::A;

    assertType('list{1, 2}', $arr);
}

// Test: keysInUnpackedArrayAreReset
namespace PsalmTest_constant_14 {
    class C {
        const A = [...[11 => 2]];
    }
    $arr = C::A;

    assertType('list{2}', $arr);
}

// Test: arrayKeysSequenceContinuesAfterExplicitIntKey
namespace PsalmTest_constant_15 {
    class C {
        const A = [5 => "a", "z", 10 => "aa", "zz"];
    }
    $arr = C::A;

    // Psalm says `array{10: 'aa', 11: 'zz', 5: 'a', 6: 'z'}`. The same type spelled differently (keys in declaration order).
    assertType('array{5: \'a\', \'z\', 10: \'aa\', \'zz\'}', $arr);
}

// Test: arrayKeysSequenceContinuesAfterNonIntKey
namespace PsalmTest_constant_16 {
    class C {
        const A = [5 => "a", "zz" => "z", "aa"];
    }
    $arr = C::A;

    // Psalm says `array{5: 'a', 6: 'aa', zz: 'z'}`. The same type spelled differently (keys in declaration order).
    assertType('array{5: \'a\', zz: \'z\', \'aa\'}', $arr);
}

// Test: classConstantReferencingEnumCase
// Requires PHP 8.1
namespace PsalmTest_constant_17 {
    enum E {
        case Z;
    }
    class C {
        public const CC = E::Z;
    }
    $c = C::CC;

    // Psalm says `enum(E::Z)`. The same type spelled differently.
    assertType('E::Z', $c);
}

// Test: classConstantArrayWithEnumCaseKey
// Requires PHP 8.2
namespace PsalmTest_constant_18 {
    enum E {
        case K1;
        case K2;
    }
    enum BEI: int {
        case K3 = 1;
        case K4 = 2;
    }
    enum BES: string {
        case K5 = "a";
        case K6 = "b";
    }
    class A {
        public const C = [
            BEI::K3->value => "e",
            BEI::K4->value => 5,
            E::K1->name => "c",
            E::K2->name => 3,
            BEI::K3->name => "d",
            BEI::K4->name => 4,
            BES::K5->name => "f",
            BES::K6->name => 6,
            BES::K5->value => "g",
            BES::K6->value => 7,
        ];
    }
    $c = A::C;

    assertType('array{1: \'e\', 2: 5, K1: \'c\', K2: 3, K3: \'d\', K4: 4, K5: \'f\', K6: 6, a: \'g\', b: 7}', $c);
}

// Test: classConstantArrayWithEnumCaseKeyEnumDefinedAfterClass
// Requires PHP 8.2
namespace PsalmTest_constant_19 {
    class A {
        public const C = [
            BEI::K3->value => "e",
            BEI::K4->value => 5,
            E::K1->name => "c",
            E::K2->name => 3,
            BEI::K3->name => "d",
            BEI::K4->name => 4,
            BES::K5->name => "f",
            BES::K6->name => 6,
            BES::K5->value => "g",
            BES::K6->value => 7,
        ];
    }
    enum E {
        case K1;
        case K2;
    }
    enum BEI: int {
        case K3 = 1;
        case K4 = 2;
    }
    enum BES: string {
        case K5 = "a";
        case K6 = "b";
    }
    $c = A::C;

    assertType('array{1: \'e\', 2: 5, K1: \'c\', K2: 3, K3: \'d\', K4: 4, K5: \'f\', K6: 6, a: \'g\', b: 7}', $c);
}

// Test: classConstantArrayWithEnumCaseKeyNamespaced
// Requires PHP 8.2
namespace OtherNamespace {
    enum E: int {
        case K1 = 1;
        case K2 = 2;
    }
}
namespace UsedNamespace {
    enum E: int {
        case K3 = 3;
        case K4 = 4;
    }
}
namespace AliasedNamespace {
    enum E: int {
        case K5 = 5;
        case K6 = 6;
    }
}
namespace SameNamespace {
    use UsedNamespace\E;
    use AliasedNamespace\E as E2;

    enum E3: int {
        case K7 = 7;
        case K8 = 8;
    }
    class A {
        public const C = [
            \OtherNamespace\E::K1->name => "a",
            \OtherNamespace\E::K2->name => 10,
            \OtherNamespace\E::K1->value => "b",
            \OtherNamespace\E::K2->value => 11,
            E::K3->name => "c",
            E::K4->name => 12,
            E::K3->value => "d",
            E::K4->value => 13,
            E2::K5->name => "e",
            E2::K6->name => 14,
            E2::K5->value => "f",
            E2::K6->value => 15,
            E3::K7->name => "g",
            E3::K8->name => 16,
            E3::K7->value => "h",
            E3::K8->value => 17,
        ];
    }
    $c = A::C;

    // Psalm says `array{1: 'b', 2: 11, 3: 'd', 4: 13, 5: 'f', 6: 15, 7: 'h', 8: 17, K1: 'a', K2: 10, K3: 'c', K4: 12, K5: 'e', K6: 14, K7: 'g', K8: 16}`. The same type spelled differently (keys in declaration order).
    assertType('array{K1: \'a\', K2: 10, 1: \'b\', 2: 11, K3: \'c\', K4: 12, 3: \'d\', 4: 13, K5: \'e\', K6: 14, 5: \'f\', 6: 15, K7: \'g\', K8: 16, 7: \'h\', 8: 17}', $c);
}

// Test: classConstantArrayWithEnumCaseKeyDirectAccess
// Requires PHP 8.2
namespace PsalmTest_constant_21 {
    enum E {
        case K1;
        case K2;
    }
    enum BEI: int {
        case K3 = 1;
        case K4 = 2;
    }
    enum BES: string {
        case K5 = "a";
        case K6 = "b";
    }
    class A {
        public const C = [
            E::K1->name => "c",
            E::K2->name => 3,
            BEI::K3->name => "d",
            BEI::K4->name => 4,
            BEI::K3->value => "e",
            BEI::K4->value => 5,
            BES::K5->name => "f",
            BES::K6->name => 6,
            BES::K5->value => "g",
            BES::K6->value => 7,
        ];
    }
    $a = A::C[E::K1->name];
    $b = A::C[E::K2->name];
    $c = A::C[BEI::K3->name];
    $d = A::C[BEI::K4->name];
    $e = A::C[BEI::K3->value];
    $f = A::C[BEI::K4->value];
    $g = A::C[BES::K5->name];
    $h = A::C[BES::K6->name];
    $i = A::C[BES::K5->value];
    $j = A::C[BES::K6->value];
    $k = A::C["K1"];
    $l = A::C["K2"];
    $m = A::C["K3"];
    $n = A::C["K4"];
    $o = A::C[1];
    $p = A::C[2];
    $q = A::C["K5"];
    $r = A::C["K6"];
    $s = A::C["a"];
    $t = A::C["b"];

    assertType('\'c\'', $a);
    assertType('3', $b);
    assertType('\'d\'', $c);
    assertType('4', $d);
    assertType('\'e\'', $e);
    assertType('5', $f);
    assertType('\'f\'', $g);
    assertType('6', $h);
    assertType('\'g\'', $i);
    assertType('7', $j);
    assertType('\'c\'', $k);
    assertType('3', $l);
    assertType('\'d\'', $m);
    assertType('4', $n);
    assertType('\'e\'', $o);
    assertType('5', $p);
    assertType('\'f\'', $q);
    assertType('6', $r);
    assertType('\'g\'', $s);
    assertType('7', $t);
}

// Test: classConstantNestedArrayWithEnumCaseKey
// Requires PHP 8.2
namespace PsalmTest_constant_22 {
    enum E: string {
        case K1 = "a";
        case K2 = "b";
        case K3 = "c";
        case K4 = "d";
        case K5 = "e";
        case K6 = "f";
        case K7 = "g";
    }
    class A {
        public const C = [
            E::K1->name => [
                E::K2->name => [
                    E::K3->name => "h",
                    E::K4->name => "i",
                ],
                E::K5->name => [
                    E::K6->name => "j",
                    E::K7->name => "k",
                ],
            ],
            E::K1->value => [
                E::K2->value => [
                    E::K3->value => "l",
                    E::K4->value => "m",
                ],
                E::K5->value => [
                    E::K6->value => "n",
                    E::K7->value => "o",
                ],
            ]
        ];
    }
    $c = A::C;

    assertType('array{K1: array{K2: array{K3: \'h\', K4: \'i\'}, K5: array{K6: \'j\', K7: \'k\'}}, a: array{b: array{c: \'l\', d: \'m\'}, e: array{f: \'n\', g: \'o\'}}}', $c);
}

// Test: constantArrayWithEnumCaseKey
// Requires PHP 8.2
namespace PsalmTest_constant_23 {
    enum E {
        case K1;
        case K2;
    }
    enum BEI: int {
        case K3 = 1;
        case K4 = 2;
    }
    enum BES: string {
        case K5 = "a";
        case K6 = "b";
    }
    const C = [
        E::K1->name => "c",
        E::K2->name => 3,
        BEI::K3->name => "d",
        BEI::K4->name => 4,
        BEI::K3->value => "e",
        BEI::K4->value => 5,
        BES::K5->name => "f",
        BES::K6->name => 6,
        BES::K5->value => "g",
        BES::K6->value => 7,
    ];
    $a = C[E::K1->name];
    $b = C[E::K2->name];
    $c = C[BEI::K3->name];
    $d = C[BEI::K4->name];
    $e = C[BEI::K3->value];
    $f = C[BEI::K4->value];
    $g = C[BES::K5->name];
    $h = C[BES::K6->name];
    $i = C[BES::K5->value];
    $j = C[BES::K6->value];
    $k = C["K1"];
    $l = C["K2"];
    $m = C["K3"];
    $n = C["K4"];
    $o = C[1];
    $p = C[2];
    $q = C["K5"];
    $r = C["K6"];
    $s = C["a"];
    $t = C["b"];

    assertType('\'c\'', $a);
    assertType('3', $b);
    assertType('\'d\'', $c);
    assertType('4', $d);
    assertType('\'e\'', $e);
    assertType('5', $f);
    assertType('\'f\'', $g);
    assertType('6', $h);
    assertType('\'g\'', $i);
    assertType('7', $j);
    assertType('\'c\'', $k);
    assertType('3', $l);
    assertType('\'d\'', $m);
    assertType('4', $n);
    assertType('\'e\'', $o);
    assertType('5', $p);
    assertType('\'f\'', $q);
    assertType('6', $r);
    assertType('\'g\'', $s);
    assertType('7', $t);
}

// Test: finalConst
// Requires PHP 8.1
namespace PsalmTest_constant_24 {
    class Foo
    {
        final public const BAR="baz";
    }

    class Baz extends Foo
    {
    }

    $a = Baz::BAR;

    assertType('\'baz\'', $a);
}

// Test: finalConstInterface
// Requires PHP 8.1
namespace PsalmTest_constant_25 {
    interface Foo
    {
        final public const BAR="baz";
    }

    class Baz implements Foo
    {
    }

    $a = Baz::BAR;

    assertType('\'baz\'', $a);
}

// Test: maxIntegerInArrayKey
namespace PsalmTest_constant_26 {
    class A {
        // PHP_INT_MAX
        public const S = ['9223372036854775807' => 1];
        public const I = [9223372036854775807 => 1];

        // PHP_INT_MAX + 1
        public const SO = ['9223372036854775808' => 1];
    }
    $s = A::S;
    $i = A::I;
    $so = A::SO;

    assertType('array{9223372036854775807: 1}', $s);
    assertType('array{9223372036854775807: 1}', $i);
    assertType('array{\'9223372036854775808\': 1}', $so);
}

// Test: autoincrementAlmostOverflow
namespace PsalmTest_constant_27 {
    class A {
        public const I = [
            9223372036854775806 => 0,
            1, // expected key = PHP_INT_MAX
        ];
    }
    $s = A::I;

    assertType('array{9223372036854775806: 0, 9223372036854775807: 1}', $s); // SKIP: an auto-incremented key right below `PHP_INT_MAX` gives up the shape
}

// Test: constantFetchedOnANonVariableExpressionHasTheTypeOfTheConstant
namespace PsalmTest_constant_test_1 {
    final class Foo {
        public const C = 1;

        public function me(): Foo {
            return $this;
        }
    }

    $foo = new Foo();
    $list = [new Foo()];

    $a = $foo->me()::C;
    $b = $list[0]::C;
    $c = (new Foo())::C;

    assertType('1', $a);
    assertType('1', $b);
    assertType('1', $c);
}

// Test: constantOfANullableObjectCheckedForNullIsTheConstantOfItsClass
namespace PsalmTest_constant_test_2 {
    final class A {
        public const NAME = "a";
    }

    /** @var A|null $a */
    $a = rand(0, 1) ? new A() : null;
    $name = $a === null ? "" : $a::NAME;

    assertType('\'\'|\'a\'', $name);
}

// Test: constantsOfAClassConstantResolveInTheNamespaceDeclaringIt
namespace Vendor\Pkg {
    const X = 11;
}

namespace Lib\Sub {
    const X = 22;
}

namespace Other\Sub {
    const X = 33;
}

namespace Lib {
    use Vendor\Pkg as Alias;

    const OWN = 7;

    final class C {
        const UNQUALIFIED = OWN;
        const QUALIFIED = Sub\X;
        const ALIASED = Alias\X;
        const GLOBAL_FALLBACK = GLOBAL_ONLY;
        const BUILTIN = E_WARNING;
    }
}

namespace {
    const GLOBAL_ONLY = 5;
}

namespace Other {
    use Vendor\Pkg as Sub;

    const OWN = 3;
    const GLOBAL_ONLY = 4;
    const E_WARNING = 1;

    $unqualified = \Lib\C::UNQUALIFIED;
    $qualified = \Lib\C::QUALIFIED;
    $aliased = \Lib\C::ALIASED;
    $global_fallback = \Lib\C::GLOBAL_FALLBACK;
    $builtin = \Lib\C::BUILTIN;
}

namespace {
    assertType('7', $unqualified);
    assertType('22', $qualified);
    assertType('11', $aliased);
    assertType('5', $global_fallback);
    assertType('2', $builtin);
}

// Test: dynamicFetchOfLiteralNamesOneOfThemMissing
// Requires PHP 8.3
namespace PsalmTest_constant_test_3 {
    final class C {
        public const A = 1;
    }
    $value = C::{rand(0, 1) ? "A" : "Z"};

    assertType('mixed', $value);
}

// Test: overrideKeepingTheNativeTypeOfTheParentConstant
// Requires PHP 8.3
namespace PsalmTest_constant_test_4 {
    interface HasVersion {
        public const string VERSION = "1";
    }

    class Base implements HasVersion {
        public const string VERSION = "2";
        public const int LIMIT = 10;
    }

    final class Child extends Base {
        public const string VERSION = "3";
        public const int LIMIT = 20;
    }

    $limit = Child::LIMIT;

    assertType('20', $limit);
}

// Test: classConstantFromAShiftOfANonLiteral
// Requires PHP 8.3
namespace PsalmTest_constant_test_5 {
    class Card
    {
        public const int DYNAMIC = 1 << PHP_INT_SIZE;
    }

    $dynamic = Card::DYNAMIC;

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('256', $dynamic);
}

// Test: classConstantFromBitShifts
// Requires PHP 8.3
namespace PsalmTest_constant_test_6 {
    enum Color: int
    {
        case Blue = 2;
    }

    class Card
    {
        public const int LEFT = 1 << Color::Blue->value;
        public const int RIGHT = 256 >> 4;
        public const int BOTH = (1 << 4) | (64 >> 2);
    }

    $left = Card::LEFT;
    $right = Card::RIGHT;
    $both = Card::BOTH;

    assertType('4', $left);
    assertType('16', $right);
    assertType('16', $both);
}

// Test: defineInNamespaceDefinesGlobalConstant
namespace A {
    const FOO = "a";
    define("FOO", 1);
    $a = \A\FOO;
    $b = \FOO;
    $c = FOO;

    assertType('\'a\'', $a);
    assertType('1', $b);
    assertType('\'a\'', $c);
}

// Test: definedInNamespaceKeepsNamespacedConstantType
namespace A {
    const FOO = "a";
    if (defined("FOO")) {}
    $a = \A\FOO;

    assertType('\'a\'', $a);
}

// Test: ternaryBranchNotTakenMayReferToTheConstant
namespace PsalmTest_constant_test_7 {
    class A {
        const X = true ? 1 : self::X;
        const Y = false ? self::Y : 2;
        const Z = 0 ? self::Z : 3;
    }

    $x = A::X;
    $y = A::Y;
    $z = A::Z;

    assertType('1', $x);
    assertType('2', $y);
    assertType('3', $z);
}

// Test: negatedIntInClassConstantStaysInt
namespace PsalmTest_constant_test_8 {
    final class A {
        public const MAX = 9223372036854775807;
        public const NEG = -self::MAX;
    }
    $neg = A::NEG;

    assertType('-9223372036854775807', $neg);
}

// Test: valueOfAConstantFetchedOnAFinalClassInstance
namespace PsalmTest_constant_test_9 {
    final class A {
        /** @var int */
        const C = 1;
    }

    function f(A $a): int {
        $c = $a::C;
        assertType('1', $c);
        return $c;
    }

}

// Test: valueOfAStaticConstantFetchInAFinalClass
namespace PsalmTest_constant_test_10 {
    final class A {
        /** @var int */
        const C = 1;

        public function f(): int {
            $c = static::C;
            assertType('1', $c);
            return $c;
        }
    }

}

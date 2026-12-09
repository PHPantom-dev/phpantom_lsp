<?php
// Source: Psalm AnnotationTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: nopType
namespace PsalmTest_annotation_1 {
    $_a = "hello";

    /** @var int $_a */

    assertType('int', $_a);
}

// Test: doubleVar
namespace PsalmTest_annotation_2 {
    function foo() : array {
        return ["hello" => new \stdClass, "goodbye" => new \stdClass];
    }

    $_a = null;
    $_b = null;

    /**
     * @var string $_key
     * @var \stdClass $_value
     */
    foreach (foo() as $_key => $_value) {
        $_a = $_key;
        $_b = $_value;
    }

    assertType('null|string', $_a);
    assertType('null|stdClass', $_b);
}

// Test: spreadOperatorByRefAnnotation
namespace PsalmTest_annotation_3 {
    /**
     * @param string &...$s
     * @psalm-suppress UnusedParam
     */
    function foo(&...$s) : void {}
    /**
     * @param string ...&$s
     * @psalm-suppress UnusedParam
     */
    function bar(&...$s) : void {}
    /**
     * @param string[] &$s
     * @psalm-suppress UnusedParam
     */
    function bat(&...$s) : void {}

    $a = "hello";
    $b = "goodbye";
    $c = "hello again";
    foo($a);
    bar($b);
    bat($c);

    assertType('string', $a);
    assertType('string', $b);
    assertType('string', $c);
}

// Test: arrayWithKeySlashesAndNewline
namespace PsalmTest_annotation_4 {
    $_arr = ["foo\bar\nbaz" => "literal"];

    // PHPantom keeps the value the literal names, where Psalm widens it to
    // `string`. Only the key's escaping is what this case is really about:
    // `\b` is no escape at all and stays two characters, while `\n` really
    // is a newline, so the key is spelled back out double-quoted.
    assertType('array{"foo\\bar\nbaz": "literal"}', $_arr);
}

// Test: multipleLineGenericArray2
namespace PsalmTest_annotation_5 {
    /**
     * @psalm-type TRelAlternate =
     * list<
     *      array{
     *          href: string,
     *          lang: string
     *      }
     * >
     */
    class A {
        /** @return TRelAlternate */
        public function ret(): array { return []; }
    }

    $_ = (new A)->ret();

    assertType('list<array{href: string, lang: string}>', $_);
}

// Test: spacesInTheTextOfAnInlineTagAfterAType
namespace PsalmTest_annotation_6 {
    /**
     * @return non-empty-string {@see the list of names}
     */
    function f(): string {
        return "a";
    }

    /** @return bool {@link https://example.com the docs} */
    function g(): bool {
        return true;
    }

    $a = f();
    $b = g();
    echo $a, (int) $b;

    assertType('bool', $b);
}

// Test: intMaskOfAConstantOfTheNamespaceTakesPrecedenceOverTheGlobalOne
// Requires PHP 8.0
namespace Foo {
    const E_ERROR = 4;

    /**
     * @param int-mask<E_ERROR> $y
     */
    function takesMask(int $y): void {
        assertType('0|4', $y);
        echo $y;
    }

}

// Test: selfAndStaticOfAGlobalTagAreTheClassOfTheMethod
// Requires PHP 8.1
namespace PsalmTest_annotation_7 {
    final class K {
        public function me(): int {
            return 1;
        }

        /**
         * @global static $k
         * @global self $s
         */
        public function g(): int {
            global $k, $s;

            assertType('K&static', $k); // SKIP: PHPantom gives `static`
            assertType('K', $s);

            return $k->me() + $s->me();
        }
    }

}

// Test: optionalShapeKeysNamedLikeScalarAliases
namespace PsalmTest_annotation_8 {
    /** @var array{double?: string, integer?: int, boolean?: bool, real?: float} $a */
    $a = [];
    $double = $a["double"] ?? null;
    $integer = $a["integer"] ?? null;
    $boolean = $a["boolean"] ?? null;
    $real = $a["real"] ?? null;

    assertType('null|string', $double);
    assertType('int|null', $integer);
    assertType('bool|null', $boolean);
    assertType('float|null', $real);
}

// Test: namedVarLinesKeepTheirOwnNames
namespace PsalmTest_annotation_9 {
    /**
     * @var int $n
     * @var string $m
     */
    $x = $n;
    $y = $m;
    echo $x . $y;

    assertType('int', $x);
    assertType('string', $y);
}

// Test: typesWithSpacesAroundPipeAndAmpersand
namespace PsalmTest_annotation_10 {
    final class A {}
    interface I1 {}
    interface I2 {}

    /** @return A |null */
    function r1() { return null; }

    /** @psalm-return A  |  null the result | or not */
    function r2() { return null; }

    /** @phpstan-return A| null */
    function r3() { return null; }

    /** @return I1 &I2 */
    function r5() { throw new \Exception(); }

    /**
     * @param A |null $x
     * @return A|null
     */
    function p1($x) { return $x; }

    /**
     * @param A  |  null $x the x | or not
     * @return A|null
     */
    function p2($x) { return $x; }

    /**
     * @param I1 & I2 $x
     * @return I1&I2
     */
    function p3($x) { return $x; }

    /**
     * @param A & $x
     * @param-out A |null $x
     */
    function p4(&$x): void { $x = null; }

    /**
     * @template T of A |null
     * @param T $x
     * @return T
     */
    function t($x) { return $x; }

    /**
     * @param mixed $x
     * @psalm-assert A |null $x
     */
    function a($x): void { assert($x === null || $x instanceof A); }

    $_r1 = r1();
    $_r2 = r2();
    $_r3 = r3();
    $_r5 = r5();
    $_p1 = p1(null);
    $_p2 = p2(null);
    /** @var A |null $_v */
    $_v = json_decode('null');
    $_o = new A();
    p4($_o);
    $_t = t(null);
    $_a = json_decode('null');
    a($_a);

    assertType('A|null', $_r1);
    assertType('A|null', $_r2);
    assertType('A|null', $_r3);
    assertType('I1&I2', $_r5);
    assertType('A|null', $_p1);
    assertType('A|null', $_p2);
    assertType('A|null', $_v);
    assertType('A|null', $_o); // SKIP: PHPantom gives `null`
    assertType('null', $_t);
    assertType('A|null', $_a); // SKIP: PHPantom gives `null`
}

// Test: thisUnionWithSpacesAroundPipe
namespace PsalmTest_annotation_11 {
    class T {
        /** @return $this | null */
        public function a() { return $this; }

        /** @return $this |null */
        public function b() { return null; }

        /** @param $this | null $x */
        public function c($x): ?self { return $x; }
    }

    $_a = (new T)->a();
    $_b = (new T)->b();
    $_c = (new T)->c(null);

    assertType('T|null', $_a);
    assertType('T|null', $_b);
    assertType('T|null', $_c);
}

// Test: typesContinuedOnTheNextLine
namespace PsalmTest_annotation_12 {
    final class A {}
    final class B {}

    /**
     * @mixin A
     *     |B
     */
    class T {
        /**
         * @return $this
         *     |null
         */
        public function a() { return null; }
    }

    /**
     * @return A
     *     |null
     */
    function r() { return null; }

    /**
     * @param A|
     *     null $x
     * @return A|null
     */
    function p($x) { return $x; }

    /**
     * @global A
     *     |null $_g
     */
    function g(): ?A { global $_g; return $_g; }

    /**
     * @global $this
     *     |null $_h
     */
    function h(): void {}

    /**
     * @param A &
     *     $x
     */
    function pr(&$x): A { return $x; }

    /**
     * @psalm-type Foo = A
     *     |null
     */
    final class F {
        /** @return Foo */
        public static function f() { return null; }
    }

    $_a = (new T)->a();
    $_r = r();
    $_p = p(null);
    $_f = F::f();

    assertType('T|null', $_a);
    assertType('A|null', $_r);
    assertType('A|null', $_p);
    assertType('A|null', $_f);
}

// Test: typeAndVariableLinesOfEachTag
namespace PsalmTest_annotation_13 {
    /**
     * @property int $a
     * @property-read string &$b
     */
    final class A {
        public function __get(string $name) {
            return null;
        }
    }

    /**
     * @param int ...$xs
     * @return list<int>
     */
    function variadic(...$xs): array {
        return array_values($xs);
    }

    /**
     * @param int &$x
     * @param-out string $x
     */
    function byRef(&$x): int {
        $old = $x;
        $x = "a";
        return $old;
    }

    /**
     * @global float $g
     */
    function readGlobal(): float {
        global $g;
        return $g;
    }

    $o = new A();
    $pa = $o->a;
    $pb = $o->b;
    $xs = variadic(1, 2);
    $r = 1;
    $old = byRef($r);

    assertType('int', $pa);
    assertType('string', $pb); // SKIP: PHPantom gives no type
    assertType('list<int>', $xs);
    assertType('string', $r); // SKIP: PHPantom gives `"a"`
    assertType('int', $old);
}

// Test: keyOfAndValueOfOfImportedTypeAlias
namespace PsalmTest_annotation_14 {
    /**
     * @psalm-type ATTRIBUTES=array{a: int, b: string}
     */
    class Foo {}

    /**
     * @psalm-import-type ATTRIBUTES from Foo as ATTRS
     */
    class Bar {
        /** @return key-of<ATTRS> */
        public static function key() {
            return "a";
        }

        /** @return value-of<ATTRS> */
        public static function value() {
            return 1;
        }
    }

    $key = Bar::key();
    $value = Bar::value();
    echo $key, $value;

    assertType('\'a\'|\'b\'', $key);
    assertType('int|string', $value);
}

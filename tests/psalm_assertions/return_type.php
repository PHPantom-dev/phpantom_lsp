<?php
// Source: Psalm ReturnTypeTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: extendsStaticCallReturnType
namespace PsalmTest_return_type_1 {
    /**
     * @psalm-consistent-constructor
     */
    abstract class BaseLoad {
        /** @return static */
        public static function load() {
            return new static();
        }
    }

    class LoadChild extends BaseLoad {
    }

    $b = LoadChild::load();

    assertType('PsalmTest_return_type_1\LoadChild', $b);
}

// Test: extendsStaticCallArrayReturnType
namespace PsalmTest_return_type_2 {
    /**
     * @psalm-consistent-constructor
     */
    abstract class BaseMulti {
        /** @return array<int,static> */
        public static function loadMultiple() {
            return [new static()];
        }
    }

    class MultiChild extends BaseMulti {
    }

    $bees = MultiChild::loadMultiple();

    assertType('array<int, PsalmTest_return_type_2\MultiChild>', $bees);
}

// Test: overrideReturnType
namespace PsalmTest_return_type_3 {
    class ParentBlah {
        /** @return string|null */
        public function blah() {
            return rand(0, 10) === 4 ? "blah" : null;
        }
    }

    class ChildBlah extends ParentBlah {
        /** @return string */
        public function blah() {
            return "blah";
        }
    }

    $blah = (new ChildBlah())->blah();

    assertType('string', $blah);
}

// Test: interfaceReturnType
namespace PsalmTest_return_type_4 {
    interface Blahable {
        /** @return string|null */
        public function blah();
    }

    class BlahImpl implements Blahable {
        /** @return string|null */
        public function blah() {
            return rand(0, 10) === 4 ? "blah" : null;
        }
    }

    $blah = (new BlahImpl())->blah();

    assertType('null|string', $blah);
}

// Test: overrideReturnTypeInGrandparent
namespace PsalmTest_return_type_5 {
    abstract class A {
        /** @return string|null */
        abstract public function blah();
    }

    abstract class B extends A {
    }

    class C extends B {
        /** @return string|null */
        public function blah() {
            return rand(0, 10) === 4 ? "blahblah" : null;
        }
    }

    $blah = (new C())->blah();

    assertType('null|string', $blah);
}

// Test: infersArrowClosureReturnTypes
// Requires PHP 7.4
namespace PsalmTest_return_type_6 {
    /**
     * @param \Closure(int, int): bool $op
     * @return \Closure(int): bool
     */
    function reflexive(\Closure $op): \Closure {
        return fn ($x) => $op($x, $x);
    }

    $res = reflexive(fn(int $a, int $b): bool => $a === $b);

    assertType('Closure(int):bool', $res);
}

// Test: infersObjectShapeOfCastScalar
namespace PsalmTest_return_type_7 {
    function returnsInt(): int {
        return 1;
    }

    $obj = (object)returnsInt();

    // PHPantom is more precise than Psalm here: an object cast always
    // instantiates stdClass, so the result keeps that class identity
    // alongside the shape.
    assertType('object{scalar: int}&stdClass', $obj);
}

// Test: infersObjectShapeOfCastArray
namespace PsalmTest_return_type_8 {
    /**
     * @return array{a:1}
     */
    function returnsArray(): array {
        return ["a" => 1];
    }

    $obj = (object)returnsArray();

    // PHPantom is more precise than Psalm here: an object cast always
    // instantiates stdClass, so the result keeps that class identity
    // alongside the shape, and, like PHPStan, it keeps the shape's
    // literal values.
    assertType('object{a: 1}&stdClass', $obj);
}

// Test: arrayCombine
namespace PsalmTest_return_type_9 {
    class a {}

    /**
     * @return list{0, 0}|list<a>
     */
    function ret() {
        return [new a, new a, new a];
    }

    $result = ret();

    // PHPantom keeps the declared union, where Psalm folds it into one list shape.
    assertType('list{0, 0}|list<a>', $result);
}

// Test: arrayCombineInv
namespace PsalmTest_return_type_10 {
    class a {}

    /**
     * @return list<a>|list{0, 0}
     */
    function ret() {
        return [new a, new a, new a];
    }

    $result = ret();

    // PHPantom keeps the declared union, where Psalm folds it into one list shape.
    assertType('list<a>|list{0, 0}', $result);
}

// Test: newReturnTypesInPhp82
// Requires PHP 8.2
namespace PsalmTest_return_type_11 {
    function alwaysTrue(): true {
        return true;
    }

    function alwaysFalse(): false {
        return false;
    }

    function alwaysNull(): null {
        return null;
    }
    $true = alwaysTrue();
    $false = alwaysFalse();
    $null = alwaysNull();

    assertType('null', $null);
}

// Test: returnTypeIsInheritedWhenTheImplementationDocumentsOnlyItsParams
// Requires PHP 8.3
namespace PsalmTest_return_type_12 {
    interface Node {}
    final class Leaf implements Node {}
    final class Message {}

    /** @template T of Node */
    interface Handler {
        /**
         * @param T $node
         * @return list<Message>
         */
        public function handle(Node $node): array;
    }

    /** @implements Handler<Leaf> */
    final class LeafHandler implements Handler {
        /** @param Leaf $node */
        #[\Override]
        public function handle(Node $node): array {
            return [new Message()];
        }
    }

    $messages = (new LeafHandler())->handle(new Leaf());

    assertType('list<Message>', $messages);
}

// Test: returnTypeIsInheritedFromTwoInterfacesThatDocumentTheSameOne
// Requires PHP 8.3
namespace PsalmTest_return_type_13 {
    interface InstanceHandler {
        /** @return class-string */
        public function getClass(): string;
    }

    interface StaticHandler {
        /** @return class-string */
        public function getClass(): string;
    }

    final class Handler implements InstanceHandler, StaticHandler {
        #[\Override]
        public function getClass(): string {
            return Handler::class;
        }
    }

    $class = (new Handler())->getClass();

    assertType('class-string', $class);
}

// Test: returnTypeIsInheritedFromTwoGenericInterfacesResolvingToTheSameOne
// Requires PHP 8.3
namespace PsalmTest_return_type_14 {
    /** @template T */
    interface First {
        /** @return T */
        public function get(): mixed;
    }

    /** @template T */
    interface Second {
        /** @return T */
        public function get(): mixed;
    }

    /**
     * @implements First<int>
     * @implements Second<int>
     */
    final class IntHolder implements First, Second {
        #[\Override]
        public function get(): mixed {
            return 1;
        }
    }

    /**
     * @template U
     * @implements First<U>
     * @implements Second<U>
     */
    final class Holder implements First, Second {
        /** @param U $value */
        public function __construct(private mixed $value) {}

        #[\Override]
        public function get(): mixed {
            return $this->value;
        }
    }

    $int = (new IntHolder())->get();
    $string = (new Holder("a"))->get();

    assertType('int', $int);
    assertType('\'a\'', $string); // SKIP: PHPantom gives `string`
}

// Test: narrowerNativeReturnTypeWinsOverInheritedDocblockWithStringable
// Requires PHP 8.0
namespace PsalmTest_return_type_15 {
    abstract class A {
        /**
         * @return string|\Stringable
         */
        abstract public function render(): string|\Stringable;
    }

    final class B extends A {
        public function render(): string {
            return "x";
        }
    }

    $s = (new B())->render();

    assertType('string', $s);
}

// Test: nativeStringableReturnTypeKeepsStringableOverInheritedStringOrStringable
// Requires PHP 8.0
namespace PsalmTest_return_type_16 {
    abstract class A {
        /**
         * @return string|\Stringable
         */
        abstract public function render(): string|\Stringable;
    }

    final class B extends A {
        public function render(): \Stringable {
            return new class implements \Stringable {
                public function __toString(): string { return "x"; }
            };
        }
    }

    $s = (new B())->render();

    assertType('Stringable', $s);
}

// Test: overriddenInterfaceReturnTypesIgnoreAStringCastAsContainment
// Requires PHP 8.0
namespace PsalmTest_return_type_17 {
    interface I1 {
        /** @return string */
        public function render();
    }
    interface I2 {
        /** @return \Stringable */
        public function render();
    }
    final class C implements I1, I2 {
        public function render() {
            return "x";
        }
    }

    $x = (new C())->render();

    assertType('string', $x);
}

// Test: wordPressHashNotationAfterReturnAndVarType
namespace PsalmTest_return_type_18 {
    /**
     * @return array<string, mixed> {
     *     Output of the process.
     *
     *     @type string $stdout    Output that was sent to STDOUT.
     *     @type int    $exit_code Exit code of the process.
     * }
     */
    function run(): array {
        return ["stdout" => "", "exit_code" => 0];
    }

    final class Db {
        /**
         * @var array[] {
         *     Array of queries that were executed.
         *
         *     @type array ...$0 {
         *         @type string $0 The query.
         *     }
         * }
         */
        public array $queries = [];
    }

    $a = run();
    $b = (new Db)->queries;

    assertType('array<string, mixed>', $a);
}

// Test: spacedShapesThatAreNotWordPressHashNotation
namespace PsalmTest_return_type_19 {
    /**
     * @return array { 'user@host': int }
     */
    function host(): array {
        return ["user@host" => 1];
    }

    /**
     * @return array { cb: callable(int $x): void, n: ($flag is true ? int : string) }
     */
    function callbacks(bool $flag): array {
        return ["cb" => static function (int $x): void {}, "n" => $flag ? 1 : "a"];
    }

    /**
     * @param array { 'a$b': int } $p
     */
    function takes(array $p): int {
        return $p["a\$b"];
    }

    $a = host();
    $b = callbacks(true);

    assertType('array{\'user@host\': int}', $a);
    assertType('array{cb: callable(int):void, n: int}', $b);
}

// Test: truthyAndFalsyNumericString
namespace PsalmTest_return_type_20 {
    /** @var numeric-string $s */
    $s = "1";
    /** @var lowercase-string&numeric-string $l */
    $l = "1";
    $t = null;
    $f = null;
    $u = null;
    if ($s) {
        $t = $s;
    } else {
        $f = $s;
    }
    if ($l) {
        $u = $l;
    }

    assertType('\'0\'|null', $f);
}

// Test: laravelStyleStrLowerConditionalReturnType
namespace PsalmTest_return_type_21 {
    /**
     * @param string $value
     * @return ($value is "" ? "" : non-empty-string&lowercase-string)
     */
    function lower(string $value): string {
        return strtolower($value);
    }

    $a = lower("FOO");
    /** @var "" $empty */
    $empty = "";
    $b = lower($empty);

    assertType('\'\'', $b);
}

// Test: objectCastOfAShapedArrayOrAScalarIsAStdClass
namespace PsalmTest_return_type_22 {
    /** @var array{a: int}|int $values */
    $values = 1;
    $object = (object) $values;

    assertType('stdClass', $object);
}

// Test: objectCastOfAShapedArrayOrNullIsAStdClass
namespace PsalmTest_return_type_23 {
    /** @var array{a: int}|null $values */
    $values = null;
    $object = (object) $values;

    assertType('stdClass', $object);
}

// Test: objectCastOfAShapedArrayIsAnArgumentOfItsClassAndOfObject
namespace PsalmTest_return_type_24 {
    function takesStdClass(\stdClass $o): void {}
    function takesObject(object $o): void {}
    /** @param object{a: int} $o */
    function takesShape($o): void {}
    /**
     * @template T of object
     * @param T $o
     * @return T
     */
    function identity($o) {
        return $o;
    }

    $o = (object) ["a" => 1];
    takesStdClass($o);
    takesObject($o);
    takesShape($o);
    $same = identity($o);

    assertType('object{a:1}&stdClass', $same);
}

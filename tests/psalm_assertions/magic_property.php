<?php
// Source: Psalm MagicPropertyTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: magicPropertyThatIsNotSetIsStillReadThroughGet
namespace PsalmTest_magic_property_1 {
    final class Node {
        public function __get(string $name): Node {
            return new Node();
        }

        public function __isset(string $name): bool {
            return $name === "title";
        }

        public function getName(): string {
            return "node";
        }
    }

    function f(Node $node): string {
        if (isset($node->title)) {
            error_log("t");
        }

        return $node->title->getName();
    }

    $node = new Node();
    if (!isset($node->title)) {
        $not_set = $node->title;
    }
    $after = $node->title;

    assertType('Node', $not_set);
    assertType('Node', $after);
}

// Test: magicPropertyThatCanBeNullIsNullWhereItIsNotSet
namespace PsalmTest_magic_property_2 {
    final class Node {
        public function __get(string $name): ?Node {
            return null;
        }

        public function __isset(string $name): bool {
            return false;
        }
    }

    $node = new Node();
    if (!isset($node->title)) {
        $not_set = $node->title;
    }

    assertType('null', $not_set);
}

// Test: coalesceOfAMagicPropertyThatNeverReturnsNull
namespace PsalmTest_magic_property_3 {
    final class Bag {
        public function __get(string $name): string {
            return $name;
        }

        public function __isset(string $name): bool {
            return $name === "known";
        }
    }

    $bag = new Bag();
    $t = $bag->x ?? null;

    assertType('null|string', $t);
}

// Test: propertyAnnotationWithATemplateOfAUsedTraitIsLocalizedInTheClass
// Requires PHP 8.0
namespace PsalmTest_magic_property_4 {
    /**
     * @template T
     * @property T|null $at
     */
    trait Tr {
        public function __get(string $name): mixed {
            return null;
        }
        public function __set(string $name, mixed $value): void {}
    }

    final class C {
        /** @use Tr<int> */
        use Tr;

        public function fill(): void {
            $this->at = 5;
        }
    }

    $at = (new C())->at;

    assertType('int|null', $at);
}

// Test: propertyAnnotationWithATemplateOfTheParentIsLocalizedInTheChild
// Requires PHP 8.0
namespace PsalmTest_magic_property_5 {
    /**
     * @template T
     * @property T|null $at
     */
    abstract class Base {
        public function __get(string $name): mixed {
            return null;
        }
        public function __set(string $name, mixed $value): void {}
    }

    /** @extends Base<int> */
    class Child extends Base {
        public function fill(): void {
            $this->at = 5;
        }
    }

    final class GrandChild extends Child {}

    $at = (new Child())->at;
    $grandChildAt = (new GrandChild())->at;

    assertType('int|null', $at);
    assertType('int|null', $grandChildAt);
}

// Test: propertyOfTheChildHidesThePropertyAnnotationOfTheParent
// Requires PHP 8.0
namespace PsalmTest_magic_property_6 {
    /**
     * @property string|null $value
     */
    abstract class Base {
        public function __get(string $name): mixed {
            return null;
        }
        public function __set(string $name, mixed $value): void {}
    }

    class Child extends Base {
        public int $value = 0;

        public function fill(): void {
            $this->value = 5;
        }
    }

    final class GrandChild extends Child {}

    $value = (new Child())->value;
    $grandChildValue = (new GrandChild())->value;

    assertType('int', $value);
    assertType('int', $grandChildValue);
}

// Test: propertyOfATraitHidesThePropertyAnnotationOfTheParent
// Requires PHP 8.0
namespace PsalmTest_magic_property_7 {
    /**
     * @property string|null $value
     */
    abstract class Base {
        public function __get(string $name): mixed {
            return null;
        }
        public function __set(string $name, mixed $value): void {}
    }

    trait HasValue {
        public int $value = 0;
    }

    final class Child extends Base {
        use HasValue;

        public function fill(): void {
            $this->value = 5;
        }
    }

    $value = (new Child())->value;

    assertType('int', $value);
}

// Test: protectedPropertyOfTheChildKeepsItsTypeInsideAndTheParentAnnotationOutside
// Requires PHP 8.0
namespace PsalmTest_magic_property_8 {
    /**
     * @property string|null $value
     */
    abstract class Base {
        public function __get(string $name): mixed {
            return null;
        }
        public function __set(string $name, mixed $value): void {}
    }

    final class Child extends Base {
        protected int $value = 0;

        public function fill(): void {
            $this->value = 5;
        }

        public function get(): int {
            return $this->value;
        }
    }

    $child = new Child();
    $value = $child->value;
    $child->value = "a";

    assertType('null|string', $value);
}

// Test: protectedPropertyKeepsItsTypeInsideTheClassAndItsAnnotationOutside
// Requires PHP 8.0
namespace PsalmTest_magic_property_9 {
    /**
     * @property string|null $value
     */
    final class Single {
        protected int $value = 0;

        public function __get(string $name): mixed {
            return null;
        }

        public function get(): int {
            return $this->value;
        }
    }

    $value = (new Single())->value;

    assertType('null|string', $value);
}

// Test: protectedPropertyKeepsItsTypeInsideTheClassAndTheAnnotationOfItsTraitOutside
// Requires PHP 8.0
namespace PsalmTest_magic_property_10 {
    /**
     * @property string|null $value
     */
    trait Magic {
        public function __get(string $name): mixed {
            return null;
        }
    }

    final class Single {
        use Magic;

        protected int $value = 0;

        public function get(): int {
            return $this->value;
        }
    }

    $value = (new Single())->value;

    assertType('null|string', $value);
}

// Test: propertyOfTheChildHidesThePropertyAnnotationOfAGenericParent
// Requires PHP 8.0
namespace PsalmTest_magic_property_11 {
    /**
     * @template T
     * @property T|null $value
     */
    abstract class Base {
        public function __get(string $name): mixed {
            return null;
        }
    }

    /** @extends Base<string> */
    final class Child extends Base {
        public int $value = 0;

        public function get(): int {
            return $this->value;
        }
    }

    $value = (new Child())->value;

    assertType('int', $value);
}

// Test: publicPropertyOfTheClassHidesThePropertyAnnotationOfItsTrait
// Requires PHP 8.0
namespace PsalmTest_magic_property_12 {
    /**
     * @property string|null $value
     */
    trait Magic {
        public function __get(string $name): mixed {
            return null;
        }
    }

    final class Single {
        use Magic;

        public int $value = 0;

        public function get(): int {
            return $this->value;
        }
    }

    $value = (new Single())->value;

    assertType('int', $value);
}

// Test: writeAnnotationOfTheChildDoesNotNarrowTheReadsOfItsPublicProperty
// Requires PHP 8.0
namespace PsalmTest_magic_property_13 {
    /**
     * @property-read string|null $value
     */
    abstract class Base {
        public function __get(string $name): mixed {
            return null;
        }
        public function __set(string $name, mixed $value): void {}
    }

    /**
     * @property-write int $value
     */
    final class Child extends Base {
        public int $value = 0;

        public function get(): int {
            return $this->value;
        }
    }

    $value = (new Child())->value;

    assertType('int', $value);
}

// Test: propertyAnnotationOfTheClassNarrowsThePublicPropertyOfItsTrait
// Requires PHP 8.0
namespace PsalmTest_magic_property_14 {
    trait HasValue {
        public string|int $value = 0;
    }

    /**
     * @property int $value
     */
    final class Child {
        use HasValue;
    }

    $value = (new Child())->value;

    assertType('int', $value);
}

// Test: propertyAnnotationOfTheChildNarrowsAPublicPropertyThatTheParentAnnotates
// Requires PHP 8.0
namespace PsalmTest_magic_property_15 {
    /**
     * @property string $value
     */
    abstract class Base {
        public mixed $value = "";

        public function __get(string $name): mixed {
            return null;
        }
    }

    /**
     * @property int $value
     */
    final class Child extends Base {}

    $value = (new Child())->value;

    assertType('int', $value);
}

// Test: propertyAnnotationOfTheChildNarrowsThePropertyOfTheParent
namespace PsalmTest_magic_property_16 {
    abstract class Base {
        /** @var mixed */
        public $value;
    }

    /**
     * @property int $value
     */
    final class Child extends Base {}

    $value = (new Child())->value;

    assertType('int', $value);
}

// Test: propertyAnnotationOfTheParentDescribesItsInheritedProperty
// Requires PHP 8.0
namespace PsalmTest_magic_property_17 {
    /**
     * @property-read int $value
     */
    abstract class Base {
        /** @var int|string */
        protected $value = 0;

        public function __get(string $name): mixed {
            return $this->$name;
        }
    }

    final class Child extends Base {}

    $value = (new Child())->value;

    assertType('int', $value);
}

// Test: propertyReadIsExpanded
namespace PsalmTest_magic_property_18 {
    /** @property self::TYPE_* $type */
    class A {
        public const TYPE_A = 1;
        public const TYPE_B = 2;

        public function __get(string $_prop) {}
        /** @param mixed $_value */
        public function __set(string $_prop, $_value) {}
    }
    $a = (new A)->type;

    assertType('1|2', $a);
}

// Test: propertyWithSelfLiteralConstant
// Requires PHP 8.1
namespace PsalmTest_magic_property_19 {
    /** @property self::FOO_A $f */
    final class C {
        public const FOO_A = "a";
        public const FOO_B = "b";

        public function __get(string $_prop): mixed { return null; }
        /** @param mixed $_value */
        public function __set(string $_prop, $_value): void {}
    }
    $c = new C();
    $v = $c->f;

    assertType('\'a\'', $v);
}

// Test: pseudoPropertyFetchKeepsDeclaredPropertyTypeOnUnionReceiver
// Requires PHP 8.1
namespace PsalmTest_magic_property_20 {
    class Real {
        public int $value = 0;
    }

    /**
     * @property string $value
     */
    class Pseudo {
        public function __set(string $name, mixed $value): void {}
        public function __get(string $name): mixed { return null; }
    }

    /** @var Real|Pseudo $x */
    $x = new Real();
    $y = $x->value;

    assertType('int|string', $y);
}

// Test: propertyTypesWithSpacesAroundPipe
namespace PsalmTest_magic_property_21 {
    final class B {}

    /**
     * @property B |null $a
     * @property-read B | null $b
     * @psalm-property B  |  null $c
     * @property B
     *     |null $d
     */
    class A {
        public function __get(string $name) {
            return null;
        }

        /** @param mixed $value */
        public function __set(string $name, $value): void {}
    }

    $a = (new A)->a;
    $b = (new A)->b;
    $c = (new A)->c;
    $d = (new A)->d;

    assertType('B|null', $a);
    assertType('B|null', $b);
    assertType('B|null', $c);
    assertType('B|null', $d);
}

// Test: magicPropertyReadAfterAWriteOfAValueItCannotBeReadAsIsTheReadType
// Requires PHP 8.0
namespace PsalmTest_magic_property_22 {
    /**
     * @property-write array|string $foo
     * @property-read string $foo
     * @property ?string $bar
     */
    final class M {
        public function __get(string $n): mixed {
            return "";
        }

        public function __set(string $n, mixed $v): void {}
    }

    $m = new M();
    $m->foo = [];
    $converted = $m->foo;
    $m->foo = "x";
    $kept = $m->foo;
    $m->bar = "y";
    $narrowed = $m->bar;

    assertType('string', $converted); // SKIP: PHPantom gives `array{}`
    assertType('\'x\'', $kept);
    assertType('\'y\'', $narrowed);
}

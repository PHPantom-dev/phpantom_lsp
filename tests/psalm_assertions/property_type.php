<?php
// Source: Psalm PropertyTypeTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: sharedPropertyInIf
namespace PsalmTest_property_type_1 {
    class A {
        /** @var int */
        public $foo = 0;
    }
    class B {
        /** @var string */
        public $foo = "";
    }

    $a = rand(0, 10) ? new A(): (rand(0, 10) ? new B() : null);
    $b = null;

    if ($a instanceof A || $a instanceof B) {
        $b = $a->foo;
    }

    assertType('int|null|string', $b);
}

// Test: sharedPropertyInElseIf
namespace PsalmTest_property_type_2 {
    class A {
        /** @var int */
        public $foo = 0;
    }
    class B {
        /** @var string */
        public $foo = "";
    }

    $a = rand(0, 10) ? new A() : new B();
    if (rand(0, 1)) {
        $a = null;
    }
    $b = null;

    if (rand(0, 10) === 4) {
        // do nothing
    }
    elseif ($a instanceof A || $a instanceof B) {
        $b = $a->foo;
    }

    assertType('int|null|string', $b);
}

// Test: grandparentReflectedProperties
namespace PsalmTest_property_type_3 {
    $a = new \DOMElement("foo");
    $owner = $a->ownerDocument;

    assertType('DOMDocument|null', $owner);
}

// Test: selfPropertyType
namespace PsalmTest_property_type_4 {
    class Node
    {
        /** @var self|null */
        public $next;

        public function __construct() {
            if (rand(0, 1)) {
                $this->next = new Node();
            }
        }
    }

    $node = new Node();
    $next = $node->next;

    assertType('Node|null', $next);
}

// Test: setPropertiesOfStdClass
namespace PsalmTest_property_type_5 {
    $a = new \stdClass();
    $a->b = "c";

    assertType('stdClass', $a);
}

// Test: getPropertiesOfSimpleXmlElement
namespace PsalmTest_property_type_6 {
    $a = new \SimpleXMLElement("<person><child role=\"son\"></child></person>");
    $b = $a->b;

    assertType('SimpleXMLElement', $a);
    // PHPantom follows PHPStan: a child read can be `null` (a child of a
    // missing element is), so it is a benevolent `SimpleXMLElement|null`.
    assertType('(SimpleXMLElement|null)', $b);
}

// Test: staticVarSelf
namespace PsalmTest_property_type_7 {
    class Foo {
        /** @var self */
        public static $current;
    }

    $a = Foo::$current;

    assertType('Foo', $a);
}

// Test: intersectionPropertyAccess
namespace PsalmTest_property_type_8 {
    /** @property int $test1 */
    class a {
        public function __get(string $name)
        {
            return 0;
        }
    }

    /** @var a&object{test2: "lmao"} */
    $r = null;

    $test1 = $r->test1;
    $test2 = $r->test2;

    assertType('int', $test1);
    assertType('\'lmao\'', $test2);
}

// Test: objectOfAnIncrementedPropertyIsEvaluatedOnce
namespace PsalmTest_property_type_9 {
    final class Counter {
        public int $count = 0;
        public static int $total = 0;
    }

    $counters = [new Counter(), new Counter()];
    $i = 0;
    $counters[$i++]->count++;

    $names = ["count"];
    $j = 0;
    $counters[0]->{$names[$j++]}++;

    $classes = [Counter::class];
    $k = 0;
    $classes[$k++]::$total++;

    assertType('1', $i);
    assertType('1', $j);
    assertType('1', $k);
}

// Test: keyOfAnIncrementedPropertyItemIsEvaluatedOnce
namespace PsalmTest_property_type_10 {
    final class Box {
        /** @var list<int> */
        public array $items = [1, 2];

        /** @var list<int> */
        public static array $all = [1, 2];
    }

    $b = new Box();
    $i = 0;
    $b->items[$i++]++;

    $j = 0;
    Box::$all[$j++]++;

    assertType('1', $i);
    assertType('1', $j);
}

// Test: staticInThePropertyTypeOfAParentIsTheClassOfTheObjectRead
namespace PsalmTest_property_type_11 {
    class Node {
        /** @var ?static */
        public ?self $next = null;
        /** @var ?self */
        public ?self $prev = null;
    }
    final class Leaf extends Node {}
    $leaf = new Leaf();
    $next = $leaf->next;
    $prev = $leaf->prev;
    $vars = get_object_vars($leaf);
    $column = array_column([$leaf], "next");

    assertType('Leaf|null', $next);
    assertType('Node|null', $prev);
    assertType('array{next: Leaf|null, prev: Node|null}', $vars); // SKIP: PHPantom gives `array`
    assertType('list{Leaf|null}', $column); // SKIP: PHPantom gives `array{?static}`
}

// Test: propertyNamedByOneOfSeveralLiteralsHasTheTypeOfEach
// Requires PHP 8.0
namespace PsalmTest_property_type_12 {
    final class A {
        public string $x = "";
        public bool $y = false;
    }

    final class B {
        public int $x = 1;
        public float $y = 1.2;
    }

    final class C {
        public string $x = "";
        private int $z = 0;

        /** @param "x"|"z" $p */
        public function own(string $p): int|string {
            return $this->{$p};
        }
    }

    /** @param "x"|"y" $p */
    function get(A|B $o, string $p): bool|float|string|int {
        return $o->{$p};
    }

    $p = rand(0, 1) ? "x" : "y";
    $value = (new A())->{$p};

    assertType('bool|string', $value);
}

// Test: variablePropertyAssignmentUnderSeveralLiteralNamesThroughMagicSetterEvaluatesTheValueOnce
// Requires PHP 8.0
namespace PsalmTest_property_type_13 {
    /** @psalm-no-seal-properties */
    final class S {
        public function __set(string $n, int $v): void {}
    }

    $s = new S();
    $i = 0;
    $n = rand(0, 1) ? "a" : "b";
    $s->$n = ++$i;

    assertType('1', $i);
}

// Test: declaredPropertyOfAStdClassSubclassKeepsItsTypeAndAnUndeclaredOneStaysDynamic
// Requires PHP 8.1
namespace PsalmTest_property_type_14 {
    final class Item extends \stdClass {
        /** @var list<string> */
        public array $tags = [];

        public int $count = 0;

        public ?string $note = null;
    }

    function write(Item $item): void {
        $item->tags = ["a"];
        $item->count = 2;
        $item->extra = "x";
    }

    function read(Item $item): void {
        $tags = $item->tags;
        $count = $item->count;
        $note = $item->note;
        $extra = $item->extra;

        assertType('list<string>', $tags);
        assertType('int', $count);
        assertType('null|string', $note);
        assertType('mixed', $extra);
        echo count($tags), $count, $note;
    }

}

// Test: variablePropertyAssignmentOnArrayElementOrMethodCall
namespace PsalmTest_property_type_15 {
    final class A
    {
        public int $p = 0;

        /** @psalm-mutation-free */
        public function self(): A
        {
            return $this;
        }
    }

    /** @var array<int, A> */
    $arr = [new A()];
    $k = 0;
    $name = "p";
    $arr[$k]->$name = 5;
    $b = $arr[$k]->p;

    $o = new A();
    $o->self()->$name = 5;
    $c = $o->self()->p;

    assertType('int', $b);
    assertType('int', $c);
}

// Test: variablePropertyNameThatIsNotAnIdentifier
namespace PsalmTest_property_type_16 {
    $o = new \stdClass();
    $o->a = [1];
    $o->{"a[0]"} = "x";
    $v = $o->a[0];
    $w = $o->{"a[0]"};

    assertType('1', $v);
    assertType('mixed', $w);
}

// Test: nullsafeFetchOnAnUnreadNonNullPropertyReceiverIsNotNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_17 {
    final class Item { public bool $flag = true; }
    final class Holder { public function __construct(public Item $item) {} }

    /** @var Holder $h */
    $h = null;
    $_r = $h->item?->flag;

    assertType('bool', $_r);
}

// Test: nullsafeMethodCallOnAnUnreadNonNullPropertyReceiverIsNotNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_18 {
    final class Item { public function get(): bool { return true; } }
    final class Holder { public function __construct(public Item $item) {} }

    /** @var Holder $h */
    $h = null;
    $_r = $h->item?->get();

    assertType('bool', $_r);
}

// Test: nullsafeFetchOnAnUnreadNonNullPropertyChainIsNotNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_19 {
    final class Item { public bool $flag = true; }
    final class B { public function __construct(public Item $item) {} }
    final class A { public function __construct(public B $b) {} }

    /** @var A $a */
    $a = null;
    $_r = $a->b->item?->flag;

    assertType('bool', $_r);
}

// Test: nullsafeFetchOnAnUnreadNullablePropertyReceiverStaysNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_20 {
    final class Item { public bool $flag = true; }
    final class Holder { public function __construct(public ?Item $item) {} }

    /** @var Holder $h */
    $h = null;
    $_r = $h->item?->flag;

    assertType('bool|null', $_r);
}

// Test: nullsafeCallOnAnUnreadPropertyOfANullableHolderStaysNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_21 {
    final class Item { public function get(): bool { return true; } }
    final class Holder { public function __construct(public Item $item) {} }

    /** @var ?Holder $h */
    $h = null;
    $_h = $h;
    $_r = $h->item?->get();

    assertType('Holder|null', $_h);
    assertType('bool|null', $_r);
}

// Test: nullsafeDoubleChainOnAnUnreadNonNullPropertyReceiverIsNotNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_22 {
    final class Sub { public bool $flag = true; }
    final class Item { public function __construct(public Sub $sub) {} }
    final class Holder { public function __construct(public Item $item) {} }

    /** @var Holder $h */
    $h = null;
    $_r = $h->item?->sub?->flag;

    assertType('bool', $_r);
}

// Test: nullsafeDoubleChainWithANullableInnerPropertyStaysNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_23 {
    final class Sub { public bool $flag = true; }
    final class Item { public function __construct(public ?Sub $sub) {} }
    final class Holder { public function __construct(public Item $item) {} }

    /** @var Holder $h */
    $h = null;
    $_r = $h->item?->sub?->flag;

    assertType('bool|null', $_r);
}

// Test: nullsafeFetchOnAMagicPropertyReceiverIsNotNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_24 {
    final class Item { public bool $flag = true; }

    /** @property Item $item */
    final class Holder {
        public function __get(string $name): mixed {
            return new Item();
        }
    }

    /** @var Holder $h */
    $h = null;
    $_r = $h->item?->flag;

    assertType('bool', $_r);
}

// Test: nullsafePropertyNotNullNarrowsTheReceiver
// Requires PHP 8.0
namespace PsalmTest_property_type_25 {
    final class B { public ?string $value = null; }
    final class A { public ?B $b = null; }
    /** @var A $a */
    $a = $_GET["a"];
    if ($a->b?->value !== null) {
        $x = $a->b->value;
    } else {
        $x = "";
    }

    assertType('string', $x);
}

// Test: nullsafePropertyNotNullNarrowsTheNullsafeFetch
// Requires PHP 8.0
namespace PsalmTest_property_type_26 {
    final class B { public ?string $value = null; }
    final class A { public ?B $b = null; }
    /** @var A $a */
    $a = $_GET["a"];
    if ($a->b?->value !== null) {
        $x = $a->b?->value;
    } else {
        $x = "";
    }

    assertType('string', $x);
}

// Test: nullsafePropertyTruthyNarrowsTheReceiver
// Requires PHP 8.0
namespace PsalmTest_property_type_27 {
    final class B { public ?string $value = null; }
    final class A { public ?B $b = null; }
    /** @var A $a */
    $a = $_GET["a"];
    if ($a->b?->value) {
        $x = $a->b;
    } else {
        $x = new B();
    }

    assertType('B', $x);
}

// Test: nullsafePropertyStaysNullableOutsideTheCheck
// Requires PHP 8.0
namespace PsalmTest_property_type_28 {
    final class B { public ?string $value = null; }
    final class A { public ?B $b = null; }
    /** @var A $a */
    $a = $_GET["a"];
    if ($a->b?->value !== null) {
        echo "set";
    }
    $x = $a->b?->value;

    assertType('null|string', $x);
}

// Test: aTypedPropertyThatNoConstructorSetsHasItsTypeAfterACoalesce
namespace PsalmTest_property_type_29 {
    final class Meta {
        public string $name;
    }

    $m = new Meta();
    $label = $m->name ?? "default";
    $name = $m->name;

    assertType('string', $label);
    assertType('string', $name);
}

// Test: objectShapeOrStdClassPropertyReadAfterAssignmentHasTheAssignedType
namespace PsalmTest_property_type_30 {
    /** @return object{p: int}|\stdClass */
    function make(): object {
        return new \stdClass();
    }

    $o = make();
    $o->p = 1;
    $p = $o->p;

    assertType('1', $p);
}

// Test: castObjectPropertyMissingFromItsShapeReadAfterAssignmentHasTheAssignedType
namespace PsalmTest_property_type_31 {
    $o = (object) ["p" => 1];
    $o->q = "a";
    $q = $o->q;
    $o->f = static fn(): int => 1;
    $f = $o->f;

    assertType('\'a\'', $q);
    assertType('Closure():1', $f);
}

// Test: stdClassObjectShapeParamPropertyMissingFromItsShapeReadAfterAssignmentHasTheAssignedType
namespace PsalmTest_property_type_32 {
    /** @param object{p: int}&\stdClass $o */
    function f(object $o): void {
        $o->q = "a";
        $q = $o->q;
        assertType('\'a\'', $q);
    }

}

// Test: nullsafeAfterAPropertyReadOffANullableHolderIsNullable
// Requires PHP 8.0
namespace PsalmTest_property_type_33 {
    final class Sub {
        public bool $flag = true;
        public function get(): bool { return true; }
    }
    final class Item {
        public function __construct(public Sub $sub) {}
        public function sub(): Sub { return $this->sub; }
    }
    final class Holder { public function __construct(public Item $item) {} }

    function fetch(?Holder $h): void { assertType('bool|null', $h->item?->sub->flag); }
    function deepFetch(?Holder $h): void { assertType('bool|null', $h->item->sub?->flag); }
    function deepCall(?Holder $h): void { assertType('bool|null', $h->item->sub?->get()); }
    function plainRead(?Holder $h): void { assertType('PsalmTest_property_type_33\Item', $h->item); }

    // A plain call on `null` throws, so what it returned is a `Sub`.
    function afterACall(?Holder $h): void { assertType('bool', $h->item->sub()?->get()); }

    function guarded(?Holder $h): void {
        if ($h !== null) {
            assertType('bool', $h->item?->sub->get());
        }
    }

    function checked(?Holder $h): void {
        if ($h->item?->sub->get()) {
            assertType('true', $h->item?->sub->get());
        }
    }
}

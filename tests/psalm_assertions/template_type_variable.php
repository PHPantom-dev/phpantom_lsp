<?php
// Source: Psalm Template/TypeVariableTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: constructorlessConstructionOfUnconstrainableTemplate
namespace PsalmTest_template_type_variable_1 {
    /** @template T = int */
    final class WithDefault {}

    /** @template T of string */
    final class WithConstraint {}

    $a = new WithDefault();
    $b = new WithConstraint();

    assertType('WithDefault<int>', $a);
    assertType('WithConstraint<string>', $b);
}

// Test: typeVariableResolvedByForeach
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_2 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @return T */
        public function get(): mixed { return $this->value; }

        /** @param T $value */
        public function set(mixed $value): void { $this->value = $value; }
    }

    /**
     * @template T
     * @param Box<T> $box
     * @return T
     */
    function unbox(Box $box): mixed { return $box->get(); }

    final class Foo { public function bar(): void {} }

    /** @var array<string, int> $arr */
    $arr = [];
    $key = null;
    $val = null;
    foreach (unbox(new Box($arr)) as $k => $v) {
        $key = $k;
        $val = $v;
    }

    assertType('null|string', $key);
    assertType('int|null', $val);
}

// Test: typeVariableResolvedByDestructuring
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_3 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @return T */
        public function get(): mixed { return $this->value; }

        /** @param T $value */
        public function set(mixed $value): void { $this->value = $value; }
    }

    /**
     * @template T
     * @param Box<T> $box
     * @return T
     */
    function unbox(Box $box): mixed { return $box->get(); }

    final class Foo { public function bar(): void {} }

    /** @var array{string, int} $tuple */
    $tuple = ["a", 1];
    [$a, $b] = unbox(new Box($tuple));

    assertType('string', $a);
    assertType('int', $b);
}

// Test: typeVariableResolvedByClone
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_4 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @return T */
        public function get(): mixed { return $this->value; }

        /** @param T $value */
        public function set(mixed $value): void { $this->value = $value; }
    }

    /**
     * @template T
     * @param Box<T> $box
     * @return T
     */
    function unbox(Box $box): mixed { return $box->get(); }

    final class Foo { public function bar(): void {} }

    $copy = clone unbox(new Box(new Foo()));

    assertType('Foo', $copy);
}

// Test: typeVariableResolvedByForeachOverAListOfIt
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_5 {
    /** @template T */
    final class Bag {
        /** @param iterable<T> $items */
        public function __construct(iterable $items) {}

        /** @param T $item */
        public function add(mixed $item): void {}

        /** @return list<T> */
        public function all(): array { return []; }
    }

    /** @var array<string, int> $counts */
    $counts = [];
    $names = new Bag(array_keys($counts));
    $name = null;
    $count = null;
    foreach ($names->all() as $name) {
        $count = $counts[$name];
    }

    assertType('null|string', $name);
    assertType('int|null', $count);
}

// Test: typeVariableResolvedByForeachKey
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_6 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @param T $value */
        public function set(mixed $value): void { $this->value = $value; }

        /** @return array<T, int> */
        public function counts(): array { return []; }
    }

    /** @var string $s */
    $s = "a";
    $box = new Box($s);
    $key = null;
    foreach ($box->counts() as $key => $_) {
        $_ = [$key => true];
    }

    assertType('null|string', $key);
}

// Test: typeVariableResolvedByForeachOverAnIteratorAggregate
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_7 {
    /**
     * @template T
     * @implements \IteratorAggregate<int, T>
     */
    final class Set implements \IteratorAggregate {
        /** @param iterable<T> $items */
        public function __construct(iterable $items) {}

        /** @param T $item */
        public function add(mixed $item): void {}

        public function getIterator(): \Iterator { return new \ArrayIterator([]); }
    }

    final class Foo { const C = 1; }

    $set = new Set([new Foo()]);
    $c = null;
    foreach ($set as $foo) {
        $c = $foo::C;
    }

    assertType('1|null', $c);
}

// Test: typeVariableResolvedByArrayFetchAndDestructuring
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_8 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @param T $value */
        public function set(mixed $value): void { $this->value = $value; }

        /** @return non-empty-list<T> */
        public function all(): array { return [$this->value]; }

        /** @return array{0: T, k: T} */
        public function shape(): array { return [$this->value, "k" => $this->value]; }
    }

    final class Foo { const C = 1; }

    $box = new Box(new Foo());
    $item = $box->all()[0];
    $item_by_key = $box->shape()["k"];
    [$first] = $box->all();
    ["k" => $kth] = $box->shape();
    $fetched = $item::C;
    $fetched_by_key = $item_by_key::C;
    $destructured = $first::C;
    $destructured_by_key = $kth::C;

    assertType('1', $fetched);
    assertType('1', $fetched_by_key);
    assertType('1', $destructured);
    assertType('1', $destructured_by_key);
}

// Test: typeVariableOfANestedListResolvedByTheInnerForeach
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_9 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @param T $value */
        public function set(mixed $value): void { $this->value = $value; }

        /** @return list<list<T>> */
        public function chunks(): array { return [[$this->value]]; }
    }

    final class Foo { const C = 1; }

    $box = new Box(new Foo());
    $c = null;
    foreach ($box->chunks() as $chunk) {
        foreach ($chunk as $foo) {
            $c = $foo::C;
        }
    }

    assertType('1|null', $c);
}

// Test: typeVariableResolvedByIssetCoalesceAndArrayKeyExists
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_10 {
    /** @template T */
    final class Box {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @param T $value */
        public function set(mixed $value): void { $this->value = $value; }

        /** @return array<string, T> */
        public function byName(): array { return ["a" => $this->value]; }
    }

    final class Foo { const C = 1; }

    $foos = (new Box(new Foo()))->byName();
    $by_isset = null;
    $by_key_exists = null;
    if (isset($foos["a"])) {
        $foo = $foos["a"];
        $by_isset = $foo::C;
    }
    if (array_key_exists("b", $foos)) {
        $foo = $foos["b"];
        $by_key_exists = $foo::C;
    }
    $maybe_foo = $foos["c"] ?? null;

    assertType('1|null', $by_isset);
    assertType('1|null', $by_key_exists);
    assertType('Foo|null', $maybe_foo);
}

// Test: typeVariableResolvedByDestructuringAnArrayAccess
// Requires PHP 8.1
namespace PsalmTest_template_type_variable_11 {
    /**
     * @template T
     * @implements \ArrayAccess<int, T>
     */
    final class Vec implements \ArrayAccess {
        /** @param list<T> $items */
        public function __construct(private array $items) {}

        /** @param T $item */
        public function push(mixed $item): void { $this->items[] = $item; }

        public function offsetExists(mixed $offset): bool { return isset($this->items[$offset]); }

        /** @return T */
        public function offsetGet(mixed $offset): mixed { return $this->items[$offset]; }

        public function offsetSet(mixed $offset, mixed $value): void {}

        public function offsetUnset(mixed $offset): void {}
    }

    final class Foo { const C = 1; }

    $vec = new Vec([new Foo()]);
    [$first] = $vec;
    $c = $first::C;

    assertType('1', $c);
}

// Test: constructionCoalesceAssignedToItemOfAnotherObjectPropertyTakesItsType
namespace PsalmTest_template_type_variable_12 {
    final class D {
        /** @var array<string, \SplObjectStorage<object, array<string, bool>>> */
        public array $r = [];
    }

    $d = new D();
    $w = $d->r["e"] ??= new \SplObjectStorage();
    $m = $w[new \stdClass()] ?? [];

    assertType('array<string, bool>', $m);
}

// Test: typedCallbackAcceptingEveryValueOfWidenedVariable
// Requires PHP 8.0
namespace PsalmTest_template_type_variable_13 {
    /** @template T */
    final class Coll {
        /** @param list<T> $items */
        public function __construct(private array $items) {}

        /** @param T $item */
        public function add($item): void { $this->items[] = $item; }

        /** @return list<T> */
        public function all(): array { return $this->items; }

        /**
         * @template R
         * @param callable(T): R $f
         * @return list<R>
         */
        public function map(callable $f): array { return array_map($f, $this->items); }

        /** @param callable(T): void $f */
        public function each(callable $f): void { foreach ($this->items as $i) { $f($i); } }
    }

    $c = new Coll([1]);
    $c->add("x");
    $joined = array_reduce($c->all(), fn(string $carry, int|string $i): string => $carry . $i, "");
    $c->each(function (int|string $i): void {});

    assertType('string', $joined); // SKIP: `add("x")` does not widen the template, so the items stay `int` and the reduction a digit string
}

// Test: classStringOfAVariableResolvesThroughItsValues
namespace PsalmTest_template_type_variable_14 {
    /** @template T as object */
    class Box {
        /** @param T $o */
        public function __construct(object $o) {}

        /** @param T $o */
        public function add(object $o): void {}

        /** @return class-string<T> */
        public function getName(): string { throw new \Exception(); }
    }

    final class P {}
    final class Q {}

    $box = new Box(new P());
    $name = $box->getName();

    $widened = new Box(new P());
    $widened->add(new Q());
    $widened_name = $widened->getName();

    assertType('Box<`_0:P>', $box); // SKIP: PHPantom gives `Box<P>`
    assertType('class-string<P>', $name);
    assertType('class-string<P>|class-string<Q>', $widened_name); // SKIP: PHPantom gives `class-string<P>`
}

// Test: classStringOfAVariableResolvesInASubclass
namespace PsalmTest_template_type_variable_15 {
    /** @template T as object */
    class Base {
        /** @param T $o */
        public function __construct(object $o) {}

        /** @return class-string<T> */
        public function getName(): string { throw new \Exception(); }

        /** @param T $o */
        public function isInstance(object $o): bool { return true; }
    }

    /**
     * @template T as object
     * @extends Base<T>
     */
    final class Child extends Base {
        /** @param T $o */
        public function __construct(object $o) { parent::__construct($o); }
    }

    final class P {}

    $child = new Child(new P());
    $name = $child->getName();

    assertType('Child<`_0:P>', $child); // SKIP: PHPantom gives `Child<P>`
    assertType('class-string<P>', $name);
}

// Test: keyOfValueOfAndIndexedAccessOfAVariableResolveThroughItsValues
namespace PsalmTest_template_type_variable_16 {
    /** @template T of array<string, int> */
    final class Row {
        /** @param T $a */
        public function __construct(array $a) {}

        /** @param T $a */
        public function add(array $a): void {}

        /** @return key-of<T> */
        public function key() { throw new \Exception(); }

        /** @return value-of<T> */
        public function value() { throw new \Exception(); }

        /**
         * @template K of key-of<T>
         * @param K $k
         * @return T[K]
         */
        public function at(string $k) { throw new \Exception(); }
    }

    $row = new Row(["a" => 1]);
    $key = $row->key();
    $value = $row->value();
    $at = $row->at("a");

    $widened = new Row(["a" => 1]);
    $widened->add(["b" => 2]);
    $widened_key = $widened->key();

    assertType('Row<`_0:array{a: 1}>', $row); // SKIP: PHPantom gives `Row<array{a: 1}>`
    assertType('\'a\'', $key);
    assertType('1', $value);
    assertType('1', $at);
    assertType('\'a\'|\'b\'', $widened_key); // SKIP: PHPantom gives `'a'`
}

// Test: assertionOfAParentNarrowsTheVariableOfASubclass
namespace PsalmTest_template_type_variable_17 {
    /** @template T as object */
    class Base {
        /** @param T $o */
        public function __construct(object $o) {}

        /** @param T $o */
        public function isInstance(object $o): bool { return true; }

        /**
         * @template C of object
         * @param class-string<C> $c
         * @psalm-assert-if-true self<T&C> $this
         */
        public function isSubclassOf(string $c): bool { return true; }
    }

    /**
     * @template T as object
     * @extends Base<T>
     */
    final class Child extends Base {
        /** @param T $o */
        public function __construct(object $o) { parent::__construct($o); }
    }

    interface I {}
    class P {}

    $child = new Child(new P());
    if (!$child->isSubclassOf(I::class)) {
        throw new \Exception();
    }

    $kept = new Child(new P());
    assert($kept instanceof Base);

    assertType('Child<P&I>', $child);
    assertType('Child<`_1:P>', $kept); // SKIP: PHPantom gives `Child<P>`
}

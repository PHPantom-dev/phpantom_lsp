<?php
// Source: Psalm Template/ClassTemplateExtendsTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: templateExtendsSameName
namespace PsalmTest_template_class_template_extends_1 {
    /**
     * @template TValue
     */
    class ValueContainer
    {
        /**
         * @var TValue
         */
        private $v;
        /**
         * @param TValue $v
         */
        public function __construct($v)
        {
            $this->v = $v;
        }
        /**
         * @return TValue
         */
        public function getValue()
        {
            return $this->v;
        }
    }

    /**
     * @template TKey
     * @template TValue
     * @template-extends ValueContainer<TValue>
     */
    class KeyValueContainer extends ValueContainer
    {
        /**
         * @var TKey
         */
        private $k;
        /**
         * @param TKey $k
         * @param TValue $v
         */
        public function __construct($k, $v)
        {
            $this->k = $k;
            parent::__construct($v);
        }
        /**
         * @return TKey
         */
        public function getKey()
        {
            return $this->k;
        }
    }
    $a = new KeyValueContainer("hello", 15);
    $b = $a->getValue();

    assertType('KeyValueContainer<string, int>', $a);
    assertType('int', $b);
}

// Test: templateExtendsDifferentName
namespace PsalmTest_template_class_template_extends_2 {
    /**
     * @template TValue
     */
    class ValueContainer
    {
        /**
         * @var TValue
         */
        private $v;
        /**
         * @param TValue $v
         */
        public function __construct($v)
        {
            $this->v = $v;
        }
        /**
         * @return TValue
         */
        public function getValue()
        {
            return $this->v;
        }
    }

    /**
     * @template TKey
     * @template Tv
     * @template-extends ValueContainer<Tv>
     */
    class KeyValueContainer extends ValueContainer
    {
        /**
         * @var TKey
         */
        private $k;
        /**
         * @param TKey $k
         * @param Tv $v
         */
        public function __construct($k, $v)
        {
            $this->k = $k;
            parent::__construct($v);
        }
        /**
         * @return TKey
         */
        public function getKey()
        {
            return $this->k;
        }
    }
    $a = new KeyValueContainer("hello", 15);
    $b = $a->getValue();

    assertType('KeyValueContainer<string, int>', $a);
    assertType('int', $b);
}

// Test: extendsWithNonTemplate
namespace PsalmTest_template_class_template_extends_3 {
    /**
     * @template T
     */
    abstract class Container
    {
        /**
         * @return T
         */
        public abstract function getItem();
    }

    class Foo
    {
    }

    /**
     * @template-extends Container<Foo>
     */
    class FooContainer extends Container
    {
        /**
         * @return Foo
         */
        public function getItem()
        {
            return new Foo();
        }
    }

    /**
     * @template TItem
     * @param Container<TItem> $c
     * @return TItem
     */
    function getItemFromContainer(Container $c) {
        return $c->getItem();
    }

    $fc = new FooContainer();

    $f1 = $fc->getItem();
    $f2 = getItemFromContainer($fc);

    assertType('FooContainer', $fc);
    assertType('Foo', $f1);
    assertType('Foo', $f2);
}

// Test: supportBareExtends
namespace PsalmTest_template_class_template_extends_4 {
    /**
     * @template T
     */
    abstract class Container
    {
        /**
         * @return T
         */
        public abstract function getItem();
    }

    class Foo
    {
    }

    /**
     * @extends Container<Foo>
     */
    class FooContainer extends Container
    {
        /**
         * @return Foo
         */
        public function getItem()
        {
            return new Foo();
        }
    }

    /**
     * @template TItem
     * @param Container<TItem> $c
     * @return TItem
     */
    function getItemFromContainer(Container $c) {
        return $c->getItem();
    }

    $fc = new FooContainer();

    $f1 = $fc->getItem();
    $f2 = getItemFromContainer($fc);

    assertType('FooContainer', $fc);
    assertType('Foo', $f1);
    assertType('Foo', $f2);
}

// Test: extendsWithNonTemplateWithoutImplementing
namespace PsalmTest_template_class_template_extends_5 {
    /**
     * @template T as array-key
     */
    abstract class User
    {
        /**
         * @var T
         */
        private $id;
        /**
         * @param T $id
         */
        public function __construct($id)
        {
            $this->id = $id;
        }
        /**
         * @return T
         */
        public function getID()
        {
            return $this->id;
        }
    }

    /**
     * @template-extends User<int>
     */
    class AppUser extends User {}

    $au = new AppUser(-1);
    $id = $au->getId();

    assertType('AppUser', $au);
    assertType('int', $id);
}

// Test: extendsTwiceSameNameCorrect
namespace PsalmTest_template_class_template_extends_6 {
    /**
     * @template T
     */
    class Container
    {
        /**
         * @var T
         */
        private $v;
        /**
         * @param T $v
         */
        public function __construct($v)
        {
            $this->v = $v;
        }
        /**
         * @return T
         */
        public function getValue()
        {
            return $this->v;
        }
    }

    /**
     * @template T
     * @template-extends Container<T>
     */
    class ChildContainer extends Container {}

    /**
     * @template T
     * @template-extends ChildContainer<T>
     */
    class GrandChildContainer extends ChildContainer {}

    $fc = new GrandChildContainer(5);
    $a = $fc->getValue();

    assertType('int', $a);
}

// Test: extendsTwiceDifferentNameUnbrokenChain
namespace PsalmTest_template_class_template_extends_7 {
    /**
     * @psalm-template T1
     */
    class Container
    {
        /**
         * @var T1
         */
        private $v;

        /**
         * @param T1 $v
         */
        public function __construct($v)
        {
            $this->v = $v;
        }

        /**
         * @return T1
         */
        public function getValue()
        {
            return $this->v;
        }
    }

    /**
     * @psalm-template T2
     * @extends Container<T2>
     */
    class ChildContainer extends Container {}

    /**
     * @psalm-template T3
     * @extends ChildContainer<T3>
     */
    class GrandChildContainer extends ChildContainer {}

    $fc = new GrandChildContainer(5);
    $a = $fc->getValue();

    assertType('int', $a);
}

// Test: templateExtendsOnceAndBound
namespace PsalmTest_template_class_template_extends_8 {
    /** @template T1 */
    class Repo {
        /** @return ?T1 */
        public function findOne() {
            return null;
        }
    }

    class SpecificEntity {}

    /** @template-extends Repo<SpecificEntity> */
    class AnotherRepo extends Repo {}

    $a = new AnotherRepo();
    $b = $a->findOne();

    assertType('AnotherRepo', $a);
    assertType('SpecificEntity|null', $b);
}

// Test: templateExtendsTwiceAndBound
namespace PsalmTest_template_class_template_extends_9 {
    /** @template T1 */
    class Repo {
        /** @return ?T1 */
        public function findOne() {
            return null;
        }
    }

    /**
     * @template T2
     * @template-extends Repo<T2>
     */
    class CommonAppRepo extends Repo {}

    class SpecificEntity {}

    /** @template-extends CommonAppRepo<SpecificEntity> */
    class SpecificRepo extends CommonAppRepo {}

    $a = new SpecificRepo();
    $b = $a->findOne();

    assertType('SpecificRepo', $a);
    assertType('SpecificEntity|null', $b);
}

// Test: templatedInterfaceExtendedMethodInheritReturnType
namespace PsalmTest_template_class_template_extends_10 {
    class Foo {}

    /**
     * @template-implements \IteratorAggregate<int, Foo>
     */
    class SomeIterator implements \IteratorAggregate
    {
        public function getIterator() {
            yield new Foo;
        }
    }

    $i = (new SomeIterator())->getIterator();

    // PHPantom is more precise than Psalm here: `getIterator()` is declared
    // `: Traversable`, so the `TValue[]` half of the stub's
    // `@return Traversable<TKey, TValue>|TValue[]` can never be returned.
    assertType('Traversable<int, Foo>', $i);
}

// Test: extendClassThatParameterizesTemplatedParent
namespace PsalmTest_template_class_template_extends_11 {
    /**
     * @template T
     */
    abstract class Collection
    {
        /**
         * @return array<T>
         */
        abstract function elements() : array;

        /**
         * @return T|null
         */
        public function first()
        {
            return $this->elements()[0] ?? null;
        }
    }

    /**
     * @template-extends Collection<int>
     */
    abstract class Bridge extends Collection {}


    class Service extends Bridge
    {
        /**
         * @return array<int>
         */
        public function elements(): array
        {
            return [1, 2, 3];
        }
    }

    $a = (new Service)->first();

    assertType('int|null', $a);
}

// Test: splObjectStorage
namespace PsalmTest_template_class_template_extends_12 {
    class SomeService
    {
        /**
         * @var \SplObjectStorage<\stdClass, mixed>
         */
        public $handlers;

        /**
         * @param \SplObjectStorage<\stdClass, mixed> $handlers
         */
        public function __construct(\SplObjectStorage $handlers)
        {
            $this->handlers = $handlers;
        }
    }

    /** @var \SplObjectStorage<\stdClass, mixed> */
    $storage = new \SplObjectStorage();
    new SomeService($storage);

    $c = new \stdClass();
    $storage[$c] = "hello";
    /** @psalm-suppress MixedAssignment */
    $b = $storage->offsetGet($c);

    assertType('mixed', $b);
}

// Test: templateExtendsOnceWithSpecificStaticCall
namespace PsalmTest_template_class_template_extends_13 {
    /**
     * @template T
     * @psalm-consistent-constructor
     * @psalm-consistent-templates
     */
    class Container {
        /** @var T */
        private $t;

        /** @param T $t */
        private function __construct($t) {
            $this->t = $t;
        }

        /**
         * @template U
         * @param U $t
         * @return static<U>
         */
        public static function getContainer($t) {
            return new static($t);
        }

        /**
         * @return T
         */
        public function getValue()
        {
            return $this->t;
        }
    }

    /**
     * @template T1
     * @template-extends Container<T1>
     */
    class AContainer extends Container {}

    class A {
        function foo() : void {}
    }

    $b = AContainer::getContainer(new A());

    assertType('AContainer<A>', $b);
}

// Test: templateExtendsDifferentNameWithStaticCall
namespace PsalmTest_template_class_template_extends_14 {
    /**
     * @template T
     * @psalm-consistent-constructor
     * @psalm-consistent-templates
     */
    class Container {
        /** @var T */
        private $t;

        /** @param T $t */
        private function __construct($t) {
            $this->t = $t;
        }

        /**
         * @template U
         * @param U $t
         * @return static<U>
         */
        public static function getContainer($t) {
            return new static($t);
        }

        /**
         * @return T
         */
        public function getValue()
        {
            return $this->t;
        }
    }

    /**
     * @template T1
     * @template-extends Container<T1>
     */
    class ObjectContainer extends Container {}

    /**
     * @template T2
     * @template-extends ObjectContainer<T2>
     */
    class AContainer extends ObjectContainer {}

    class A {
        function foo() : void {}
    }

    $b = AContainer::getContainer(new A());

    assertType('AContainer<A>', $b);
}

// Test: templateExtendsSameNameWithStaticCall
namespace PsalmTest_template_class_template_extends_15 {
    /**
     * @template T
     * @psalm-consistent-constructor
     * @psalm-consistent-templates
     */
    class Container {
        /** @var T */
        private $t;

        /** @param T $t */
        private function __construct($t) {
            $this->t = $t;
        }

        /**
         * @template U
         * @param U $t
         * @return static<U>
         */
        public static function getContainer($t) {
            return new static($t);
        }

        /**
         * @return T
         */
        public function getValue()
        {
            return $this->t;
        }
    }

    /**
     * @template T
     * @template-extends Container<T>
     */
    class ObjectContainer extends Container {}

    /**
     * @template T
     * @template-extends ObjectContainer<T>
     */
    class AContainer extends ObjectContainer {}

    class A {
        function foo() : void {}
    }

    $b = AContainer::getContainer(new A());

    assertType('AContainer<A>', $b);
}

// Test: extendArrayObjectWithTemplateParams
namespace PsalmTest_template_class_template_extends_16 {
    /**
     * @template TKey of array-key
     * @template TValue
     * @template-extends \ArrayObject<TKey,TValue>
     */
    class C extends \ArrayObject {
        /**
         * @param array<TKey,TValue> $kv
         */
        public function __construct(array $kv) {
            parent::__construct($kv);
        }
    }

    $c = new C(["a" => 1]);
    $i = $c->getIterator();

    assertType('C<string, int>', $c);
    assertType('ArrayIterator<string, int>', $i);
}

// Test: methodLevelTemplateKeyOfWithStringLiteral
namespace PsalmTest_template_class_template_extends_16b {
    /**
     * @template TData as array
     */
    class Config {
        /** @var TData */
        private $data;

        /** @param TData $data */
        public function __construct(array $data) {
            $this->data = $data;
        }

        /**
         * @template K as key-of<TData>
         * @param K $key
         * @return TData[K]
         */
        public function get(string $key) {
            return $this->data[$key];
        }
    }

    /** @var Config<array{name: string, age: int}> */
    $config = new Config(['name' => 'John', 'age' => 30]);

    $name = $config->get('name');
    $age = $config->get('age');

    assertType('string', $name);
    assertType('int', $age);
}

// Test: keyOfClassTemplateExtended
namespace PsalmTest_template_class_template_extends_17 {
    /**
     * @template TData as array
     * @psalm-no-seal-properties
     */
    abstract class DataBag {
        /**
         * @var TData
         */
        protected $data;

        /**
         * @param TData $data
         */
        public function __construct(array $data) {
            $this->data = $data;
        }

        /**
         * @template K as key-of<TData>
         *
         * @param K $property
         *
         * @return TData[K]
         */
        public function __get(string $property) {
            return $this->data[$property];
        }

        /**
         * @template K as key-of<TData>
         *
         * @param K $property
         * @param TData[K] $value
         */
        public function __set(string $property, $value) {
            $this->data[$property] = $value;
        }
    }

    /** @extends DataBag<array{a: int, b: string}> */
    class FooBag extends DataBag {}

    $foo = new FooBag(["a" => 5, "b" => "hello"]);

    $foo->a = 9;
    $foo->b = "hello";

    $a = $foo->a;
    $b = $foo->b;

    // The writes above dispatch to `__set`, which is free not to store
    // the value as given, so the reads resolve through `__get` instead
    // of through the written values.
    assertType('int', $a);
    assertType('string', $b);
}

// Test: inheritTemplateParamViaConstructorSameName
namespace PsalmTest_template_class_template_extends_18 {
    class Dog {}

    /**
     * @template T
     */
    class Collection {
        /** @var array<T> */
        protected $arr = [];

        /**
          * @param array<T> $arr
          */
        public function __construct(array $arr) {
            $this->arr = $arr;
        }
    }

    /**
     * @template T
     * @template V
     * @extends Collection<V>
     */
    class CollectionChild extends Collection {
    }

    $dogs = new CollectionChild([new Dog(), new Dog()]);

    assertType('CollectionChild<mixed, Dog>', $dogs);
}

// Test: inheritTemplateParamViaConstructorDifferentName
namespace PsalmTest_template_class_template_extends_19 {
    class Dog {}

    /**
     * @template T
     */
    class Collection {
        /** @var array<T> */
        protected $arr = [];

        /**
          * @param array<T> $arr
          */
        public function __construct(array $arr) {
            $this->arr = $arr;
        }
    }

    /**
     * @template U
     * @template V
     * @extends Collection<V>
     */
    class CollectionChild extends Collection {
    }

    $dogs = new CollectionChild([new Dog(), new Dog()]);

    assertType('CollectionChild<mixed, Dog>', $dogs);
}

// Test: implementsTemplatedTwice
namespace PsalmTest_template_class_template_extends_20 {
    /**
     * @template T1
     */
    interface A {
        /** @return T1 */
        public function get();
    }

    /**
     * @template T2
     * @extends A<T2>
     */
    interface B extends A {}

    /**
     * @template T3
     * @implements B<T3>
     */
    class C implements B {
        /** @var T3 */
        private $val;

        /**
         * @psalm-param T3 $val
         */
        public function __construct($val) {
            $this->val = $val;
        }

        public function get() {
            return $this->val;
        }
    }

    $foo = (new C("foo"))->get();

    assertType('string', $foo);
}

// Test: templateInheritedPropertyCorrectly
namespace PsalmTest_template_class_template_extends_21 {
    /**
     * @template TKey1
     * @template TValue1
     */
    class Pair
    {
        /** @psalm-var TKey1 */
        public $one;

        /** @psalm-var TValue1 */
        public $two;

        /**
         * @psalm-param TKey1 $key
         * @psalm-param TValue1 $value
         */
        public function __construct($key, $value) {
            $this->one = $key;
            $this->two = $value;
        }
    }

    /**
     * @template TValue2
     * @extends Pair<string, TValue2>
     */
    class StringKeyedPair extends Pair {
        /**
         * @param TValue2 $value
         */
        public function __construct(string $key, $value) {
            parent::__construct($key, $value);
        }
    }

    $pair = new StringKeyedPair("somekey", 250);
    $a = $pair->two;
    $b = $pair->one;

    assertType('StringKeyedPair<int>', $pair);
    assertType('int', $a);
    assertType('string', $b);
}

// Test: templateInheritedPropertySameName
namespace PsalmTest_template_class_template_extends_22 {
    /**
     * @template TKey
     * @template TValue
     */
    class Pair
    {
        /** @psalm-var TKey */
        public $one;

        /** @psalm-var TValue */
        public $two;

        /**
         * @psalm-param TKey $key
         * @psalm-param TValue $value
         */
        public function __construct($key, $value) {
            $this->one = $key;
            $this->two = $value;
        }
    }

    /**
     * @template TValue
     * @extends Pair<string, TValue>
     */
    class StringKeyedPair extends Pair {
        /**
         * @param TValue $value
         */
        public function __construct(string $key, $value) {
            parent::__construct($key, $value);
        }
    }

    $pair = new StringKeyedPair("somekey", 250);
    $a = $pair->two;
    $b = $pair->one;

    assertType('StringKeyedPair<int>', $pair);
    assertType('int', $a);
    assertType('string', $b);
}

// Test: templateInheritedPropertySameNameFlipped
namespace PsalmTest_template_class_template_extends_23 {
    /**
     * @template TKey
     * @template TValue
     */
    class Pair
    {
        /** @psalm-var TKey */
        public $one;

        /** @psalm-var TValue */
        public $two;

        /**
         * @psalm-param TKey $key
         * @psalm-param TValue $value
         */
        public function __construct($key, $value) {
            $this->one = $key;
            $this->two = $value;
        }
    }

    /**
     * @template TValue
     * @extends Pair<TValue, string>
     */
    class StringKeyedPair extends Pair {
        /**
         * @param TValue $value
         */
        public function __construct(string $key, $value) {
            parent::__construct($value, $key);
        }
    }

    $pair = new StringKeyedPair("somekey", 250);
    $a = $pair->one;
    $b = $pair->two;

    assertType('StringKeyedPair<int>', $pair);
    assertType('int', $a);
    assertType('string', $b);
}

// Test: templateExtendsFewerTemplateParameters
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_24 {
    class Real {}

    class RealE extends Real {}

    /**
     * @template TKey as array-key
     * @template TValue as object
     */
    class a {
        /**
         * @param TKey $key
         * @param TValue $real
         */
        public function __construct(public int|string $key, public object $real) {}
        /**
         * @return TValue
         */
        public function ret(): object {
            return $this->real;
        }
    }
    /**
     * @template TTKey as array-key
     * @template TTValue as object
     *
     * @extends a<TTKey, TTValue>
     */
    class b extends a {
    }

    /**
     * @template TObject as Real
     *
     * @extends b<string, TObject>
     */
    class c1 extends b {
        /**
         * @param TObject $real
         */
        public function __construct(object $real) {
            parent::__construct("", $real);
        }
    }

    /**
     * @template TObject as Real
     * @template TOther
     *
     * @extends b<string, TObject>
     */
    class c2 extends b {
        /**
         * @param TOther $other
         * @param TObject $real
         */
        public function __construct($other, object $real) {
            parent::__construct("", $real);
        }
    }

    /**
     * @template TOther as object
     * @template TObject as Real
     *
     * @extends b<string, TObject|TOther>
     */
    class c3 extends b {
        /**
         * @param TOther $other
         * @param TObject $real
         */
        public function __construct(object $other, object $real) {
            parent::__construct("", $real);
        }
    }

    $a = new a(123, new RealE);
    $resultA = $a->ret();

    $b = new b(123, new RealE);
    $resultB = $b->ret();

    $c1 = new c1(new RealE);
    $resultC1 = $c1->ret();

    $c2 = new c2(false, new RealE);
    $resultC2 = $c2->ret();


    class Secondary {}

    $c3 = new c3(new Secondary, new RealE);
    $resultC3 = $c3->ret();

    assertType('a<int, RealE>', $a);
    assertType('RealE', $resultA);
    assertType('b<int, RealE>', $b);
    assertType('RealE', $resultB);
    assertType('c1<RealE>', $c1);
    assertType('RealE', $resultC1);
    assertType('c2<RealE, false>', $c2);
    assertType('RealE', $resultC2);
    assertType('c3<Secondary, RealE>', $c3);
    assertType('RealE|Secondary', $resultC3);
}

// Test: extendsFillingATemplateBoundByStaticWithTheFinalClassItself
namespace PsalmTest_template_class_template_extends_25 {
    /** @template T of static */
    abstract class SB {
        /** @return T */
        abstract public function get();
    }

    /** @extends SB<Child> */
    final class Child extends SB {
        public function get() { return $this; }
    }

    $child = (new Child())->get();

    assertType('Child', $child);
}

// Test: subclassAssertedOfAGenericParentTakesTheTypeArgumentsOfTheParent
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_26 {
    /**
     * @template TSuccess
     * @template TError
     */
    abstract class Result {
        /** @return TSuccess|TError */
        abstract public function get(): mixed;
    }

    /**
     * @template TSuccess
     * @extends Result<TSuccess, never>
     */
    final class Success extends Result {
        /** @param TSuccess $value */
        public function __construct(private mixed $value) {}

        /** @return TSuccess */
        public function get(): mixed {
            return $this->value;
        }
    }

    /**
     * @template TSuccess
     * @template TError
     * @param Result<TSuccess, TError> $result
     * @return TSuccess
     */
    function expectSuccess(Result $result): mixed {
        assert($result instanceof Success);

        return $result->get();
    }

    /** @var Result<int, string> $r */
    $r = new Success(1);
    $value = expectSuccess($r);

    assertType('int', $value);
}

// Test: classAssertedOfAGenericGrandparentInterfaceTakesItsTypeArgumentsThroughTheChain
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_27 {
    /**
     * @template TKey of array-key
     * @template TValue
     */
    interface Arrayable {}

    /**
     * @template TKey of array-key
     * @template TValue
     * @extends Arrayable<TKey, TValue>
     */
    interface Enumerable extends Arrayable {}

    /**
     * @template TKey of array-key
     * @template TValue
     * @implements Enumerable<TKey, TValue>
     */
    final class Collection implements Enumerable {
        /** @return TValue */
        public function first(): mixed {
            throw new \RuntimeException();
        }
    }

    /**
     * @template TKey of array-key
     * @template TValue
     * @param Arrayable<TKey, TValue> $items
     * @return TValue
     */
    function first(Arrayable $items): mixed {
        assert($items instanceof Collection);

        return $items->first();
    }

    /** @return Arrayable<int, string> */
    function arrayable(): Arrayable {
        throw new \RuntimeException();
    }

    $a = arrayable();
    $value = first($a);
    assert($a instanceof Collection);

    assertType('string', $value);
    assertType('Collection<int, string>', $a); // SKIP: PHPantom gives `Collection`
}

// Test: classAssertedOfAGenericGrandparentClassTakesItsTypeArgumentsThroughTheChain
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_28 {
    /**
     * @template TKey of array-key
     * @template TValue
     */
    abstract class AbstractCollection {}

    /**
     * @template TKey of array-key
     * @template TValue
     * @extends AbstractCollection<TKey, TValue>
     */
    abstract class MiddleCollection extends AbstractCollection {}

    /**
     * @template TKey of array-key
     * @template TValue
     * @extends MiddleCollection<TKey, TValue>
     */
    final class Collection extends MiddleCollection {
        /** @return TValue */
        public function first(): mixed {
            throw new \RuntimeException();
        }
    }

    /**
     * @template TKey of array-key
     * @template TValue
     * @param AbstractCollection<TKey, TValue> $items
     * @return TValue
     */
    function first(AbstractCollection $items): mixed {
        assert($items instanceof Collection);

        return $items->first();
    }

    /** @return AbstractCollection<int, string> */
    function collection(): AbstractCollection {
        throw new \RuntimeException();
    }

    $a = collection();
    $value = first($a);
    assert($a instanceof Collection);

    assertType('string', $value);
    assertType('Collection<int, string>', $a); // SKIP: PHPantom gives `Collection`
}

// Test: classAssertedOfAUnionOfGenericTypesKeepsTheirTypeArguments
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_29 {
    /**
     * @template TKey of array-key
     * @template TValue
     */
    interface Arrayable {}

    /**
     * @template TKey of array-key
     * @template TValue
     * @extends Arrayable<TKey, TValue>
     * @extends \IteratorAggregate<TKey, TValue>
     */
    interface Enumerable extends Arrayable, \IteratorAggregate {}

    /**
     * @template TKey of array-key
     * @template TValue
     * @implements Enumerable<TKey, TValue>
     */
    final class Collection implements Enumerable {
        /** @return TValue */
        public function first(): mixed {
            throw new \RuntimeException();
        }

        public function getIterator(): \Iterator {
            throw new \RuntimeException();
        }
    }

    /**
     * @template TKey of array-key
     * @template TValue
     * @param Collection<TKey, TValue>|null $items
     * @return TValue
     */
    function fromCollection(?Collection $items): mixed {
        assert($items instanceof Collection);

        return $items->first();
    }

    /**
     * @template TKey of array-key
     * @template TValue
     * @param iterable<TKey, TValue> $items
     * @return TValue
     */
    function fromIterable(iterable $items): mixed {
        assert($items instanceof Collection);

        return $items->first();
    }

    /**
     * @template TKey of array-key
     * @template TValue
     * @param Collection<TKey, TValue>|Arrayable<TKey, TValue>|iterable<TKey, TValue>|null $items
     * @return Collection<TKey, TValue>
     */
    function fromAny($items): Collection {
        assert($items instanceof Collection);

        return $items;
    }

    /** @var Collection<int, string>|null $c */
    $c = null;
    $value_from_collection = fromCollection($c);
    /** @var iterable<int, string> $i */
    $i = [];
    $value_from_iterable = fromIterable($i);
    /** @var Arrayable<int, string> $a */
    $a = new Collection();
    $collection = fromAny($a);

    assertType('string', $value_from_collection); // SKIP: PHPantom gives `mixed`
    assertType('string', $value_from_iterable);
    assertType('Collection<int, string>', $collection);
}

// Test: templateTagNamesParentInAnotherCase
namespace PsalmTest_template_class_template_extends_30 {
    /** @template T */
    class Foo {
        /** @var T|null */
        public $t = null;
    }

    /** @extends foo<int> */
    final class Bar extends Foo {}

    /** @template T */
    interface I {
        /** @return T */
        public function get();
    }

    /** @implements i<int> */
    final class C implements I {
        public function get() {
            return 1;
        }
    }

    /** @template T */
    trait Tr {
        /** @var T|null */
        public $u = null;
    }

    final class D {
        /** @use tr<int> */
        use Tr;
    }

    $a = (new Bar)->t;
    $b = (new C)->get();
    $c = (new D)->u;

    assertType('int|null', $a);
    assertType('int', $b);
    assertType('int|null', $c);
}

// Test: implementedTemplateWithUnionOfOwnTemplateIsResolvedAtTheCall
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_31 {
    /** @template T1 */
    interface InputType {
        /** @return T1 */
        public function castValue(mixed $value);
    }

    /**
     * @template T2
     * @implements InputType<T2|null>
     */
    final class NullableType implements InputType {
        /** @param T2 $innerType */
        public function __construct(private $innerType) {}

        public function castValue(mixed $value) {
            throw new \Exception("irrelevant");
        }
    }

    /** @var NullableType<string> $n */
    $n = new NullableType("a");
    $result = $n->castValue(1);

    assertType('null|string', $result);
}

// Test: implementedTemplateWithOwnTemplateIsResolvedAtTheCall
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_32 {
    /** @template T1 */
    interface Box {
        /** @return T1 */
        public function get();
    }

    /**
     * @template T2
     * @implements Box<list<T2>>
     */
    final class ListBox implements Box {
        /** @param list<T2> $items */
        public function __construct(private array $items) {}

        public function get() {
            return $this->items;
        }
    }

    /** @var ListBox<int> $box */
    $box = new ListBox([1]);
    $items = $box->get();

    assertType('list<int>', $items);
}

// Test: inheritedDocblockReturnTypeResolvesThroughSubclassTemplates
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_33 {
    /**
     * @template-covariant T
     */
    interface ReadableList {
        /** @return list<T> */
        public function toArray(): array;
    }

    /**
     * @template T
     * @implements ReadableList<T>
     */
    class Collection implements ReadableList {
        /** @param list<T> $values */
        public function __construct(protected array $values = []) {}

        public function toArray(): array {
            return $this->values;
        }
    }

    /**
     * @template T of scalar
     * @extends Collection<T>
     */
    class ScalarList extends Collection {}

    /** @var ScalarList<string> $strings */
    $strings = new ScalarList();
    $list = $strings->toArray();

    assertType('list<string>', $list);
}

// Test: inheritedDocblockReturnTypeResolvesSwappedTemplates
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_34 {
    /**
     * @template A
     * @template B
     */
    interface Pair {
        /** @return array{A, B} */
        public function toArray(): array;
    }

    /**
     * @template K
     * @template V
     * @implements Pair<V, K>
     */
    class Impl implements Pair {
        /** @param array{V, K} $pair */
        public function __construct(private array $pair) {}

        public function toArray(): array {
            return $this->pair;
        }
    }

    /**
     * @template X
     * @template Y
     * @extends Impl<Y, X>
     */
    class Swapped extends Impl {}

    /** @var Swapped<int, string> $swapped */
    $swapped = new Swapped([1, "a"]);
    $pair = $swapped->toArray();

    assertType('list{int, string}', $pair);
}

// Test: propertyOfAParentGivenATypeNamingAnImportedAliasIsExpanded
namespace PsalmTest_template_class_template_extends_35 {
    /** @template T */
    abstract class A {
        /** @var T */
        public $value;

        /** @param T $value */
        public function __construct($value) {
            $this->value = $value;
        }
    }

    /** @psalm-type Foo=string */
    class B {}

    /**
     * @psalm-import-type Foo from B
     * @extends A<list<Foo>>
     */
    class C extends A {}

    $instance = new C(["hello"]);
    $output = $instance->value;

    assertType('list<string>', $output);
}

// Test: propertyOfAParentGivenATypeMentioningTheTemplatesOfTheChildIsLocalized
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_36 {
    /** @template T */
    abstract class Base {
        /** @var T */
        public mixed $value;
    }

    /**
     * @template U
     * @extends Base<list<U>>
     */
    abstract class Mid extends Base {}

    /**
     * @template K
     * @template V
     * @extends Base<array<K, V>>
     */
    abstract class Two extends Base {}

    /**
     * @template W
     * @extends Two<string, W>
     */
    abstract class Grand extends Two {}

    /**
     * @param Mid<\DateTime> $mid
     * @param Two<int, string> $two
     * @param Grand<bool> $grand
     */
    function read(Mid $mid, Two $two, Grand $grand): void {
        $m = $mid->value;
        assertType('list<DateTime>', $m);

        $t = $two->value;
        assertType('array<int, string>', $t);

        $g = $grand->value;
        assertType('array<string, bool>', $g);
    }

}

// Test: composedParentArgumentBindsInheritedProperty
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_37 {
    /** @template T */
    final class Box {}

    /** @template T */
    abstract class Base {
        /** @param T $value */
        public function __construct(public mixed $value) {}
    }

    /**
     * @template TModel of object
     * @extends Base<Box<TModel>>
     */
    final class Composed extends Base {}

    /**
     * @template TModel of object
     * @param Composed<TModel> $composed
     * @return Box<TModel>
     */
    function generic(Composed $composed): Box {
        return $composed->value;
    }

    /** @return Composed<\stdClass> */
    function make(): Composed {
        throw new \RuntimeException();
    }

    $value = make()->value;

    assertType('Box<stdClass>', $value);
}

// Test: composedParentArgumentBindsInheritedPropertyOfAList
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_38 {
    /** @template T */
    abstract class Base {
        /** @var T */
        public mixed $value;
    }

    /**
     * @template U
     * @extends Base<list<U>>
     */
    abstract class Mid extends Base {}

    /** @return Mid<\DateTime> */
    function make(): Mid {
        throw new \RuntimeException();
    }

    $value = make()->value;

    assertType('list<DateTime>', $value);
}

// Test: inheritedPropertyGivenATemplatePassedThroughClassesInBetween
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_39 {
    class Model {}
    final class Post extends Model {}

    /**
     * @template TRelated of Model
     * @template TResult
     */
    abstract class Relation {
        /** @param TRelated $related */
        public function __construct(public Model $related) {}
    }

    /**
     * @template TRelated of Model
     * @template TResult
     * @extends Relation<TRelated, TResult>
     */
    abstract class HasOneOrMany extends Relation {}

    /**
     * @template TRelated of Model
     * @extends HasOneOrMany<TRelated, list<TRelated>>
     */
    abstract class HasMany extends HasOneOrMany {}

    /**
     * @template TModel of Model
     * @extends HasMany<TModel>
     */
    final class MorphMany extends HasMany {}

    /**
     * @param HasMany<Post> $has_many
     * @param MorphMany<Post> $morph_many
     */
    function f(HasMany $has_many, MorphMany $morph_many): void {
        $a = $has_many->related;
        assertType('Post', $a);

        $b = $morph_many->related;
        assertType('Post', $b);
    }

}

// Test: composedParentArgumentBindsInheritedMembersThroughTwoExtends
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_40 {
    /** @template T */
    final class Box {}

    /** @template T */
    abstract class Base {
        /** @param T $value */
        public function __construct(public mixed $value) {}

        /** @param T $value */
        public function __invoke(mixed $value): void {}

        /** @return T */
        public function get(): mixed {
            throw new \RuntimeException();
        }

        /** @return T */
        public static function make(): mixed {
            throw new \RuntimeException();
        }
    }

    /**
     * @template TItem of object
     * @extends Base<list<Box<TItem>>>
     */
    abstract class Middle extends Base {}

    /**
     * @template TModel of object
     * @extends Middle<TModel>
     */
    final class Leaf extends Middle {}

    /** @param callable(list<Box<\stdClass>>): void $callback */
    function takesCallback(callable $callback): void {}

    /** @param Leaf<\stdClass> $leaf */
    function f(Leaf $leaf): void {
        takesCallback($leaf);
    }

    /** @return Leaf<\stdClass> */
    function make(): Leaf {
        throw new \RuntimeException();
    }

    $leaf = make();
    $value = $leaf->value;
    $get = $leaf->get();
    $static = $leaf::make();

    assertType('list<Box<stdClass>>', $value);
    assertType('list<Box<stdClass>>', $get);
    assertType('list<Box<stdClass>>', $static);
}

// Test: selfInExtendsIsTheExtendingClass
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_41 {
    /** @template T */
    abstract class Base {
        /** @return T */
        public function get(): mixed { throw new \Exception(); }
    }

    /** @extends Base<self> */
    class Child extends Base {}

    final class GrandChild extends Child {}

    $a = (new Child())->get();
    $b = (new GrandChild())->get();

    assertType('Child', $a);
    assertType('Child', $b); // SKIP: PHPantom gives `GrandChild`
}

// Test: extendsLeavingOutTrailingTemplateWithDefault
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_42 {
    /**
     * @psalm-mutable
     * @template TModel of object
     * @template TCount of int|null = null
     */
    abstract class Factory {
        public static function new(): static {
            throw new \Exception();
        }

        /** @return TCount */
        public function count(): mixed {
            throw new \Exception();
        }

        /** @return (TCount is null|0|1 ? TModel : list<TModel>) */
        public function create(): mixed {
            throw new \Exception();
        }
    }

    /** @psalm-immutable */
    final class User {}

    /** @extends Factory<User> */
    final class UserFactory extends Factory {}

    $factory = new UserFactory();
    $count = $factory->count();
    $created = $factory->create();
    $static_count = UserFactory::new()->count();

    assertType('null', $count);
    assertType('User', $created); // SKIP: PHPantom gives `list<User>`
    assertType('null', $static_count);
}

// Test: templatesWithDefaultsBoundWithoutExtendsOrPartially
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_43 {
    /**
     * @psalm-mutable
     * @template TM of object = \stdClass
     */
    abstract class Res {
        /** @return TM */
        public function m(): object {
            throw new \Exception();
        }
    }

    final class MyRes extends Res {}

    abstract class MidRes extends Res {}

    final class LeafRes extends MidRes {}

    /**
     * @template TK of array-key
     * @template TV = string
     */
    interface Repo {
        /** @return TV */
        public function find(): mixed;
    }

    /** @implements Repo<int> */
    final class IntRepo implements Repo {
        public function find(): mixed {
            return "";
        }
    }

    /**
     * @template T
     * @template U = list<T>
     */
    trait Wraps {
        /** @return U */
        public function wrapped(): mixed {
            throw new \Exception();
        }
    }

    final class IntWraps {
        /** @use Wraps<int> */
        use Wraps;
    }

    $mine = (new MyRes())->m();
    $leaf = (new LeafRes())->m();
    $found = (new IntRepo())->find();
    $wrapped = (new IntWraps())->wrapped();

    assertType('stdClass', $mine);
    assertType('stdClass', $leaf);
    assertType('string', $found); // SKIP: PHPantom gives `int`
    assertType('list<int>', $wrapped);
}

// Test: templateDefaultSyntaxForms
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_44 {
    /**
     * @psalm-mutable
     * @psalm-template TA of int = 5
     * @phpstan-template TB = 'a=b'
     * @template-covariant TC of callable(int=): void = callable(int=): void
     * @template TD of array{x?: int} = array{x?: int} description text after the default
     */
    abstract class Forms {
        /** @return TA */
        public function a(): int {
            throw new \Exception();
        }

        /** @return TB */
        public function b(): mixed {
            throw new \Exception();
        }

        /** @return TC */
        public function c(): callable {
            throw new \Exception();
        }

        /** @return TD */
        public function d(): array {
            throw new \Exception();
        }
    }

    final class F extends Forms {}

    $f = new F();
    $a = $f->a();
    $b = $f->b();
    $c = $f->c();
    $d = $f->d();

    assertType('5', $a);
    assertType('\'a=b\'', $b);
    assertType('callable(int=):void', $c);
    assertType('array{x?: int}', $d);
}

// Test: templateDefaultWithinBoundNamingEarlierTemplate
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_45 {
    /**
     * @psalm-mutable
     * @template T of object
     * @template U of T = T
     * @template K of array-key = int
     * @template V of array<K, mixed> = array<K, U>
     */
    abstract class Corr {
        /** @return U */
        public function u(): object {
            throw new \Exception();
        }

        /** @return V */
        public function v(): array {
            throw new \Exception();
        }
    }

    final class Item {}

    /** @extends Corr<Item> */
    final class C extends Corr {}

    $u = (new C())->u();
    $v = (new C())->v();

    assertType('Item', $u);
    assertType('array<int, Item>', $v); // SKIP: PHPantom gives `array<K, U>`
}

// Test: staticReturnOnChildOfConstrainedTemplateParent
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_46 {
    /** @template T of \DateTimeInterface */
    abstract class AbstractSelector
    {
        public function limit(int $limit): static { return $this; }
    }

    /** @extends AbstractSelector<\DateTime> */
    final class Selector extends AbstractSelector {}

    $s = (new Selector)->limit(10);

    assertType('Selector', $s);
}

// Test: nativeReturnTypeOverridingInheritedTemplateReturn
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_47 {
    /** @template T */
    abstract class Foo
    {
        /** @return T|null */
        abstract public function bar();
    }

    /** @extends Foo<string> */
    class Bar extends Foo
    {
        public function bar(): string|null
        {
            return null;
        }
    }

    $v = (new Bar())->bar();

    assertType('null|string', $v);
}

// Test: untypedOverrideBindsTheConditionalOfTheParentByTheDefaultOfAParamNotPassed
// Requires PHP 8.3
namespace PsalmTest_template_class_template_extends_48 {
    interface AccessResult {}

    interface Accessible {
        /**
         * @param string $operation
         * @param bool $return_as_object
         * @return ($return_as_object is true ? AccessResult : bool)
         */
        public function access($operation, $return_as_object = false);
    }

    abstract class EntityBase implements Accessible {
        /**
         * {@inheritdoc}
         */
        #[\Override]
        public function access($operation, $return_as_object = false) {
            return $return_as_object ? new class implements AccessResult {} : true;
        }
    }

    final class Menu extends EntityBase {}

    function check(Menu $menu, bool $as_object): void {
        $default = $menu->access("edit");
        $object = $menu->access("edit", true);
        $either = $menu->access("edit", $as_object);
        assertType('bool', $default);
        assertType('AccessResult', $object);
        assertType('AccessResult|bool', $either);
    }

}

// Test: untypedOverrideBindsTheTemplateDefaultOfItsDocumentingMethod
// Requires PHP 8.3
namespace PsalmTest_template_class_template_extends_49 {
    class P {
        /**
         * @template T = string
         * @param list<T> $a
         * @return T
         */
        public function f(array $a = []) {
            throw new \Exception();
        }
    }

    final class C extends P {
        #[\Override]
        public function f(array $a = []) {
            throw new \Exception();
        }
    }

    $x = (new C())->f();
    assertType('string', $x);
    $y = (new C())->f([5]);
    assertType('5', $y);

}

// Test: untypedOverrideBindsTheTemplateOfAByReferenceParamOfTheParent
// Requires PHP 8.3
namespace PsalmTest_template_class_template_extends_50 {
    interface Accessor {
        /**
         * @template T of object|mixed[]
         * @param T $objectOrArray
         */
        public function setValue(object|array &$objectOrArray, string $path, mixed $value): void;
    }

    final class PropertyAccessor implements Accessor {
        #[\Override]
        public function setValue(object|array &$objectOrArray, string $path, mixed $value): void {}
    }

    /** @param array<string, mixed> $data */
    function write(array $data, PropertyAccessor $accessor): void {
        $accessor->setValue($data, "x", 1);
        assertType('array<string, mixed>', $data);
    }

}

// Test: classStringOfGenericReplacedOnCallerSide
namespace PsalmTest_template_class_template_extends_51 {
    /** @template T */
    interface Coll {}

    /** @template T */
    abstract class Base
    {
        /** @var class-string<Coll<T>>|null */
        public $prop = null;

        /** @return class-string<Coll<T>> */
        abstract public function getType(): string;

        /** @return class-string<Coll<list<T>>> */
        abstract public function nested(): string;
    }

    /**
     * @template T
     * @param T $_t
     * @return class-string<Coll<T>>
     */
    function f($_t): string
    {
        throw new \RuntimeException();
    }

    /** @return Base<int> */
    function makeBase(): Base
    {
        throw new \RuntimeException();
    }

    $b = makeBase();
    $type = $b->getType();
    $nested = $b->nested();
    $prop = $b->prop;
    $fromFunction = f(true);

    assertType('class-string<Coll<int>>', $type);
    assertType('class-string<Coll<list<int>>>', $nested);
    assertType('class-string<Coll<int>>|null', $prop);
    assertType('class-string<Coll<true>>', $fromFunction);
}

// Test: classStringOfGenericAsExtendsArgument
// Requires PHP 8.0
namespace PsalmTest_template_class_template_extends_52 {
    /** @template T */
    final class Box {}

    /** @template V */
    class Base
    {
        /** @return V */
        public function get(): mixed
        {
            throw new \RuntimeException();
        }
    }

    /**
     * @template T of object
     * @extends Base<class-string<Box<T>>>
     */
    final class Cls extends Base {}

    /** @return Cls<\DateTime> */
    function makeCls(): Cls
    {
        throw new \RuntimeException();
    }

    $l = makeCls()->get();

    assertType('class-string<Box<DateTime>>', $l);
}

// Test: chainedCallOnATemplateInferredFromAnImplementedStatic
// Requires PHP 8.3
namespace PsalmTest_template_class_template_extends_53 {
    /** @implements \IteratorAggregate<int, static> */
    final class Node implements \IteratorAggregate {
        #[\Override]
        public function getIterator(): \Iterator {
            return new \ArrayIterator([$this]);
        }

        /** @return list<static> */
        public function all(): array {
            return wrap($this)->same()->items();
        }
    }

    /** @template T */
    final class Box {
        /** @param list<T> $items */
        public function __construct(private array $items) {}

        /** @return self<T> */
        public function same(): self {
            return $this;
        }

        /** @return list<T> */
        public function items(): array {
            return $this->items;
        }
    }

    /**
     * @template T
     * @param iterable<T> $value
     * @return Box<T>
     */
    function wrap(iterable $value): Box {
        return new Box([]);
    }

    $n = wrap(new Node())->same();

    assertType('Box<Node>', $n);
}

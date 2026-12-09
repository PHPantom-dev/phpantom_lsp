<?php
// Source: Psalm Template/ClassTemplateTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: cachingIterator
namespace PsalmTest_template_class_template_1 {
    $input = range("a", "z");

    $arrayIterator = new \ArrayIterator($input);
    $decoratorIterator = new \CachingIterator($arrayIterator);
    $next = $decoratorIterator->hasNext();
    $key = $decoratorIterator->key();
    $value = $decoratorIterator->current();

    assertType('string', $value);
    assertType('bool', $next);
}

// Test: infiniteIterator
namespace PsalmTest_template_class_template_2 {
    $input = range("a", "z");

    $arrayIterator = new \ArrayIterator($input);
    $decoratorIterator = new \InfiniteIterator($arrayIterator);
    $key = $decoratorIterator->key();
    $value = $decoratorIterator->current();

    assertType('string', $value);
}

// Test: limitIterator
namespace PsalmTest_template_class_template_3 {
    $input = range("a", "z");

    $arrayIterator = new \ArrayIterator($input);
    $decoratorIterator = new \LimitIterator($arrayIterator, 1, 1);
    $key = $decoratorIterator->key();
    $value = $decoratorIterator->current();

    assertType('string', $value);
}

// Test: callbackFilterIterator
namespace PsalmTest_template_class_template_4 {
    $input = range("a", "z");

    $arrayIterator = new \ArrayIterator($input);
    $decoratorIterator = new \CallbackFilterIterator(
        $arrayIterator,
        static function (string $value): bool {return "a" === $value;}
    );
    $key = $decoratorIterator->key();
    $value = $decoratorIterator->current();

    assertType('string', $value);
}

// Test: noRewindIterator
namespace PsalmTest_template_class_template_5 {
    $input = range("a", "z");

    $arrayIterator = new \ArrayIterator($input);
    $decoratorIterator = new \NoRewindIterator($arrayIterator);
    $key = $decoratorIterator->key();
    $value = $decoratorIterator->current();

    assertType('string', $value);
}


// Test: classTemplate
namespace PsalmTest_template_class_template_6 {
    class A {}
    class B {}
    class C {}
    class D {}

    /**
     * @template T as object
     */
    class Foo {
        /** @var T::class */
        public $T;

        /**
         * @param class-string<T> $T
         */
        public function __construct(string $T) {
            $this->T = $T;
        }

        /**
         * @return T
         * @psalm-suppress MixedMethodCall
         */
        public function bar() {
            $t = $this->T;
            return new $t();
        }
    }

    $at = "A";

    /**
     * @var Foo<A>
     * @psalm-suppress ArgumentTypeCoercion
     */
    $afoo = new Foo($at);
    $afoo_bar = $afoo->bar();

    $bfoo = new Foo(B::class);
    $bfoo_bar = $bfoo->bar();

    // this shouldn’t cause a problem as it’s a docbblock type
    if (!($bfoo_bar instanceof B)) {}

    $c = C::class;
    $cfoo = new Foo($c);
    $cfoo_bar = $cfoo->bar();

    assertType('Foo<A>', $afoo);
    assertType('A', $afoo_bar); 
    assertType('Foo<B>', $bfoo);
    assertType('B', $bfoo_bar);
    assertType('Foo<C>', $cfoo);
    assertType('C', $cfoo_bar);
}

// Test: classTemplateSelf
namespace PsalmTest_template_class_template_7 {
    /**
     * @template T as object
     */
    class Foo {
        /** @var class-string<T> */
        public $T;

        /**
         * @param class-string<T> $T
         */
        public function __construct(string $T) {
            $this->T = $T;
        }

        /**
         * @return T
         * @psalm-suppress MixedMethodCall
         */
        public function bar() {
            $t = $this->T;
            return new $t();
        }
    }

    class E {
        /**
         * @return Foo<self>
         */
        public static function getFoo() {
            return new Foo(__CLASS__);
        }

        /**
         * @return Foo<self>
         */
        public static function getFoo2() {
            return new Foo(self::class);
        }

        /**
         * @return Foo<static>
         */
        public static function getFoo3() {
            return new Foo(static::class);
        }
    }

    class G extends E {}

    $efoo = E::getFoo();
    $efoo2 = E::getFoo2();
    $efoo3 = E::getFoo3();

    $gfoo = G::getFoo();
    $gfoo2 = G::getFoo2();
    $gfoo3 = G::getFoo3();

    assertType('Foo<E>', $efoo);
    assertType('Foo<E>', $efoo2);
    assertType('Foo<PsalmTest_template_class_template_7\E>', $efoo3);
    assertType('Foo<E>', $gfoo);
    assertType('Foo<E>', $gfoo2);
    assertType('Foo<PsalmTest_template_class_template_7\G>', $gfoo3);
}

// Test: classTemplateExternalClasses
namespace PsalmTest_template_class_template_8 {
    /**
     * @template T as object
     */
    class Foo {
        /** @var T::class */
        public $T;

        /**
         * @param class-string<T> $T
         */
        public function __construct(string $T) {
            $this->T = $T;
        }

        /**
         * @return T
         * @psalm-suppress MixedMethodCall
         */
        public function bar() {
            $t = $this->T;
            return new $t();
        }
    }

    $efoo = new Foo(\Exception::class);
    $efoo_bar = $efoo->bar();

    $ffoo = new Foo(\LogicException::class);
    $ffoo_bar = $ffoo->bar();

    assertType('Foo<Exception>', $efoo);
    assertType('Exception', $efoo_bar);
    assertType('Foo<LogicException>', $ffoo);
    assertType('LogicException', $ffoo_bar);
}

// Test: classTemplateContainerSimpleCall
namespace PsalmTest_template_class_template_9 {
    class A {}

    /**
     * @template T
     */
    class Foo {
        /** @var T */
        public $obj;

        /**
         * @param T $obj
         */
        public function __construct($obj) {
            $this->obj = $obj;
        }

        /**
         * @return T
         */
        public function bar() {
            return $this->obj;
        }
    }

    $afoo = new Foo(new A());
    $afoo_bar = $afoo->bar();

    assertType('Foo<A>', $afoo);
    assertType('A', $afoo_bar);
}

// Test: getMagicPropertyOnClass
namespace PsalmTest_template_class_template_10 {
    class A {}

    /**
     * @template T as A
     * @property ?T $x
     */
    class B {
        /** @var ?T */
        public $y;

        public function __get() {}
    }

    $b = new B();
    $b_x = $b->x;
    $b_y = $b->y;

    assertType('A|null', $b_x);
    assertType('A|null', $b_y);
}

// Test: mixedTemplatedParamOutWithNoExtendedTemplate
namespace PsalmTest_template_class_template_11 {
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
     * @psalm-suppress MissingTemplateParam
     * @template TKey
     * @template TValue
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
    assertType('mixed', $b);
}

// Test: mixedTemplatedParamOutDifferentParamName
namespace PsalmTest_template_class_template_12 {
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
     *
     * @psalm-suppress MissingTemplateParam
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
    assertType('mixed', $b);
}

// Test: doesntExtendTemplateAndDoesNotOverride
namespace PsalmTest_template_class_template_13 {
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
     * @psalm-suppress MissingTemplateParam
     */
    class AppUser extends User {}

    $au = new AppUser(-1);
    $id = $au->getId();

    assertType('AppUser', $au);
    assertType('array-key', $id);
}

// Test: templateTKeyedArrayValues
namespace PsalmTest_template_class_template_14 {
    /**
     * @template TKey
     * @template TValue
     */
    class Collection {
        /**
         * @return array{0:Collection<TKey,TValue>,1:Collection<TKey,TValue>}
         * @psalm-suppress InvalidReturnType
         */
        public function partition() {}
    }

    /** @var Collection<int,string> $c */
    $c = new Collection;
    [$partA, $partB] = $c->partition();

    assertType('Collection<int, string>', $partA);
    assertType('Collection<int, string>', $partB);
}

// Test: doublyLinkedListConstructor
namespace PsalmTest_template_class_template_15 {
    $list = new \SplDoublyLinkedList();
    $list->add(5, "hello");
    $list->add(5, 1);

    /** @var \SplDoublyLinkedList<string> */
    $templated_list = new \SplDoublyLinkedList();
    $templated_list->add(5, "hello");
    $a = $templated_list->bottom();

    assertType('string', $a);
}

// Test: allowTemplateParamsToCoerceToMinimumTypes
namespace PsalmTest_template_class_template_16 {
    /**
     * @psalm-template TKey of array-key
     * @psalm-template T
     */
    class ArrayCollection
    {
        /**
         * @var array<TKey,T>
         */
        private $elements;

        /**
         * @param array<TKey,T> $elements
         */
        public function __construct(array $elements = [])
        {
            $this->elements = $elements;
        }
    }

    /** @psalm-suppress MixedArgument */
    $c = new ArrayCollection($GLOBALS["a"]);

    assertType('ArrayCollection<array-key, mixed>', $c);
}

// Test: doNotCombineTypes
namespace PsalmTest_template_class_template_17 {
    class A {}
    class B {}

    /**
     * @template T
     */
    class C {
        /**
         * @var T
         */
        private $t;

        /**
         * @param T $t
         */
        public function __construct($t) {
            $this->t = $t;
        }

        /**
         * @return T
         */
        public function get() {
            return $this->t;
        }
    }

    /**
     * @param C<A> $a
     * @param C<B> $b
     * @return C<A>|C<B>
     */
    function randomCollection(C $a, C $b) : C {
        if (rand(0, 1)) {
            return $a;
        }

        return $b;
    }

    $random_collection = randomCollection(new C(new A), new C(new B));

    $a_or_b = $random_collection->get();

    assertType('C<A>|C<B>', $random_collection);
    assertType('A|B', $a_or_b);
}

// Test: doNotCombineTypesWhenMemoized
namespace PsalmTest_template_class_template_18 {
    class A {}
    class B {}

    /**
     * @template T
     */
    class C {
        /**
         * @var T
         */
        private $t;

        /**
         * @param T $t
         */
        public function __construct($t) {
            $this->t = $t;
        }

        /**
         * @return T
         * @psalm-mutation-free
         */
        public function get() {
            return $this->t;
        }
    }

    /** @var C<A>|C<B> $random_collection **/
    $a_or_b = $random_collection->get();

    assertType('C<A>|C<B>', $random_collection);
    assertType('A|B', $a_or_b);
}

// Test: templatedGet
namespace PsalmTest_template_class_template_19 {
    /**
     * @template P as string
     * @template V as mixed
     * 
     * @psalm-no-seal-properties
     */
    class PropertyBag {
        /** @var array<P,V> */
        protected $data = [];

        /** @param array<P,V> $data */
        public function __construct(array $data) {
            $this->data = $data;
        }

        /** @param P $name */
        public function __isset(string $name): bool {
            return isset($this->data[$name]);
        }

        /**
         * @param P $name
         * @return V
         */
        public function __get(string $name) {
            return $this->data[$name];
        }
    }

    $p = new PropertyBag(["a" => "data for a", "b" => "data for b"]);

    $a = $p->a;

    assertType('string', $a);
}

// Test: templatedInterfaceIntersectionSecond
namespace PsalmTest_template_class_template_20 {
    /** @psalm-template T */
    interface IParent {
        /** @psalm-return T */
        function foo();
    }

    /** @psalm-suppress MissingTemplateParam */
    interface IChild extends IParent {}

    class C {}

    /** @psalm-return IChild&IParent<C> */
    function makeConcrete() : IChild {
        return new class() implements IChild {
            public function foo() {
                return new C();
            }
        };
    }

    $a = makeConcrete()->foo();

    assertType('C', $a);
}

// Test: returnTemplateIntersectionGenericObjectAndTemplate
namespace PsalmTest_template_class_template_21 {
    /** @psalm-template Tp */
    interface I {
        /** @psalm-return Tp */
        function getMe();
    }

    class C {}

    /**
     * @psalm-template T as object
     *
     * @psalm-param class-string<T> $className
     *
     * @psalm-return T&I<T>
     *
     * @psalm-suppress MissingTemplateParam
     */
    function makeConcrete(string $className) : object
    {
        /** @var T&I<T> */
        return new class() extends C implements I {
            public function getMe() {
                return $this;
            }
        };
    }

    $a = makeConcrete(C::class);

    assertType('C&I<C>', $a);
}

// Test: weakReferenceIsTyped
namespace PsalmTest_template_class_template_22 {
    $e = new \Exception;
    $r = \WeakReference::create($e);
    $ex = $r->get();

    assertType('Exception|null', $ex);
}

// Test: createEmptyArrayCollection
namespace PsalmTest_template_class_template_23 {
    $a = new ArrayCollection([]);

    /**
     * @psalm-template TKey of array-key
     * @psalm-template T
     */
    class ArrayCollection
    {
        /**
         * An array containing the entries of this collection.
         *
         * @psalm-var array<TKey,T>
         * @var array
         */
        private $elements = [];

        /**
         * Initializes a new ArrayCollection.
         *
         * @param array $elements
         *
         * @psalm-param array<TKey,T> $elements
         */
        public function __construct(array $elements = [])
        {
            $this->elements = $elements;
        }

        /**
         * @param TKey $key
         * @param T $t
         */
        public function add($key, $t) : void {
            $this->elements[$key] = $t;
        }
    }

    assertType('ArrayCollection<never, never>', $a);
}

// Test: unionClassStringInferenceAndDefaultEmptyArray
namespace PsalmTest_template_class_template_24 {
    class A{}

    $packages = Collection::fromClassString(A::class);

    /**
     * @template T
     */
    class Collection{
        /** @var array<T> $items */
        protected $items = [];

        /**
         * @param array<string, T> $items
         */
        public function __construct(array $items = [])
        {
            $this->items = $items;
        }

        /**
         * @template C as object
         * @param class-string<C> $classString
         * @param array<string, C> $elements
         * @return Collection<C>
         */
        public static function fromClassString(string $classString, array $elements = []) : Collection
        {
            return new Collection($elements);
        }
    }

    assertType('Collection<A>', $packages);
}

// Test: newWithoutInferredTemplate
namespace PsalmTest_template_class_template_25 {
    /**
     * @psalm-template T2 of object
     */
    final class Foo {}

    $f = new Foo();

    assertType('Foo<object>', $f);
}

// Test: templateDefaultSimpleString
namespace PsalmTest_template_class_template_26 {
    /**
     * @template T as string
     */
    class C {
        /** @var T */
        public $t;

        /**
         * @param T $t
         */
        function __construct(string $t = "hello") {
            $this->t = $t;
        }
    }

    $c = new C();

    // Psalm says `C<string>`. A `string` bound keeps a literal argument
    // (`new C("x")` is `C<'x'>`), and the omitted argument is the default.
    assertType("C<'hello'>", $c);
}

// Test: templateDefaultClassConstant
namespace PsalmTest_template_class_template_27 {
    class D {}

    /**
     * @template T as object
     */
    class E {
        /** @var class-string<T> */
        public $t;

        /**
         * @param class-string<T> $t
         */
        function __construct(string $t = D::class) {
            $this->t = $t;
        }
    }

    $e = new E();

    assertType('E<D>', $e);
}

// Test: combineTwoTemplatedArrays
namespace PsalmTest_template_class_template_28 {
    /** @template T */
    class Option
    {
        /** @param T $v */
        public function __construct(private $v) {}

        /**
         * @template E
         * @param E $else
         * @return T|E
         */
        public function getOrElse($else)
        {
           return rand(0, 1) === 1 ? $this->v : $else;
        }
    }

    $opt = new Option([1, 3]);

    $b = $opt->getOrElse([2, 4])[0];

    assertType('1|2', $b);
}

// Test: complexTypes
namespace PsalmTest_template_class_template_29 {
    /**
     * @template T
     */
    class Future {
        /**
         * @param T $v
         */
        public function __construct(private $v) {}
        /** @return T */
        public function get() { return $this->v; }
    }


    /**
     * @template TTObject
     *
     * @extends Future<\ArrayObject<int, TTObject>>
     */
    class FutureB extends Future {
        /** @param TTObject $data */
        public function __construct($data) { parent::__construct(new \ArrayObject([$data])); }
    }

    $a = new FutureB(123);

    $r = $a->get();

    // PHPantom, like PHPStan, widens a literal argument when inferring a class template.
    assertType('FutureB<int>', $a);
    assertType('ArrayObject<int, int>', $r);
}

// Test: promoted property with template
// Requires PHP 8.0
namespace PsalmTest_template_class_template_30 {
    /**
     * @template T
     */
    class A {
        public function __construct(
            /** @var T */
            public mixed $t
        ) {}
    }

    $a = new A(5);
    $t = $a->t;

    assertType('A<int>', $a);
    assertType('int', $t);
}

// Test: template of simple type with additional comment without dot
namespace PsalmTest_template_class_template_31 {
    /**
     * @psalm-template T of string
     *
     * lorem ipsum
     */
    class Foo {
        /** @psalm-var T */
        public string $t;

        /** @psalm-param T $t */
        public function __construct(string $t) {
            $this->t = $t;
        }

        /**
         * @psalm-return T
         */
        public function t(): string {
            return $this->t;
        }
    }
    $t = (new Foo(''))->t();

    // A template bounded by a scalar keeps the literal it is inferred from,
    // as in PHPStan.
    assertType('\'\'', $t);
}

// Test: template of simple type with additional comment with dot
namespace PsalmTest_template_class_template_32 {
    /**
     * @psalm-template T of string
     *
     * lorem ipsum.
     */
    class Foo {
        /** @psalm-var T */
        public string $t;

        /** @psalm-param T $t */
        public function __construct(string $t) {
            $this->t = $t;
        }

        /**
         * @psalm-return T
         */
        public function t(): string {
            return $this->t;
        }
    }
    $t = (new Foo(''))->t();

    // A template bounded by a scalar keeps the literal it is inferred from,
    // as in PHPStan.
    assertType('\'\'', $t);
}

// Test: literalClassStringArgumentForTheClassStringOfATemplate
namespace PsalmTest_template_class_template_33 {
    /** @psalm-consistent-constructor */
    class Animal {}
    final class Cat extends Animal {}

    /**
     * @template T of Animal
     * @param class-string<T> $species
     * @return T
     */
    function adopt(string $species): Animal {
        return new $species();
    }

    $cat = adopt(Cat::class);

    assertType('Cat', $cat);
}

// Test: staticDeclaredByAParentOfTheBoundOfATemplateReceiverIsTheTemplate
namespace PsalmTest_template_class_template_34 {
    /** @property-read string|null $category */
    class Bag {
        public function __get(string $name): ?string {
            return null;
        }

        public function with(): static {
            return clone $this;
        }
    }

    abstract class Base extends Bag {}

    final class Concrete extends Base {}

    /**
     * @template T of Base
     * @param T $obj
     * @return T
     */
    function fill(Base $obj): Base {
        $obj = $obj->with();
        if ($obj->category !== null) {
            return $obj->with();
        }
        return $obj;
    }

    $copy = fill(new Concrete());

    assertType('Concrete', $copy);
}

// Test: closureOfAMethodOfAGenericObject
namespace PsalmTest_template_class_template_35 {
    /**
     * @template S
     * @template A
     */
    final class Iso
    {
        /** @var callable(S): A */
        private $to;

        /** @param callable(S): A $to */
        public function __construct(callable $to)
        {
            $this->to = $to;
        }

        /**
         * @param S $s
         * @return A
         */
        public function to($s)
        {
            return ($this->to)($s);
        }
    }

    /** @var Iso<int, string> $iso */
    $iso = new Iso(fn(int $i): string => (string) $i);
    $first_class = $iso->to(...);
    $from_callable = \Closure::fromCallable([$iso, "to"]);
    $first_class_result = $first_class(1);
    $from_callable_result = $from_callable(1);

    assertType('Closure(int):string', $first_class);
    assertType('Closure(int):string', $from_callable); // SKIP: PHPantom gives `Closure(): string`
    assertType('string', $first_class_result);
    assertType('string', $from_callable_result);
}

// Test: closureOfAMethodOfAnObjectThatIsNotGeneric
namespace PsalmTest_template_class_template_36 {
    final class Plain
    {
        public function to(int $s): string
        {
            return (string) $s;
        }
    }

    $plain = new Plain();
    $first_class = $plain->to(...);
    $from_callable = \Closure::fromCallable([$plain, "to"]);

    assertType('Closure(int):string', $first_class);
    assertType('Closure(int):string', $from_callable); // SKIP: PHPantom gives `Closure(): string`
}

// Test: methodTemplateBoundedByAClassTemplateTakesTheReceiverBindings
// Requires PHP 8.0
namespace PsalmTest_template_class_template_37 {
    /**
     * @template TKey of array-key
     * @template TValue
     */
    abstract class Coll {
        /** @return static<int, TKey> */
        abstract public function keys(): static;

        /**
         * @template TA of array<TKey, TValue>
         * @param callable(key-of<TA>, value-of<TA>): void $c
         */
        abstract public function kv(callable $c): void;

        /**
         * @template TNew of TValue
         * @param callable(TNew): void $c
         */
        abstract public function narrow(callable $c): void;

        public function test(): void {
            $this->keys()->narrow(function ($key): void {
                assertType('TKey', $key);
            });
        }
    }

    /** @param Coll<string, \Exception> $c */
    function test(Coll $c): void {
        $c->kv(function (string $key, \Exception $value): void {});
        $c->kv(function ($key, $value): void {
            assertType('string', $key);
            assertType('Exception', $value);
        });
    }

}

// Test: closureParamOfAnInheritedMethodWithAParamConditionalTakesTheReceiverBindings
// Requires PHP 8.3
namespace PsalmTest_template_class_template_38 {
    /**
     * @template TKey of array-key
     * @template-covariant TValue
     */
    interface Enumerable {
        /**
         * @template TGroupKey of array-key
         * @param (callable(TValue, TKey): TGroupKey)|string $groupBy
         * @return static<($groupBy is string ? array-key : TGroupKey), static<TKey, TValue>>
         */
        public function groupBy($groupBy);
    }

    /**
     * @template TKey of array-key
     * @template-covariant TValue
     * @implements Enumerable<TKey, TValue>
     */
    abstract class Coll implements Enumerable {
        /** {@inheritDoc} */
        #[\Override]
        abstract public function groupBy($groupBy);
    }

    final class Model {}

    /** @param Coll<int, Model> $models */
    function test(Coll $models): void {
        $models->groupBy(function ($model): string {
            assertType('Model', $model);
            return "";
        });
    }

}

// Test: staticReturnKeepsTheTypeArgumentsOfTheCalledClass
// Requires PHP 8.0
namespace PsalmTest_template_class_template_39 {
    /** @template T of object */
    class Coll {
        /** @param list<T> $items */
        public function __construct(public array $items) {}

        public function copy(): static {
            return clone $this;
        }
    }

    /** @extends Coll<\stdClass> */
    final class StdColl extends Coll {}

    /** @return Coll<\stdClass> */
    function getColl(): Coll {
        return new Coll([]);
    }

    $copy = getColl()->copy();
    $std_copy = (new StdColl([]))->copy();

    assertType('Coll<stdClass>', $copy);
    assertType('StdColl', $std_copy);
}

// Test: closurePropertyOfAGenericObjectIsLocalizedAfterACallWritingIt
// Requires PHP 8.0
namespace PsalmTest_template_class_template_40 {
    /** @template T of object */
    final class Box {
        /** @var \Closure(T): void */
        public \Closure $cb;

        /** @param T $v */
        public function __construct(object $v) {
            $this->cb = function (object $_x): void {};
        }

        /** @param \Closure(T): void $cb */
        public function setCb(\Closure $cb): void {
            $this->cb = $cb;
        }
    }

    /** @param Box<\DateTime> $b */
    function check(Box $b): void {
        $b->setCb(function (object $x): void {});
        $r = $b->cb;
        assertType('Closure(DateTime):void', $r);
    }

}

// Test: templatedInterfaceIntersectionFirst
namespace PsalmTest_template_class_template_41 {
    /** @psalm-template T */
    interface IParent {
        /** @psalm-return T */
        function foo();
    }

    /** @psalm-suppress MissingTemplateParam */
    interface IChild extends IParent {}

    class C {}

    /** @psalm-return IParent<C>&IChild */
    function makeConcrete() : IChild {
        return new class() implements IChild {
            public function foo() {
                return new C();
            }
        };
    }

    $a = makeConcrete()->foo();

    assertType('C', $a);
}

// Test: partialGenericTypeFillsTemplateDefaults
// Requires PHP 8.0
namespace PsalmTest_template_class_template_42 {
    /**
     * @psalm-mutable
     * @template TA
     * @template TB of string = 'pivot'
     */
    abstract class Rel {
        /** @return TA */
        public function a(): mixed {
            throw new \Exception();
        }

        /** @return TB */
        public function acc(): string {
            throw new \Exception();
        }
    }

    /**
     * @psalm-mutable
     * @template T
     * @template U = list<T>
     */
    abstract class Pair {
        /** @return U */
        public function u(): mixed {
            throw new \Exception();
        }
    }

    /** @psalm-immutable */
    class Pivot {}

    /** @psalm-immutable */
    final class MorphPivot extends Pivot {}

    /**
     * @psalm-mutable
     * @template TRelated of object
     * @template TDeclaring of object
     * @template-covariant TPivot of Pivot = Pivot
     */
    class BelongsToMany {
        /** @return TPivot */
        public function pivot(): object {
            throw new \Exception();
        }
    }

    /**
     * @psalm-mutable
     * @template TRelated of object
     * @template TDeclaring of object
     * @template-covariant TPivot of Pivot = MorphPivot
     * @extends BelongsToMany<TRelated, TDeclaring, TPivot>
     */
    class MorphToMany extends BelongsToMany {}

    /** @psalm-mutable */
    final class Team {
        /** @return BelongsToMany<Team, $this> */
        public function users(): BelongsToMany {
            throw new \Exception();
        }

        /** @return MorphToMany<Team, $this> */
        public function tags(): MorphToMany {
            throw new \Exception();
        }
    }

    /** @return Rel<int> */
    function rel(): Rel {
        throw new \Exception();
    }

    /** @var Pair<string> $pair */
    $pair = null;

    $a = rel()->a();
    $acc = rel()->acc();
    $u = $pair->u();
    $pivot = (new Team())->users()->pivot();
    $morph_pivot = (new Team())->tags()->pivot();

    assertType('int', $a);
    assertType('\'pivot\'', $acc);
    assertType('list<string>', $u);
    assertType('Pivot', $pivot);
    assertType('MorphPivot', $morph_pivot);
}

// Test: newOfClassWithTemplateDefaults
// Requires PHP 8.0
namespace PsalmTest_template_class_template_43 {
    /**
     * @psalm-mutable
     * @template T = int
     */
    final class Box {}

    /**
     * @psalm-mutable
     * @template T of object = \stdClass
     */
    final class OBox {
        /** @param T|null $t */
        public function __construct(?object $t = null) {}
    }

    /**
     * @psalm-mutable
     * @template TA
     * @template TB = string
     */
    final class Pair {
        /** @param TA $a */
        public function __construct(mixed $a) {}
    }

    /**
     * @psalm-mutable
     * @template T of int = int
     * @psalm-purity-template C(pure) <= io
     */
    final class Gen {
        /** @param T $t */
        public function __construct(int $t) {}
    }

    $box = new Box();
    $obox = new OBox();
    $inferred_obox = new OBox(new \Exception());
    $pair = new Pair(1);
    $gen = new Gen(5);

    assertType('Box<int>', $box);
    assertType('OBox<stdClass>', $obox);
    assertType('OBox<Exception>', $inferred_obox);
    assertType('Pair<1, string>', $pair); // SKIP: PHPantom gives `Pair<int, string>`
    assertType('Gen<5>', $gen);
}

// Test: selfReferencingTemplateDefault
// Requires PHP 8.0
namespace PsalmTest_template_class_template_44 {
    /**
     * @psalm-mutable
     * @template T
     * @template TNext of Node = Node<T>
     * @template TKey of array-key = key-of<self::MAP>
     */
    final class Node {
        public const MAP = ["a" => 1];

        /** @return TNext */
        public function next(): Node {
            throw new \Exception();
        }

        /** @return T */
        public function value(): mixed {
            throw new \Exception();
        }
    }

    /** @return Node<int> */
    function node(): Node {
        throw new \Exception();
    }

    $node = node();
    $value = node()->next()->next()->value();

    assertType('Node<int, Node<int>, \'a\'>', $node); // SKIP: PHPantom gives `Node<int>`
    assertType('int', $value);
}

// Test: selfReferencingTemplateDefaultIsExpandedOneLevelDeep
// Requires PHP 8.0
namespace PsalmTest_template_class_template_45 {
    /**
     * @psalm-immutable
     * @template T
     * @template TNext of Node = Node<T>
     * @template TKey of string = key-of<self::MAP>
     */
    final class Node {
        public const MAP = ["a" => 1];

        /** @return TNext */
        public function next(): Node {
            throw new \Exception();
        }

        /** @return TKey */
        public function key(): string {
            throw new \Exception();
        }
    }

    /** @return Node<int> */
    function node(): Node {
        throw new \Exception();
    }

    $next = node()->next();
    $key = node()->key();
    $next_next = $next->next();
    $next_key = $next->key();

    assertType('Node<int, Node<int>, \'a\'>', $next); // SKIP: PHPantom gives `Node<int>`
    assertType('\'a\'', $key);
    assertType('Node<int, Node<int>, \'a\'>', $next_next); // SKIP: PHPantom gives `Node<int>`
    assertType('\'a\'', $next_key);
}

// Test: newThroughAnInheritedConstructorUsesTheDefault
// Requires PHP 8.0
namespace PsalmTest_template_class_template_46 {
    /**
     * @psalm-immutable
     * @template T
     */
    class Base {
        /** @param (callable(): T)|null $cb */
        public function __construct(?callable $cb = null) {}
    }

    /**
     * @psalm-immutable
     * @template U = int
     * @extends Base<U>
     */
    final class Child extends Base {}

    $omitted = new Child();
    $null = new Child(null);
    $inferred = new Child(fn(): string => "x");

    assertType('Child<int>', $omitted);
    assertType('Child<int>', $null);
    assertType('Child<\'x\'>', $inferred); // SKIP: PHPantom gives `Child<string>`
}

// Test: newIgnoresWhatAnArgumentSaysAboutOtherTemplates
// Requires PHP 8.0
namespace PsalmTest_template_class_template_47 {
    /**
     * @psalm-immutable
     * @template T = int
     * @template U
     */
    final class Box {
        /** @param (callable(): T)|list<U> $value */
        public function __construct(callable|array $value) {}
    }

    $box = new Box([true]);

    assertType('Box<int, true>', $box);
}

// Test: partialGenericWithARequiredArgumentLeftOutKeepsArgumentPositions
namespace PsalmTest_template_class_template_48 {
    /**
     * @psalm-immutable
     * @template A
     * @template B
     * @template C = int
     */
    final class Foo {}

    /**
     * @template T1
     * @template T2
     * @template T3
     * @param Foo<T1, T2, T3> $f
     * @return array{T1, T2, T3}
     */
    function unpackFoo(Foo $f): array {
        throw new \Exception();
    }

    /** @var Foo<string> $foo */
    $foo = null;

    $unpacked = unpackFoo($foo);

    assertType('list{string, mixed, mixed}', $unpacked);
}

// Test: emptyTemplateDefaultKeepsTheRestOfTheDocblock
// Requires PHP 8.0
namespace PsalmTest_template_class_template_49 {
    /**
     * @psalm-immutable
     * @template T of int =
     * @template U = string
     */
    final class A {
        /** @return T */
        public function t(): int {
            throw new \Exception();
        }

        /** @return U */
        public function u(): mixed {
            throw new \Exception();
        }
    }

    $t = (new A())->t();
    $u = (new A())->u();

    assertType('int', $t);
    assertType('string', $u);
}

// Test: methodTemplateDefaultNamingClassTemplate
// Requires PHP 8.0
namespace PsalmTest_template_class_template_50 {
    /**
     * @psalm-mutable
     * @template T
     */
    interface Promise {
        /**
         * @psalm-impure
         * @template TResult1 = T
         * @template TResult2 = never
         * @param (callable(T): TResult1)|null $a
         * @param (callable(mixed): TResult2)|null $b
         * @return Promise<TResult1|TResult2>
         */
        public function then(?callable $a = null, ?callable $b = null): Promise;
    }

    /** @var Promise<int> $p */
    $p = null;

    $nulls = $p->then(null, null);
    $omitted = $p->then();
    $first = $p->then(fn(int $i): string => (string) $i);
    $second = $p->then(null, fn(mixed $e): float => 1.0);

    assertType('Promise<int>', $nulls);
    assertType('Promise<int>', $omitted);
    assertType('Promise<float(1)|int>', $second); // SKIP: PHPantom gives `Promise<int|float>`
}

// Test: methodTemplateDefaultNamingClassTemplateGivenANonCallableArgument
// Requires PHP 8.0
namespace PsalmTest_template_class_template_51 {
    /**
     * @psalm-mutable
     * @template TValue
     */
    final class Coll {
        /**
         * @template TResult = TValue
         * @param (callable(TValue): TResult)|string|null $callback
         * @return TResult|null
         */
        public function max(callable|string|null $callback = null): mixed {
            return null;
        }
    }

    /** @var Coll<int> $c */
    $c = null;

    $omitted = $c->max();
    $key = $c->max("price");
    $callback = $c->max(fn(int $i): string => "x");

    assertType('int|null', $omitted);
    assertType('int|null', $key);
    assertType('\'x\'|null', $callback); // SKIP: PHPantom gives `string|null`
}

// Test: inheritedMethodTemplateDefault
// Requires PHP 8.0
namespace PsalmTest_template_class_template_52 {
    /**
     * @psalm-mutable
     * @template T
     */
    abstract class Base {
        /**
         * @template R = T
         * @param (callable(T): R)|null $cb
         * @return list<R>
         */
        public function map(?callable $cb = null): array {
            return [];
        }
    }

    /** @extends Base<int> */
    final class Child extends Base {
        public function map(?callable $cb = null): array {
            return [];
        }
    }

    /**
     * @template T
     */
    trait MapsT {
        /**
         * @template R = T
         * @param (callable(T): R)|null $cb
         * @return list<R>
         */
        public function tmap(?callable $cb = null): array {
            return [];
        }
    }

    /** @psalm-mutable */
    final class UsesT {
        /** @use MapsT<string> */
        use MapsT;
    }

    $overridden = (new Child())->map();
    $from_trait = (new UsesT())->tmap();

    assertType('list<int>', $overridden);
    assertType('list<string>', $from_trait);
}

// Test: methodTemplateDefaultLeavesTemplateInferredFromParamDefault
// Requires PHP 8.0
namespace PsalmTest_template_class_template_53 {
    /**
     * @psalm-mutable
     * @template TModel of object
     */
    abstract class Factory {
        /**
         * @template TV = TModel
         * @param TV|null $v
         * @return TV
         */
        public static function pick(mixed $v = null): mixed {
            throw new \Exception();
        }
    }

    /** @psalm-mutable */
    final class Req {
        /**
         * @template TDefault = null
         * @param TDefault $default
         * @return string|TDefault
         */
        public function input(string $k, mixed $default = null): mixed {
            throw new \Exception();
        }

        /**
         * @template TAsync of bool = false
         * @param TAsync $async
         * @return (TAsync is true ? int : string)
         */
        public function send(bool $async = false): mixed {
            throw new \Exception();
        }
    }

    /** @psalm-immutable */
    final class User {}

    /** @extends Factory<User> */
    final class UserFactory extends Factory {}

    $picked = UserFactory::pick();
    $input = (new Req())->input("x");
    $input_with_default = (new Req())->input("x", 5);
    $sent = (new Req())->send();
    $sent_async = (new Req())->send(true);

    assertType('null', $picked); // SKIP: PHPantom gives `User`
    assertType('null|string', $input);
    assertType('5|string', $input_with_default);
    assertType('string', $sent);
    assertType('int', $sent_async);
}

// Test: classTemplateBoundUsingTemplateRedeclaredWithAnotherTagPrefix
// Requires PHP 8.0
namespace PsalmTest_template_class_template_54 {
    final class Foo {}

    /**
     * @template T
     * @template U of T
     * @psalm-template T of object
     */
    final class DupBox {
        /** @param U $u */
        public function __construct(private object $u) {}

        /** @return U */
        public function get(): object {
            return $this->u;
        }
    }

    $u = (new DupBox(new Foo()))->get();

    assertType('Foo', $u);
}

// Test: templateInVarDocblockOfPromotedProperty
// Requires PHP 8.1
namespace PsalmTest_template_class_template_55 {
    /** @template T */
    final class Foo {
        public function __construct(
            /** @var T */
            public mixed $withVar,
        ) {}
    }

    /** @var Foo<int> $foo */
    $foo = new Foo(1);
    $x = $foo->withVar;

    assertType('int', $x);
}

// Test: classNamedOnlyInATemplateBoundIsKnown
// Requires PHP 8.0
namespace PsalmTest_template_class_template_56 {
    /** @template TArr of array{a: \DateTime, b: \stdClass} */
    abstract class Holder {
        /** @return value-of<TArr> */
        abstract public function read(): mixed;
    }

    /** @return Holder */
    function holder(): Holder {
        throw new \Exception();
    }

    $value = holder()->read();

    assertType('DateTime|stdClass', $value);
}

// Test: templateNestedInAnInvariantGenericParamOfAConstructorIsInferred
// Requires PHP 8.0
namespace PsalmTest_template_class_template_57 {
    /**
     * @template K
     * @template V
     */
    class Map {}

    /** @template T */
    class A {
        /** @param T $t */
        public function __construct(private mixed $t) {}
    }

    /** @template T */
    class ContainerClass {
        /** @param Map<int, A<T>> $m */
        public function __construct(private Map $m) {}
    }

    /** @var Map<int, A<string>> $map */
    $map = new Map();
    $test = new ContainerClass($map);

    assertType('ContainerClass<string>', $test);
}

// Test: templateNestedInAnInvariantGenericParamOfAFunctionIsInferred
namespace PsalmTest_template_class_template_58 {
    /**
     * @template K
     * @template V
     */
    class Map {}

    /** @template T */
    class A {}

    /**
     * @template T
     * @param Map<int, A<T>> $m
     * @return T
     */
    function f(Map $m) { throw new \Exception(); }

    /** @var Map<int, A<string>> $map */
    $map = new Map();
    $r = f($map);

    assertType('string', $r);
}

// Test: templateNestedInACovariantGenericParamAcceptsASubtype
namespace PsalmTest_template_class_template_59 {
    /**
     * @template K
     * @template-covariant V
     */
    class Map {}

    /** @template T */
    class A {}

    /**
     * @template T
     * @extends A<T>
     */
    class ChildA extends A {}

    /**
     * @template T
     * @param Map<int, A<T>> $m
     * @return T
     */
    function f(Map $m) { throw new \Exception(); }

    /** @var Map<int, ChildA<string>> $map */
    $map = new Map();
    $r = f($map);

    assertType('string', $r);
}

// Test: classStringPropertyOfAParentReadInAChildIsTheClassStringOfTheBoundClass
namespace PsalmTest_template_class_template_60 {
    /** @template T of object */
    abstract class Repository {
        /** @var class-string<T> */
        protected string $model;

        /** @param class-string<T> $model */
        public function __construct(string $model) {
            $this->model = $model;
        }
    }

    final class Foo {}

    /** @extends Repository<Foo> */
    final class FooRepository extends Repository {
        /** @return class-string<Foo> */
        public function getModel(): string {
            return $this->model;
        }

        public function setModel(): void {
            $this->model = Foo::class;
        }
    }

    $model = (new FooRepository(Foo::class))->getModel();

    assertType('class-string<Foo>', $model);
}

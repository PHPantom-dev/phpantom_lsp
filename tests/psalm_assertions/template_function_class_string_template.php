<?php
// Source: Psalm Template/FunctionClassStringTemplateTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: returnTemplatedClassClassName
namespace PsalmTest_template_function_class_string_template_1 {
    class I {
        /**
         * @template T as Foo
         * @param class-string<T> $class
         * @return T|null
         */
        public function loader(string $class) {
            return $class::load();
        }
    }

    /**
     * @psalm-consistent-constructor
     */
    class Foo {
        /** @return static */
        public static function load() {
            return new static();
        }
    }

    class FooChild extends Foo{}

    $a = (new I)->loader(FooChild::class);

    assertType('FooChild|null', $a);
}

// Test: templateFilterArrayWithIntersection
namespace PsalmTest_template_function_class_string_template_2 {
    /**
     * @template T as object
     * @template S as object
     * @param array<T> $a
     * @param interface-string<S> $type
     * @return array<T&S>
     */
    function filter(array $a, string $type): array {
        $result = [];
        foreach ($a as $item) {
            if (is_a($item, $type)) {
                $result[] = $item;
            }
        }
        return $result;
    }

    interface A {}
    interface B {}

    /** @var array<A> */
    $x = [];
    $y = filter($x, B::class);

    assertType('array<A&B>', $y);
}

// Test: templateFilterWithIntersection
namespace PsalmTest_template_function_class_string_template_3 {
    /**
     * @template T as object
     * @template S as object
     * @param T $item
     * @param interface-string<S> $type
     * @return T&S
     */
    function filter($item, string $type) {
        if (is_a($item, $type)) {
            return $item;
        };

        throw new \UnexpectedValueException("bad");
    }

    interface A {}
    interface B {}

    /** @var A */
    $x = null;

    $y = filter($x, B::class);

    assertType('A&B', $y); 
}

// Test: templateFromDifferentClassStrings
namespace PsalmTest_template_function_class_string_template_4 {
    /**
     * @psalm-consistent-constructor
     */
    class A {}

    class B extends A {}
    class C extends A {}

    /**
     * @template T of A
     * @param class-string<T> $a1
     * @param class-string<T> $a2
     * @return T
     */
    function test(string $a1, string $a2) {
        if (rand(0, 1)) return new $a1();

        return new $a2();
    }

    $b_or_c = test(B::class, C::class);

    assertType('B|C', $b_or_c);
}

// Test: templateBoundFromGetClassOfAnObjectOfAKnownClass
// Requires PHP 8.0
namespace PsalmTest_template_function_class_string_template_5 {
    /**
     * @template T of object
     * @param class-string<T> $className
     * @return T|null
     */
    function find(string $className): ?object {
        return null;
    }

    $object = new \stdClass();

    $viaGetClass = find(get_class($object));
    $viaClassConstant = find($object::class);

    assertType('null|stdClass', $viaGetClass);
    assertType('null|stdClass', $viaClassConstant); // SKIP: PHPantom gives `object|null`
}

// Test: intersectionWithTemplateKeptAfterAMixedClassString
namespace PsalmTest_template_function_class_string_template_6 {
    interface Stub {}
    interface A {}

    /**
     * @template T of object
     * @param class-string<T> $className
     * @return T&Stub
     */
    function createStub(string $className): Stub {
        throw new \RuntimeException();
    }

    /** @psalm-suppress MixedArgument */
    $x = createStub($GLOBALS["className"]);
    $y = createStub(A::class);

    assertType('Stub', $x); // SKIP: PHPantom gives `object&Stub`
    assertType('A&Stub', $y);
}

// Test: classStringOutsideTheBoundTakenByStringInConditionalReturn
// Requires PHP 8.0
namespace PsalmTest_template_function_class_string_template_7 {
    interface I {}
    final class Impl implements I {}

    interface Container {
        /**
         * @template T of I
         * @param class-string<T>|string $id
         * @return ($id is class-string<T> ? T : I)
         */
        public function get(string $id): mixed;
    }

    final class Other {}

    function container(): Container {
        throw new \RuntimeException();
    }

    $outside = container()->get(Other::class);
    $inside = container()->get(Impl::class);
    $name = container()->get("foo");

    assertType('I', $outside); // SKIP: PHPantom gives `Other`
    assertType('Impl', $inside);
    assertType('I', $name);
}

// Test: classStringOutsideTheBoundTakenByStringBindsNothing
namespace PsalmTest_template_function_class_string_template_8 {
    interface I {}
    final class Impl implements I {}
    final class Other {}

    /**
     * @template T of I
     * @param class-string<T>|string $id
     * @return list<T>
     */
    function f(string $id): array {
        return [];
    }

    /** @var class-string $class_string */
    $class_string = Impl::class;

    $outside = f(Other::class);
    $any_class = f($class_string);
    $either = f(rand(0, 1) ? Impl::class : Other::class);

    assertType('list<I>', $outside);
    assertType('list<I>', $any_class); // SKIP: PHPantom gives `list<object>`
    assertType('list<Impl>', $either); // SKIP: PHPantom gives `list<I>`
}

// Test: classStringInsideAUnionBoundTakenByStringStillBinds
namespace PsalmTest_template_function_class_string_template_9 {
    interface A {}
    interface B {}
    final class Bc implements B {}

    /**
     * @template T of A|B
     * @param class-string<T>|string $id
     * @return list<T>
     */
    function f(string $id): array {
        return [];
    }

    $inside = f(Bc::class);

    assertType('list<Bc>', $inside);
}

// Test: classStringOutsideTheBoundOfANonFinalClassTakenByStringBindsNothing
namespace PsalmTest_template_function_class_string_template_10 {
    interface I {}
    class Base {}

    /**
     * @template T of I
     * @param class-string<T>|string $id
     * @return list<T>
     */
    function f(string $id): array {
        return [];
    }

    /** @var class-string<Base> $class_string */
    $class_string = Base::class;

    $outside = f($class_string);

    assertType('list<I>', $outside);
}

// Test: classStringOutsideTheBoundTakenByStringInAnArrayBindsNothing
namespace PsalmTest_template_function_class_string_template_11 {
    interface I {}
    final class Other {}

    /**
     * @template T of I
     * @param array<class-string<T>|string> $ids
     * @return list<T>
     */
    function f(array $ids): array {
        return [];
    }

    $outside = f([Other::class]);

    assertType('list<I>', $outside);
}

// Test: classStringOutsideTheBoundTakenByAnotherClassStringTemplate
namespace PsalmTest_template_function_class_string_template_12 {
    interface I {}
    interface J {}
    final class OtherJ implements J {}

    /**
     * @template T of I
     * @template U of J
     * @param class-string<T>|class-string<U> $id
     * @return list{list<T>, list<U>}
     */
    function f(string $id): array {
        return [[], []];
    }

    $outside = f(OtherJ::class);

    assertType('list{list<I>, list<OtherJ>}', $outside);
}

// Test: classStringOutsideTheBoundTakenByAnotherBareTemplate
namespace PsalmTest_template_function_class_string_template_13 {
    interface I {}
    final class Other {}

    /**
     * @template T of I
     * @template U
     * @param class-string<T>|U $id
     * @return list<T>
     */
    function f($id): array {
        return [];
    }

    $outside = f(Other::class);

    assertType('list<I>', $outside);
}

// Test: classStringOutsideTheBoundTakenByStringBindsNoClassTemplate
namespace PsalmTest_template_function_class_string_template_14 {
    interface I {}
    final class Impl implements I {}
    final class Other {}

    /**
     * @template T of I
     * @psalm-immutable
     */
    final class Box {
        /** @param class-string<T>|string $id */
        public function __construct(string $id) {}
    }

    $outside = new Box(Other::class);
    $inside = new Box(Impl::class);

    assertType('Box<I>', $outside); // SKIP: PHPantom gives `Box<Other>`
    assertType('Box<Impl>', $inside);
}

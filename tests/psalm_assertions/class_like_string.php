<?php
// Source: Psalm ClassLikeStringTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: classStringOfUnionTypeParameter
namespace PsalmTest_class_like_string_1 {
    class A {}
    class B {}

    /**
     * @template T as A|B
     *
     * @param class-string<T> $class
     * @return class-string<T>
     */
    function test(string $class): string {
        return $class;
    }

    $r = test(A::class);

    assertType('class-string<A>', $r);
}

// Test: getClassCombinedWithOtherStringsIsNonFalsy
namespace PsalmTest_class_like_string_2 {
    interface Shape {}

    function shape(): Shape {
        return new class implements Shape {};
    }

    $shape = shape();

    $key = get_class($shape);
    if (rand(0, 1)) {
        $key = $key . "|";
    }

    $literal = get_class($shape);
    if (rand(0, 1)) {
        $literal = "x";
    }

    $ternary = rand(0, 1) ? get_class($shape) : "|" . get_class($shape);

    $empty = get_class($shape);
    if (rand(0, 1)) {
        $empty = "";
    }

    $same = rand(0, 1) ? get_class($shape) : get_class($shape);

    assertType('class-string<Shape>|""', $empty); // Psalm says `string`; the two strings are kept apart
    assertType('class-string<Shape>', $same);
}

// Test: getParentClassWithoutArgumentIsTheParentClass
namespace PsalmTest_class_like_string_3 {
    class A {}

    class B extends A {
        public function f(): void {
            $parent = get_parent_class();
            assertType('\'PsalmTest_class_like_string_3\\\\A\'', $parent); // Psalm says `A::class`; the same name as a literal
            $object = new $parent();
            assertType('A', $object);
        }
    }

}

// Test: classStringStaysClassStringWhenClassExistsNegated
namespace PsalmTest_class_like_string_4 {
    /** @return class-string */
    function getClassName(): string {
        return \stdClass::class;
    }
    $className = getClassName();
    if (class_exists($className)) {
        throw new \RuntimeException($className);
    }

    assertType('class-string', $className);
}

// Test: typedClassStringStaysWhenClassExistsNegated
namespace PsalmTest_class_like_string_5 {
    interface Collection {}

    /** @return class-string<Collection> */
    function getClassName(): string {
        throw new \RuntimeException();
    }
    $className = getClassName();
    if (class_exists($className)) {
        throw new \RuntimeException($className);
    }

    assertType('class-string<Collection>', $className);
}

// Test: interfaceStringStaysWhenInterfaceExistsNegated
namespace PsalmTest_class_like_string_6 {
    /** @return interface-string */
    function getName(): string {
        return \Countable::class;
    }
    $name = getName();
    if (interface_exists($name)) {
        throw new \RuntimeException($name);
    }

    assertType('interface-string', $name);
}

// Test: enumStringOfAnInterfaceKeepsItsKindAndAcceptsEnums
// Requires PHP 8.1
namespace PsalmTest_class_like_string_7 {
    interface HasLabel {}
    enum Suit implements HasLabel { case Hearts; }

    /** @return enum-string<HasLabel> */
    function getName(): string {
        throw new \RuntimeException();
    }
    $name = getName();

    /** @param enum-string<HasLabel> $c */
    function takes(string $c): void {}

    takes(Suit::class);

    assertType('enum-string<HasLabel>', $name);
}

// Test: traitStringStaysWhenTraitExistsNegated
namespace PsalmTest_class_like_string_8 {
    /** @return trait-string */
    function getName(): string {
        throw new \RuntimeException();
    }
    $name = getName();
    if (trait_exists($name)) {
        throw new \RuntimeException($name);
    }

    assertType('trait-string', $name);
}

// Test: classStringStaysClassStringWhenInterfaceExistsNegated
namespace PsalmTest_class_like_string_9 {
    /** @return class-string */
    function getClassName(): string {
        return \stdClass::class;
    }
    $className = getClassName();
    if (interface_exists($className)) {
        throw new \RuntimeException($className);
    }

    assertType('class-string', $className);
}

// Test: classStringOfUnionTypeParameterAcceptsEveryClassOfTheBound
// Requires PHP 8.0
namespace PsalmTest_class_like_string_10 {
    final class A {}
    final class B {}

    /**
     * @template T as A|B
     * @param class-string<T> $class
     * @return class-string<T>
     */
    function test(string $class): string {
        return $class;
    }

    /** @template T as A|B */
    final class Box {
        /** @param class-string<T> $class */
        public function __construct(public string $class) {}
    }

    $r = test(B::class);
    $box = new Box(B::class);

    assertType('class-string<B>', $r);
    assertType('Box<B>', $box);
}

// Test: classStringOfUnionTypeArrayOrObject
namespace PsalmTest_class_like_string_11 {
    class A {}

    /**
     * @template T as array|object
     *
     * @param class-string<T> $class
     * @return class-string<T>
     */
    function test(string $class): string {
        return $class;
    }

    $r = test(A::class);

    assertType('class-string<A>', $r);
}

// Test: classStringOfUnionTypeNullOrObject
namespace PsalmTest_class_like_string_12 {
    class A {}

    /**
     * @template T as null|object
     *
     * @param class-string<T> $class
     * @return class-string<T>
     */
    function test(string $class): string {
        return $class;
    }

    $r = test(A::class);

    assertType('class-string<A>', $r);
}

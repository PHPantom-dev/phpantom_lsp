<?php
// Source: Psalm DocblockInheritanceTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: inheritParentReturnDocbblock
namespace PsalmTest_docblock_inheritance_1 {
    class Foo {
        /**
         * @return int[]
         */
        public function doFoo() {
            return [1, 2, 3];
        }
    }

    class Bar extends Foo {
        public function doFoo(): array {
            return [4, 5, 6];
        }
    }

    $b = (new Bar)->doFoo();

    assertType('array<array-key, int>', $b);
}

// Test: anInheritedParameterTypeBringsTheTemplatesOfTheOverriddenMethod
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_2 {
    interface P {
        /**
         * @template T
         * @param T $value
         * @param list<T> $more
         * @return list<T>
         */
        public function wrap($value, array $more): array;
    }

    final class Q implements P {
        /**
         * @return list<mixed>
         */
        #[\Override]
        public function wrap($value, array $more): array {
            return [$value, ...$more];
        }
    }

    $list = (new Q())->wrap(1, [2]);
    $closure = (new Q())->wrap(...);
    $of_closure = $closure("a", []);

    assertType('list<mixed>', $list);
    assertType('list<mixed>', $of_closure);
}

// Test: anInheritedParameterTypeBringsTheTemplatesOfTheOverriddenStaticMethod
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_3 {
    interface P {
        /**
         * @template T
         * @param T $value
         * @param list<T> $more
         * @return list<T>
         */
        public static function wrap($value, array $more): array;
    }

    final class Q implements P {
        /**
         * @return list<mixed>
         */
        #[\Override]
        public static function wrap($value, array $more): array {
            return [$value, ...$more];
        }
    }

    $list = Q::wrap(1, [2]);

    assertType('list<mixed>', $list);
}

// Test: anInheritedParameterTypeBringsTheTemplatesOfTheMethodOverriddenByATrait
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_4 {
    interface P {
        /**
         * @template T
         * @param T $value
         * @param list<T> $more
         * @return list<T>
         */
        public function wrap($value, array $more): array;
    }

    trait Wraps {
        /** @return list<mixed> */
        public function wrap($value, array $more): array {
            return [$value, ...$more];
        }
    }

    class Q implements P {
        use Wraps;
    }

    final class R extends Q {}

    $list = (new R())->wrap(1, [2]);

    assertType('list<mixed>', $list);
}

// Test: anInheritedParameterTypeBringsTheTemplatesBoundedByThoseOfTheClass
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_5 {
    class A {}

    final class B extends A {}

    /** @template C of object */
    abstract class P {
        /**
         * @template T of C
         * @param C $object
         * @param T $other
         * @return C
         */
        abstract public function pick(object $object, object $other): object;
    }

    /**
     * @template D of object
     * @extends P<D>
     */
    class Q extends P {
        /** @return D */
        #[\Override]
        public function pick(object $object, object $other): object {
            return $other;
        }
    }

    /** @param Q<A> $q */
    function pick(Q $q): void {
        $picked = $q->pick(new A(), new B());
        assertType('A', $picked);
        echo $picked::class;
    }

}

// Test: aMethodWithoutDocblockInheritsTheTypeOfItsByReferenceParameter
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_6 {
    interface P {
        /**
         * @template T
         * @param T $value
         * @param-out list<T> $value
         * @return T
         */
        public function wrap(&$value);
    }

    final class Q implements P {
        #[\Override]
        public function wrap(&$value) {
            $result = $value;
            $value = [$value];
            return $result;
        }
    }

    $value = 1;
    $result = (new Q())->wrap($value);

    // Psalm says `list<1>`. PHPantom is more precise: it narrows the
    // inherited `@param-out` to the one-element list the body writes.
    assertType('array{1}', $value);
    assertType('1', $result);
}

// Test: theInheritedReturnTypeHasTheTemplateTheOverrideRedeclares
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_7 {
    interface P {
        /**
         * @template T
         * @param T $value
         * @param list<T> $list
         * @return T
         */
        public function first($value, array $list);
    }

    final class AllParams implements P {
        /**
         * @template T
         * @param T $value
         * @param list<T> $list
         */
        #[\Override]
        public function first($value, array $list) {
            return $value;
        }
    }

    final class OneParam implements P {
        /**
         * @template T
         * @param T $value
         */
        #[\Override]
        public function first($value, array $list) {
            return $value;
        }
    }

    final class OtherParam implements P {
        /** @param list<mixed> $list */
        #[\Override]
        public function first($value, array $list) {
            return $value;
        }
    }

    $all = (new AllParams())->first("a", [1]);
    $one = (new OneParam())->first("a", [1]);
    $other = (new OtherParam())->first("a", [1]);

    assertType('\'a\'|1', $all);
    assertType('\'a\'|1', $one);
    assertType('\'a\'', $other);
}

// Test: aConditionalReturnTypeOnAParameterOfATemplateOfTheMethod
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_8 {
    interface P {
        /**
         * @template T as bool
         * @param T $many
         * @return (T is true ? string : array)
         */
        public function find(bool $many = true);
    }

    final class Q implements P {
        /** @return ($many is true ? string : list<string>) */
        #[\Override]
        public function find(bool $many = true): string|array {
            return $many ? "a" : ["a"];
        }
    }

    final class R implements P {
        /**
         * @template T as bool
         * @param T $many
         * @return ($many is true ? string : list<string>)
         */
        #[\Override]
        public function find(bool $many = true): string|array {
            return $many ? "a" : ["a"];
        }
    }

    $q = (new Q())->find(false);
    $r = (new R())->find(false);

    assertType('list<string>', $q);
    assertType('list<string>', $r);
}

// Test: aRedeclaredTemplateIsTheOneOfTheInheritedParameterType
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_9 {
    class A {}

    final class B extends A {}

    interface P {
        /**
         * @template T of object
         * @param class-string<T> $class
         * @return T
         */
        public function make(string $class): object;
    }

    final class Q implements P {
        /**
         * @template T of object
         * @return T
         */
        #[\Override]
        public function make(string $class): object {
            return $this->make($class);
        }
    }

    $a = (new Q())->make(A::class);
    $b = (new Q())->make(B::class);

    assertType('A', $a);
    assertType('B', $b);
}

// Test: aRedeclaredTemplateWithAWiderBoundIsTheOneOfTheInheritedParameterType
// Requires PHP 8.3
namespace PsalmTest_docblock_inheritance_10 {
    class A {}

    final class B extends A {}

    interface P {
        /**
         * @template T of object
         * @param class-string<T> $class
         * @return T
         */
        public function make(string $class): object;
    }

    final class Q implements P {
        /**
         * @template T
         * @return T
         */
        #[\Override]
        public function make(string $class): object {
            return $this->make($class);
        }
    }

    $b = (new Q())->make(B::class);

    assertType('B', $b);
}

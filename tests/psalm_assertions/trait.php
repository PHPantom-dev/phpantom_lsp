<?php
// Source: Psalm TraitTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: traitSelf
namespace PsalmTest_trait_1 {
    trait T {
        public function g(): self
        {
            return $this;
        }
    }

    class A {
        use T;
    }

    $a = (new A)->g();

    assertType('A', $a);
}

// Test: parentTraitSelf
namespace PsalmTest_trait_2 {
    trait T {
        public function g(): self
        {
            return $this;
        }
    }

    class A {
        use T;
    }

    class B extends A {
    }

    class C {
        use T;
    }

    $a = (new B)->g();

    assertType('A', $a);
}

// Test: ownMethodOfATraitIsUsedInsteadOfTheMethodItAdaptsFromAnotherTrait
namespace PsalmTest_trait_3 {
    trait T {
        public function foo(): string {
            return "";
        }
    }

    trait T2 {
        use T {
            foo as private;
        }

        public function foo(): string {
            return "own";
        }
    }

    final class C {
        use T2;
    }

    $a = (new C)->foo();

    assertType('string', $a);
}

// Test: ownMethodOfAClassIsUsedInsteadOfTheTraitMethodAdaptedAsPrivate
namespace PsalmTest_trait_4 {
    class P {
        public function __call(string $name, array $arguments): int {
            return 1;
        }
    }

    trait T {
        public function foo(): string {
            return "";
        }
    }

    final class C extends P {
        use T {
            foo as private;
        }

        public function foo(): string {
            return "own";
        }
    }

    $a = (new C)->foo();

    assertType('string', $a);
}

// Test: ownMethodOfAClassWithoutAMagicCallIsPublicWhenTheTraitMethodIsAdaptedAsPrivate
namespace PsalmTest_trait_5 {
    trait T {
        public function foo(): string {
            return "";
        }
    }

    final class C {
        use T {
            foo as private;
        }

        public function foo(): string {
            return "own";
        }
    }

    $a = (new C)->foo();

    assertType('string', $a);
}

// Test: parentClassConstantAndStaticPropertyInATraitAreTheOnesOfTheClassUsingIt
namespace PsalmTest_trait_6 {
    class Box {
        /** @var "box"|"crate" */
        public const KIND = "box";
        /** @var "box"|"other" */
        public static string $count = "box";
    }

    trait Describes {
        public function describe(): void {
            $name = parent::class;
            assertType('Box::class', $name); // SKIP: PHPantom gives `'PsalmTest_trait_6\\Box'`
            $kind = parent::KIND;
            assertType('"box"', $kind);
            $count = parent::$count;
            assertType('"box"|"other"', $count);
        }
    }

    final class UsesTrait extends Box {
        use Describes;

        /** @var "crate" */
        public const KIND = "crate";
    }

}

// Test: selfConstantInTheTypeOfATraitPropertyIsTheOneOfTheUsingClass
namespace PsalmTest_trait_7 {
    trait HasKind {
        /** @var self::KIND */
        public int $kind = 5;
    }
    final class UsesTrait {
        use HasKind;
        /** @var 5 */
        public const KIND = 5;
    }
    $kind = (new UsesTrait())->kind;
    $vars = get_object_vars(new UsesTrait());

    assertType('5', $kind);
    assertType('array{kind: 5}', $vars); // SKIP: PHPantom gives `array`
}

// Test: selfConstantInTheTypeOfAStaticTraitPropertyIsTheOneOfTheUsingClass
namespace PsalmTest_trait_8 {
    trait HasKind {
        /** @var self::KIND */
        public static int $kind = 5;
    }
    class UsesTrait {
        use HasKind;
        /** @var 5 */
        public const KIND = 5;
    }
    final class OtherUser {
        use HasKind;
        /** @var 6 */
        public const KIND = 6;
    }
    final class Child extends UsesTrait {}
    $kind = UsesTrait::$kind;
    $other = OtherUser::$kind;
    $inherited = Child::$kind;

    assertType('5', $kind);
    assertType('6', $other);
    assertType('5', $inherited);
}

// Test: traitConstantIsNotChangedByTheAdaptationOfAMethodOfItsName
// Requires PHP 8.3
namespace PsalmTest_trait_9 {
    trait Greets {
        public const string hello = "hi";

        public function hello(): string {
            return self::hello;
        }
    }

    final class Greeter {
        use Greets {
            hello as greet;
        }
    }

    trait Counts {
        public const int count = 1;

        public function count(): int {
            return self::count;
        }
    }

    final class Counter {
        use Counts {
            count as protected;
        }
    }

    $hello = Greeter::hello;
    $count = Counter::count;

    assertType('\'hi\'', $hello);
    assertType('1', $count);
}

// Test: insteadofPicksTheTraitListedSecond
// Requires PHP 8.1
namespace PsalmTest_trait_10 {
    trait A { public function items(): int { return 1; } }
    trait B { public function items(): string { return "b"; } }

    final class Post {
        use A, B {
            B::items insteadof A;
            A::items as oldItems;
        }
    }

    $items = (new Post())->items();
    $old = (new Post())->oldItems();

    assertType('string', $items);
    assertType('int', $old);

}

// Test: insteadofPicksTheTraitListedFirst
// Requires PHP 8.1
namespace PsalmTest_trait_11 {
    trait A { public function items(): int { return 1; } }
    trait B { public function items(): string { return "b"; } }

    final class Post {
        use A, B {
            A::items insteadof B;
            B::items as oldItems;
        }
    }

    $items = (new Post())->items();
    $old = (new Post())->oldItems();

    assertType('int', $items);
    assertType('string', $old);

}

// Test: insteadofAndAliasWithTheTraitsReversed
// Requires PHP 8.1
namespace PsalmTest_trait_12 {
    trait A { public function items(): int { return 1; } }
    trait B { public function items(): string { return "b"; } }

    final class Post {
        use B, A {
            B::items insteadof A;
            A::items as oldItems;
        }
    }

    $items = (new Post())->items();
    $old = (new Post())->oldItems();

    assertType('string', $items);
    assertType('int', $old);

}

// Test: insteadofPicksTheTraitListedFirstWithTheTraitsReversed
// Requires PHP 8.1
namespace PsalmTest_trait_13 {
    trait A { public function items(): int { return 1; } }
    trait B { public function items(): string { return "b"; } }

    final class Post {
        use B, A {
            A::items insteadof B;
            B::items as oldItems;
        }
    }

    $items = (new Post())->items();
    $old = (new Post())->oldItems();

    assertType('int', $items);
    assertType('string', $old);

}

// Test: insteadofExcludesEveryListedTraitOfAnImportedNamespace
// Requires PHP 8.1
namespace Lib {
    trait A { public function items(): int { return 1; } }
    trait B { public function items(): string { return "b"; } }
    trait C { public function items(): float { return 1.5; } }
}

namespace App {
    use Lib\A;
    use Lib\B as Renamed;
    use Lib\C;

    final class Post {
        use A, Renamed, C {
            C::items insteadof A, Renamed;
        }
    }

    $items = (new Post())->items();
}

assertType('float', $items);

namespace {
}

// Test: thisInGenericReturnTypeParam
namespace PsalmTest_trait_14 {
    /**
     * @template TModel of object
     * @template TDeclaringModel of object
     */
    class GenericContainer {
        /** @var TModel */
        public object $model;
        /** @var TDeclaringModel */
        public object $declaringModel;
    }

    trait MyTrait {
        /**
         * @template T of object
         * @param class-string<T> $related
         * @return GenericContainer<T, $this>
         */
        public function withThis(string $related): GenericContainer {
            /** @var GenericContainer<T, $this> */
            return new GenericContainer();
        }
    }

    final class Concrete {
        use MyTrait;
    }

    $a = (new Concrete())->withThis(\stdClass::class);

    assertType('GenericContainer<stdClass, Concrete>', $a);
}

// Test: thisInGenericReturnTypeParamNonFinal
namespace PsalmTest_trait_15 {
    /**
     * @template TModel of object
     * @template TDeclaringModel of object
     */
    class GenericContainer {
        /** @var TModel */
        public object $model;
        /** @var TDeclaringModel */
        public object $declaringModel;
    }

    trait MyTrait {
        /**
         * @template T of object
         * @param class-string<T> $related
         * @return GenericContainer<T, $this>
         */
        public function withThis(string $related): GenericContainer {
            /** @var GenericContainer<T, $this> */
            return new GenericContainer();
        }
    }

    class NonFinal {
        use MyTrait;
    }

    $a = (new NonFinal())->withThis(\stdClass::class);

    assertType('GenericContainer<stdClass, NonFinal>', $a);
}

// Test: traitMethodWithCollectionReturnThisSecondParam
namespace PsalmTest_trait_16 {
    /**
     * @template T
     * @template V
     */
    class Collection {
        /** @var list<V> */
        public array $items = [];
    }

    trait HasItems {
        /**
         * @return Collection<int, $this>
         */
        public function toCollection(): Collection {
            /** @var Collection<int, $this> */
            return new Collection();
        }
    }

    class User {
        use HasItems;
    }

    $a = (new User())->toCollection();

    assertType('Collection<int, User>', $a);
}

// Test: classMethodWithCollectionReturnThisSecondParam
namespace PsalmTest_trait_17 {
    /**
     * @template T
     * @template V
     */
    class Collection {
        /** @var list<V> */
        public array $items = [];
    }

    class User {
        /**
         * @return Collection<int, $this>
         */
        public function toCollection(): Collection {
            /** @var Collection<int, $this> */
            return new Collection();
        }
    }

    $a = (new User())->toCollection();

    assertType('Collection<int, User>', $a);
}

// Test: thisInVarAnnotationInsideMethod
namespace PsalmTest_trait_18 {
    /**
     * @template T
     * @template V
     */
    class Collection {
        /** @var list<V> */
        public array $items = [];
    }

    class User {
        /**
         * @return Collection<int, $this>
         */
        public function getCollection(): Collection {
            /** @var Collection<int, $this> */
            $c = new Collection();
            return $c;
        }
    }

    $a = (new User())->getCollection();

    assertType('Collection<int, User>', $a);
}

// Test: normalParamAnnotationNotAffected
namespace PsalmTest_trait_19 {
    class Foo {
        /**
         * @param string $bar
         * @return string
         */
        public function test(string $bar): string {
            return $bar;
        }
    }

    $a = (new Foo())->test("hello");

    assertType('string', $a);
}

// Test: privateTraitMethodMadeProtectedIsVisibleFromAChildClass
namespace PsalmTest_trait_20 {
    class GrandParent {
        public function __call(string $name, array $args): int {
            return 1;
        }
    }

    trait SecretTrait {
        private function secret(): string {
            return "x";
        }
    }

    class Middle extends GrandParent {
        use SecretTrait {
            secret as protected;
        }
    }

    final class Leaf extends Middle {
        public function go(): string {
            return $this->secret();
        }
    }

    $a = (new Leaf)->go();

    assertType('string', $a);
}

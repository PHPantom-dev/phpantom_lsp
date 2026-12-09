<?php
// Source: Psalm InterfaceTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: extendsAndImplements
namespace PsalmTest_interface_1 {
    interface A
    {
        /**
         * @return string
         */
        public function fooFoo();
    }

    interface B
    {
        /**
         * @return string
         */
        public function barBar();
    }

    interface C extends A, B
    {
        /**
         * @return string
         */
        public function baz();
    }

    class D implements C
    {
        /**
         * @return string
         */
        public function fooFoo()
        {
            return "hello";
        }

        /**
         * @return string
         */
        public function barBar()
        {
            return "goodbye";
        }

        /**
         * @return string
         */
        public function baz()
        {
            return "hello again";
        }
    }

    $cee = (new D())->baz();
    $dee = (new D())->fooFoo();

    assertType('string', $cee);
    assertType('string', $dee);
}

// Test: hookedSetterDocblockKeepsNativeInputType
// Requires PHP 8.4
namespace PsalmTest_interface_2 {
    interface I {
        public string $value {
            get;
            /** @param non-empty-string|list<string> $value */
            set(string|array $value);
        }
    }
    function make(): I {
        throw new \RuntimeException();
    }
    $i = make();
    $i->value = [123];
    $read = $i->value;

    assertType('string', $read);
}

// Test: hookedSetterDocblockKeepsPropertyTypeFallback
// Requires PHP 8.4
namespace PsalmTest_interface_3 {
    interface I {
        public string $value {
            get;
            /** @param non-empty-string $value */
            set;
        }
    }
    function make(): I {
        throw new \RuntimeException();
    }
    $i = make();
    $i->value = "";
    $read = $i->value;

    assertType('string', $read);
}

// Test: hookedGenericReadRoot
// Requires PHP 8.4
namespace PsalmTest_interface_4 {
    class Animal {
    }
    final class Dog extends Animal {
    }
    /** @template T */
    interface Marker {
    }
    /** @template T of Animal */
    interface Sink {
        /** @var T */
        public Animal $value {
            get;
            set;
        }
    }
    /** @return Marker<int>&Sink<Animal> */
    function make() {
        throw new \RuntimeException();
    }
    $i = make();
    $i->value = new Dog();
    $read = $i->value;

    assertType('Animal', $read);
}

// Test: hookedGenericReadReverse
// Requires PHP 8.4
namespace PsalmTest_interface_5 {
    class Animal {
    }
    final class Dog extends Animal {
    }
    /** @template T */
    interface Marker {
    }
    /** @template T of Animal */
    interface Sink {
        /** @var T */
        public Animal $value {
            get;
            set;
        }
    }
    /** @return Sink<Animal>&Marker<int> */
    function make() {
        throw new \RuntimeException();
    }
    $i = make();
    $i->value = new Dog();
    $read = $i->value;

    assertType('Animal', $read);
}

// Test: hookedUnionReadState
// Requires PHP 8.4
namespace PsalmTest_interface_6 {
    interface I {
        public bool $value {
            get;
            set;
        }
    }
    interface J {
        public bool $value {
            get;
            set;
        }
    }
    function make(): I|J {
        throw new \RuntimeException();
    }
    $i = make();
    $i->value = true;
    $read = $i->value;

    assertType('bool', $read);
}

// Test: hookedWriteDoesNotNarrowRead
// Requires PHP 8.4
namespace PsalmTest_interface_7 {
    interface I {
        public bool $value {
            get;
            set;
        }
    }
    function make(): I {
        throw new \RuntimeException();
    }
    $i = make();
    assert($i->value === false);
    $i->value = true;
    $read = $i->value;

    assertType('bool', $read);
}

// Test: hookedLiteralDynamicWrite
// Requires PHP 8.4
namespace PsalmTest_interface_8 {
    interface I {
        public bool $value {
            get;
            set;
        }
    }
    function make(): I {
        throw new \RuntimeException();
    }
    $i = make();
    $i->{"value"} = true;
    $read = $i->value;

    assertType('bool', $read);
}

// Test: hookedExplicitSetterInput
// Requires PHP 8.4
namespace PsalmTest_interface_9 {
    interface I {
        public string $value {
            get;
            set(string|array $value);
        }
    }
    function make(): I {
        throw new \RuntimeException();
    }
    $i = make();
    $i->value = ["ok"];
    $read = $i->value;

    assertType('string', $read);
}

// Test: hookedGenericComparatorReadState
// Requires PHP 8.4
namespace PsalmTest_interface_10 {
    class Animal {
    }
    final class Dog extends Animal {
    }
    /** @template-covariant T */
    final class Box {
        /** @param T $value */
        public function __construct(public readonly mixed $value) {
        }
    }
    interface I {
        /** @var Box<Animal> */
        public Box $value {
            get;
            set;
        }
    }
    function make(): I {
        throw new \RuntimeException();
    }
    $i = make();
    $i->value = new Box(new Dog());
    $read = $i->value;

    assertType('Box<Animal>', $read);
}

// Test: interfacePropertyWithGenericGetHookAfterPlainInterface
// Requires PHP 8.4
namespace PsalmTest_interface_11 {
    interface A {}

    /** @template T */
    interface B {
        /** @var T */
        public mixed $bar { get; }
    }

    /** @return A&B<int> */
    function getIt(): A&B {
        throw new \RuntimeException();
    }

    $x = getIt()->bar;

    assertType('int', $x);
}

// Test: interfacePropertyWithGenericGetHookBeforePlainInterface
// Requires PHP 8.4
namespace PsalmTest_interface_12 {
    interface A {}

    /** @template T */
    interface B {
        /** @var T */
        public mixed $bar { get; }
    }

    /** @return B<int>&A */
    function getIt(): B&A {
        throw new \RuntimeException();
    }

    $x = getIt()->bar;

    assertType('int', $x);
}

// Test: interfacePropertyWithGenericGetHookOnThreeMemberIntersection
// Requires PHP 8.4
namespace PsalmTest_interface_13 {
    interface A {}
    interface C {}

    /** @template T */
    interface B {
        /** @var T */
        public mixed $bar { get; }
    }

    /** @return A&C&B<int> */
    function getIt(): A&C&B {
        throw new \RuntimeException();
    }

    $x = getIt()->bar;

    assertType('int', $x);
}

// Test: genericClassPropertyFetchedThroughIntersectionWithInterface
// Requires PHP 8.4
namespace PsalmTest_interface_14 {
    interface A {}

    /** @template T */
    class Box {
        /** @var T */
        public mixed $value;

        /** @param T $value */
        public function __construct(mixed $value) {
            $this->value = $value;
        }
    }

    /** @return A&Box<int> */
    function getIt(): A&Box {
        throw new \RuntimeException();
    }

    $x = getIt()->value;

    assertType('int', $x);
}

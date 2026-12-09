<?php
// Source: Psalm TypeAnnotationTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: sameDocBlockTypeAliasAsTypeParameterForInterface
namespace PsalmTest_type_annotation_1 {
    /** @template T */
    interface A {
        /** @return T */
        public function output();
    }

    /**
     * @psalm-type Foo=string
     * @implements A<Foo>
     */
    class C implements A {
        public function output() {
            return "hello";
        }
    }

    $instance = new C();
    $output = $instance->output();

    assertType('string', $output);
}

// Test: sameDocBlockTypeAliasAsTypeParameterForExtendedRegularClass
namespace PsalmTest_type_annotation_2 {
    /** @template T */
    class A {
        /** @var T */
        public $value;

        /** @param T $value */
        public function __construct($value) {
            $this->value = $value;
        }
    }

    /**
     * @psalm-type Foo=string
     * @extends A<Foo>
     */
    class C extends A {}

    $instance = new C("hello");
    $output = $instance->value;

    assertType('string', $output);
}

// Test: sameDocBlockTypeAliasAsTypeParameterForExtendedAbstractClass
namespace PsalmTest_type_annotation_3 {
    /** @template T */
    abstract class A {
        /** @var T */
        public $value;

        /** @param T $value */
        public function __construct($value) {
            $this->value = $value;
        }
    }

    /**
     * @psalm-type Foo=string
     * @extends A<Foo>
     */
    class C extends A {}

    $instance = new C("hello");
    $output = $instance->value;

    assertType('string', $output);
}

// Test: importedTypeInsideLocalTypeAliasUsedAsTypeParameter
namespace PsalmTest_type_annotation_4 {
    /** @template T */
    abstract class A {
        /** @var T */
        public $value;

        /** @param T $value */
        public function __construct($value) {
            $this->value = $value;
        }
    }

    /**
     * @psalm-type Foo=string
     */
    class B {}

    /**
     * @psalm-import-type Foo from B
     * @psalm-type Baz=Foo
     *
     * @extends A<Baz>
     */
    class C extends A {}

    $instance = new C("hello");
    $output = $instance->value;

    assertType('string', $output);
}

// Test: importedTypeWithPhpstanAnnotation
namespace PsalmTest_type_annotation_5 {
    /** @template T */
    abstract class A {
        /** @var T */
        public $value;

        /** @param T $value */
        public function __construct($value) {
            $this->value = $value;
        }
    }

    /**
     * @phpstan-type Foo=string
     */
    class B {}

    /**
     * @phpstan-import-type Foo from B
     * @phpstan-type Baz=Foo
     *
     * @extends A<Baz>
     */
    class C extends A {}

    $instance = new C("hello");
    $output = $instance->value;

    assertType('string', $output);
}

// Test: importedTypeUsedInAssertion
namespace PsalmTest_type_annotation_6 {
    /** @psalm-type Foo = string */
    class A {}

    /**
     * @psalm-immutable
     * @psalm-import-type Foo from A as FooAlias
     */
    class B {
        /**
         * @param mixed $input
         * @psalm-return FooAlias
         */
        public function convertToFoo($input) {
            $this->assertFoo($input);
            return $input;
        }

        /**
         * @param mixed $value
         * @psalm-assert FooAlias $value
         */
        private function assertFoo($value): void {
            if(!is_string($value)) {
                throw new \InvalidArgumentException();
            }
        }
    }

    $instance = new B();
    $output = $instance->convertToFoo("hallo");

    assertType('string', $output);
}

// Test: callableWithReturnTypeTypeAliasWithinBrackets
namespace PsalmTest_type_annotation_7 {
    /** @psalm-type TCallback (callable():int) */
    class Foo {
        /** @psalm-var TCallback */
        public static callable $callback;
    }
    $output = Foo::$callback;

    assertType('callable():int', $output);
}

// Test: callableWithReturnTypeTypeAlias
namespace PsalmTest_type_annotation_8 {
    /** @psalm-type TCallback callable():int */
    class Foo {
        /** @psalm-var TCallback */
        public static callable $callback;
    }
    $output = Foo::$callback;

    assertType('callable():int', $output);
}

// Test: bareWordsCommentAfterType
namespace PsalmTest_type_annotation_9 {
    /**
     * @psalm-type T string
     *
     * Lorem ipsum
     */
    class Foo {
        /** @psalm-var T */
        public static string $t;
    }
    $t = Foo::$t;

    assertType('string', $t);
}

// Test: multilineTypeWithComment
namespace PsalmTest_type_annotation_10 {
    /**
     * @psalm-type PhoneType = array{
     *    phone: string
     * }
     *
     * Bar
     */
    class Foo {
        /** @var PhoneType */
        public static $phone;
    }
    $output = Foo::$phone;

    assertType('array{phone: string}', $output);
}

// Test: forwardReferencedTypeAliasInSameDocblock
// Requires PHP 8.0
namespace Src {
    /**
     * @phpstan-type ParentType = array{child: ChildType}
     * @phpstan-type ChildType = array{foo: string}
     */
    class Types {}
    /** @phpstan-import-type ParentType from Types */
    class Bar {
        public function __construct(
            /** @var ParentType */
            public array $foo = ['child' => ['foo' => 'bla']],
        ) {}
    }
    $_z = (new Bar)->foo;

    assertType('array{child: array{foo: string}}', $_z);
}

// Test: typeAliasResolvesForwardReferenceWithinSameDocblock
namespace Barrr {
    /**
     * @psalm-type _C=array{c:_CC}
     * @psalm-type _CC=float
     */
    class A {
        /**
         * @param _C $arr
         */
        public function foo(array $arr) : void {
            assertType('array{c: float}', $arr);
        }
    }

}

// Test: duplicateTypeAliasKeepsLastDeclarationAfterReordering
namespace DupOrder {
    /**
     * @phpstan-type A = B
     * @psalm-type A = int
     * @psalm-type B = string
     */
    class C {
        /**
         * @param A $a
         */
        public function foo($a): void {
            assertType('int', $a);
        }
    }

}

// Test: typeAliasKeyNameNotTreatedAsDependency
namespace KeyDep {
    /**
     * @psalm-type A = array{b: B}
     * @psalm-type B = array{A?: string}
     */
    class C {
        /**
         * @param A $a
         */
        public function foo(array $a): void {
            assertType('array{b: array{A?: string}}', $a);
        }
    }

}

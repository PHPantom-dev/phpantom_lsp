<?php
// Source: Psalm MethodSignatureTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: staticReturnShouldBeStatic
namespace PsalmTest_method_signature_1 {
    class A {
        /** @return static */
        public static function foo() {
            return new static();
        }

        final public function __construct() {}
    }

    class B extends A {
        public static function foo() {
            return new static();
        }
    }

    $b = B::foo();

    assertType('B', $b);
}

// Test: allowLessSpecificDocblockTypeOnParent
namespace PsalmTest_method_signature_2 {
    abstract class Foo {
        /**
         * @return array|string
         */
        abstract public function getTargets();
    }

    class Bar extends Foo {
        public function getTargets(): string {
            return "baz";
        }
    }

    $a = (new Bar)->getTargets();

    assertType('string', $a);
}

// Test: overrideWithAConditionalReturnOnAParameterKeepsItsTemplateBoundedByTheInheritedType
// Requires PHP 8.3
namespace PsalmTest_method_signature_3 {
    interface LocatorInterface {
        /**
         * @param bool $first
         * @return string|array
         */
        public function locate(string $name, $first = true);
    }

    final class Locator implements LocatorInterface {
        /**
         * @return ($first is true ? string : list<string>)
         */
        #[\Override]
        public function locate(string $name, $first = true): string|array {
            return $first ? $name : [$name];
        }
    }

    $many = (new Locator())->locate("a", false);

    assertType('list<string>', $many);
}

// Test: overrideWithAConditionalReturnOnAParameterOfATemplateTypeOfTheOverriddenMethod
// Requires PHP 8.3
namespace PsalmTest_method_signature_4 {
    interface LocatorInterface {
        /**
         * @template TFirst as bool
         * @param TFirst $first
         * @return (TFirst is true ? string : array)
         */
        public function locate(string $name, bool $first = true);
    }

    final class Locator implements LocatorInterface {
        /**
         * @return ($first is true ? string : list<string>)
         */
        #[\Override]
        public function locate(string $name, bool $first = true): string|array {
            return $first ? $name : [$name];
        }
    }

    function any(): bool {
        return (bool) rand(0, 1);
    }

    $one = (new Locator())->locate("a");
    $many = (new Locator())->locate("a", false);
    $any = (new Locator())->locate("a", any());

    assertType('string', $one);
    assertType('list<string>', $many);
    assertType('list<string>|string', $any);
}

// Test: overrideWithAConditionalReturnOnAParameterOfATemplateTypeOfTheOverriddenClass
// Requires PHP 8.3
namespace PsalmTest_method_signature_5 {
    /** @template C */
    interface P {
        /** @param C $x */
        public function f($x): mixed;
    }

    /** @implements P<int|string> */
    final class Q implements P {
        /** @return ($x is int ? list<int> : string) */
        #[\Override]
        public function f($x): array|string {
            return is_int($x) ? [$x] : $x;
        }
    }

    $string = (new Q())->f("s");
    $ints = (new Q())->f(1);

    assertType('string', $string);
    assertType('list<int>', $ints);
}

// Test: overrideWithoutADocblockTakesTheTemplateOfTheOverriddenMethod
// Requires PHP 8.3
namespace PsalmTest_method_signature_6 {
    interface LocatorInterface {
        /**
         * @template TFirst as bool
         * @param TFirst $first
         * @return (TFirst is true ? string : list<string>)
         */
        public function locate(string $name, bool $first = true);
    }

    final class Locator implements LocatorInterface {
        #[\Override]
        public function locate(string $name, bool $first = true): string|array {
            return $first ? $name : [$name];
        }
    }

    $many = (new Locator())->locate("a", false);

    assertType('list<string>', $many);
}

// Test: parametersDocumentedByDifferentAncestorsAreInheritedEach
// Requires PHP 8.3
namespace PsalmTest_method_signature_7 {
    interface Source {
        /**
         * @param list<string> $names
         */
        public function merge(array $names, array $counts): int;
    }

    abstract class Middle implements Source {
        /**
         * @param array<string, int> $counts
         */
        #[\Override]
        public function merge(array $names, array $counts): int {
            return 0;
        }
    }

    final class Leaf extends Middle {
        #[\Override]
        public function merge($names, $counts): int {
            assertType('list<string>', $names);
            assertType('array<string, int>', $counts);
            return count($names) + count($counts);
        }
    }

}

// Test: overrideDocumentingSomeParamsKeepsItsOwnType
// Requires PHP 8.3
namespace PsalmTest_method_signature_8 {
    class Repository {
        /**
         * @param string|null $key
         * @param bool $strict
         */
        public function flag($key = null, $strict = false): bool {
            return $strict || $key !== null;
        }
    }

    final class CachedRepository extends Repository {
        /**
         * @param bool|int $strict
         */
        #[\Override]
        public function flag($key = null, $strict = false): bool {
            assertType('string|null', $key);
            assertType('bool|int', $strict);

            return false;
        }
    }

}

// Test: overrideDocumentingSomeParamsInheritsTheOthersFromTheParent
// Requires PHP 8.3
namespace PsalmTest_method_signature_9 {
    class Repository {
        /**
         * @param string|null $key
         * @param bool $default
         * @param bool $strict
         */
        public function flag($key = null, $default = false, $strict = false): bool {
            return $default || $strict || $key !== null;
        }
    }

    final class CachedRepository extends Repository {
        /**
         * @inheritDoc
         * @param bool $strict
         */
        #[\Override]
        public function flag($key = null, $default = false, $strict = false): bool {
            assertType('string|null', $key);
            assertType('bool', $default);
            assertType('bool', $strict);

            return false;
        }
    }

}

// Test: inheritedParamTypeKeepsWhatAPartiallyDocumentedOverrideWidensItsNativeTypeWith
// Requires PHP 8.3
namespace PsalmTest_method_signature_10 {
    final class D {}

    interface I {
        /** @param D|null $d */
        public function decide(?D $d = null): bool;
    }

    final class M implements I {
        /** @param bool $x */
        #[\Override]
        public function decide(bool|D|null $d = null, bool $x = false): bool {
            assertType('bool|D|null', $d);
            if (\is_bool($d)) {
                $x = $d;
            }
            return $x;
        }
    }

}

// Test: inheritedParamTypeKeepsWhatAnUndocumentedOverrideWidensItsNativeTypeWith
// Requires PHP 8.3
namespace PsalmTest_method_signature_11 {
    final class D {}

    interface I {
        /** @param D|null $d */
        public function decide(?D $d = null): bool;
    }

    final class M implements I {
        #[\Override]
        public function decide(bool|D|null $d = null): bool {
            assertType('bool|D|null', $d);
            return \is_bool($d);
        }
    }

}

// Test: inheritedParamTypeOfAnOverrideWidenedToMixedIsMixed
// Requires PHP 8.3
namespace PsalmTest_method_signature_12 {
    final class D {
        public function foo(): void {}
    }

    interface I {
        /** @param D|null $d */
        public function decide(?D $d = null): void;
    }

    final class M implements I {
        #[\Override]
        public function decide(mixed $d = null): void {
            assertType('mixed', $d);
            $d->foo();
        }
    }

}

// Test: inheritedParamTypeThatTheNativeTypeDoesNotContainIsNotApplied
// Requires PHP 8.3
namespace PsalmTest_method_signature_13 {
    class P {
        /** @param string $x */
        public function g($x, int $y): void {}
    }

    final class Q extends P {
        /** @param positive-int $y */
        #[\Override]
        public function g(int $x, int $y): void {
            assertType('int', $x);

        }
    }

}

// Test: unrelatedInterfacesDocumentingAParameterAlikeGiveTheOverrideTheirType
// Requires PHP 8.3
namespace PsalmTest_method_signature_14 {
    interface A {
        /** @param int $x */
        public function f($x): void;
    }

    interface B {
        /** @param int $x */
        public function f($x): void;
    }

    final class C implements A, B {
        /** @return void */
        #[\Override]
        public function f($x): void {
            assertType('int', $x);
        }
    }

}

// Test: implicitStringableWithoutReturnSignature
// Requires PHP 8.1
namespace PsalmTest_method_signature_15 {
    final class Text {
        public function __toString() {
            return "text";
        }
    }
    $text = (new Text())->__toString();

    assertType('string', $text);
}

// Test: untypedAmqpValueDoesNotRequireNativeReturnType
// Requires PHP 8.1
namespace PsalmTest_method_signature_16 {
    final class Value implements AMQPValue {
        /** @return string */
        public function toAmqpValue() {
            return "value";
        }
    }
    $value = (new Value())->toAmqpValue();

    assertType('string', $value);
}

// Test: tentativeReturnTypeWillChangeRemainsSupported
// Requires PHP 8.1
namespace PsalmTest_method_signature_17 {
    final class Value implements \JsonSerializable {
        /** @return int */
        #[\ReturnTypeWillChange]
        public function jsonSerialize() {
            return 1;
        }
    }
    $value = (new Value())->jsonSerialize();

    assertType('int', $value);
}

// Test: untypedJsonSerializableBeforeTentativeReturns
// Requires PHP 8.0
namespace PsalmTest_method_signature_18 {
    final class Value implements \JsonSerializable {
        /** @return int */
        public function jsonSerialize() {
            return 1;
        }
    }
    $value = (new Value())->jsonSerialize();

    assertType('int', $value);
}

// Test: explicitStringableWithoutReturnSignature
// Requires PHP 8.1
namespace PsalmTest_method_signature_19 {
    final class Text implements \Stringable {
        public function __toString() {
            return "text";
        }
    }
    $text = (new Text())->__toString();

    assertType('string', $text);
}

// Test: nativeToStringWithoutReturnSignatureIn80
// Requires PHP 8.0
namespace PsalmTest_method_signature_20 {
    final class E extends \Exception {
        public function __toString() { return "exception"; }
    }
    final class Failure extends \Error {
        public function __toString() { return "error"; }
    }
    /** @extends \ReflectionClass<object> */
    final class Reflection extends \ReflectionClass {
        public function __toString() { return "reflection"; }
    }
    final class ReflectionInterface implements \Reflector {
        public function __toString() { return "reflector"; }
    }
    $exception = (new E())->__toString();
    $error = (new Failure())->__toString();
    $reflection = (new Reflection(\stdClass::class))->__toString();
    $reflector = (new ReflectionInterface())->__toString();

    assertType('string', $exception);
    assertType('string', $error);
    assertType('string', $reflection);
    assertType('string', $reflector);
}

// Test: nativeToStringWithoutReturnSignatureIn84
// Requires PHP 8.4
namespace PsalmTest_method_signature_21 {
    final class E extends \Exception {
        public function __toString() { return "exception"; }
    }
    final class Failure extends \Error {
        public function __toString() { return "error"; }
    }
    /** @extends \ReflectionClass<object> */
    final class Reflection extends \ReflectionClass {
        public function __toString() { return "reflection"; }
    }
    final class ReflectionInterface implements \Reflector {
        public function __toString() { return "reflector"; }
    }
    $exception = (new E())->__toString();
    $error = (new Failure())->__toString();
    $reflection = (new Reflection(\stdClass::class))->__toString();
    $reflector = (new ReflectionInterface())->__toString();

    assertType('string', $exception);
    assertType('string', $error);
    assertType('string', $reflection);
    assertType('string', $reflector);
}

// Test: nativeToStringFromTraits
// Requires PHP 8.1
namespace PsalmTest_method_signature_22 {
    trait StringableTrait {
        public function __TOSTRING() { return "exception"; }
    }
    trait Renderer {
        public function render(): string { return "error"; }
    }
    final class E extends \Exception {
        use StringableTrait;
    }
    final class Failure extends \Error {
        use Renderer { render as __toString; }
    }
    $exception = (new E())->__toString();
    $error = (new Failure())->__toString();

    assertType('string', $exception);
    assertType('string', $error);
}

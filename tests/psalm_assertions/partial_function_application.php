<?php
// Source: Psalm PartialFunctionApplicationTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: PartialApplication:NamedFunction
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_1 {
    function add(int $a, int $b): int {
        return $a + $b;
    }
    $add_one = add(1, ?);
    $result = $add_one(2);

    assertType('Closure(int):int', $add_one);
    assertType('int', $result);
}

// Test: PartialApplication:NamedPlaceholdersKeepTheirOrder
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_2 {
    function format(int $a, string $b, float $c, bool $d = false): string {
        return "$a$b$c$d";
    }
    $closure = format(c: ?, a: ?, b: "b");

    assertType('Closure(float, int):string', $closure);
}

// Test: PartialApplication:VariadicPlaceholderKeepsTheRest
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_3 {
    function format(int $a, string $b, float $c, bool $d = false): string {
        return "$a$b$c$d";
    }
    $rest = format(1, ...);
    $named_and_rest = format(?, c: 1.5, ...);

    assertType('Closure(string, float, bool=):string', $rest);
    assertType('Closure(int, string, bool=):string', $named_and_rest);
}

// Test: PartialApplication:Thunk
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_4 {
    function add(int $a, int $b): int {
        return $a + $b;
    }
    $thunk = add(1, 2, ...);

    assertType('Closure():int', $thunk);
}

// Test: PartialApplication:VariadicFunction
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_5 {
    function sum(int $a, int $b = 0, float ...$rest): float {
        return $a + $b + array_sum($rest);
    }
    $keeps_variadic = sum(1, ...);
    $fills_variadic = sum(?, ?, ?, ?);
    $binds_variadic = sum(1, 2, 3.5, ...);

    assertType('Closure(int=, float...):float', $keeps_variadic);
    assertType('Closure(int, int, float, float):float', $fills_variadic); // SKIP: PHPantom gives `Closure(int, int=, float...): float`
    assertType('Closure(float...):float', $binds_variadic); // SKIP: PHPantom gives `Closure(): float`
}

// Test: PartialApplication:InstanceMethod
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_6 {
    class A {
        public function add(int $a, int $b): int {
            return $a + $b;
        }
    }
    $closure = (new A)->add(?, 2);

    assertType('Closure(int):int', $closure);
}

// Test: PartialApplication:StaticMethod
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_7 {
    class A {
        public static function make(int $a, string $b = ""): self {
            return new self();
        }
    }
    $closure = A::make(?);
    $object = $closure(1);

    assertType('Closure(int):A', $closure);
    assertType('A', $object);
}

// Test: PartialApplication:BoundArgumentSideEffectsAreKept
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_8 {
    function combine(int $a, int $b): int {
        return $a + $b;
    }
    $closure = combine($assigned = 1, ?);

    assertType('1', $assigned); // SKIP: PHPantom gives no type
    assertType('Closure(int):int', $closure);
}

// Test: PartialApplication:AssertionOfTheCalleeDoesNotNarrowBoundArguments
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_9 {
    /**
     * @psalm-assert int $x
     */
    function assertInt(mixed $x, int $other): void {}

    function f(mixed $x): void {
        $closure = assertInt($x, ?);
        assertType('mixed', $x);
    }

}

// Test: PartialApplication:ImpureCalleeDoesNotInvalidatePropertyNarrowing
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_10 {
    final class A {
        public ?int $prop = null;
        public function reset(int $a, int $b): void {
            $this->prop = null;
        }
    }
    function f(A $a): void {
        if ($a->prop === null) {
            return;
        }
        $closure = $a->reset(1, ?);
        $prop = $a->prop;
        assertType('int', $prop);
    }

}

// Test: PartialApplication:StaticReturnIsTheClassOfTheReceiver
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_11 {
    class P {
        public static function create(int $a): static {
            return new static();
        }
        public function me(int $a): static {
            return $this;
        }
    }
    final class Q extends P {}
    $static = Q::create(?);
    $method = (new Q())->me(?);

    assertType('Closure(int):Q', $static);
    assertType('Closure(int):Q', $method);
}

// Test: PartialApplication:StaticReturnOfANonFinalReceiver
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_12 {
    class P {
        public static function create(int $a): static {
            return new static();
        }
        public function me(int $a): static {
            return $this;
        }
        public function test(): void {
            $late = static::create(?);
            assertType('Closure(int):(P&static)', $late); // SKIP: PHPantom gives `Closure(int): static(P)`
            $self = self::create(?);
            assertType('Closure(int):(P&static)', $self); // SKIP: PHPantom gives `Closure(int): static(P)`
        }
    }
    /** @var P $p */;
    $method = $p->me(?);
    $named = P::create(?);

    assertType('Closure(int):P', $method);
    assertType('Closure(int):P', $named);
}

// Test: PartialApplication:SignatureOfFunctionsWithByReferenceParameters
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_13 {
    $sort = sort(?);
    $replace = str_replace('a', 'b', ?);
    $exists = array_key_exists(?, ['a' => 1]);

    assertType('Closure(array<array-key, mixed> &$_):bool', $sort); // SKIP: PHPantom gives `Closure(array &): true`
    assertType('Closure(array<array-key, float|int|string>|string):(array<array-key, string>|string)', $replace); // SKIP: PHPantom gives `Closure(string|array<string>): string`
    assertType('Closure(array-key):bool', $exists);
}

// Test: PartialApplication:AsABoundArgumentOfAnotherOne
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_14 {
    function add(int $a, int $b): int {
        return $a + $b;
    }
    $closure = add(add(1, ?)(2), ?);

    assertType('Closure(int):int', $closure);
}

// Test: PartialApplication:MagicMethodWithPseudoMethod
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_15 {
    /** @method int add(int $a, int $b) */
    final class M {
        public function __call(string $name, array $args): mixed {
            return 1;
        }
    }
    $closure = (new M())->add(1, ?);

    assertType('Closure(int):int', $closure);
}

// Test: PartialApplication:BoundPropertyOfAReferenceParameter
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_16 {
    final class P {
        public ?array $out = null;
    }
    function fill(int $n, ?array &$out, int $x): void {
        $out = [$n, $x];
    }
    $p = new P();
    $closure = fill(1, $p->out, ?);
    $out = $p->out;

    assertType('Closure(int):void', $closure);
    assertType('array<array-key, mixed>|null', $out); // SKIP: PHPantom gives `?array`
}

// Test: PartialApplication:BoundReferencesKeepTheirValue
// Requires PHP 8.6
namespace PsalmTest_partial_function_application_17 {
    /** @param-out int $x */
    function fill(mixed &$x, int $v): void {
        $x = $v;
    }
    final class H {
        public int|string $value = 'before';
        public static int|string $static = 'before';
    }
    function f(H $h): void {
        $items = ['k' => 'before'];
        $property = fill($h->value, ?);
        $static = fill(H::$static, ?);
        $element = fill($items['k'], ?);
        assertType('int|string', $h->value);
        assertType('int|string', H::$static);
        assertType('array{k: \'before\'|int}', $items); // SKIP: PHPantom gives `array{k: 'before'}`
    }

}

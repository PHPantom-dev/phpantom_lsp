<?php
// Source: Psalm ReferenceConstraintTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: paramOutChangeType
namespace PsalmTest_reference_constraint_1 {
    /**
     * @param-out int $s
     */
    function addFoo(?string &$s) : void {
        if ($s === null) {
            $s = 5;
            return;
        }
        $s = 4;
    }

    addFoo($a);

    assertType('4|5', $a);
}

// Test: paramOutReturn
namespace PsalmTest_reference_constraint_2 {
    /**
     * @param-out bool $s
     */
    function foo(?bool &$s) : void {
        $s = true;
    }

    $b = false;
    foo($b);

    // PHPantom narrows the `@param-out` type by what the callee's body writes.
    assertType('true', $b);
}

// Test: PHP80-paramOutChangeTypeWithNamedArgument
namespace PsalmTest_reference_constraint_3 {
    /**
     * @param-out int $s
     */
    function addFoo(bool $five = true, ?string &$s = null) : void {
        if ($five) {
            $s = 5;
            return;
        }
        $s = 4;
    }

    addFoo(s: $a);

    assertType('4|5', $a);
}

// Test: paramOutOfAByRefParamAfterTheArgumentThatBindsItsTemplate
// Requires PHP 8.0
namespace PsalmTest_reference_constraint_4 {
    /**
     * @template TFlags as int
     * @param TFlags $flags
     * @param-out (TFlags is 256 ? "M256" : "M0") $matches
     */
    function after(int $flags, mixed &$matches = []): void {}

    after(0, $m);

    assertType('\'M0\'', $m);
}

// Test: paramOutOnVariadicParam
namespace PsalmTest_reference_constraint_5 {
    /**
     * @param-out int ...$refs
     */
    function setAll(string &...$refs): void {
        foreach ($refs as &$ref) {
            $ref = 1;
        }
    }

    $a = "x";
    setAll($a);

    assertType('int', $a);
}

// Test: referenceToPropertyAcceptsItsDeclaredType
namespace PsalmTest_reference_constraint_6 {
    final class A {
        public int $i = 0;
        public ?int $n = 0;
        /** @var array{a: int} */
        public array $shape = ["a" => 1];
        /** @var array<string, int|null> */
        public array $map = [];
        public $untyped;
        public static int $s = 0;
    }

    $a = new A();
    $i = &$a->i;
    $i = 5;
    $n = &$a->n;
    $n = null;
    $shape_item = &$a->shape["a"];
    $shape_item = 2;
    $map_item = &$a->map["x"];
    $map_item = 3;
    $untyped = &$a->untyped;
    $untyped = "anything";
    $s = &A::$s;
    $s = 6;

    assertType('5', $i);
    assertType('2', $shape_item);
}

// Test: referenceToItemOfTypedArrayPropertyHasTheItemType
namespace PsalmTest_reference_constraint_7 {
    final class A {
        /** @var array<string, list<int>> */
        public array $map = [];
    }

    $a = new A();
    $key = str_repeat("a", rand(1, 2));
    $x = &$a->map[$key];

    assertType('list<int>', $x);
}

// Test: staticVariableThatIsNeverWrittenHasTheTypeOfItsInitializer
// Requires PHP 8.3
namespace PsalmTest_reference_constraint_8 {
    function make(): \stdClass {
        return new \stdClass;
    }

    function memoized(): \stdClass {
        static $value = make();
        assertType('stdClass', $value);

        return $value;
    }

    function readInAnArrowFunction(): int {
        static $base = 5;
        $add = fn(int $i): int => $i + $base;

        return $add(1);
    }

    final class Lazy {
        /** @param \Closure(): string $callable */
        public function __construct(private \Closure $callable) {}

        public function get(): string {
            static $value = ($this->callable)();
            assertType('string', $value);

            return $value;
        }
    }

}

// Test: referenceToPropertyHoldsItsDeclaredTypeAfterACallWritesIt
namespace PsalmTest_reference_constraint_9 {
    final class A {
        public ?int $n = null;
        public static ?int $s = null;

        public function resetN(): void {
            $this->n = null;
        }

        public static function resetS(): void {
            self::$s = null;
        }
    }

    $a = new A();
    $a->n = 5;
    $n = &$a->n;
    $a->resetN();

    A::$s = 5;
    $s = &A::$s;
    A::resetS();

    assertType('int|null', $n);
    assertType('int|null', $s); // SKIP: PHPantom gives `5`
}

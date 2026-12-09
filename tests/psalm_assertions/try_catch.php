<?php
// Source: Psalm TryCatchTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: tryCatchVar
namespace PsalmTest_try_catch_1 {
    try {
        $worked = true;
    }
    catch (\Exception $e) {
        $worked = false;
    }

    assertType('bool', $worked);
}

// Test: propertyFetchedInTryKeepsItsTypeAfterIt
// Requires PHP 8.1
namespace PsalmTest_try_catch_2 {
    final class Entity {
        public function __construct(public string $id) {}
    }

    function foo(Entity $entity): string {
        try {
            echo $entity->id;
        } catch (\Exception) {
        }

        assertType('string', $entity->id);

        return "x" . $entity->id;
    }

}

// Test: variableAssignedInSeveralCatchesOfATryThatAlwaysThrows
// Requires PHP 8.0
namespace PsalmTest_try_catch_3 {
    try {
        if (rand(0, 1)) {
            throw new \InvalidArgumentException();
        } else {
            throw new \RuntimeException();
        }
    } catch (\InvalidArgumentException) {
        $foo = false;
    } catch (\RuntimeException) {
        $foo = true;
    }

    assertType('bool', $foo);
}

// Test: variableAssignedInFinallyHasThatType
// Requires PHP 8.0
namespace PsalmTest_try_catch_4 {
    try {
        $value = 1;
    } catch (\Throwable) {
        $value = "a";
    } finally {
        $value = 2.5;
    }

    // Psalm says `float`. PHPantom is more precise: it keeps the literal.
    assertType('2.5', $value);
}

// Test: variableAssignedInAConditionOfAFinallyBlockDoesNotKeepTheTypeBeforeTheTry
// Requires PHP 8.0
namespace PsalmTest_try_catch_5 {
    function g(): void {}

    function f(): int {
        $t = null;

        try {
            $t = 1;
            g();
        } finally {
            if (rand(0, 1)) {
                $t = 2;
            }
        }

        assertType('1|2', $t);

        return $t;
    }

}

// Test: variableAssignedInAConditionOfAFinallyBlockAfterACatchHasTheTypesOfTheTryAndTheCatch
// Requires PHP 8.0
namespace PsalmTest_try_catch_6 {
    function g(): void {}

    function f(): string {
        $s = null;

        try {
            $s = "a";
            g();
        } catch (\Exception $e) {
            $s = "b";
        } finally {
            if (rand(0, 1)) {
                $s = "c";
            }
        }

        assertType('\'a\'|\'b\'|\'c\'', $s);

        return $s;
    }

}

// Test: variableAssignedInAConditionOfAFinallyBlockWithAReturnInTheTryHasNoNull
// Requires PHP 8.0
namespace PsalmTest_try_catch_7 {
    function g(): void {}

    function f(): int {
        $t = 0;

        try {
            if (rand(0, 1)) {
                return 5;
            }

            $t = 1;
            g();
        } finally {
            if (rand(0, 1)) {
                $t = 2;
            }
        }

        assertType('1|2', $t);

        return $t + 1;
    }

}

// Test: variableAssignedInAConditionOfAFinallyBlockKeepsTheAssignedTypeAfterTheTry
namespace PsalmTest_try_catch_8 {
    function g(): void {}

    function inAnIf(): void {
        $t = null;
        try {
            g();
        } finally {
            if (rand(0, 1)) {
                $t = new \Exception();
            }
        }
        assertType('Exception|null', $t);
    }

    function inACatchOfANestedTry(): void {
        $t = null;
        try {
            g();
        } finally {
            try {
                g();
            } catch (\Throwable $e) {
                $t = $e;
            }
        }
        assertType('Throwable|null', $t);
    }

    function inALoop(): void {
        $t = null;
        try {
            g();
        } finally {
            foreach ([1, 2] as $i) {
                if ($i > rand(0, 3)) {
                    $t = $i;
                }
            }
        }
        assertType('1|2|null', $t);
    }

    function inAClosure(): void {
        $t = null;
        $f = function () use (&$t): void {
            try {
                g();
            } finally {
                if (rand(0, 1)) {
                    $t = new \Exception();
                }
            }
        };
        $f();
        assertType('Exception|null', $t);
    }

}

// Test: staticCallInAConditionOfAFinallyBlockHasTheTypeOfTheStateAfterTheTry
// Requires PHP 8.0
namespace PsalmTest_try_catch_9 {
    final class A {
        /** @return ($arg is int ? 1 : 2) */
        public static function digit(int|string $arg): int {
            return is_int($arg) ? 1 : 2;
        }
    }

    final class B {
        /** @return 3 */
        public static function digit(int|string $_arg): int {
            return 3;
        }
    }

    function staticCall(bool $fail): void {
        $arg = 1;
        $result = 0;
        try {
            if ($fail) {
                throw new \RuntimeException();
            }
            $arg = "hi";
        } finally {
            if (rand(0, 1)) {
                $result = A::digit($arg);
            }
        }
        assertType('0|2', $result);
    }

    /** @param class-string<A>|class-string<B> $class */
    function staticCallOnSeveralClasses(bool $fail, string $class): void {
        $arg = 1;
        $result = 0;
        try {
            if ($fail) {
                throw new \RuntimeException();
            }
            $arg = "hi";
        } finally {
            if (rand(0, 1)) {
                $result = $class::digit($arg);
            }
        }
        assertType('0|2|3', $result); // SKIP: PHPantom gives `int`
    }

}

// Test: variableAssignedUnconditionallyInAFinallyBlockHasTheAssignedTypeAfterTheTry
namespace PsalmTest_try_catch_10 {
    function g(): void {}

    function f(): void {
        $t = null;
        try {
            g();
        } finally {
            $t = 1;
        }
        assertType('1', $t);
    }

}

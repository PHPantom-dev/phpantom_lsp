<?php
// Source: Psalm AssertAnnotationTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: assertingTheClassWithNarrowerTypeArgumentsNarrowsThemInsteadOfIntersecting
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_1 {
    /** @template T of object */
    interface Foo {
        /**
         * @template TCheck
         * @param TCheck $type
         * @psalm-assert-if-true Foo<TCheck> $this
         */
        public function supports(object $type): bool;
    }

    /** @var Foo<object> $f */
    $f = null;
    $narrowed = null;

    if ($f->supports(new \stdClass())) {
        $narrowed = $f;
    }

    assertType('Foo<stdClass>|null', $narrowed);
}

// Test: assertingIfFalseTheClassWithNarrowerTypeArgumentsNarrowsThemInTheFalseBranch
namespace PsalmTest_assert_annotation_2 {
    /** @template T */
    interface I {}

    /** @psalm-assert-if-false I<int> $i */
    function isNotInt(I $i): bool { return false; }

    /** @var I<int|string> $a */
    $a = null;

    if (!isNotInt($a)) {
        $false_branch = $a;
    } else {
        $true_branch = $a;
    }

    assertType('I<int>', $false_branch);
    assertType('I<int|string>', $true_branch);
}

// Test: negatedIterableIntersectionKeepsWhatMayNotBeCountable
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_3 {
    /** @psalm-assert-if-true iterable&\Countable $x */
    function isCountable(mixed $x): bool {
        return is_iterable($x) && $x instanceof \Countable;
    }

    function t(): \Traversable { return new \ArrayIterator([]); }
    /** @return iterable|int */
    function i() { return 1; }

    $t = t();
    if (isCountable($t)) {
        throw new \Exception();
    }
    $i = i();
    if (isCountable($i)) {
        throw new \Exception();
    }

    assertType('Traversable<mixed, mixed>', $t); // SKIP: PHPantom gives `Traversable`
    assertType('int|iterable<mixed, mixed>', $i);
}

// Test: negatedIterableIntersectionKeepsAnArray
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_4 {
    /** @psalm-assert-if-true iterable&\Countable $x */
    function isCountable(mixed $x): bool {
        return is_iterable($x) && $x instanceof \Countable;
    }

    /** @return array<int> */
    function a(): array { return []; }

    $a = a();
    if (isCountable($a)) {
        throw new \Exception();
    }

    assertType('array<array-key, int>', $a);
}

// Test: assertShapeWhoseRestFitsNoValueOfTheArrayDropsTheRest
namespace PsalmTest_assert_annotation_5 {
    /**
     * @param mixed $v
     * @psalm-assert-if-true array{a: int, ...<string, bool>} $v
     */
    function isABoolRest($v): bool {
        return true;
    }

    /** @param non-empty-array<string, int|string> $a */
    function h(array $a): array {
        if (isABoolRest($a)) {
            assertType('array{a: int}', $a);
        }

        return $a;
    }

}

// Test: assertionOfABuiltinThatReturnsZeroIsNotNegatedWhenItReturnsFalse
namespace PsalmTest_assert_annotation_6 {
    function f(string $a, string $b): void {
        if (strpos($a, 'x') === false) {
            assertType('string', $a);
        }

        if (false === stripos($b, 'x')) {
            assertType('string', $b);
        }
    }

}

// Test: negatedArrayAssertionKeepsTheExistingArrayType
namespace PsalmTest_assert_annotation_7 {
    /**
     * @param mixed $value
     * @psalm-assert-if-true array<string, string> $value
     */
    function isStringMap($value): bool {
        return true;
    }

    /**
     * @param mixed $value
     * @psalm-assert-if-true array{name: string} $value
     */
    function isNamed($value): bool {
        return true;
    }

    /** @param list<int> $numbers */
    function withMap(array $numbers): void {
        if (!isStringMap($numbers)) {
            assertType('list<int>', $numbers);
        }
    }

    /** @param list<int> $numbers */
    function withShape(array $numbers): void {
        if (!isNamed($numbers)) {
            assertType('list<int>', $numbers);
        }
    }

}

// Test: assertIfTrueAndIfFalseOfAUnionTypeKeepEveryMember
// Requires PHP 8.1
namespace PsalmTest_assert_annotation_8 {
    /**
     * @psalm-assert-if-true int|string $value
     */
    function isIntOrString(mixed $value): bool {
        return is_int($value) || is_string($value);
    }

    /**
     * @psalm-assert-if-false int|string $value
     */
    function isNotIntOrString(mixed $value): bool {
        return !is_int($value) && !is_string($value);
    }

    function test(mixed $a, int|string|null $b, mixed $c): void {
        if (isIntOrString($a)) {
            assertType('int|string', $a);
        }

        if (isIntOrString($b)) {
            assertType('int|string', $b);
        } else {
            assertType('null', $b);
        }

        if (isNotIntOrString($c)) {
            return;
        }

        assertType('int|string', $c);
    }

}

// Test: assertIfTrueAndFalseKeepEveryAlternativeOfAUnion
namespace PsalmTest_assert_annotation_9 {
    /** @psalm-assert-if-true 'a'|'b' $x */
    function isAOrB(string $x): bool {
        return $x === "a" || $x === "b";
    }

    /** @psalm-assert-if-false 'a'|'b' $x */
    function isNotAOrB(string $x): bool {
        return $x !== "a" && $x !== "b";
    }

    /** @var string $s */
    $s = "";
    /** @var string $t */
    $t = "";

    $ifTrue = isAOrB($s) ? $s : null;
    $ifFalse = isNotAOrB($t) ? null : $t;

    assertType('\'a\'|\'b\'|null', $ifTrue);
    assertType('\'a\'|\'b\'|null', $ifFalse);
}

// Test: assertIfTrueUnionDoesNotIntersectUnrelatedFinalClasses
namespace PsalmTest_assert_annotation_10 {
    interface ToOneAssociation {}
    interface OneToOneAssociation extends ToOneAssociation {}

    abstract class Association {
        /**
         * @psalm-assert-if-true OwningSide $this
         * @psalm-assert-if-false InverseSide $this
         */
        final public function isOwningSide(): bool {
            return $this instanceof OwningSide;
        }

        /** @psalm-assert-if-true ToOneAssociation $this */
        final public function isToOne(): bool {
            return $this instanceof ToOneAssociation;
        }

        /** @psalm-assert-if-true OneToOneOwningSide|ManyToOneAssociation $this */
        final public function isToOneOwningSide(): bool {
            return $this->isToOne() && $this->isOwningSide();
        }

        /** @psalm-assert-if-true OneToOneAssociation $this */
        final public function isOneToOne(): bool {
            return $this instanceof OneToOneAssociation;
        }
    }

    abstract class OwningSide extends Association {}
    abstract class InverseSide extends Association {}
    abstract class ToOneOwningSide extends OwningSide implements ToOneAssociation {}
    final class ManyToOneAssociation extends ToOneOwningSide {}
    final class OneToOneOwningSide extends ToOneOwningSide implements OneToOneAssociation {}
    final class OneToOneInverseSide extends InverseSide implements OneToOneAssociation {}
    final class ManyToManyOwningSide extends OwningSide {}

    /** @var ManyToOneAssociation|OneToOneOwningSide|OneToOneInverseSide|ManyToManyOwningSide $assoc */
    $assoc = null;

    if ($assoc->isToOne()) {
        assertType('ManyToOneAssociation|OneToOneInverseSide|OneToOneOwningSide', $assoc);

        if ($assoc->isOwningSide()) {
            assert($assoc->isToOneOwningSide());
            assertType('ManyToOneAssociation|OneToOneOwningSide', $assoc);

            if ($assoc->isOneToOne()) {
                assertType('OneToOneOwningSide', $assoc);
            }
        }
    }

}

// Test: assertIfTrueAndFalseKeepEveryAlternativeOfAUnionOnAProperty
namespace PsalmTest_assert_annotation_11 {
    final class Foo {
        public string $bar = "";

        /** @psalm-assert-if-true 'a'|'b' $this->bar */
        public function hasAOrB(): bool {
            return $this->bar === "a" || $this->bar === "b";
        }

        /** @psalm-assert-if-false 'a'|'b' $this->bar */
        public function hasNotAOrB(): bool {
            return $this->bar !== "a" && $this->bar !== "b";
        }
    }

    /** @psalm-assert-if-true 'a'|'b' $foo->bar */
    function fooHasAOrB(Foo $foo): bool {
        return $foo->hasAOrB();
    }

    /** @psalm-assert-if-false 'a'|'b' $foo->bar */
    function fooHasNotAOrB(Foo $foo): bool {
        return $foo->hasNotAOrB();
    }

    $one = new Foo();
    $two = new Foo();
    $three = new Foo();
    $four = new Foo();

    $viaThisTrue = $one->hasAOrB() ? $one->bar : null;
    $viaThisFalse = $two->hasNotAOrB() ? null : $two->bar;
    $viaArgumentTrue = fooHasAOrB($three) ? $three->bar : null;
    $viaArgumentFalse = fooHasNotAOrB($four) ? null : $four->bar;

    assertType('\'a\'|\'b\'|null', $viaThisTrue);
    assertType('\'a\'|\'b\'|null', $viaThisFalse);
    assertType('\'a\'|\'b\'|null', $viaArgumentTrue);
    assertType('\'a\'|\'b\'|null', $viaArgumentFalse);
}

// Test: assertArrayKeyExistsWithNamedArgumentsNarrowsTheArrayOfItsParameter
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_12 {
    /**
     * @param array{k?: int} $target
     * @param array{k?: int} $other
     * @psalm-assert array-key-exists $target[$key]
     */
    function check(string $key, array $target, array $other): void {}

    /**
     * @param array{k?: int} $target
     * @param array{k?: int} $other
     * @psalm-assert-if-true array-key-exists $target[$key]
     */
    function has(string $key, array $target, array $other): bool {
        return array_key_exists($key, $target);
    }

    /**
     * @param array{k?: int} $a
     * @param array{k?: int} $b
     */
    function viaAssert(array $a, array $b): void {
        check(key: "k", other: $b, target: $a);
        assertType('array{k: int}', $a); // SKIP: PHPantom gives `array{k?: int}`
        assertType('array{k?: int}', $b);
    }

    /**
     * @param array{k?: int} $a
     * @param array{k?: int} $b
     */
    function viaAssertIfTrue(array $a, array $b): void {
        if (has(key: "k", other: $b, target: $a)) {
            assertType('array{k: int}', $a); // SKIP: PHPantom gives `array{k?: int}`
            assertType('array{k?: int}', $b);
        }
    }

}

// Test: assertionsWithNamedArgumentsAreAboutTheArgumentOfTheirParameter
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_13 {
    /** @psalm-assert int $target */
    function assertInt(mixed $other, mixed $target): void {}

    /** @psalm-assert-if-true int $target */
    function isInt(mixed $other, mixed $target): bool {
        return is_int($target);
    }

    /** @psalm-assert-if-false int $target */
    function isNotInt(mixed $other, mixed $target): bool {
        return !is_int($target);
    }

    final class Asserts {
        /** @psalm-assert int $target */
        public function assertInt(mixed $other, mixed $target): void {}

        /** @psalm-assert int $target */
        public static function assertIntStatic(mixed $other, mixed $target): void {}
    }

    final class AssertingConstructor {
        /** @psalm-assert int $target */
        public function __construct(mixed $other, mixed $target) {}
    }

    function viaFunction(mixed $a, mixed $b): void {
        assertInt(target: $a, other: $b);
        assertType('int', $a);
        assertType('mixed', $b);
    }

    function viaIfTrue(mixed $a, mixed $b): void {
        if (isInt(target: $a, other: $b)) {
            assertType('int', $a);
            assertType('mixed', $b);
        }
    }

    function viaIfFalse(mixed $a, mixed $b): void {
        if (!isNotInt(target: $a, other: $b)) {
            assertType('int', $a);
            assertType('mixed', $b);
        }
    }

    function viaMethod(Asserts $asserts, mixed $a, mixed $b): void {
        $asserts->assertInt(target: $a, other: $b);
        assertType('int', $a);
        assertType('mixed', $b);
    }

    function viaStaticMethod(mixed $a, mixed $b): void {
        Asserts::assertIntStatic(target: $a, other: $b);
        assertType('int', $a);
        assertType('mixed', $b);
    }

    function viaConstructor(mixed $a, mixed $b): void {
        new AssertingConstructor(target: $a, other: $b);
        assertType('int', $a); // SKIP: PHPantom gives `mixed`
        assertType('mixed', $b);
    }

    function positionalAfterNamed(mixed $a, mixed $b): void {
        assertInt($b, target: $a);
        assertType('int', $a);
        assertType('mixed', $b);
    }

}

// Test: assertionOnAParameterANamedArgumentSkipsIsNotApplied
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_14 {
    /** @psalm-assert int $first */
    function assertFirst(mixed $first = 0, mixed $second = null): void {}

    function skipped(mixed $b): void {
        assertFirst(second: $b);
        assertType('mixed', $b);
    }

}

// Test: propertyAssertionsWithNamedArgumentsAreAboutTheArgumentOfTheirParameter
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_15 {
    final class User {
        public ?string $name = null;
    }

    /** @psalm-assert !null $target->name */
    function assertNamed(int $min, User $target): void {
        if ($target->name === null || strlen($target->name) < $min) {
            throw new \InvalidArgumentException();
        }
    }

    /** @psalm-assert-if-true !null $target->name */
    function isNamed(User $other, User $target): bool {
        return $target->name !== null && $other->name === null;
    }

    /** @psalm-assert-if-false !null $target->name */
    function isAnonymous(User $other, User $target): bool {
        return $target->name === null || $other->name !== null;
    }

    final class Asserts {
        /** @psalm-assert-if-true !null $target->name */
        public function isNamed(User $other, User $target): bool {
            return $target->name !== null && $other->name === null;
        }

        /** @psalm-assert-if-true !null $target->name */
        public static function isNamedStatic(User $other, User $target): bool {
            return $target->name !== null && $other->name === null;
        }
    }

    final class AssertingConstructor {
        /** @psalm-assert !null $target->name */
        public function __construct(int $min, User $target) {
            if ($target->name === null || strlen($target->name) < $min) {
                throw new \InvalidArgumentException();
            }
        }
    }

    function viaFunction(User $a, int $n): void {
        assertNamed(target: $a, min: $n);
        assertType('string', $a->name);
    }

    function viaIfTrue(User $a, User $b): void {
        if (isNamed(target: $a, other: $b)) {
            assertType('string', $a->name);
        }
    }

    function viaIfFalse(User $a, User $b): void {
        if (!isAnonymous(target: $a, other: $b)) {
            assertType('string', $a->name);
        }
    }

    function viaMethod(Asserts $asserts, User $a, User $b): void {
        if ($asserts->isNamed(target: $a, other: $b)) {
            assertType('string', $a->name);
        }
    }

    function viaStaticMethod(User $a, User $b): void {
        if (Asserts::isNamedStatic(target: $a, other: $b)) {
            assertType('string', $a->name);
        }
    }

    function viaConstructor(User $a, int $n): void {
        new AssertingConstructor(target: $a, min: $n);
        assertType('string', $a->name); // SKIP: PHPantom gives `?string`
    }

    function positionalAfterNamed(User $a, User $b): void {
        if (isNamed($b, target: $a)) {
            assertType('string', $a->name);
        }
    }

}

// Test: staticInAnAssertionOfAStaticCallIsTheClassItNames
namespace PsalmTest_assert_annotation_16 {
    abstract class Model {
        /** @psalm-assert-if-true static $x */
        public static function is(object $x): bool {
            return $x instanceof static;
        }

        /** @psalm-assert-if-false static $x */
        public static function isNot(object $x): bool {
            return !$x instanceof static;
        }

        /** @psalm-assert static $x */
        public static function mustBe(object $x): void {
            if (!$x instanceof static) {
                throw new \Exception();
            }
        }
    }

    final class User extends Model {
        public string $name = "";
    }

    function ifTrue(object $o): string {
        if (User::is($o)) {
            assertType('User', $o);
            return $o->name;
        }

        return "";
    }

    function ifFalse(object $o): string {
        if (User::isNot($o)) {
            return "";
        }

        assertType('User', $o);
        return $o->name;
    }

    function always(object $o): string {
        User::mustBe($o);
        assertType('User', $o);
        return $o->name;
    }

}

// Test: staticInAnAssertOfAnInstanceCallIsTheTypeOfTheObject
namespace PsalmTest_assert_annotation_17 {
    abstract class Model {
        /** @psalm-assert static $x */
        public function mustBe(object $x): void {
            if (!$x instanceof static) {
                throw new \Exception();
            }
        }

        public function onThis(object $o): void {
            $this->mustBe($o);
            assertType('Model&static', $o); // SKIP: PHPantom gives `Model`
        }
    }

    final class User extends Model {}

    function onAFinalClass(User $u, object $o): void {
        $u->mustBe($o);
        assertType('User', $o);
    }

    function onAnAbstractClass(Model $m, object $o): void {
        $m->mustBe($o);
        assertType('Model&static', $o); // SKIP: PHPantom gives `Model`
    }

}

// Test: negatedAssertIfTrueOfALiteralStringKeepsTheString
// Requires PHP 8.1
namespace PsalmTest_assert_annotation_18 {
    /** @psalm-assert-if-true literal-string $s */
    function isKnown(mixed $s): bool {
        return in_array($s, ["a", "b"], true);
    }

    function check(string $s): void {
        if (isKnown($s)) {

            return;
        }

        assertType('string', $s);
    }

}

// Test: negatedAssertIfTrueOfALowercaseStringKeepsTheString
// Requires PHP 8.1
namespace PsalmTest_assert_annotation_19 {
    /** @psalm-assert-if-true lowercase-string $s */
    function isLower(mixed $s): bool {
        return is_string($s) && $s === strtolower($s);
    }

    function check(string $s): void {
        if (isLower($s)) {

            return;
        }

        assertType('string', $s);
    }

}

// Test: assertKeyOfAClassConstantNarrowsToItsKeys
namespace PsalmTest_assert_annotation_20 {
    final class OwnerTypes {
        public const ALLOWED = ["organization" => true, "prof" => true];
    }

    /** @psalm-assert key-of<OwnerTypes::ALLOWED> $type */
    function assertOwnerType(string $type): void {
        if (!array_key_exists($type, OwnerTypes::ALLOWED)) {
            throw new \InvalidArgumentException("unknown owner type");
        }
    }

    function getOwnerType(): string {
        return "";
    }

    $type = getOwnerType();
    assertOwnerType($type);

    assertType('\'organization\'|\'prof\'', $type);
}

// Test: assertTemplateBoundToAUnionNarrowsToIt
namespace PsalmTest_assert_annotation_21 {
    /**
     * @template T of string
     * @param T $expected
     * @psalm-assert T $actual
     */
    function assertSame(string $expected, string $actual): void {}

    /** @var "a"|"b" $expected */
    $expected = rand(0, 1) ? "a" : "b";
    function getActual(): string {
        return "";
    }

    $actual = getActual();
    assertSame($expected, $actual);

    assertType('\'a\'|\'b\'', $actual);
}

// Test: assertKeyOfAClassConstantOnAPropertyNotFetchedYetNarrowsToItsKeys
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_22 {
    final class OwnerTypes {
        public const ALLOWED = ["organization" => true, "prof" => true];
    }

    final class Owner {
        public function __construct(public string $type) {}

        /** @psalm-assert key-of<OwnerTypes::ALLOWED> $this->type */
        public function assertKnownType(): void {
            if (!array_key_exists($this->type, OwnerTypes::ALLOWED)) {
                throw new \InvalidArgumentException("unknown owner type");
            }
        }
    }

    function ownerType(Owner $owner): void {
        $owner->assertKnownType();
        assertType('\'organization\'|\'prof\'', $owner->type);
    }

}

// Test: assertAllStrings
namespace PsalmTest_assert_annotation_23 {
    /**
     * @psalm-assert iterable<mixed,string> $i
     *
     * @param iterable<mixed,mixed> $i
     */
    function assertAllStrings(iterable $i): void {
        /** @psalm-suppress MixedAssignment */
        foreach ($i as $s) {
            if (!is_string($s)) {
                throw new \UnexpectedValueException("");
            }
        }
    }

    function getArray(): array {
        return [];
    }

    function getIterable(): iterable {
        return [];
    }

    $array = getArray();
    assertAllStrings($array);

    $iterable = getIterable();
    assertAllStrings($iterable);

    assertType('array<array-key, string>', $array);
    assertType('iterable<mixed, string>', $iterable);
}

// Test: assertIfTrueAndAssertIfFalseOnSameVariable
namespace PsalmTest_assert_annotation_24 {
    /**
     * @psalm-assert-if-true string $s
     * @psalm-assert-if-false null $s
     */
    function isString(?string $s): bool {
        return $s !== null;
    }

    $s = rand(0, 1) ? "a" : null;

    if (isString($s)) {
        $a = $s;
        $b = null;
    } else {
        $a = "";
        $b = $s;
    }

    // Psalm says `string`. PHPantom is more precise: it keeps the literal.
    assertType('"a"|""', $a);
    assertType('null', $b);
}

// Test: severalAssertIfFalse
namespace PsalmTest_assert_annotation_25 {
    /**
     * @psalm-assert-if-false null $a
     * @psalm-assert-if-false null $b
     */
    function anySet(?int $a, ?int $b): bool {
        return $a !== null || $b !== null;
    }

    $a = rand(0, 1) ? 1 : null;
    $b = rand(0, 1) ? 1 : null;

    if (anySet($a, $b)) {
        $set = [$a, $b];
        $unset = [null, null];
    } else {
        $set = [1, 1];
        $unset = [$a, $b];
    }

    assertType('list{1|null, 1|null}', $set);
    assertType('list{null, null}', $unset);
}

// Test: assertOnGenericMethodResolvesClassTemplate
namespace PsalmTest_assert_annotation_26 {
    final class Item {}

    /**
     * @psalm-immutable
     * @template T
     */
    final class Box {
        /** @return T|null */
        public function first() { throw new \LogicException(); }

        /** @psalm-assert-if-false null $this->first() */
        public function isNotEmpty(): bool { return true; }
    }

    /** @param Box<Item> $box */
    function check(Box $box): void {
        if ($box->isNotEmpty()) {
            $x = $box->first();
            assertType('Item', $x);
        }
    }

}

// Test: assertOnConditionalReturnResolvesLikeCallWithoutArguments
namespace PsalmTest_assert_annotation_27 {
    final class Item {}

    /**
     * @psalm-immutable
     * @template T
     */
    final class Box {
        /**
         * @template D
         * @param D|(\Closure(): D)|null $default
         * @return ($default is \Closure ? D : (D|T))
         */
        public function first($default = null) { throw new \LogicException(); }

        /** @psalm-assert-if-false null $this->first() */
        public function isNotEmpty(): bool { return true; }
    }

    /** @param Box<Item> $box */
    function check(Box $box): void {
        if ($box->isNotEmpty()) {
            $x = $box->first();
            assertType('Item', $x); // SKIP: PHPantom gives `mixed~null`
        } else {
            $y = $box->first();
            assertType('null', $y);
        }
    }

}

// Test: memoizedCallWithUnboundMethodTemplateResolvesClassTemplate
namespace PsalmTest_assert_annotation_28 {
    final class Item {}

    /**
     * @psalm-immutable
     * @template T
     */
    class Box {
        /**
         * @template U
         * @return T|null
         */
        public function first() { throw new \LogicException(); }

        /** @return T */
        public function firstOrFail() {
            if ($this->first() === null) {
                throw new \LogicException();
            }
            $x = $this->first();
            assertType('T', $x); // SKIP: PHPantom gives `T|null`
            return $x;
        }

        /** @psalm-assert-if-false null $this->first() */
        public function isNotEmpty(): bool { return true; }
    }

    /**
     * @psalm-immutable
     * @template V
     * @extends Box<list<V>>
     */
    final class ListBox extends Box {}

    /** @param Box<Item> $box */
    function check(Box $box): void {
        if ($box->first() === null) {
            throw new \LogicException();
        }
        $x = $box->first();
        assertType('Item', $x);
    }

    /** @param ListBox<Item> $box */
    function checkInherited(ListBox $box): void {
        if ($box->first() === null) {
            throw new \LogicException();
        }
        $x = $box->first();
        assertType('list<Item>', $x);
    }

    /** @param Box<Item> $box */
    function checkAsserted(Box $box): void {
        if ($box->isNotEmpty()) {
            $x = $box->first();
            assertType('Item', $x);
        }
    }

}

// Test: memoizedCallBindsUnboundMethodTemplateToNever
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_29 {
    final class Item {}

    /**
     * @psalm-immutable
     * @template T
     */
    final class Box {
        /** @param T $item */
        public function __construct(public mixed $item) {}

        /**
         * @template U
         * @return T|U|null
         */
        public function first() { throw new \LogicException(); }
    }

    $box = new Box(new Item());
    if ($box->first() === null) {
        throw new \LogicException();
    }
    $x = $box->first();

    assertType('Item', $x);
}

// Test: assertionOnPropertyReturnedByMethod
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_30 {
    class a {
        public ?int $id = null;
        /**
         * @psalm-mutation-free
         *
         * @psalm-assert-if-true !null $this->id
         */
        public function isExists(): bool {
            return $this->id !== null;
        }
    }

    class b {
        public ?int $id = null;
        public function __construct(private a $a) {
            if ($this->getA()->isExists()) {
                assertType('?int', $this->id);
            }
        }
        public function getA(): a { return $this->a; }
    }

}

// Test: assertOnPropertyValue
namespace PsalmTest_assert_annotation_31 {
    class Foo {
        public array $foo = [];
    };


    /** @psalm-assert array{a:1} $o->foo */
    function change(Foo $o): void
    {
        $o->foo = ["a" => 1];
    }
    $o = new Foo;
    change($o);

    assertType('array{a: 1}', $o->foo);
}

// Test: assertStringIsNonEmptyString
namespace PsalmTest_assert_annotation_32 {
    /** @var string $str */;
    /** @var string|int $stringOrInt */;

    if (isNonEmptyString($str)) {

    } else {
        assertType('string', $str);
    }

    if (isNonEmptyString($stringOrInt)) {

    } else {
        assertType('string|int', $stringOrInt);
    }

    /**
     * @param mixed $_str
     * @psalm-assert-if-true non-empty-string $_str
     */
    function isNonEmptyString($_str): bool
    {
        return true;
    }

}

// Test: assertStringIsNonEmptyStringInNamespace
namespace X {
    /** @var string $str */;
    /** @var string|int $stringOrInt */;

    if (isNonEmptyString($str)) {

    } else {
        assertType('string', $str);
    }

    if (isNonEmptyString($stringOrInt)) {

    } else {
        assertType('string|int', $stringOrInt);
    }

    /**
     * @param mixed $_str
     * @psalm-assert-if-true non-empty-string $_str
     */
    function isNonEmptyString($_str): bool
    {
        return true;
    }

}

// Test: assertObjectWithClosedInheritance
namespace PsalmTest_assert_annotation_33 {
    /**
     * @psalm-inheritors FirstChoice|SecondChoice|ThirdChoice
     */
    interface Choice
    {
    }

    final class FirstChoice implements Choice
    {
    }

    final class SecondChoice implements Choice
    {
    }

    final class ThirdChoice implements Choice
    {
    }

    /**
     * @psalm-assert-if-true FirstChoice $choice
     */
    function isFirstChoice(Choice $choice): bool
    {
        return $choice instanceof FirstChoice;
    }

    /**
     * @psalm-assert-if-true SecondChoice $choice
     */
    function isSecondChoice(Choice $choice): bool
    {
        return $choice instanceof SecondChoice;
    }

    function testFirstChoice(Choice $choice): void
    {
        if (isFirstChoice($choice)) {
            assertType('FirstChoice', $choice);
        } else {
            assertType('SecondChoice|ThirdChoice', $choice); // SKIP: PHPantom gives `Choice`
        }
    }

    function testFirstAndSecondChoice(Choice $choice): void
    {
        if (isFirstChoice($choice)) {
            assertType('FirstChoice', $choice);
        } elseif (isSecondChoice($choice)) {
            assertType('SecondChoice', $choice);
        } else {
            assertType('ThirdChoice', $choice); // SKIP: PHPantom gives `Choice`
        }
    }

}

// Test: assertFromInheritedDocBlock
// Requires PHP 8.1
namespace Namespace1 {

    /** @template InstanceType */
    interface PluginManagerInterface
    {
        /** @psalm-assert InstanceType $value */
        public function validate(mixed $value): void;
    }

    /**
     * @template InstanceType
     * @template-implements PluginManagerInterface<InstanceType>
     */
    abstract class AbstractPluginManager implements PluginManagerInterface
    {
    }

    /**
     * @template InstanceType of object
     * @template-extends AbstractPluginManager<InstanceType>
     */
    abstract class AbstractSingleInstancePluginManager extends AbstractPluginManager
    {
        public function validate(mixed $value): void
        {
        }
    }
}

namespace Namespace2 {
    use InvalidArgumentException;use Namespace1\AbstractSingleInstancePluginManager;
    use Namespace1\AbstractPluginManager;
    use stdClass;

    /** @template-extends AbstractSingleInstancePluginManager<stdClass> */
    final class Qoo extends AbstractSingleInstancePluginManager
    {
    }

    /** @template-extends AbstractPluginManager<callable> */
    final class Ooq extends AbstractPluginManager
    {
        public function validate(mixed $value): void
        {
        }
    }
}

namespace {
    $baz = new \Namespace2\Qoo();

    /** @var mixed $object */
    $object = null;
    $baz->validate($object);

    $ooq = new \Namespace2\Ooq();
    /** @var mixed $callable */
    $callable = null;
    $ooq->validate($callable);
}

namespace {
    assertType('stdClass', $object);
    assertType('callable', $callable);
}

// Test: callAssertingSeveralArgumentsIsNotRedundantIfOneOfThemChangesAType
// Requires PHP 8.1
namespace PsalmTest_assert_annotation_34 {
    /**
     * @psalm-assert string $a
     * @psalm-assert int $b
     */
    function assertBoth(mixed $a, mixed $b): void {}

    function f(string $a, mixed $b): void {
        assertBoth($a, $b);
        assertType('int', $b);
    }

}

// Test: staticCallOfAnotherClassDoesNotAssertTheCallersThisProperty
namespace PsalmTest_assert_annotation_35 {
    class Holder {
        /** @psalm-assert int $this->v */
        public static function assertSet(): void {}

        /** @psalm-assert-if-true int $this->v */
        public static function isSet(): bool {
            return true;
        }
    }

    class Caller {
        public ?int $v = null;

        public function test(): void {
            $this->v = null;
            Holder::assertSet();
            assertType('null', $this->v);
            if (Holder::isSet()) {
                assertType('null', $this->v);
            }
        }
    }

}

// Test: instanceMethodOfAnotherClassCalledStaticallyDoesNotAssertTheCallersThis
namespace PsalmTest_assert_annotation_36 {
    interface Marker {}

    class Other {
        public ?int $v = null;

        /** @psalm-assert int $this->v */
        public function set(): void {}

        /** @psalm-assert-if-true Marker $this */
        public function isMarker(): bool {
            return true;
        }
    }

    class Caller {
        public ?int $v = null;

        public function test(): void {
            $this->v = null;
            Other::set();
            assertType('null', $this->v);
            if (Other::isMarker()) {
                assertType('Caller&static', $this); // SKIP: PHPantom gives `$this(Caller)`
            }
        }
    }

}

// Test: staticCallOnSeveralClassesAssertsWhatEachOfThemAsserts
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_37 {
    class Other {
        public static function isString(mixed $_x): bool {
            return true;
        }

        /** @psalm-assert-if-true int $x */
        public static function isInt(mixed $x): bool {
            return is_int($x);
        }
    }

    class Other2 {
        public static function isInt(mixed $_x): bool {
            return true;
        }
    }

    class Other3 {
        /** @psalm-assert-if-true int $x */
        public static function isInt(mixed $x): bool {
            return is_int($x);
        }
    }

    class Caller {
        /** @psalm-assert-if-true string $x */
        public function isString(mixed $x): bool {
            return is_string($x);
        }

        public function test(bool $flag, mixed $x): void {
            $class = $flag ? self::class : Other::class;
            if ($class::isString($x)) {
                assertType('mixed', $x);
            }
            $static = $flag ? Other2::class : Other::class;
            if ($static::isInt($x)) {
                assertType('mixed', $x);
            }
            $asserting = $flag ? Other3::class : Other::class;
            if ($asserting::isInt($x)) {
                assertType('int', $x); // SKIP: PHPantom gives `mixed`
            }
        }
    }

}

// Test: classNamedFalsyInAssertedUnion
namespace Ns {
    class falsy {}

    /**
     * @param mixed $value
     * @psalm-assert \Ns\falsy|null $value
     */
    function nullOrFalsyObject($value): void {}

    /** @return falsy|int|null */
    function get() {
        return null;
    }
    $s = get();
    nullOrFalsyObject($s);

    assertType('Ns\\falsy|null', $s);
}

// Test: keyNamedEmptyInAssertedShape
namespace PsalmTest_assert_annotation_38 {
    /**
     * @param mixed $value
     * @psalm-assert array{empty: int, falsy: string} $value
     */
    function isShape($value): void {}

    /** @return array<string, int|string> */
    function get(): array {
        return [];
    }
    $a = get();
    isShape($a);

    assertType('array{empty: int, falsy: string}', $a);
}

// Test: constantsNamedEmptyAndFalsyInAssertion
namespace PsalmTest_assert_annotation_39 {
    final class K {
        const empty = 1;
        const falsy = 2;
    }

    /**
     * @param mixed $value
     * @psalm-assert K::empty|K::falsy $value
     */
    function isK($value): void {}

    /** @param mixed $v */
    function f($v): void {
        isK($v);
        assertType('1|2', $v);
    }

}

// Test: methodCallOnSeveralTypesAssertsOnTheVariablesAsTheyWereBeforeTheCall
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_40 {
    class Model {
        public ?int $id = null;

        /** @psalm-assert !null $this->id */
        public function assertId(): void {
            if ($this->id === null) {
                throw new \RuntimeException();
            }
        }
    }

    final class A extends Model {}
    final class B extends Model {}

    function f(A|B $model): void {
        $model->assertId();
        assertType('int', $model->id);
    }

}

// Test: methodCallOnSeveralTypesAssertsOnlyWhatEachOfThemAsserts
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_41 {
    final class A {
        public ?int $id = null;

        /** @psalm-assert !null $this->id */
        public function check(): void {
            if ($this->id === null) {
                throw new \RuntimeException();
            }
        }

        /** @psalm-assert int $x */
        public function checkInt(mixed $x): void {
            if (!is_int($x)) {
                throw new \RuntimeException();
            }
        }
    }

    final class B {
        public ?int $id = null;

        public function check(): void {}

        public function checkInt(mixed $_x): void {}
    }

    function f(A|B $model, B|A $other, ?int $x): void {
        $model->check();
        $id = $model->id;
        assertType('int|null', $id);
        $other->check();
        $id = $other->id;
        assertType('int|null', $id);
        $model->checkInt($x);
        assertType('int|null', $x);
    }

}

// Test: methodCallOnSeveralTypesAssertsIfTrueOnlyWhatEachOfThemAsserts
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_42 {
    final class A {
        public ?int $id = null;

        /** @psalm-assert-if-true !null $this->id */
        public function hasId(): bool {
            return $this->id !== null;
        }
    }

    final class B {
        public ?int $id = null;

        public function hasId(): bool {
            return true;
        }
    }

    final class C {
        public ?int $id = null;

        /** @psalm-assert-if-true !null $this->id */
        public function hasId(): bool {
            return $this->id !== null;
        }
    }

    function f(A|B $model, B|A $other, A|C $asserting): void {
        if ($model->hasId()) {
            $id = $model->id;
        assertType('int|null', $id);
        }
        if ($other->hasId()) {
            $id = $other->id;
        assertType('int|null', $id);
        }
        if ($asserting->hasId()) {
            assertType('int', $asserting->id);
        }
    }

}

// Test: staticCallOnSeveralClassesAssertsOnTheVariablesAsTheyWereBeforeTheCall
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_43 {
    final class A {
        /** @psalm-assert int $x */
        public static function checkInt(mixed $x): void {
            if (!is_int($x)) {
                throw new \RuntimeException();
            }
        }
    }

    final class B {
        /** @psalm-assert int $x */
        public static function checkInt(mixed $x): void {
            if (!is_int($x)) {
                throw new \RuntimeException();
            }
        }
    }

    final class C {
        public static function checkInt(mixed $_x): void {}
    }

    /**
     * @param class-string<A>|class-string<B> $asserting
     * @param class-string<A>|class-string<C> $class
     */
    function f(string $asserting, string $class, ?int $x, ?int $y): void {
        $asserting::checkInt($x);
        assertType('int', $x); // SKIP: PHPantom gives `?int`
        $class::checkInt($y);
        assertType('int|null', $y);
    }

}

// Test: staticInAnAssertionOnAnObjectThatMayBeOfASubclassIsNotNegated
// Requires PHP 8.0
namespace PsalmTest_assert_annotation_44 {
    class User {
        /** @psalm-assert-if-true static $x */
        public static function is(object $x): bool {
            return $x instanceof static;
        }

        /** @psalm-assert-if-true static $x */
        public function same(object $x): bool {
            return $x instanceof static;
        }
    }

    final class Admin extends User {}

    final class Other {}

    function onTheClassOfAnObject(User $u, User|Other $o): void {
        if ($u::is($o)) {
            assertType('User&static', $o); // SKIP: PHPantom gives `User|Other`
        } else {
            assertType('Other|User', $o);
        }
    }

    /** @param class-string<User> $class */
    function onAClassString(string $class, User|Other $o): void {
        if ($class::is($o)) {
            assertType('User&static', $o); // SKIP: PHPantom gives `User|Other`
        } else {
            assertType('Other|User', $o);
        }
    }

    function onAnObject(User $u, User|Other $o): void {
        if ($u->same($o)) {
            assertType('User&static', $o); // SKIP: PHPantom gives `User`
        } else {
            assertType('Other|User', $o); // SKIP: PHPantom gives `Other`
        }
    }

    function onAnObjectOfAFinalClass(Admin $a, Admin|Other $o): void {
        if ($a->same($o)) {
            assertType('Admin', $o);
        } else {
            assertType('Other', $o);
        }
    }

}

// Test: assertTemplatedObjectWithClosedInheritance
namespace PsalmTest_assert_annotation_45 {
    /**
     * @template-covariant E
     * @template-covariant A
     * @psalm-inheritors Left<E> | Right<A>
     */
    interface Either {
        /** @psalm-assert-if-true Left<E> $this */
        public function isLeft(): bool;

        /** @psalm-assert-if-true Right<A> $this */
        public function isRight(): bool;
    }

    /**
     * @template E
     * @implements Either<E, never>
     */
    final class Left implements Either {
        public function isLeft(): bool
        {
            return true;
        }
        public function isRight(): bool
        {
            return false;
        }
    }

    /**
     * @template A
     * @implements Either<never, A>
     */
    final class Right implements Either {
        public function isLeft(): bool
        {
            return false;
        }
        public function isRight(): bool
        {
            return true;
        }
    }

    /**
     * @template E
     * @template A
     * @param Either<E, A> $either
     * @psalm-assert-if-true Left<E> $either
     */
    function isLeft(Either $either): bool
    {
        return $either instanceof Left;
    }

    /**
     * @template E
     * @template A
     * @param Either<E, A> $either
     * @psalm-assert-if-true Right<A> $either
     */
    function isRight(Either $either): bool
    {
        return $either instanceof Right;
    }

    /**
     * @return Either<\OutOfRangeException, int>
     */
    function getEither(): Either
    {
        throw new \RuntimeException("???");
    }

    /**
     * @param Left<\OutOfRangeException> $_left
     */
    function testLeft(Left $_left): void {}

    /**
     * @param Right<int> $_right
     */
    function testRight(Right $_right): void {}

    /** @param Either<\OutOfRangeException, int> $either */
    function isLeftFunctionIfElse(Either $either): void
    {
        if (isLeft($either)) {
            assertType('Left<OutOfRangeException>', $either);
            testLeft($either);
        } else {
            assertType('Right<int>', $either); // SKIP: PHPantom gives `Either<OutOfRangeException, int>`
            testRight($either);
        }
    }

    /** @param Either<\OutOfRangeException, int> $either */
    function isRightFunctionIfElse(Either $either): void
    {
        if (isRight($either)) {
            testRight($either);
            assertType('Right<int>', $either);
        } else {
            assertType('Left<OutOfRangeException>', $either); // SKIP: PHPantom gives `Either<OutOfRangeException, int>`
            testLeft($either);
        }
    }

    /** @param Either<\OutOfRangeException, int> $either */
    function testRightFunctionTernary(Either $either): void
    {
        isRight($either) ? testRight($either) : testLeft($either);
    }

    /** @param Either<\OutOfRangeException, int> $either */
    function testLeftFunctionTernary(Either $either): void
    {
        isLeft($either) ? testLeft($either) : testRight($either);
    }

    /** @param Either<\OutOfRangeException, int> $either */
    function isLeftMethodIfElse(Either $either): void
    {
        if ($either->isLeft()) {
            assertType('Left<OutOfRangeException>', $either);
            testLeft($either);
        } else {
            assertType('Right<int>', $either); // SKIP: PHPantom gives `Either<OutOfRangeException, int>`
            testRight($either);
        }
    }

    /** @param Either<\OutOfRangeException, int> $either */
    function isRightMethodIfElse(Either $either): void
    {
        if ($either->isRight()) {
            testRight($either);
            assertType('Right<int>', $either);
        } else {
            assertType('Left<OutOfRangeException>', $either); // SKIP: PHPantom gives `Either<OutOfRangeException, int>`
            testLeft($either);
        }
    }

    /** @param Either<\OutOfRangeException, int> $either */
    function testRightMethodTernary(Either $either): void
    {
        $either->isRight() ? testRight($either) : testLeft($either);
    }

    /** @param Either<\OutOfRangeException, int> $either */
    function testLeftMethodTernary(Either $either): void
    {
        $either->isLeft() ? testLeft($either) : testRight($either);
    }

}

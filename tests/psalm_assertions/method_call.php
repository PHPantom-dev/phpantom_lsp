<?php
// Source: Psalm MethodCallTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: dateTimeImmutableStatic
namespace PsalmTest_method_call_1 {
    final class MyDate extends \DateTimeImmutable {}

    $today = new MyDate();
    $yesterday = $today->sub(new \DateInterval("P1D"));

    $b = (new \DateTimeImmutable())->modify("+3 hours");

    assertType('PsalmTest_method_call_1\MyDate', $yesterday);
    // Psalm's expectation is for PHP < 8.4, where `modify()` could return
    // `false`; the runner analyses as PHP 8.5, where it throws instead.
    assertType('DateTimeImmutable', $b);
}

// Test: magicCall
namespace PsalmTest_method_call_2 {
    /** @psalm-no-seal-methods */
    class A {
        public function __call(string $method_name, array $args) : string {
            return "hello";
        }
    }

    $a = new A;
    $s = $a->bar();

    assertType('string', $s);
}

// Test: pdoStatementSetFetchMode
namespace PsalmTest_method_call_4 {
    class A {
        /** @var ?string */
        public $a;
    }
    class B extends A {}

    $db = new \PDO("sqlite::memory:");
    $db->setAttribute(\PDO::ATTR_ERRMODE, \PDO::ERRMODE_EXCEPTION);
    $db->setAttribute(\PDO::ATTR_DEFAULT_FETCH_MODE, \PDO::FETCH_ASSOC);
    $stmt = $db->prepare("select \"a\" as a");
    $stmt->setFetchMode(\PDO::FETCH_CLASS, A::class);
    $stmt2 = $db->prepare("select \"a\" as a");
    $stmt2->setFetchMode(\PDO::FETCH_ASSOC);
    $stmt3 = $db->prepare("select \"a\" as a");
    $stmt3->setFetchMode(\PDO::ATTR_DEFAULT_FETCH_MODE);
    $stmt->execute();
    $stmt2->execute();
    /** @psalm-suppress MixedAssignment */
    $a = $stmt->fetch();
    $b = $stmt->fetchAll();
    $c = $stmt->fetch(\PDO::FETCH_CLASS);
    $d = $stmt->fetchAll(\PDO::FETCH_CLASS);
    $e = $stmt->fetchAll(\PDO::FETCH_CLASS, B::class);
    $f = $stmt->fetch(\PDO::FETCH_ASSOC);
    $g = $stmt->fetchAll(\PDO::FETCH_ASSOC);
    /** @psalm-suppress MixedAssignment */
    $h = $stmt2->fetch();
    $i = $stmt2->fetchAll();
    $j = $stmt2->fetch(\PDO::FETCH_BOTH);
    $k = $stmt2->fetchAll(\PDO::FETCH_BOTH);
    /** @psalm-suppress MixedAssignment */
    $l = $stmt3->fetch();

    assertType('mixed', $h);
    assertType('mixed', $l);
}

// Test: parentMagicMethodCall
namespace PsalmTest_method_call_6 {
    /** @psalm-no-seal-methods */
    class Model {
        /**
         * @return static
         */
        public function __call(string $method, array $args) {
            /** @psalm-suppress UnsafeInstantiation */
            return new static;
        }
    }

    class BlahModel extends Model {
        /**
         * @param mixed $input
         */
        public function create($input): BlahModel
        {
            return parent::create([]);
        }
    }

    $m = new BlahModel();
    $n = $m->create([]);

    assertType('BlahModel', $n);
}

// Test: classKeywordsWhateverTheirCase
namespace PsalmTest_method_call_7 {
    class A {
        public static function m(): string {
            return (string) rand(0, 1);
        }
    }

    final class B extends A {
        /** @return "b" */
        public static function m(): string {
            return "b";
        }

        public static function viaParent(): string {
            return PARENT::m();
        }

        public static function make(): Self {
            return new Self();
        }

        public static function makeStatic(): B {
            return new STATIC();
        }
    }

    $a = B::viaParent();
    $b = B::make();
    $c = B::makeStatic();

    assertType('string', $a);
    assertType('B', $b);
    assertType('B', $c);
}

// Test: argumentAssigningNullToTheReceiverLeavesItNull
// Requires PHP 8.0
namespace PsalmTest_method_call_8 {
    final class Box {
        public function foo(mixed $_x): self {
            return $this;
        }
    }

    /** @param-out null $x */
    function clear(mixed &$x): int {
        $x = null;
        return 1;
    }

    function assigned(Box $h): void {
        $h->foo($h = null);
        assertType('null', $h);
    }

    function nullsafe(?Box $h): void {
        $h?->foo($h = null);
        assertType('null', $h); // SKIP: PHPantom gives `?Box`
    }

    function byReference(Box $h): void {
        $h->foo(clear($h));
        assertType('null', $h);
    }

    final class Conn {
        public function close(mixed $_x = null): void {}
    }

    final class Holder {
        public ?Conn $conn = null;

        public function shut(): void {
            if ($this->conn) {
                $this->conn->close($this->conn = null);
            }
        }
    }

}

// Test: argumentClosureKeepsTheReceiverNarrowedUnlessItCapturesItByReference
// Requires PHP 8.0
namespace PsalmTest_method_call_9 {
    final class Box {
        public function foo(mixed $_x): self {
            return $this;
        }
    }

    function arrow(?Box $h): void {
        $h->foo(fn() => $h = null);
        assertType('Box', $h); // SKIP: PHPantom gives `?Box`
    }

    function byValue(?Box $h): void {
        $h->foo(function () use ($h): void {
            $h = null;
        });
        assertType('Box', $h); // SKIP: PHPantom gives `?Box`
    }

    function byReference(?Box $h): void {
        $h->foo(function () use (&$h): void {
            $h = null;
        });
        assertType('Box|null', $h);
    }

}

// Test: argumentAssigningTheVariableHoldingTheReceiverDoesNotNarrowTheReceiver
// Requires PHP 8.0
namespace PsalmTest_method_call_10 {
    final class Box {
        public function foo(mixed $_x): self {
            return $this;
        }
    }

    final class A {
        public ?Box $b = null;
    }

    function plain(A $a): void {
        $a->b->foo($a = new A());
        $b = $a->b;
        assertType('Box|null', $b);
    }

    function nullsafe(A $a): void {
        $a->b?->foo($a = new A());
        $b = $a->b;
        assertType('Box|null', $b);
    }

}

// Test: psalmOverloadOfAConstructorIsChosenByNamedArgumentsSelfAndParent
// Requires PHP 8.0
namespace PsalmTest_method_call_11 {
    class Connection {
        /**
         * @psalm-overload (string $dsnOrHost)
         * @psalm-overload (string $dsnOrHost, int $port)
         */
        public function __construct(string $dsnOrHost, ?int $port = null) {
        }

        public static function memory(): self {
            return new self("sqlite::memory:");
        }
    }

    final class Pooled extends Connection {
        public function __construct(string $host) {
            parent::__construct($host, 5432);
        }
    }

    $named = new Connection(dsnOrHost: "localhost", port: 3306);
    $memory = Connection::memory();

    assertType('Connection', $named);
    assertType('Connection', $memory);
}

// Test: psalmOverloadOfAConstructorAcceptsEachDeclaredSignature
namespace PsalmTest_method_call_12 {
    class Connection {
        /**
         * @psalm-overload (string $dsnOrHost)
         * @psalm-overload (string $dsnOrHost, int $port)
         */
        public function __construct(string $dsnOrHost, ?int $port = null) {
        }
    }

    final class Pooled extends Connection {}

    $first = new Connection("sqlite::memory:");
    $second = new Connection("localhost", 3306);
    $third = new Pooled("localhost", 3306);

    assertType('Connection', $first);
    assertType('Connection', $second);
    assertType('Pooled', $third);
}

// Test: psalmOverloadOfAStaticMethodIsNotChosenForAFirstClassCallable
// Requires PHP 8.1
namespace PsalmTest_method_call_13 {
    final class Picker {
        /**
         * @psalm-overload (int $x): int
         * @psalm-overload (string $x): string
         */
        public static function pick(int|string $x): int|string {
            return $x;
        }
    }

    $f = Picker::pick(...);
    $r = $f(1);

    assertType('int|string', $r);
}

// Test: psalmOverloadOfAMethodReturnsSelfAndStaticOfTheCalledClass
// Requires PHP 8.1
namespace PsalmTest_method_call_14 {
    class Base {
        /**
         * @psalm-overload (string $argument): self
         * @psalm-overload (int $argument): static
         */
        public function with(string|int $argument): static {
            return $this;
        }
    }

    final class Child extends Base {}

    $child = new Child();

    $byName = $child->with("x");
    $byId = $child->with(1);

    assertType('Base', $byName); // SKIP: PHPantom gives `Child`
    assertType('Child', $byId);
}

// Test: psalmOverloadOfAMethodWithAUnionArgumentFallsBackToTheRealSignature
// Requires PHP 8.0
namespace PsalmTest_method_call_15 {
    final class Picker {
        /**
         * @psalm-overload (int $x): int
         * @psalm-overload (string $x): string
         */
        public function pick(int|string $x): int|string {
            return $x;
        }
    }

    /** @var int|string $v */
    $either = (new Picker())->pick($v);
    $int = (new Picker())->pick(1);

    assertType('int|string', $either);
    assertType('int', $int); // SKIP: PHPantom gives `int|string`
}

// Test: psalmOverloadOfAStaticMethodWithAUnionArgumentFallsBackToTheRealSignature
// Requires PHP 8.0
namespace PsalmTest_method_call_16 {
    final class Picker {
        /**
         * @psalm-overload (int $x): int
         * @psalm-overload (string $x): string
         */
        public static function pick(int|string $x): int|string {
            return $x;
        }
    }

    /** @var int|string $v */
    $either = Picker::pick($v);
    $int = Picker::pick(1);

    assertType('int|string', $either);
    assertType('int', $int); // SKIP: PHPantom gives `int|string`
}

// Test: methodWithOverloadsAsAFirstClassCallableKeepsItsOwnSignature
// Requires PHP 8.1
namespace PsalmTest_method_call_17 {
    final class Picker {
        /**
         * @psalm-overload (string $a): int
         * @psalm-overload (int $a): string
         */
        public function pick(string|int $a): int|string {
            return 0;
        }
    }

    $callable = (new Picker())->pick(...);
    $result = $callable("a");

    assertType('int|string', $result);
}

// Test: methodOverridingOneWithOverloadsUsesItsOwnSignature
// Requires PHP 8.3
namespace PsalmTest_method_call_18 {
    class Base {
        /**
         * @psalm-overload (string $a): int
         * @psalm-overload (int $a): string
         */
        public function pick(string|int $a): int|string {
            return 0;
        }
    }

    final class Child extends Base {
        #[\Override]
        public function pick(string|int $a): int|string {
            return 1;
        }
    }

    $result = (new Child())->pick("a");

    assertType('int|string', $result);
}

// Test: argumentsOfACallANullsafeOperatorShortCircuits
// Requires PHP 8.0
namespace PsalmTest_method_call_19 {
    final class Entry {
        public \DateTime $date;
        public string $format = "Y";

        public function __construct() {
            $this->date = new \DateTime();
        }

        public function self(): self {
            return $this;
        }
    }

    function age(?Entry $entry): ?\DateInterval {
        return $entry?->date->diff($entry->date);
    }

    function formatted(?Entry $entry): ?string {
        return $entry?->self()->date->diff($entry->date)->format($entry->format);
    }

    function checked(?Entry $entry): void {
        if ($entry?->self()->date->format($entry->format) !== null) {
            assertType('Entry', $entry);
        }
    }

}

// Test: nullsafeChainWithTwoHopsComparedToNullNarrowsEveryReceiver
// Requires PHP 8.0
namespace PsalmTest_method_call_20 {
    final class Box {
        public function get(): self { return $this; }
    }

    final class Holder {
        public ?Box $box = null;
    }

    function notNull(?Holder $h): void {
        if ($h?->box?->get() !== null) {
            assertType('Holder', $h);
            $h->box->get();
        }
    }

    function nullLeaves(?Holder $h): void {
        if (null === $h?->box?->get()) {
            return;
        }

        assertType('Holder', $h);
        $h->box->get();
    }

    function withAPlainLinkAfter(?Holder $h): void {
        if ($h?->box?->get()->get() !== null) {
            assertType('Holder', $h);
            $h->box->get();
        }
    }

}

// Test: nullsafeChainWithTwoHopsAndArgumentsWithoutAnIdNarrowsEveryReceiver
// Requires PHP 8.0
namespace PsalmTest_method_call_21 {
    final class Box {
        public function find(string $_k): self { return $this; }
    }

    final class Holder {
        public ?Box $box = null;
    }

    function literal(?Holder $h): void {
        if ($h?->box?->find("x") !== null) {
            assertType('Holder', $h);
            $h->box->find("y");
        }
    }

    function call(?Holder $h, string $k): void {
        if ($h?->box?->find(strtolower($k)) !== null) {
            assertType('Holder', $h);
            $h->box->find($k);
        }
    }

}

// Test: nullsafePropertyNarrowedByConditionHasTheNonNullType
// Requires PHP 8.0
namespace PsalmTest_method_call_22 {
    final class B {
        public ?string $value = null;
    }
    final class A {
        public ?B $b = null;
    }
    function f(A $a): int|string {
        return $a->b?->value !== null ? $a->b?->value : 1;
    }
    $narrowed = f(new A());

    assertType('int|string', $narrowed);
}

// Test: negatedMemoizedGetterIsNotNarrowedAfterABranchThatMutatesItsReceiver
// Requires PHP 8.0
namespace PsalmTest_method_call_23 {
    final class Quote {}

    final class Order {
        private int $counter = 0;

        /**
         * @return false|Quote
         * @psalm-mutation-free
         */
        public function quote() {
            return $this->counter > 0 ? new Quote() : false;
        }

        public function touch(): void {
            $this->counter++;
        }
    }

    $o = new Order();

    if (!$o->quote()) {
        $o->touch();
    }

    $q = $o->quote();

    assertType('Quote|false', $q);
}

// Test: memoizedGetterForgottenInAnElseifOrAnElseIsNotNarrowedAfterIt
// Requires PHP 8.0
namespace PsalmTest_method_call_24 {
    final class A {
        private ?string $s = null;

        /** @psalm-mutation-free */
        public function get(): ?string {
            return $this->s;
        }

        public function set(?string $s): void {
            $this->s = $s;
        }
    }

    function inElseif(A $a, int $i): void {
        if ($a->get() !== null) {
            if ($i === 1) {
                echo 1;
            } elseif ($i === 2) {
                $a->set(null);
            }

            $r = $a->get();
            assertType('null|string', $r);
        }
    }

    function inElse(A $a, bool $b): void {
        if ($a->get() !== null) {
            if ($b) {
                echo 1;
            } else {
                $a->set(null);
            }

            $r = $a->get();
            assertType('null|string', $r);
        }
    }

}

// Test: propertyItemsAreForgottenAfterAMethodWritingThem
namespace PsalmTest_method_call_25 {
    final class Foo {
        /** @var array<string, int> */
        public array $map = [];
        /** @var array<string, array<string, int>> */
        public array $nested = [];
        /** @var list<int> */
        public array $list = [];

        public function assignProperty(): void { $this->map = ["a" => 2]; }
        public function assignItem(): void { $this->map["a"] = 2; }
        public function assignNestedItem(): void { $this->nested["a"]["b"] = 2; }
        public function addToItem(): void { $this->map["a"] += 1; }
        public function incrementItem(): void { $this->map["a"]++; }
        public function destructureIntoItem(): void { [$this->map["a"]] = [2]; }
        public function destructureIntoProperty(): void { [$this->map] = [["a" => 2]]; }
        public function iterateIntoItem(): void { foreach ([2] as $this->map["a"]) {} }
        public function unsetItem(): void { unset($this->map["a"]); }
        public function append(): void { $this->list[] = 2; }
    }

    $foo = new Foo();

    $foo->map["a"] = 1;
    $foo->assignProperty();
    $a = $foo->map["a"];

    $foo->map["a"] = 1;
    $foo->assignItem();
    $b = $foo->map["a"];

    $foo->nested["a"]["b"] = 1;
    $foo->assignNestedItem();
    $c = $foo->nested["a"]["b"];

    $foo->map["a"] = 1;
    $foo->addToItem();
    $d = $foo->map["a"];

    $foo->map["a"] = 1;
    $foo->incrementItem();
    $e = $foo->map["a"];

    $foo->map["a"] = 1;
    $foo->destructureIntoItem();
    $f = $foo->map["a"];

    $foo->map["a"] = 1;
    $foo->destructureIntoProperty();
    $g = $foo->map["a"];

    $foo->map["a"] = 1;
    $foo->iterateIntoItem();
    $h = $foo->map["a"];

    $foo->map["a"] = 1;
    $foo->unsetItem();
    $i = $foo->map;

    $foo->list = [1];
    $foo->append();
    $j = $foo->list;

    assertType('int', $a);
    assertType('int', $b);
    assertType('int', $c);
    assertType('int', $d);
    assertType('int', $e);
    assertType('int', $f);
    assertType('int', $g);
    assertType('int', $h);
    assertType('array<string, int>', $i);
    assertType('list<int>', $j);
}

// Test: nullablePropertyStaysNonNullAfterAMethodWritingAnItemOfIt
namespace PsalmTest_method_call_26 {
    final class Foo {
        /** @var array<string, int>|null */
        public ?array $map = null;

        public function add(): void { $this->map["a"] = 2; }

        public function remove(): void {
            if ($this->map !== null) {
                unset($this->map["a"]);
            }
        }
    }

    $foo = new Foo();
    $foo->map = ["a" => 1];
    $foo->add();
    $a = $foo->map;

    $foo->map = null;
    $foo->remove();
    $b = $foo->map;

    assertType('array<string, int>', $a); // SKIP: PHPantom gives `array<string, int>|null`
    assertType('array<string, int>|null', $b);
}

// Test: propertyKeepsWhatItHeldForAReceiverTypeWhoseMethodDoesNotWriteIt
// Requires PHP 8.0
namespace PsalmTest_method_call_27 {
    final class A {
        public int|string $p = 0;
        public int $other = 0;

        public function reset(): void { $this->other = 0; }
    }

    final class B {
        public int $p = 0;

        public function reset(): void { $this->p = 0; }
    }

    function ab(A|B $x): void {
        if (is_string($x->p)) {
            $x->reset();
            $a = $x->p;
            assertType('string', $a); // Psalm says `int|string`. PHPantom is more precise: a string `$p` makes `$x` an `A`, whose `reset()` leaves `$p` alone.
        }
    }

    function ba(B|A $x): void {
        if (is_string($x->p)) {
            $x->reset();
            $b = $x->p;
            assertType('string', $b); // Psalm says `int|string`. PHPantom is more precise: a string `$p` makes `$x` an `A`, whose `reset()` leaves `$p` alone.
        }
    }

}

// Test: otherPropertiesOfAHeldObjectAreKeptAfterAMethodWritingOneOfThem
// Requires PHP 8.0
namespace PsalmTest_method_call_28 {
    final class Leaf {
        public int $n = 0;
        public int $m = 0;
    }

    final class Ctx {
        public ?string $joinSql = null;
        /** @var array<string, string> */
        public array $aliases = [];
        public int $counter = 0;
        public Leaf $leaf;

        public function __construct() { $this->leaf = new Leaf(); }
    }

    final class Persister {
        public function __construct(public Ctx $ctx) {}

        public function alias(string $c): string {
            $a = "t" . $this->ctx->counter++;
            $this->ctx->aliases[$c] = $a;
            $this->ctx->leaf->n = 1;
            return $a;
        }

        public function build(string $c): string {
            $this->ctx->joinSql = "";
            $this->ctx->aliases["x"] = "a";
            $this->ctx->leaf->n = 2;
            $this->ctx->leaf->m = 2;
            $this->alias($c);
            $this->ctx->joinSql .= " JOIN";

            $aliases = $this->ctx->aliases;
            assertType('array<string, string>', $aliases); // SKIP: PHPantom gives `array{x: "a", ...<string, string>}`
            $n = $this->ctx->leaf->n;
            assertType('int', $n); // SKIP: PHPantom gives `2`
            $m = $this->ctx->leaf->m;
            assertType('2', $m);

            return $this->ctx->joinSql;
        }
    }

}

// Test: propertyOfAHeldObjectIsForgottenAfterAMethodWritingItInABranchOrUnsettingIt
// Requires PHP 8.0
namespace PsalmTest_method_call_29 {
    final class Ctx {
        public ?string $x = null;
        public ?string $y = null;
        /** @var array<string, int> */
        public array $items = [];
    }

    final class Holder {
        public function __construct(public Ctx $ctx) {}

        public function setX(): void { $this->ctx->x = null; }
        public function addItem(): void { $this->ctx->items["k"] = 1; }
        public function unsetX(): void { unset($this->ctx->x); }
    }

    function branch(Holder $h, bool $b): void {
        $h->ctx->x = "a";
        $h->ctx->items["k"] = 5;

        if ($b) {
            $h->setX();
            $h->addItem();
        }

        $x = $h->ctx->x;
        assertType('null|string', $x);
        $k = $h->ctx->items["k"];
        assertType('int', $k);
    }

    function unsetting(Holder $h): void {
        $h->ctx->x = "a";
        $h->ctx->y = "a";
        $h->unsetX();
        $x = $h->ctx->x;
        assertType('null|string', $x);
        $y = $h->ctx->y;
        assertType('"a"', $y); // SKIP: PHPantom gives `?string`
    }

}

// Test: propertyOfAHeldObjectIsForgottenWhenAnotherReceiverTypeReplacesTheObject
// Requires PHP 8.0
namespace PsalmTest_method_call_30 {
    final class OA { public int $q = 0; }
    final class OB { public string $q = ""; }

    final class A {
        public function __construct(public OA $p) {}

        public function m(): void { $this->p = new OA(); }
    }

    final class B {
        public function __construct(public OB $p) {}

        public function m(): void { $this->p->q = "z"; }
    }

    function ab(A|B $x): void {
        $x->m();
        $q = $x->p->q;
        assertType('int|string', $q);
    }

    function ba(B|A $x): void {
        $x->m();
        $q = $x->p->q;
        assertType('int|string', $q);
    }

}

// Test: allPropertiesOfAHeldObjectWithASetHookAreForgottenAfterAMethodWritingIt
// Requires PHP 8.4
namespace PsalmTest_method_call_31 {
    final class Ctx {
        public ?string $y = null;

        public ?string $x = null {
            set(?string $value) {
                $this->x = $value;
                $this->y = null;
            }
        }
    }

    final class Holder {
        public function __construct(public Ctx $ctx) {}

        public function setX(): void { $this->ctx->x = "b"; }
    }

    function f(Holder $h): void {
        $h->ctx->y = "a";
        $h->setX();
        $y = $h->ctx->y;
        assertType('null|string', $y);
    }

}

// Test: allPropertiesOfAHeldObjectWithAMagicSetterAreForgottenAfterAMethodWritingOneOfThem
// Requires PHP 8.0
namespace PsalmTest_method_call_32 {
    final class Ctx {
        public ?string $x = null;
        public ?string $y = null;

        /** @param mixed $value */
        public function __set(string $name, $value): void { $this->y = null; }
    }

    final class Holder {
        public function __construct(public Ctx $ctx) {}

        public function setX(): void { $this->ctx->x = "b"; }
    }

    function f(Holder $h): void {
        $h->ctx->y = "a";
        $h->setX();
        $y = $h->ctx->y;
        assertType('null|string', $y);
    }

}

// Test: nullsafeCallOnAReceiverOfSeveralTypesKeepsWhatAPropertyMayHold
// Requires PHP 8.0
namespace PsalmTest_method_call_33 {
    final class RA {
        public int|string $p = 0;
        public int $other = 0;

        public function reset(): void { $this->other = 0; }
    }

    final class RB {
        public int|string $p = 0;

        public function reset(): void { $this->p = 0; }
    }

    function f(RB|RA|null $x): void {
        if ($x !== null && is_string($x->p)) {
            $x?->reset();
            $p = $x->p;
            assertType('int|string', $p);
        }
    }

}

// Test: propertyItemsOfAnotherObjectAreKeptAfterAMethodWritingThemOnAFreshReceiver
namespace PsalmTest_method_call_34 {
    final class W {
        /** @var array<string, int> */
        public array $items = [];

        public function add(): void { $this->items["k"] = 1; }
    }

    final class Z {
        /** @var array<string, int> */
        public array $items = [];
    }

    function makeW(): W { return new W(); }

    function f(Z $z): void {
        if (isset($z->items["k"]) && $z->items["k"] === 5) {
            makeW()->add();
            $a = $z->items["k"];
            assertType('5', $a);
        }
    }

}

// Test: propertyOfAPropertyIsForgottenAfterAMethodWritingIt
namespace PsalmTest_method_call_35 {
    class Bar {
        public int $x = 0;
    }

    final class SubBar extends Bar {}

    final class Foo {
        public Bar $bar;

        public function __construct() { $this->bar = new Bar(); }

        public function setBarX(): void { $this->bar->x = 2; }
    }

    $foo = new Foo();
    $foo->bar = new SubBar();
    $foo->bar->x = 1;
    $foo->setBarX();
    $a = $foo->bar->x;
    $b = $foo->bar;

    assertType('int', $a);
    assertType('SubBar', $b); // SKIP: PHPantom gives `Bar`
}

// Test: negatedMethodExistsOfAnObjectWithTheMethodKeepsItsType
namespace PsalmTest_method_call_36 {
    abstract class Platform {
        public function fold(): int {
            return 1;
        }
    }

    function getPlatform(): Platform {
        throw new \Exception();
    }

    $platform = getPlatform();

    if (method_exists($platform, "fold")) {
        throw new \Exception();
    }

    $after = $platform;

    assertType('Platform', $after);
}

// Test: mysqliGetWarningsMayReturnFalse
// Requires PHP 8.1
namespace PsalmTest_method_call_37 {
    function warnings(\mysqli $link): void {
        $object = $link->get_warnings();
        $procedural = mysqli_get_warnings($link);

        assertType('false|mysqli_warning', $object);
        assertType('false|mysqli_warning', $procedural);
    }

}

// Test: inheritedThisDocblockKeepsNativeStaticOfSubclass
// Requires PHP 8.0
namespace PsalmTest_method_call_38 {
    class Form {}

    interface BuilderInterface {
        /**
         * @return $this
         */
        public function setCompound(): static;
    }

    class Builder implements BuilderInterface {
        public function setCompound(): static {
            return $this;
        }
    }

    class FormBuilder extends Builder {
        public function getForm(): Form {
            return new Form();
        }
    }

    $form = (new FormBuilder())->setCompound()->getForm();

    assertType('Form', $form);
}

// Test: inheritedStaticDocblockKeepsNativeStaticOfSubclass
// Requires PHP 8.0
namespace PsalmTest_method_call_39 {
    class Form {}

    interface BuilderInterface {
        /**
         * @return static
         */
        public function setCompound(): static;
    }

    class Builder implements BuilderInterface {
        public function setCompound(): static {
            return $this;
        }
    }

    class FormBuilder extends Builder {
        public function getForm(): Form {
            return new Form();
        }
    }

    $form = (new FormBuilder())->setCompound()->getForm();

    assertType('Form', $form);
}

// Test: dateTimeInterfaceMicrosecond
// Requires PHP 8.4
namespace PsalmTest_method_call_40 {
    function asInterface(\DateTimeInterface $date): \DateTimeInterface {
        return $date;
    }
    $result = asInterface(new \DateTimeImmutable())->getMicrosecond();

    assertType('int', $result);
}

// Test: simpleXml
namespace PsalmTest_method_call_41 {
    $xml = new \SimpleXMLElement("<a><b></b></a>");
    $a = $xml->asXML();
    $b = $xml->asXML("foo.xml");

    assertType('false|string', $a);
    assertType('bool', $b);
}

// Test: nativeMethodOfALaterPhpVersionTakesItsReflectedReturnTypeInAGuardedBranch
// Requires PHP 8.0
namespace PsalmTest_method_call_42 {
    function f(\ReflectionClass $r): bool {
        if (PHP_VERSION_ID >= 80100) {
            $is_enum = $r->isEnum();
            assertType('bool', $is_enum);

            return $is_enum;
        }

        return false;
    }

}

// Test: inheritedNativeMethodOfALaterPhpVersionTakesItsReflectedReturnTypeInAGuardedBranch
// Requires PHP 8.0
namespace PsalmTest_method_call_43 {
    /** @extends \ReflectionClass<object> */
    final class Ref extends \ReflectionClass {}

    function f(Ref $r): bool {
        if (PHP_VERSION_ID >= 80100) {
            $is_enum = $r->isEnum();
            assertType('bool', $is_enum);

            return $is_enum;
        }

        return false;
    }

}

// Test: inheritedStaticReturnType
// Requires PHP 8.0
namespace PsalmTest_method_call_44 {
    class P {
        public function returnThis(): static {
            return $this;
        }

        /** @return static */
        public function docReturnThis(): static {
            return $this;
        }
    }

    class C extends P {}
    final class D extends P {}

    $z = (new C())->returnThis();
    $y = (new C())->docReturnThis();
    $chained = $z->returnThis();
    $finalNative = (new D())->returnThis();
    $finalDocblock = (new D())->docReturnThis();

    assertType('C', $z);
    assertType('C', $y);
    assertType('C', $chained);
    assertType('D', $finalNative);
    assertType('D', $finalDocblock);
}

// Test: staticOfCallOnIntersectionIsTheReceiver
// Requires PHP 8.1
namespace PsalmTest_method_call_45 {
    interface Revisionable {}
    interface Translatable {
        /** @return static */
        public function getTranslation(string $l);
    }

    function f(Revisionable&Translatable $e): Revisionable&Translatable {
        return $e->getTranslation("fr");
    }

    /** @var Revisionable&Translatable */
    $e = null;
    $t = $e->getTranslation("fr");

    assertType('Revisionable&Translatable', $t);
}

// Test: staticOfCallOnObjectIsTheReceiverClass
namespace PsalmTest_method_call_46 {
    interface Translatable {
        /** @return static */
        public function getTranslation(string $l);
    }

    /** @var Translatable */
    $e = null;
    $t = $e->getTranslation("fr");

    assertType('Translatable', $t);
}

// Test: staticOfCallOnObjectIsTheReceiverClassInCovariantPositions
// Requires PHP 8.1
namespace PsalmTest_method_call_47 {
    /** @template-covariant T */
    final class Box {}

    class Base {
        /** @return Box<static> */
        public function box() {
            throw new \Exception();
        }

        /** @return list<static> */
        public function many() {
            throw new \Exception();
        }

        public function fluent(): static {
            return $this;
        }
    }

    /** @var Base */
    $b = null;
    /** @var ?Base */
    $n = null;
    $box = $b->box();
    $many = $b->many();
    $closure = $b->fluent(...);
    $nullsafe = $n?->fluent();

    assertType('Box<Base>', $box);
    assertType('list<Base>', $many);
    assertType('Closure():Base', $closure);
    assertType('Base|null', $nullsafe);
}

// Test: staticOfCallOnObjectIsTheReceiverClassInAnInvariantTemplate
namespace PsalmTest_method_call_48 {
    /** @template T */
    final class Box {}

    class Base {
        /** @return Box<static> */
        public function box() {
            throw new \Exception();
        }
    }

    /** @var Base */
    $b = null;
    $box = $b->box();

    assertType('Box<Base>', $box);
}

// Test: staticIntersectionOnFinalReceiver
namespace PsalmTest_method_call_49 {
    /** @template T */
    final class B {}

    class P {
        /** @return B<static>&static */
        public function b() {
            throw new \Exception();
        }
    }

    final class F extends P {}

    $f = (new F())->b();

    assertType('B<F>&F', $f);
}

// Test: staticOnIntersectionReceiverWithFinalClass
namespace PsalmTest_method_call_50 {
    interface I {}
    interface J {}

    class P {
        /** @return static&I */
        public function si() {
            throw new \Exception();
        }

        /** @return static&J */
        public function sj() {
            throw new \Exception();
        }

        /** @return static */
        public function me() {
            throw new \Exception();
        }
    }

    final class D extends P {}

    $d = (new D())->si()->sj()->me();

    assertType('J&I&D', $d);
}

// Test: staticOfANewObjectSubstitutedIntoIntersection
namespace PsalmTest_method_call_51 {
    /** @template T */
    final class B {
        /** @return T&B<T> */
        public function some() {
            throw new \Exception();
        }
    }

    class P {
        /** @return B<static>&static */
        public function b() {
            throw new \Exception();
        }
    }

    class C extends P {}

    $t = (new C())->b()->some();

    assertType('C&B<C>', $t);
}

// Test: nullsafeChainKeepsNullOnlyForTheShortCircuit
// Requires PHP 8.0
namespace PsalmTest_method_call_52 {
    abstract class C {
        public int $id = 0;
        abstract public function c(): int;
        public static function done(): int {
            return 1;
        }
    }
    abstract class B {
        public C $prop;
        public ?C $nullableProp = null;
        /** @return array{C} */
        abstract public function items(): array;
        /** @return array{C|null} */
        abstract public function nullableItems(): array;
        abstract public function next(): self;
        abstract public function maybe(): ?C;
        abstract public function c(): int;
    }
    abstract class A {
        public B $bProp;
        abstract public function b(): B;
    }
    function aOrNull(): ?A {
        return null;
    }

    $a = aOrNull();
    $viaExpression = aOrNull()?->b()->next()->c();
    $viaVariable = $a?->b()->next()->c();
    $viaProperty = $a?->bProp->next()->c();
    $property = aOrNull()?->b()->prop->id;
    $array = aOrNull()?->b()->items()[0]->c();
    $static = aOrNull()?->b()->prop::done();
    $nested = aOrNull()?->b()->maybe()?->c();
    $coalesced = aOrNull()?->b()->nullableItems()[0]?->c() ?? 0;

    assertType('int|null', $viaExpression);
    assertType('int|null', $viaVariable);
    assertType('int|null', $viaProperty);
    assertType('int|null', $property);
    assertType('int|null', $array);
    assertType('int|null', $static); // SKIP: PHPantom gives `int`
    assertType('int|null', $nested);
    assertType('int', $coalesced);
}

// Test: nullsafeChainWithSeveralHopsKeepsNullOnlyForTheShortCircuitBeforeACallWithArguments
// Requires PHP 8.0
namespace PsalmTest_method_call_53 {
    abstract class C {
        abstract public function c(): int;
    }
    abstract class B {
        public ?B $next = null;
        abstract public function with(int $x): self;
        abstract public function c(int $x): C;
    }
    abstract class A {
        public ?B $b = null;
    }
    function aOrNull(): ?A {
        return null;
    }

    $a = aOrNull();
    $twoHops = $a?->b?->with(1)->c(2)->c();
    $threeHops = $a?->b?->next?->with(1)->c(2)->c();
    $severalCallsWithArguments = $a?->b?->with(1)->with(2)->c(3)->c();
    $hopAfterTheCall = $a?->b?->with(1)->next?->c(2)->c();

    assertType('int|null', $twoHops);
    assertType('int|null', $threeHops);
    assertType('int|null', $severalCallsWithArguments);
    assertType('int|null', $hopAfterTheCall); // SKIP: PHPantom gives no type
}

// Test: nullsafeChainKeepsShortCircuitNullInsideIssetEmptyAndCoalesce
// Requires PHP 8.0
namespace PsalmTest_method_call_54 {
    abstract class C {
        public int $id = 0;
        abstract public function c(): int;
    }
    abstract class B {
        public C $prop;
        public ?C $nullableProp = null;
        public bool $flag = true;
        /** @return array{C|null} */
        abstract public function nullableItems(): array;
    }
    abstract class A {
        abstract public function b(): B;
    }
    function aOrNull(): ?A {
        return null;
    }

    $empty = empty(aOrNull()?->b()->prop);
    $emptyFlag = empty(aOrNull()?->b()->flag);
    $isset = isset(aOrNull()?->b()->nullableItems()[0]->id);
    $coalesced = aOrNull()?->b()->prop?->c() ?? 0;
    $coalescedFlag = aOrNull()?->b()->flag ?? true;
    $coalescedProperty = aOrNull()?->b()->nullableProp->id ?? 0;

    assertType('bool', $empty);
    assertType('bool', $emptyFlag);
    assertType('bool', $isset);
    assertType('int', $coalesced);
    assertType('bool', $coalescedFlag);
    assertType('int', $coalescedProperty);
}

// Test: nullsafeOnNonNullableReceiverNeverShortCircuits
// Requires PHP 8.0
namespace PsalmTest_method_call_55 {
    abstract class C {
        abstract public function c(): int;
    }
    abstract class B {
        public C $prop;
        abstract public function next(): self;
        abstract public function c(): int;
    }
    abstract class A {
        abstract public function b(): B;
        public function viaThis(): int {
            return $this?->b()->c();
        }
    }
    function a(): A {
        throw new \Exception();
    }
    function guarded(?A $a): int {
        if ($a === null) {
            return 0;
        }

        return $a?->b()->c();
    }

    $a = a();
    $viaVariable = $a?->b()->c();
    $viaExpression = a()?->b()->c();
    $consecutive = $a?->b()?->next()->c();
    $property = $a?->b()?->prop->c();
    $coalesced = a()?->b()->prop->c() ?? 0;

    assertType('int', $viaVariable);
    assertType('int', $viaExpression);
    assertType('int', $consecutive);
    assertType('int', $property);
    assertType('int', $coalesced);
}

// Test: nullsafeChainStateIsRecomputedInLoop
// Requires PHP 8.0
namespace PsalmTest_method_call_56 {
    abstract class C {
        abstract public function c(): int;
    }
    abstract class B {
        /** @return array{C} */
        abstract public function items(): array;
    }
    abstract class A {
        abstract public function b(): B;
    }
    function a(): A {
        throw new \Exception();
    }

    $a = a();
    $last = null;
    $fallback = null;
    for ($i = 0; $i < 2; $i++) {
        $last = $a?->b()->items()[0]->c();
        $fallback = $a?->b()->items()[0]->c() ?? 0;
        $a = rand(0, 1) ? a() : null;
    }

    assertType('int|null', $last);
    assertType('int', $fallback);
}

// Test: methodLevelGenericsWillBeInherited
// Requires PHP 8.0
namespace PsalmTest_method_call_57 {
    interface I
    {
        /**
         * @template TResult
         * @param TResult $value
         * @return TResult
         */
        public function method(mixed $value): mixed;
    }
    final class A implements I
    {
        public function method(mixed $value): mixed
        {
            return $value;
        }
    }
    $_v = (new A)->method("a");
    assertType('"a"', $_v);

}

// Test: overrideWithAnExtraVariadicKeepsTheTemplatesOfTheStaticMethodBound
// Requires PHP 8.0
namespace PsalmTest_method_call_58 {
    /** @template TValue */
    interface Enumerable
    {
        /**
         * @template TWrapValue
         * @param iterable<array-key, TWrapValue>|TWrapValue $value
         * @return static<TWrapValue>
         */
        public static function wrap($value);

        /**
         * @template TTimesValue
         * @param callable(int): TTimesValue $callback
         * @return static<TTimesValue>
         */
        public static function times(int $number, ?callable $callback = null);
    }

    trait EnumeratesValues
    {
        /**
         * @template TWrapValue
         * @param iterable<array-key, TWrapValue>|TWrapValue $value
         * @return static<TWrapValue>
         */
        public static function wrap($value, ...$args)
        {
            return new static();
        }

        /**
         * @template TTimesValue
         * @param callable(int): TTimesValue $callback
         * @return static<TTimesValue>
         */
        public static function times(int $number, ?callable $callback = null, ...$args)
        {
            return new static();
        }
    }

    /**
     * @template TValue
     * @implements Enumerable<TValue>
     */
    final class Collection implements Enumerable
    {
        use EnumeratesValues;

        public function __construct() {}
    }

    /** @param array<string, int>|object $x */
    function f($x): void {
        $c = Collection::wrap($x);
        $t = Collection::times(3, static fn(int $i): string => (string) $i);
    }

    /** @var array<string, int>|object $y */
    $c = Collection::wrap($y);

    assertType('Collection<int>', $c);
}

// Test: staticCallOfAMethodNamedByALiteral
namespace PsalmTest_method_call_59 {
    final class Foo {
        public static function a(): int { return 0; }
    }

    $m = 'a';
    $r = Foo::$m();

    assertType('int', $r);
}

// Test: staticCallOfMethodsNamedByLiterals
namespace PsalmTest_method_call_60 {
    final class Foo {
        public static function a(): int { return 0; }
        public static function b(): string { return ""; }
    }

    $m = random_int(0, 1) ? 'a' : 'b';
    $r = Foo::$m();

    assertType('int|string', $r);
}

// Test: instanceCallOfAMethodNamedByALiteral
namespace PsalmTest_method_call_61 {
    final class Foo {
        public function a(): int { return 0; }
    }

    $m = 'a';
    $r = (new Foo())->$m();

    assertType('int', $r);
}

// Test: instanceCallOfMethodsNamedByLiterals
namespace PsalmTest_method_call_62 {
    final class Foo {
        public function a(): int { return 0; }
        public function b(): string { return ""; }
    }

    $m = random_int(0, 1) ? 'a' : 'b';
    $r = (new Foo())->$m();

    assertType('int|string', $r);
}

// Test: instanceCallOfMethodsNamedByLiteralsAssertsOnlyWhatEachAsserts
namespace PsalmTest_method_call_63 {
    final class Foo {
        /**
         * @param mixed $v
         * @psalm-assert-if-true string $v
         */
        public function isString($v): bool { return is_string($v); }

        /** @param mixed $v */
        public function accepts($v): bool { return true; }
    }

    /** @var mixed */
    $v = $_GET['v'];
    $m = random_int(0, 1) ? 'isString' : 'accepts';
    $r = null;
    if ((new Foo())->$m($v)) {
        $r = $v;
    }

    assertType('mixed|null', $r);
}

// Test: callOnSeveralReceiversAssertsOnlyWhatEachAsserts
namespace PsalmTest_method_call_64 {
    final class Foo {
        /**
         * @param mixed $v
         * @psalm-assert-if-true string $v
         */
        public function check($v): bool { return is_string($v); }
    }
    final class Bar {
        /** @param mixed $v */
        public function check($v): bool { return true; }
    }

    /** @var mixed */
    $v = $_GET['v'];
    $o = random_int(0, 1) ? new Foo() : new Bar();
    $r = null;
    if ($o->check($v)) {
        $r = $v;
    }

    assertType('mixed|null', $r);
}

// Test: callOnANullableReceiverKeepsItsAssertions
namespace PsalmTest_method_call_65 {
    final class Foo {
        /**
         * @param mixed $v
         * @psalm-assert-if-true string $v
         */
        public function check($v): bool { return is_string($v); }
    }

    /** @var mixed */
    $v = $_GET['v'];
    $o = random_int(0, 1) ? new Foo() : null;
    $r = null;
    if ($o->check($v)) {
        $r = $v;
    }

    assertType('null|string', $r);
}

// Test: callOnAFalsableReceiverKeepsItsAssertions
namespace PsalmTest_method_call_66 {
    final class Foo {
        /**
         * @param mixed $v
         * @psalm-assert-if-true string $v
         */
        public function check($v): bool { return is_string($v); }
    }

    /** @var mixed */
    $v = $_GET['v'];
    $o = random_int(0, 1) ? new Foo() : false;
    $r = null;
    if ($o->check($v)) {
        $r = $v;
    }

    assertType('null|string', $r);
}

// Test: instanceCallOfAMethodNamedForEachReceiver
// Requires PHP 8.0
namespace PsalmTest_method_call_67 {
    final class Validator {
        public function validate(): int { return 0; }
    }
    final class Runner {
        public function run(): string { return ""; }
    }

    /** @param Validator|Runner $o */
    function f(object $o): int|string {
        $m = $o instanceof Validator ? 'validate' : 'run';
        return $o->$m();
    }

    $r = f(new Runner());
    $s = (random_int(0, 1) ? new Validator() : new Runner())->{random_int(0, 1) ? 'validate' : 'run'}();

    assertType('int|string', $s);
}

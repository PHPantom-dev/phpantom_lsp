<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/type_alias_body_with_imported_class_keeps_fqcn.phpt. See README.md.
//
// A @psalm-type body naming imported, sibling, global and nested-alias
// classes keeps those names fully qualified at every use site instead of re-
// prefixing the consumer's namespace.

// contract.php
namespace Lib\Contract;

interface Item {}

// consumer.php
namespace App\Core;

use function PHPStan\Testing\assertType;

use Lib\Contract\Item;

class Sibling {}

/**
 * @psalm-type Ctx = array{items: array<string, Item>}
 * @psalm-type Bag = array{item: Item, sib: Sibling, glob: \Countable, cls: class-string<Item>}
 * @psalm-type Nested = list<Ctx>
 * @psalm-type Handler = callable(Item): Sibling
 */
class F {
    /** @var Ctx */
    public array $prop = ['items' => []];

    /** @param Ctx $c */
    public static function viaParam(array $c): void {
        self::find($c['items']);
        assertType('array{items: array<string, Lib\\Contract\\Item>}', $c);
        echo 1;
    }

    /** @return Ctx */
    public static function viaReturn(): array { return ['items' => []]; }

    /** @param Bag $m */
    public static function viaBag(array $m): void {
        assertType('array{item: Lib\\Contract\\Item, sib: App\\Core\\Sibling, glob: Countable, cls: class-string<Lib\\Contract\\Item>}', $m);
        echo 1;
    }

    /** @param Nested $n */
    public static function viaNested(array $n): void {
        assertType('list<array{items: array<string, Lib\\Contract\\Item>}>', $n);
        echo 1;
    }

    /** @param Handler $h */
    public static function viaCallable(callable $h): void {
        assertType('callable(Lib\\Contract\\Item): App\\Core\\Sibling', $h);
        echo 1;
    }

    public function viaProperty(): void {
        $p = $this->prop;
        assertType('array{items: array<string, Lib\\Contract\\Item>}', $p);
        echo 1;
        $r = self::viaReturn();
        assertType('array{items: array<string, Lib\\Contract\\Item>}', $r);
        echo 1;
        /** @var Ctx $local */
        $local = $GLOBALS['x'];
        assertType('array{items: array<string, Lib\\Contract\\Item>}', $local);
        echo 1;
    }

    /** @param array<string, Item> $i */
    public static function find(array $i): void {}
}

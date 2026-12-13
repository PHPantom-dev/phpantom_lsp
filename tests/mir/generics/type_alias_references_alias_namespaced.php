<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/type_alias_references_alias_namespaced.phpt. See README.md.
//
// A @psalm-type body referencing another alias expands fully in a namespaced
// file, through chains and nested generic/shape positions, and still rejects
// bad values.

namespace App\Models;

use function PHPStan\Testing\assertType;

/**
 * @psalm-type Item = array{id: int, name: string}
 * @psalm-type Items = array<int, Item>
 * @psalm-type Index = array<string, Items>
 * @psalm-type Wrapper = array{items: Items, first: Item}
 */
final class Box {
    /** @param Items $items */
    public function items(array $items): void {
        assertType('array<int, array{id: int, name: string}>', $items);
        echo 1;
    }

    /** @param Index $index */
    public function index(array $index): void {
        assertType('array<string, array<int, array{id: int, name: string}>>', $index);
        echo 1;
    }

    /** @param Wrapper $w */
    public function wrapper(array $w): void {
        assertType('array{items: array<int, array{id: int, name: string}>, first: array{id: int, name: string}}', $w);
        echo 1;
    }

    /** @param Items $items */
    public function __construct(public array $items) {}
}

new Box([1 => ['id' => 1, 'name' => 'a']]);
new Box('nope');

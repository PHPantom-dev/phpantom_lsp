<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/import_type_cross_file_alias_references_alias.phpt. See README.md.
//
// An imported alias whose body references a sibling alias in the source
// namespace expands fully, also when a local alias builds on the import.

// source.php
namespace Src;

/**
 * @psalm-type Item = array{id: int, name: string}
 * @psalm-type Items = array<int, Item>
 */
interface Source {}

// consumer.php
namespace Dst;

use function PHPStan\Testing\assertType;

use Src\Source;

/**
 * @psalm-import-type Items from Source
 * @psalm-type Named = array<string, Items>
 */
final class Consumer {
    /** @param Items $items */
    public function __construct(public array $items) {}

    /** @param Named $named */
    public function named(array $named): void {
        assertType('array<string, array<int, array{id: int, name: string}>>', $named);
        echo 1;
    }
}

new Consumer([1 => ['id' => 1, 'name' => 'a']]);
new Consumer('nope');

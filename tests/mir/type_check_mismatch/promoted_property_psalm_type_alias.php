<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/promoted_property_psalm_type_alias.phpt. See README.md.
//
// Promoted properties expand class @psalm-type aliases from their own @var
// or the ctor @param, including when read from another file

// holder.php
namespace App;

use function PHPStan\Testing\assertType;

/**
 * @psalm-type Conf = array{name: string, port: int}
 * @template T
 */
final class Holder {
    /** @param Conf $viaParam */
    public function __construct(
        public array $viaParam,
        /** @var Conf */
        public array $viaVar,
        /** @var list<Conf> */
        public array $many,
        /** @var Conf */
        private array $hidden,
        /** @var T */
        public mixed $generic,
    ) {}

    public function port(): int {
        $c = $this->hidden;
        assertType('array{name: string, port: int}', $c);
        echo 1;
        return $this->viaVar['port'];
    }
}

// app.php
namespace App;

use function PHPStan\Testing\assertType;

/** @param Holder<string> $h */
function read(Holder $h): void {
    $a = $h->viaParam;
    assertType('array{name: string, port: int}', $a);
    echo 1;
    $b = $h->viaVar;
    assertType('array{name: string, port: int}', $b);
    echo 1;
    $c = $h->many;
    assertType('list<array{name: string, port: int}>', $c);
    echo 1;
    $d = $h->generic;
    assertType('string', $d);
    echo 1;
    echo $h->viaVar['port'] + 1;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/call_writing_other_properties_keeps_narrowing.phpt. See README.md.
//
// A call to a method whose body only writes `$this` properties invalidates
// just those properties, also through the methods it calls: one only
// appended to with `.=` widens to `string`, one assigned otherwise falls
// back to its declared type, and the rest keep their narrowing. Calls on
// other objects can't reach `$this` unless it is passed along. A memoized
// call result is dropped, since it may read any property.

namespace MirCallWritingOtherPropertiesKeepsNarrowing;

use function PHPStan\Testing\assertType;

final class Logger {
    public function log(string $message): void {}
    public function attach(object $owner): void {}
}

final class Dumper {
    private Logger $logger;
    private ?string $reference = null;
    private ?int $depth = null;
    private ?string $name = null;

    public function dump(): string {
        $this->reference = '';
        $this->depth = 0;
        $this->writeNode();
        assertType("''", $this->reference); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`; mir says `string`)
        $ref = $this->reference;
        assertType('0', $this->depth); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?int`)
        $this->reference = null;
        return $ref;
    }

    public function resetDepth(): int {
        $this->depth = 1;
        $this->name = 'x';
        $this->reset();
        assertType('"x"', $this->name); // SKIP T103: A call to a method that writes other properties drops every narrowed property (PHPantom gives `?string`)
        return $this->depth;
    }

    public function memoized(): string {
        if ($this->label() === null) {
            return '';
        }
        $this->reset();
        return $this->label();
    }

    public function __construct() {
        $this->logger = new Logger();
    }

    public function logs(): string {
        $this->name = 'x';
        $this->logOnly();
        return $this->name;
    }

    public function escapes(): string {
        $this->name = 'x';
        $this->handOver();
        return $this->name;
    }

    private function logOnly(): void {
        $this->logger->log('dump');
    }

    private function handOver(): void {
        $this->logger->attach($this);
    }

    private function writeNode(): void {
        $this->writeLine('node');
    }

    private function writeLine(string $text): void {
        $this->reference .= $text;
    }

    private function reset(): void {
        $this->depth = null;
    }

    private function label(): ?string {
        return $this->depth === null ? null : $this->name;
    }
}

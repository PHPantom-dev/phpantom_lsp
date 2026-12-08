<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/recursive-iterator-values/iterators.php. See README.md.

declare(strict_types=1);

namespace RecursiveIteratorValues;

/** @return list<string> */
function phpFiles(string $path): array
{
    $files = [];

    foreach (new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($path, \FilesystemIterator::SKIP_DOTS)) as $key => $entry) {
        assertType('string', $key); // PHPStan says `mixed`; PHPantom is more precise here
        assertType('SplFileInfo|RecursiveDirectoryIterator|string', $entry); // PHPStan says `mixed`; PHPantom is more precise here

        if ($entry->isFile() && $entry->getExtension() === 'php') {
            $files[] = $entry->getPathname();
        }
    }

    return $files;
}

function types(string $path): void
{
    $directory = new \RecursiveDirectoryIterator($path);
    foreach ($directory as $key => $value) {
        assertType('string', $key);
        assertType('SplFileInfo|RecursiveDirectoryIterator|string', $value); // PHPStan says `SplFileInfo|string`; it leaves out the iterator itself, which `CURRENT_AS_SELF` returns
    }
    $iterator = new \RecursiveIteratorIterator($directory, \RecursiveIteratorIterator::SELF_FIRST);
    assertType('string', $iterator->key()); // PHPStan says `mixed`; PHPantom is more precise here
    assertType('SplFileInfo|RecursiveDirectoryIterator|string', $iterator->current()); // PHPStan says `mixed`; PHPantom is more precise here
    assertType('int', $iterator->getDepth());
    assertType('array<string, string|SplFileInfo|RecursiveDirectoryIterator>', iterator_to_array($iterator)); // PHPStan says `array<mixed>`; PHPantom is more precise here
    foreach (new \RecursiveIteratorIterator(new \RecursiveArrayIterator(['a' => [1, 2]])) as $key => $value) {
        assertType('mixed', $key); // SKIP: RecursiveIteratorIterator yields the top level's entries instead of the leaves
        assertType('mixed', $value); // SKIP: RecursiveIteratorIterator yields the top level's entries instead of the leaves
    }
    foreach (new \IteratorIterator(new \ArrayIterator(['a' => 1])) as $key => $value) {
        assertType('string', $key);
        assertType('int', $value);
    }
}

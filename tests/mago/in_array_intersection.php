<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/in_array_intersection_without_repeats.php.
// Each `Mago\confirm()` became an assertType(). See README.md.
namespace MagoInArrayIntersection;

use function PHPStan\Testing\assertType;

interface Readable {}

interface Writable {}

interface Seekable {}

/** @param list<Readable&Writable> $streams */
function narrower_haystack(Readable $stream, array $streams): void
{
    if (in_array($stream, $streams, true)) {
        assertType('MagoInArrayIntersection\Readable&MagoInArrayIntersection\Writable', $stream); // SKIP B1077: `in_array()` does not intersect the needle with the haystack's element type
    }
}

/** @param list<Readable> $streams */
function wider_haystack(Readable&Writable $stream, array $streams): void
{
    if (in_array($stream, $streams, true)) {
        assertType('MagoInArrayIntersection\Readable&MagoInArrayIntersection\Writable', $stream);
    }
}

/** @param list<Writable> $streams */
function unrelated_haystack(Readable&Seekable $stream, array $streams): void
{
    if (in_array($stream, $streams, true)) {
        assertType('MagoInArrayIntersection\Readable&MagoInArrayIntersection\Seekable&MagoInArrayIntersection\Writable', $stream); // SKIP B1077: `in_array()` does not intersect the needle with the haystack's element type
    }
}

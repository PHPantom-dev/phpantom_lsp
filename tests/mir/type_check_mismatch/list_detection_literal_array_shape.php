<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/list_detection_literal_array_shape.phpt. See README.md.
//
// `array_slice`/`array_merge`/`array_push`/`array_unshift`'s list-detection
// only checked `TList`/`TNonEmptyList`, missing the `TKeyedArray{is_list:
// true}` representation an array literal (`[1, 2, 3]`) actually uses —
// operating on a literal-array argument lost its list-ness.

namespace MirListDetectionLiteralArrayShape;

use function PHPStan\Testing\assertType;

function sliceLiteralListStaysList(): void {
    $r = array_slice([1, 2, 3], 1);
    assertType('array{2, 3}', $r); // mir says `list<1|2|3>`.
    $_ = $r;
}

function mergeLiteralListsStaysList(): void {
    $r = array_merge([1, 2], ['a', 'b']);
    assertType("array{1, 2, 'a', 'b'}", $r); // mir says `non-empty-list<1|2|"a"|"b">`.
    $_ = $r;
}

function pushOntoLiteralListStaysList(): void {
    $arr = [1, 2];
    array_push($arr, 3);
    assertType('array{1, 2, 3}', $arr); // mir says `non-empty-list<1|2|3>`.
    $_ = $arr;
}

function unshiftOntoLiteralListStaysList(): void {
    $arr = [1, 2];
    array_unshift($arr, 3);
    assertType('array{3, 1, 2}', $arr); // mir says `non-empty-list<1|2|3>`.
    $_ = $arr;
}

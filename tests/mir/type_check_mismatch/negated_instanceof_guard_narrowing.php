<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/negated_instanceof_guard_narrowing.phpt. See README.md.
//
// Negated instanceof guard narrows type after early return (PostVoter
// pattern)

namespace MirNegatedInstanceofGuardNarrowing;

use function PHPStan\Testing\assertType;

class Post {
    public function getTitle(): string { return ''; }
}
class Comment {}

/**
 * @param Post|Comment $subject
 */
function test_union(Post|Comment $subject): void {
    if (!$subject instanceof Post) {
        return;
    }
    assertType('Post', $subject);
    $_ = $subject;
}

/**
 * @param mixed $subject
 */
function test_mixed($subject): void {
    if (!$subject instanceof Post) {
        return;
    }
    assertType('Post', $subject);
    $_ = $subject;
}

function test_object(object $subject): void {
    if (!$subject instanceof Post) {
        return;
    }
    assertType('Post', $subject);
    $_ = $subject;
}

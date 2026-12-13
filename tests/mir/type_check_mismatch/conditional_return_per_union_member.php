<?php
declare(strict_types=1);
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/conditional_return_per_union_member.phpt. See README.md.
//
// A conditional return on a class resolves each member of a union argument
// on its own: `?User` for `($key is Model ? A : B)` takes `A` for `User` and
// `B` for `null`. A `null` or array argument is resolved against a subject
// mixing classes and `array`.

namespace MirConditionalReturnPerUnionMember;

use function PHPStan\Testing\assertType;

interface Arrayable {}
class Model implements Arrayable {}
final class User extends Model {}

/** @return ($key is Model ? int : ($key is (Arrayable|array<mixed>) ? float : string)) */
function find(mixed $key): mixed { return 1; }

function lookups(User $user, ?User $maybeUser, mixed $any): void {
    $a = find($user);
    assertType('int', $a);
    $b = find($maybeUser);
    assertType('int|string', $b);
    $c = find(null);
    assertType('string', $c);
    $d = find([1]);
    assertType('float', $d);
    $e = find($any);
    assertType('int|float|string', $e);
    echo 1;
}

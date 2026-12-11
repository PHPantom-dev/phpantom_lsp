<?php

namespace BleedingEdgeCollectionUsageInference;

use App\User;
use Illuminate\Support\Collection;

use function PHPStan\Testing\assertType;

/** @param Collection<int, int> $ints */
function takeInts(Collection $ints): void
{
}

/**
 * @param iterable<User>          $users
 * @param Collection<int, string> $names
 */
function emptyCollections(iterable $users, Collection $names, bool $flag): void
{
    $sent = collect();
    assertType('Illuminate\Support\Collection<int, int>', $sent); // SKIP: an empty collection or an untyped closure parameter is not typed from its later use
    takeInts($sent);

    $sentEmptyArray = collect([]);
    assertType('Illuminate\Support\Collection<int, int>', $sentEmptyArray); // SKIP: an empty collection or an untyped closure parameter is not typed from its later use
    takeInts($sentEmptyArray);

    $pushed = collect();
    foreach ($users as $user) {
        $pushed->push($user->name);
    }

    assertType('Illuminate\Support\Collection<int, string>', $pushed); // SKIP: an empty collection or an untyped closure parameter is not typed from its later use

    $put = collect([]);
    $put->put('a', 1);
    $put->put('b', 2);
    assertType("Illuminate\Support\Collection<'a'|'b', 1|2>", $put); // SKIP: an empty collection or an untyped closure parameter is not typed from its later use

    assertType('Illuminate\Support\Collection<int, string>', collect()->merge($names)); // SKIP: an empty collection or an untyped closure parameter is not typed from its later use
    assertType('Illuminate\Support\Collection<int, string>', $flag ? $names : collect());
}

function queries(int $id, string $role): void
{
    $ids = collect([1, 2, 3]);
    assertType('bool', $ids->contains($id));
    // Larastan says `Illuminate\Support\Collection<0|1|2, int>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', $ids);

    $partitioned = collect([1, 2, 3]);
    $partitioned->partition($id);
    $partitioned->some($id);
    // Larastan says `Illuminate\Support\Collection<0|1|2, int>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', $partitioned);

    $roles = collect(['admin', 'editor']);
    assertType('bool', $roles->contains($role));
    // Larastan says `Illuminate\Support\Collection<0|1, 'admin'|'editor'>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, string>', $roles);

    $rejected = collect([1, 2, 3]);
    // Larastan says `Illuminate\Support\Collection<0|1|2, int>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', $rejected->reject($id));
}

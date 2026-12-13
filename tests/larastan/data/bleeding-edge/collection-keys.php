<?php

namespace BleedingEdgeCollectionKeys;

use App\User;
use Illuminate\Database\Eloquent\Collection as EloquentCollection;
use Illuminate\Support\Collection;
use Illuminate\Support\LazyCollection;

use function PHPStan\Testing\assertType;

/**
 * @param list<int>          $list
 * @param array<string, int> $map
 * @param array<mixed>       $mixed
 */
function renumberedKeys(array $list, array $map, array $mixed, User $user): void
{
    // Larastan says `Illuminate\Support\Collection<0|1|2, 1|2|3>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', collect([1, 2, 3]));

    // Larastan says `Illuminate\Support\Collection<int, 1|2|3|4|5>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', collect([1, 2, 3])->merge([4, 5]));
    assertType('Illuminate\Support\Collection<int, int>', collect([1, 2, 3])->merge($list));
    // Larastan says `Illuminate\Support\Collection<'a'|'b'|'c', 1|2|3>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<string, int>', collect(['a' => 1, 'b' => 2])->merge(['c' => 3]));
    assertType('Illuminate\Support\Collection<string, int>', collect(['a' => 1, 'b' => 2])->merge($map));
    assertType("Illuminate\Support\Collection<'a'|'b'|int, 1|2|4>", collect(['a' => 1, 'b' => 2])->merge([4])); // SKIP: `concat()`, `flatMap()` and `shuffle()` keep the collection's key type
    // Larastan says `Illuminate\Support\Collection<int, 'x'|'y'|'z'>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, string>', collect([5 => 'x', 9 => 'y'])->merge([1 => 'z']));
    assertType('Illuminate\Support\Collection<(int|string), mixed>', collect($mixed)->merge($mixed));
    // Larastan says `Illuminate\Support\Collection<int, 1|2|3|4>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', collect([1, 2, 3])->mergeRecursive([4]));

    // Larastan says `Illuminate\Support\Collection<int, 1|2|3|4|5>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', collect([1, 2, 3])->concat([4, 5]));
    assertType("Illuminate\Support\Collection<'a'|'b'|int, 1|2|3>", collect(['a' => 1, 'b' => 2])->concat(['c' => 3])); // SKIP: `concat()`, `flatMap()` and `shuffle()` keep the collection's key type

    assertType('Illuminate\Support\Collection<int, 1|2|3>', collect([1, 2, 3])->flatMap(fn (int $value) => [$value, $value])); // SKIP: `concat()`, `flatMap()` and `shuffle()` keep the collection's key type
    assertType("Illuminate\Support\Collection<'k1'|'k2'|'k3', 1|2|3>", collect([1, 2, 3])->flatMap(fn (int $value) => ['k' . $value => $value])); // SKIP: `concat()`, `flatMap()` and `shuffle()` keep the collection's key type

    // Larastan says `Illuminate\Support\Collection<int, 1|2|3>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', collect([1, 2, 3])->multiply(2));
    // Larastan says `Illuminate\Support\Collection<int, 'x'|'y'>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, string>', collect([5 => 'x', 9 => 'y'])->shuffle());
    // Larastan says `Illuminate\Support\Collection<int, Illuminate\Support\Collection<int, 'x'|'y'>>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, Illuminate\Support\Collection<int, string>>', collect([5 => 'x', 9 => 'y'])->split(2));
    // Larastan says `Illuminate\Support\Collection<int, Illuminate\Support\Collection<'a'|'b', 1|2>>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, Illuminate\Support\Collection<string, int>>', collect(['a' => 1, 'b' => 2])->split(2));

    // Larastan says `Illuminate\Support\LazyCollection<int, 1|2|3|4|5>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\LazyCollection<int, int>', LazyCollection::make([1, 2, 3])->merge([4, 5]));
    // Larastan says `Illuminate\Support\LazyCollection<int, 1|2|3|4|5>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\LazyCollection<int, int>', LazyCollection::make([1, 2, 3])->concat([4, 5]));
    assertType('Illuminate\Support\LazyCollection<int, 1|2|3>', LazyCollection::make([1, 2, 3])->flatMap(fn (int $value) => [$value, $value])); // SKIP: `concat()`, `flatMap()` and `shuffle()` keep the collection's key type
    // Larastan says `Illuminate\Support\LazyCollection<int, 1|2|3>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\LazyCollection<int, int>', LazyCollection::make([1, 2, 3])->multiply(2));

    // Larastan says `Illuminate\Database\Eloquent\Collection<0, App\User>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', new EloquentCollection([$user]));
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', (new EloquentCollection([$user]))->merge([$user]));
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', (new EloquentCollection([$user]))->concat([$user]));
    assertType('Illuminate\Database\Eloquent\Collection<int, App\User>', (new EloquentCollection([$user]))->flatMap(fn (User $user) => [$user, $user])); // SKIP: `concat()`, `flatMap()` and `shuffle()` keep the collection's key type
}

function mutations(): void
{
    $pushed = collect([1, 2, 3]);
    $pushed->push(4);
    // Larastan says `Illuminate\Support\Collection<int, 1|2|3|4>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', $pushed);

    $added = collect([1, 2, 3]);
    $added->add(4);
    // Larastan says `Illuminate\Support\Collection<int, 1|2|3|4>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', $added);

    $prepended = collect([1, 2, 3]);
    $prepended->prepend(0);
    // Larastan says `Illuminate\Support\Collection<int, 0|1|2|3>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', $prepended);

    $prependedWithKey = collect(['a' => 1]);
    $prependedWithKey->prepend(0, 'b');
    // Larastan says `Illuminate\Support\Collection<'a'|'b', 0|1>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<string, int>', $prependedWithKey);

    $unshifted = collect([1, 2, 3]);
    $unshifted->unshift(0);
    // Larastan says `Illuminate\Support\Collection<int, 0|1|2|3>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, int>', $unshifted);

    $shifted = collect([5 => 'x', 9 => 'y']);
    $shifted->shift();
    // Larastan says `Illuminate\Support\Collection<int, 'x'|'y'>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, string>', $shifted);

    $shiftedStringKeys = collect(['a' => 1, 'b' => 2]);
    $shiftedStringKeys->shift();
    // Larastan says `Illuminate\Support\Collection<'a'|'b', 1|2>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<string, int>', $shiftedStringKeys);

    $spliced = collect([5 => 'x', 9 => 'y']);
    // Larastan says `Illuminate\Support\Collection<int, 'x'|'y'>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, string>', $spliced->splice(1));
    // Larastan says `Illuminate\Support\Collection<int, 'x'|'y'>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<int, string>', $spliced);

    $put = collect(['a' => 1, 'b' => 2]);
    $put->getOrPut('c', 3);
    // Larastan says `Illuminate\Support\Collection<'a'|'b'|'c', 1|2|3>`. PHPantom generalizes the values of an array literal bound to a template, as PHPStan does without bleeding edge.
    assertType('Illuminate\Support\Collection<string, int>', $put);
}

<?php

namespace BleedingEdgeEloquentCollectionMap;

use App\User;
use Illuminate\Database\Eloquent\Collection as EloquentCollection;

use function PHPStan\Testing\assertType;

/** @param EloquentCollection<int, User> $users */
function mappedTypesAreInferredFromUsages(EloquentCollection $users): void
{
    $labels = $users->map(fn ($user) => 'unknown');
    $labels->push('other');
    // Larastan says `Illuminate\Support\Collection<int, 'other'|'unknown'>`. Larastan grows the type with the value pushed later; PHPantom keeps the general value type.
    assertType('Illuminate\Support\Collection<int, string>', $labels);
}

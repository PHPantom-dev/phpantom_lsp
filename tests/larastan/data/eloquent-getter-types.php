<?php

namespace EloquentGetterTypes;

use App\User;

use function PHPStan\Testing\assertType;

function test(User $user): void
{
    assertType('array<string, string>', $user->getCasts()); // SKIP: Eloquent getters are typed as the framework's plain arrays
    assertType('list<string>', $user->getTouchedRelations()); // SKIP: Eloquent getters are typed as the framework's plain arrays
    assertType('list<string>', $user->getAppends()); // SKIP: Eloquent getters are typed as the framework's plain arrays
    assertType('list<string>', $user->getMutatedAttributes()); // SKIP: Eloquent getters are typed as the framework's plain arrays
}

class UserWithArrayableAttributes extends User
{
    protected function getArrayableAttributes(): array
    {
        assertType('array<string, mixed>', parent::getArrayableAttributes());

        return parent::getArrayableAttributes();
    }
}

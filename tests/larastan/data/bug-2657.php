<?php

namespace Bug2657;

use App\Account;
use App\User;
use Illuminate\Database\Eloquent\Relations\HasMany;

use function PHPStan\Testing\assertType;

final class RelationMacro
{
    /** @return HasMany<Account, User> */
    public function accounts(User $user): HasMany
    {
        $relation = $user->accounts()->latestFirst('created_at');

        assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>', $relation); // SKIP: a method returning a union of relations is not typed as their related models

        return $relation->orderBy('id');
    }
}

<?php

namespace BelongsToManyUsingPivot;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;
use Illuminate\Database\Eloquent\Relations\Pivot;

use function PHPStan\Testing\assertType;

class Subscription extends Pivot
{
}

class Podcast extends Model
{
}

class Member extends Model
{
    /** @return BelongsToMany<Podcast, $this> */
    public function podcasts(): BelongsToMany
    {
        return $this->belongsToMany(Podcast::class)->using(Subscription::class);
    }
}

// The relation's type leaves the pivot to its default `Pivot`, but its body
// names the class it uses, which is narrower.
function test(Member $member): void
{
    assertType('BelongsToManyUsingPivot\Subscription', $member->podcasts->firstOrFail()->pivot);
    assertType('BelongsToManyUsingPivot\Subscription', $member->podcasts()->firstOrFail()->pivot);
}

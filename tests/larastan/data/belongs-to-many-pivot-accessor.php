<?php

namespace BelongsToManyPivotAccessor;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;
use Illuminate\Database\Eloquent\Relations\MorphPivot;
use Illuminate\Database\Eloquent\Relations\MorphToMany;
use Illuminate\Database\Eloquent\Relations\Pivot;

use function PHPStan\Testing\assertType;

class Subscription extends Pivot
{
}

class Podcast extends Model
{
}

class Tag extends Model
{
}

class Member extends Model
{
    /** @return BelongsToMany<Podcast, $this, Subscription, 'subscription'> */
    public function podcasts(): BelongsToMany
    {
        return $this->belongsToMany(Podcast::class)->as('subscription')->using(Subscription::class);
    }

    /** @return BelongsToMany<Podcast, $this> */
    public function defaultPodcasts(): BelongsToMany
    {
        return $this->belongsToMany(Podcast::class);
    }

    /** @return MorphToMany<Tag, $this, MorphPivot, 'tagging'> */
    public function tags(): MorphToMany
    {
        return $this->morphToMany(Tag::class, 'taggable')->as('tagging');
    }
}

function test(Member $member, string $name, bool $condition): void
{
    assertType('(BelongsToManyPivotAccessor\Podcast&object{subscription: BelongsToManyPivotAccessor\Subscription})|null', $member->podcasts()->first()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('BelongsToManyPivotAccessor\Subscription', $member->podcasts()->firstOrFail()->subscription);
    assertType('BelongsToManyPivotAccessor\Podcast&object{subscription: BelongsToManyPivotAccessor\Subscription}', $member->podcasts()->findOrFail(1)); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('Illuminate\Pagination\LengthAwarePaginator<int, BelongsToManyPivotAccessor\Podcast&object{subscription: BelongsToManyPivotAccessor\Subscription}>', $member->podcasts()->paginate()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('Illuminate\Support\LazyCollection<int, BelongsToManyPivotAccessor\Podcast&object{subscription: BelongsToManyPivotAccessor\Subscription}>', $member->podcasts()->cursor()); // SKIP: the pivot accessor template in an object shape key is not substituted

    $member->podcasts()->each(function ($podcast) {
        assertType('BelongsToManyPivotAccessor\Podcast&object{subscription: BelongsToManyPivotAccessor\Subscription}', $podcast); // SKIP: a many-to-many relation's models lack the pivot accessor outside `get()`
    });

    $member->podcasts()->chunk(10, function ($podcasts) {
        assertType('Illuminate\Database\Eloquent\Collection<int, BelongsToManyPivotAccessor\Podcast&object{subscription: BelongsToManyPivotAccessor\Subscription}>', $podcasts); // SKIP: a many-to-many relation's models lack the pivot accessor outside `get()`
    });

    assertType('(BelongsToManyPivotAccessor\Podcast&object{subscription: BelongsToManyPivotAccessor\Subscription})|null', $member->belongsToMany(Podcast::class, 'a')->as('subscription')->using(Subscription::class)->first()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('(BelongsToManyPivotAccessor\Podcast&object{subscription: Illuminate\Database\Eloquent\Relations\Pivot})|null', $member->belongsToMany(Podcast::class, 'b')->as('subscription')->first()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('(BelongsToManyPivotAccessor\Podcast&object{pivot: Illuminate\Database\Eloquent\Relations\Pivot})|null', $member->defaultPodcasts()->first()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('(BelongsToManyPivotAccessor\Tag&object{tagging: Illuminate\Database\Eloquent\Relations\MorphPivot})|null', $member->tags()->first()); // SKIP: the pivot accessor template in an object shape key is not substituted

    // Without a single known accessor, no pivot property can be promised.
    assertType('BelongsToManyPivotAccessor\Podcast|null', $member->belongsToMany(Podcast::class, 'c')->as($name)->first()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('BelongsToManyPivotAccessor\Podcast|null', $member->belongsToMany(Podcast::class, 'd')->as($condition ? 'a' : 'b')->first()); // SKIP: the pivot accessor template in an object shape key is not substituted
}

/**
 * @template TModel of Model
 * @param  BelongsToMany<TModel, Member>  $relation
 */
function testTemplate(BelongsToMany $relation): void
{
    assertType('Illuminate\Database\Eloquent\Collection<int, TModel of Illuminate\Database\Eloquent\Model (function BelongsToManyPivotAccessor\testTemplate(), argument)>', $relation->get()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('Illuminate\Database\Eloquent\Collection<int, TModel of Illuminate\Database\Eloquent\Model (function BelongsToManyPivotAccessor\testTemplate(), argument)>', $relation->getResults()); // SKIP: the pivot accessor template in an object shape key is not substituted
    assertType('Illuminate\Database\Eloquent\Collection<int, TModel of Illuminate\Database\Eloquent\Model (function BelongsToManyPivotAccessor\testTemplate(), argument)>', $relation->findMany([1, 2])); // SKIP: the pivot accessor template in an object shape key is not substituted
}

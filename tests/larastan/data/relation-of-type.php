<?php

namespace RelationOfType;

use App\Account;
use App\User;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\Relations\MorphTo;

use function PHPStan\Testing\assertType;

/**
 * @param relation-of<User, 'accounts'> $accounts
 * @param relation-of<User, 'group'> $group
 * @param relation-of<User, 'posts.comments'> $nested
 * @param relation-of<User, 'accounts:id,user_id'> $columns
 * @param relation-of<User, 'accounts'|'group'> $union
 * @param relation-of<User, 'accounts'>|null $nullable
 * @param relation-of<User&object{extra: string}, 'accounts'> $intersection
 */
function relations($accounts, $group, $nested, $columns, $union, $nullable, $intersection): void
{
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>', $accounts); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\BelongsTo<App\Group, App\User>', $group); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\MorphMany<App\Comment, App\Post>', $nested); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>', $columns); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('(Illuminate\Database\Eloquent\Relations\BelongsTo<App\Group, App\User>|Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>)', $union); // SKIP: a method returning a union of relations is not typed as their related models
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>|null', $nullable); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User&object{extra: string}>', $intersection); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
}

/**
 * @param relation-of<User, string> $dynamic
 * @param relation-of<User, non-empty-string> $nonEmpty
 * @param relation-of<User, 'missing'> $missing
 * @param relation-of<User, 'posts.missing'> $missingNested
 * @param relation-of<User, 'getAllCapsName'> $nonRelation
 * @param relation-of<User, 'accounts'|'missing'> $partlyMissing
 * @param relation-of<User|\App\Team, 'accounts'> $modelUnion
 */
function fallbacks($dynamic, $nonEmpty, $missing, $missingNested, $nonRelation, $partlyMissing, $modelUnion): void
{
    assertType('Illuminate\Database\Eloquent\Relations\Relation<*, *, *>', $dynamic); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\Relation<*, *, *>', $nonEmpty); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\Relation<*, *, *>', $missing); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\Relation<*, *, *>', $missingNested); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\Relation<*, *, *>', $nonRelation); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>', $partlyMissing); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>', $modelUnion); // SKIP: a method returning a union of relations is not typed as their related models
}

/**
 * @template TModel of Model
 * @template TRelation of string
 * @param TModel $model
 * @param TRelation $relation
 * @return relation-of<TModel, TRelation>
 */
function genericRelation(Model $model, string $relation)
{
    throw new \LogicException();
}

/** @template TValue */
class GenericRelated extends Model
{
}

/** @template TValue */
class GenericParent extends Model
{
    /** @return HasMany<GenericRelated<TValue>, $this> */
    public function children(): HasMany
    {
        throw new \LogicException();
    }

    /** @return MorphTo<User|Account, $this> */
    public function subject(): MorphTo
    {
        return $this->morphTo();
    }
}

/** @param GenericParent<string> $parent */
function generics(User $user, GenericParent $parent): void
{
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<App\Account, App\User>', genericRelation($user, 'accounts')); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\HasMany<RelationOfType\GenericRelated<string>, RelationOfType\GenericParent<string>>', genericRelation($parent, 'children')); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
    assertType('Illuminate\Database\Eloquent\Relations\MorphTo<App\Account|App\User, RelationOfType\GenericParent<string>>', genericRelation($parent, 'subject')); // SKIP: Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read
}

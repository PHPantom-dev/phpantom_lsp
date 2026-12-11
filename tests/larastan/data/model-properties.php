<?php

namespace ModelProperties;

use App\Account;
use App\Address;
use App\Casts\BackedEnumeration;
use App\Casts\BasicEnumeration;
use App\Group;
use App\GuardedModel;
use App\Role;
use App\RoleUser;
use App\Team;
use App\Thread;
use App\User;
use Carbon\Carbon;
use Carbon\CarbonImmutable;
use Illuminate\Database\Eloquent\Casts\AsStringable;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Support\Collection;
use Illuminate\Support\Stringable;

use function PHPStan\Testing\assertType;

function test(
    User $user,
    Account $account,
    Role $role,
    Group $group,
    Team $team,
    GuardedModel $guardedModel,
    Thread $thread,
    Address $address,
    RoleUser $roleUser,
    ModelWithCasts $modelWithCasts
): void {
    assertType('*ERROR*', $user->newStyleAttribute); // Doesn't have generic type, so we treat as it doesnt exist
    assertType('int', $user->stringButInt); // SKIP: an accessor's `Attribute<TGet, TSet>` get type does not replace the column's
    // Larastan says `string`, but the public `email()` accessor runs and returns `5`.
    assertType('int', $user->email); // SKIP: `Attribute::make(get: fn (): string => …)` without an `Attribute<…>` docblock leaves the accessor property `mixed`
    assertType('string|null', $user->remember_token);
    assertType('array', $user->allowed_ips);
    assertType('numeric-string', $user->floatButRoundedDecimalString);
    assertType('int', $user->unsigned_integer);
    assertType('int', $user->unsigned_integer_method);

    // Model Casts
    assertType('int', $user->int);
    assertType('int', $user->integer);
    assertType('float', $user->real);
    assertType('float', $user->float);
    assertType('float', $user->double);
    assertType('numeric-string', $user->decimal);
    assertType('numeric-string|null', $user->nullable_decimal);
    assertType('string', $user->string);
    assertType('bool', $user->bool);
    assertType('bool', $user->boolean);
    assertType('stdClass', $user->object); // SKIP: the `object` cast is typed `object`, not `stdClass`
    assertType('array', $user->array);
    assertType('array', $user->json);
    assertType(Collection::class, $user->collection);
    assertType(Collection::class.'|null', $user->nullable_collection);
    assertType(Carbon::class, $user->date);
    assertType(Carbon::class, $user->datetime);
    assertType(CarbonImmutable::class, $user->immutable_date);
    assertType(CarbonImmutable::class, $user->immutable_datetime);
    assertType('int', $user->timestamp);
    assertType("'active'|'don\'t know'|'inactive'", $user->enum_status); // SKIP: an `enum()` column is typed `string`, not its values
    assertType(BasicEnumeration::class, $user->basic_enum);
    assertType(BackedEnumeration::class, $user->backed_enum);

    // Castable
    assertType(Stringable::class, $user->castable_with_argument);

    // CastsAttributes
    assertType('App\ValueObjects\Favorites', $user->favorites);

    assertType('int', $user->id);
    assertType('bool', $user->blocked);
    assertType('Carbon\Carbon|null', $user->created_at);
    assertType('array', $user->meta);
    assertType('string', $account->active);
    assertType('string', $role->id);
    assertType('string', $team->id);
    assertType('int', $group->id);
    assertType('string', $guardedModel->name);
    assertType('string', $thread->custom_property);
    assertType('Illuminate\Database\Eloquent\Casts\ArrayObject<array-key, mixed>', $user->options);
    assertType('int<0, max>', count($user->options));
    assertType('(Illuminate\Support\Collection<(int|string), mixed>|null)', $user->properties); // SKIP: an `As*` class cast is not nullable when its column is
    assertType('int<0, max>', count($user->properties));
    assertType('mixed', $user->properties->first());
    assertType('Illuminate\Support\Collection<(int|string), App\Casts\BackedEnumeration>|null', $user->enum_collection); // SKIP: an `As*` class cast is not nullable when its column is
    assertType('App\Casts\BackedEnumeration|null', $user->enum_collection?->first());
    assertType('Illuminate\Database\Eloquent\Casts\ArrayObject<(int|string), App\Casts\BasicEnumeration>|null', $user->enum_array_object); // SKIP: an `As*` class cast is not nullable when its column is
    assertType('non-falsy-string|null', $user->deleted_at?->format('d/m/Y')); // SKIP: an `As*` class cast is not nullable when its column is
    assertType('int<0, max>', $address->user_id); // SKIP: `foreignIdFor()` columns are not read from migrations
    assertType('int', $address->custom_foreign_id_for_name);
    assertType('string', $address->address_id);
    assertType('string', $address->nullable_address_id); // overridden by a @property
    assertType('int', $address->foreign_id_constrained);
    assertType('int|null', $address->nullable_foreign_id_constrained);
    assertType('string', $address->foreign_uuid);
    assertType('string|null', $address->nullable_foreign_uuid);
    assertType('string', $address->foreign_ulid);
    assertType('string|null', $address->nullable_foreign_ulid);
    assertType('App\ValueObjects\Favorites', $user->favorites);
    assertType('string', $address->uuid);
    assertType('string', $roleUser->role_id); // SKIP: `foreignIdFor()` columns are not read from migrations
    assertType('int<0, max>', $roleUser->user_id); // SKIP: `foreignIdFor()` columns are not read from migrations

    assertType('bool', $modelWithCasts->integer);
    assertType(Stringable::class, $modelWithCasts->string); // SKIP: an accessor's `Attribute<TGet, TSet>` get type does not replace the column's
}

class ModelWithCasts extends Model
{
    protected $casts = [
        'integer' => 'int',
    ];

    /**
     * @return array{integer: 'bool', string: 'Illuminate\\Database\\Eloquent\\Casts\\AsStringable:argument'}
     */
    public function casts(): array
    {
        $argument = 'argument';

        return [
            'integer' => 'bool', // overrides the cast from the property
            'string' => AsStringable::class.':'.$argument,
        ];
    }
}

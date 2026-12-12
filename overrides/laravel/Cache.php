<?php

namespace Illuminate\Support\Facades;

/**
 * The facade's generated tags drop the template the repository's methods
 * carry, so the cached value would be `mixed`.
 *
 * @method static TCacheValue remember<TCacheValue>(\UnitEnum|string $key, \Closure|\DateTimeInterface|\DateInterval|int|null $ttl, \Closure(): TCacheValue $callback)
 * @method static TCacheValue rememberForever<TCacheValue>(\UnitEnum|string $key, \Closure(): TCacheValue $callback)
 * @method static TCacheValue sear<TCacheValue>(\UnitEnum|string $key, \Closure(): TCacheValue $callback)
 * @method static TCacheValue flexible<TCacheValue>(\UnitEnum|string $key, array $ttl, callable(): TCacheValue $callback)
 * @method static TCacheValue withoutOverlapping<TCacheValue>(\UnitEnum|string $key, callable(): TCacheValue $callback)
 */
class Cache
{
}

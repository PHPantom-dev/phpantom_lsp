<?php

namespace RedisDriverPredis;

use Illuminate\Support\Facades\Redis;

use function PHPStan\Testing\assertType;

function test(): void
{
    // #907 — predis return types differ from phpredis
    assertType('int', Redis::hexists('h', 'field')); // SKIP: Redis facade calls are not typed by the configured client
    assertType('string|null', Redis::zscore('z', 'member')); // SKIP: Redis facade calls are not typed by the configured client

    $connection = Redis::connection();
    assertType('Illuminate\Redis\Connections\PredisConnection', $connection); // SKIP: Redis facade calls are not typed by the configured client
}

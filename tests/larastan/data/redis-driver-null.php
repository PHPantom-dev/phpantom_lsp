<?php

namespace RedisDriverNull;

use Illuminate\Support\Facades\Redis;

use function PHPStan\Testing\assertType;

function test(): void
{
    // testbench database.redis.client defaults to phpredis, so null resolves there
    assertType('array<int, mixed>|Redis', Redis::pipeline(function ($pipe): void { // SKIP: Redis facade calls are not typed by the configured client
        $pipe->set('foo', 'bar');
    }));
    assertType('Illuminate\Redis\Connections\PhpRedisConnection', Redis::connection()); // SKIP: Redis facade calls are not typed by the configured client
}

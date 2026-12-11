<?php

namespace Illuminate\Redis\Connections;

use Closure;
use Illuminate\Contracts\Redis\Connection as ConnectionContract;
use Illuminate\Support\Collection;
use Predis\Command\Argument\ArrayableArgument;
use Predis\Connection\ConnectionException;

/**
 * @mixin \Predis\Client
 */
class PredisConnection extends Connection implements ConnectionContract
{
    /**
     * The Predis client.
     *
     * @var \Predis\Client
     */
    protected $client;

    /**
     * The connection configuration array.
     *
     * @var array
     */
    protected $config;

    /**
     * Create a new Predis connection.
     *
     * @param  \Predis\Client  $client
     */
    public function __construct($client, array $config = [])
    {}

    /**
     * Scan all keys based on options.
     *
     * @param  mixed  $cursor
     * @param  array  $options
     * @return array|false
     */
    public function scan($cursor = 0, $options = [])
    {}

    /**
     * Scan the given sorted set for all values based on options.
     *
     * @param  string  $key
     * @param  mixed  $cursor
     * @param  array  $options
     * @return array|false
     */
    public function zscan($key, $cursor = 0, $options = [])
    {}

    /**
     * Scan the given hash for all values based on options.
     *
     * @param  string  $key
     * @param  mixed  $cursor
     * @param  array  $options
     * @return array|false
     */
    public function hscan($key, $cursor = 0, $options = [])
    {}

    /**
     * Scan the given set for all values based on options.
     *
     * @param  string  $key
     * @param  mixed  $cursor
     * @param  array  $options
     * @return array|false
     */
    public function sscan($key, $cursor = 0, $options = [])
    {}

    /**
     * Subscribe to a set of given channels for messages.
     *
     * @param  array|string  $channels
     * @param  string  $method
     * @return void
     */
    public function createSubscription($channels, Closure $callback, $method = 'subscribe')
    {}

    /**
     * Execute commands that can safely run twice in a pipeline, retrying once after a disconnect.
     *
     * With $atomic, the commands run in a transaction that is sent in the same round trip.
     *
     * @return array
     *
     * @internal
     */
    public function idempotentPipeline(callable $callback, bool $atomic = false)
    {}

    /**
     * Run a command against the Redis database.
     *
     * @param  string  $method
     * @return mixed
     *
     * @throws \Predis\Connection\ConnectionException
     */
    public function command($method, array $parameters = [])
    {}

    /**
     * Parse the command's parameters for event dispatching.
     *
     * @return array
     */
    protected function parseParametersForEvent(array $parameters)
    {}
}

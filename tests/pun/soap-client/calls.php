<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/soap-client/calls.php. See README.md.

namespace App;

use SoapClient;

final class Weather extends SoapClient
{
    public function today(): mixed
    {
        return $this->getForecast(['day' => 1]);
    }
}

final class Magic
{
    /** @param array<mixed> $arguments */
    public function __call(string $name, array $arguments): mixed
    {
        return null;
    }
}

function operations(SoapClient $client, Weather $weather, Magic $magic): void
{
    assertType('mixed', $client->download(['id' => 1]));
    assertType('mixed', $weather->getForecast());
    assertType('array|null', $client->__getFunctions());
    $magic->download();
}

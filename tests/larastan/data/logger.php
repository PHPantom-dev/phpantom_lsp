<?php

namespace Logger;

use Illuminate\Log\Logger;

use function PHPStan\Testing\assertType;

function test(Logger $logger): void
{
    assertType('array<int, Monolog\Handler\HandlerInterface>', $logger->getHandlers()); // SKIP: a call a class forwards through `__call` is not typed from the class it forwards to
}

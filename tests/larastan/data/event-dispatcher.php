<?php

namespace EventDispatcherTypes;

use Illuminate\Contracts\Events\Dispatcher as DispatcherContract;
use Illuminate\Events\Dispatcher;
use Illuminate\Support\Facades\Event;
use function PHPStan\Testing\assertType;

function dispatch(Dispatcher $dispatcher, DispatcherContract $contract, bool $halt): void
{
    assertType('mixed', $dispatcher->dispatch('event', [], true)); // SKIP: Laravel return types an argument decides
    assertType('mixed', $contract->dispatch('event', [], true)); // SKIP: Laravel return types an argument decides
    assertType('mixed', Event::dispatch('event', [], true)); // SKIP: Laravel return types an argument decides
    assertType('mixed', $dispatcher->dispatch('event', halt: $halt)); // SKIP: Laravel return types an argument decides
    assertType('list<mixed>|null', $dispatcher->dispatch('event')); // SKIP: Laravel return types an argument decides
    assertType('array<mixed>|null', $contract->dispatch('event'));
    assertType('array<mixed>|null', Event::dispatch('event'));
    assertType('mixed', Event::dispatch(halt: true, event: new \stdClass())); // SKIP: Laravel return types an argument decides
}

function fake(): void
{
    assertType('Illuminate\Support\Collection', Event::dispatched('event'));
    assertType('bool', Event::hasDispatched('event'));
    assertType('array', Event::dispatchedEvents());
    assertType('Illuminate\Support\Testing\Fakes\EventFake', Event::except('event'));
    assertType('null', Event::assertDispatched('event'));
}

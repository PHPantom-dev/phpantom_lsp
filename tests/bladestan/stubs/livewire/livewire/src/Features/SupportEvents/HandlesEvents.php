<?php

namespace Livewire\Features\SupportEvents;

use function Livewire\store;

trait HandlesEvents
{
    protected $listeners = [];

    protected function getListeners() {}

    public function dispatch($event, ...$params)
    {}
}

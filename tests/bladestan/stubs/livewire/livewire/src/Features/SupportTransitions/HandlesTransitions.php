<?php

namespace Livewire\Features\SupportTransitions;

use function Livewire\store;

trait HandlesTransitions
{
    public function transition($type = null, $skip = false)
    {}

    public function skipTransition()
    {}
}

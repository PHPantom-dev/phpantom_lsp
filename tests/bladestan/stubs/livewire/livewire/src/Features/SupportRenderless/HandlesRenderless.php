<?php

namespace Livewire\Features\SupportRenderless;

use Livewire\Features\SupportAttributes\AttributeLevel;

use function Livewire\store;

trait HandlesRenderless
{
    public function renderless()
    {}

    public function skipRender($html = null)
    {}

    public function shouldSkipRender()
    {}

    public function isRenderlessMethod($method)
    {}

}

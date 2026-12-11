<?php

namespace Livewire\Concerns;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Support\Arr;
use Livewire\Drawer\Utils;
use Livewire\Form;

trait InteractsWithProperties
{
    public function hasProperty($prop)
    {}

    public function getPropertyValue($name)
    {}

    public function fill($values)
    {}

    public function reset(...$properties)
    {}

    public function resetExcept(...$properties)
    {}

    public function pull($properties = null)
    {}

    public function only($properties)
    {}

    public function except($properties)
    {}

    public function all()
    {}
}

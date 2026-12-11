<?php

namespace Livewire\Features\SupportRedirects;

use function Livewire\store;

trait HandlesRedirects
{
    public function redirect($url, $navigate = false)
    {}

    public function redirectRoute($name, $parameters = [], $absolute = true, $navigate = false)
    {}

    public function redirectIntended($default = '/', $navigate = false)
    {}

    public function redirectAction($name, $parameters = [], $absolute = true, $navigate = false)
    {}
}

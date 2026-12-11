<?php

namespace Livewire;

use Livewire\Features\SupportValidation\HandlesValidation;
use Livewire\Features\SupportTransitions\HandlesTransitions;
use Livewire\Features\SupportStreaming\HandlesStreaming;
use Livewire\Features\SupportSlots\HandlesSlots;
use Livewire\Features\SupportReleaseTokens\HandlesReleaseTokens;
use Livewire\Features\SupportRedirects\HandlesRedirects;
use Livewire\Features\SupportPageComponents\HandlesPageComponents;
use Livewire\Features\SupportJsEvaluation\HandlesJsEvaluation;
use Livewire\Features\SupportIslands\HandlesIslands;
use Livewire\Features\SupportFormObjects\HandlesFormObjects;
use Livewire\Features\SupportEvents\HandlesEvents;
use Livewire\Features\SupportHtmlAttributeForwarding\HandlesHtmlAttributeForwarding;
use Livewire\Features\SupportDisablingBackButtonCache\HandlesDisablingBackButtonCache;
use Livewire\Features\SupportAttributes\HandlesAttributes;
use Livewire\Features\SupportRenderless\HandlesRenderless;
use Livewire\Exceptions\PropertyNotFoundException;
use Livewire\Concerns\InteractsWithProperties;
use Illuminate\Support\Traits\Macroable;
use Illuminate\Foundation\Auth\Access\AuthorizesRequests;
use BadMethodCallException;

abstract class Component
{
    use Macroable { __call as macroCall; }

    use AuthorizesRequests;
    use InteractsWithProperties;
    use HandlesEvents;
    use HandlesIslands;
    use HandlesRedirects;
    use HandlesTransitions;
    use HandlesStreaming;
    use HandlesAttributes;
    use HandlesValidation;
    use HandlesFormObjects;
    use HandlesJsEvaluation;
    use HandlesReleaseTokens;
    use HandlesPageComponents;
    use HandlesDisablingBackButtonCache;
    use HandlesSlots;
    use HandlesHtmlAttributeForwarding;
    use HandlesRenderless;

    protected $__id;
    protected $__name;

    function id()
    {}

    function setId($id)
    {}

    function getId()
    {}

    function setName($name)
    {}

    function getName()
    {}

    function forceRender()
    {}

    function skipMount()
    {}

    function skipHydrate()
    {}

    function hasProvidedView()
    {}

    function getProvidedView()
    {}

    function __isset($property)
    {}

    function __get($property)
    {}

    function __unset($property)
    {}

    function __call($method, $params)
    {}

    public function tap($callback)
    {}
}

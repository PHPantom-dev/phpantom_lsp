<?php

namespace Livewire\Features\SupportAttributes;

trait HandlesAttributes
{
    protected AttributeCollection $attributes;

    function getAttributes()
    {}

    function setPropertyAttribute($property, $attribute)
    {}

    function mergeOutsideAttributes(AttributeCollection $attributes)
    {}
}

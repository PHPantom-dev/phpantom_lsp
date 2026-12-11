<?php

namespace Livewire\Features\SupportHtmlAttributeForwarding;

trait HandlesHtmlAttributeForwarding
{
    protected array $htmlAttributes = [];

    public function withHtmlAttributes(array $attributes): self
    {}

    public function getHtmlAttributes(): array
    {}
}

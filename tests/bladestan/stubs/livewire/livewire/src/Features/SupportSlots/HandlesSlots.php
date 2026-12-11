<?php

namespace Livewire\Features\SupportSlots;

trait HandlesSlots
{
    /**
     * Parent concerns...
     */
    protected array $slotsForSkippedChildRenders = [];

    public function getSlotsForSkippedChildRenders()
    {}

    public function withChildSlots(array $slots, $childId)
    {}

    /**
     * Child concerns...
     */
    protected array $slots = [];

    public function getSlots()
    {}

    public function withSlots(array $slots, $parent = null): self
    {}

    public function withPlaceholderSlots(array $slots): self
    {}

    public function withHydratedSlots(array $slots): self
    {}


}

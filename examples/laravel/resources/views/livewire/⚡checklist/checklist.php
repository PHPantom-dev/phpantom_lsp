<?php

use Livewire\Component;

new class extends Component {
    /** @var list<string> */
    public array $items = [];

    public string $draft = '';

    public function add(): void
    {
        $this->items[] = $this->draft;
        $this->draft = '';
    }
};

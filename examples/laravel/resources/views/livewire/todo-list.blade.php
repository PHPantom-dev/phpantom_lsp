<?php

use Livewire\Component;

new class extends Component {
    /** @var list<string> */
    public array $todos = [];

    public string $draft = '';

    public function add(): void
    {
        $this->todos[] = $this->draft;
        $this->draft = '';
    }
};
?>

{{-- A single-file component: Livewire renders the rest of this template
     with the class above bound to $this and its public properties as
     variables. --}}
<div>
    {{-- Try: Ctrl+Click `draft` or `add` to jump to the member, or clear a
         value and trigger completion to list the candidates. --}}
    <input wire:model="draft">
    <button wire:click="add">Add</button>

    <ul>
        {{-- Try: hover `$todo` to see string. --}}
        @foreach ($todos as $todo)
            <li>{{ $todo }}</li>
        @endforeach
    </ul>

    {{-- Try: type `$this->` to list the component's members. --}}
    <p>{{ count($this->todos) }} to do</p>
</div>

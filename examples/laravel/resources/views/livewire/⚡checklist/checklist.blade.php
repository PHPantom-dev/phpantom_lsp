{{-- A multi-file component: Livewire renders this view with the class in
     checklist.php beside it bound to $this and its public properties as
     variables. --}}
<div>
    {{-- Try: Ctrl+Click `draft` or `add` to jump to the member in
         checklist.php, or clear a value and trigger completion to list the
         candidates. --}}
    <input wire:model="draft">
    <button wire:click="add">Add</button>

    <ul>
        {{-- Try: hover `$item` to see string. --}}
        @foreach ($items as $item)
            <li>{{ $item }}</li>
        @endforeach
    </ul>

    {{-- Try: type `$this->` to list the component's members. --}}
    <p>{{ count($this->items) }} items</p>
</div>

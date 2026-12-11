{{-- The view of App\Livewire\Counter.  Livewire renders it with the
     component bound to $this and its public properties as variables. --}}
<div>
    <h2>{{ $label }}: {{ $count }}</h2>

    {{-- wire:model binds a public property, and wire:click (like
         wire:submit and the other event listeners) calls a public method.

         Try: Ctrl+Click `label` or `increment` to jump to the member, or
         clear a value and trigger completion to list the candidates. --}}
    <input wire:model.live="label">
    <button wire:click="increment">+</button>
    <button wire:click="resetCount">Reset</button>

    {{-- Try: hover `decrement` and `labell` to see them reported, since
         Counter declares neither. --}}
    <button wire:click="decrement">-</button>
    <input wire:model="labell">
</div>

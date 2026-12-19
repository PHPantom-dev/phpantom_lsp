{{-- The view of App\Filament\Pages\BakerySettings, named by its $view
     property.  Like any Livewire view, it renders with the page bound to
     $this and the page's public properties as variables.

     Try: hover `$bakeryName`, or trigger completion after `$this->`. --}}
<x-filament-panels::page>
    <h2>{{ $bakeryName }} opens at {{ $openingHour }}:00</h2>

    <button wire:click="save">{{ $this->getTitle() }}</button>
</x-filament-panels::page>

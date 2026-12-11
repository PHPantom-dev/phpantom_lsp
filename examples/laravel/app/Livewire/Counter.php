<?php

namespace App\Livewire;

use Livewire\Component;

/**
 * A class-based Livewire component.  `<livewire:counter>` and
 * `Route::livewire('/counter', 'counter')` both name it, and
 * `resources/views/livewire/counter.blade.php` is its view.
 */
class Counter extends Component
{
    public int $count = 0;

    public string $label = 'Loaves baked';

    public function increment(): void
    {
        $this->count++;
    }

    public function resetCount(): void
    {
        $this->count = 0;
    }

    public function render()
    {
        return view('livewire.counter');
    }
}

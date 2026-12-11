<?php

namespace TestComponentType;

use Illuminate\Foundation\Testing\Concerns\InteractsWithViews;
use Illuminate\Testing\TestComponent;
use Illuminate\View\Component;

use function PHPStan\Testing\assertType;

class Alert extends Component
{
    public string $type = 'info';

    public function isDismissible(): bool
    {
        return true;
    }

    public function render(): string
    {
        return '';
    }
}

class AlertTest
{
    use InteractsWithViews;

    public function test(): void
    {
        $component = $this->component(Alert::class);

        assertType('Illuminate\Testing\TestComponent<TestComponentType\Alert>', $component); // SKIP: `TestComponent` does not forward to the component it wraps
        assertType('TestComponentType\Alert', $component->component); // SKIP: `TestComponent` does not forward to the component it wraps

        // Calls and property reads are forwarded to the component.
        assertType('bool', $component->isDismissible()); // SKIP: `TestComponent` does not forward to the component it wraps
        assertType('string', $component->type); // SKIP: `TestComponent` does not forward to the component it wraps
        assertType('*ERROR*', $component->doesNotExist());

        // Macros take precedence.
        assertType('Illuminate\Testing\TestComponent<TestComponentType\Alert>', $component->testComponentMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    }
}

function test(TestComponent $component): void
{
    assertType('bool', $component->shouldRender()); // SKIP: `TestComponent` does not forward to the component it wraps
    assertType('*ERROR*', $component->isDismissible());
    assertType('Illuminate\Testing\TestComponent', $component->testComponentMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
}

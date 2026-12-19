<?php

namespace App\Filament\Pages;

use Filament\Pages\Page;

/**
 * A Filament page.  It writes no `render()` of its own: the one it inherits
 * renders the view `$view` names, so that view is backed by this class.
 */
class BakerySettings extends Page
{
    // Try: Ctrl+Click the view name to open the template, or clear it and
    // trigger completion to list the views.
    protected string $view = 'filament.pages.bakery-settings';

    public string $bakeryName = 'Corner Bakery';

    public int $openingHour = 7;

    public function save(): void
    {
    }
}

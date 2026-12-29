<?php

namespace App\Modules\Reviews;

use Illuminate\Support\ServiceProvider;

/**
 * RouteServiceProvider registers every module's provider in a loop, so no
 * list names this one.  PHPantom finds it through `[laravel.modules]` in
 * .phpantom.toml.
 */
class ReviewsServiceProvider extends ServiceProvider
{
    protected string $name = 'reviews';

    public function register(): void
    {
        $this->mergeConfigFrom(__DIR__ . '/config.php', $this->name);
    }
}

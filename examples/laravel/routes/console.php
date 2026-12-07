<?php

use Illuminate\Support\Facades\Artisan;

// A closure command has no class, only the signature it is registered with.
// `Demo::artisanCommands()` calls it by name like any class-based command.
Artisan::command('bakery:greet {baker} {--loud}', function (string $baker) {
    $this->info($this->option('loud') ? strtoupper("Hello, $baker!") : "Hello, $baker!");
})->purpose('Greet a baker');

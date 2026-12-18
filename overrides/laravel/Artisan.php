<?php

namespace Illuminate\Support\Facades;

/**
 * The closure a command is registered with runs bound to the command.
 */
class Artisan
{
    /**
     * @param-closure-this \Illuminate\Foundation\Console\ClosureCommand $callback
     */
    public static function command($signature, $callback) {}
}

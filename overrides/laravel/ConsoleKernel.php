<?php

namespace Illuminate\Foundation\Console;

/**
 * The closure a command is registered with runs bound to the command.
 */
class Kernel
{
    /**
     * @param-closure-this \Illuminate\Foundation\Console\ClosureCommand $callback
     */
    public function command($signature, $callback) {}
}

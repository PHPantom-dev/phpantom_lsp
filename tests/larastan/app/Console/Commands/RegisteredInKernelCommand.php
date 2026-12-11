<?php

namespace App\Console\Commands;

use Illuminate\Console\Command;

use function PHPStan\Testing\assertType;

class RegisteredInKernelCommand extends Command
{
    protected $signature = 'registered-in-kernel {argument} {--option=}';

    protected $description = 'Dummy command registered through the $commands property of the console kernel.';

    public function handle(): void
    {
        assertType('array{argument: string}', $this->argument()); // SKIP: console arguments and options are not read from the command signature
        assertType('string', $this->argument('argument'));
        assertType('string|null', $this->option('option'));

        assertType('bool', $this->hasArgument('argument'));
        assertType('bool', $this->hasArgument('undefinedArgument'));
        assertType('bool', $this->hasOption('option'));
    }

    public function undefinedInput(): void
    {
        $this->argument('undefinedArgument');
        $this->option('undefinedOption');
    }
}

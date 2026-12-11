<?php

namespace App\Console\Commands;

use Illuminate\Console\Command;

use function PHPStan\Testing\assertType;

class BazCommand extends Command
{
    protected $signature = 'baz {optionalArgumentArray?*}';

    protected $description = 'Dummy command used to test console command types.';

    public function handle(): void
    {
        assertType('array{optionalArgumentArray: array<int, string>}', $this->argument()); // SKIP: console arguments and options are not read from the command signature
        assertType('array{optionalArgumentArray: array<int, string>}', $this->arguments()); // SKIP: console arguments and options are not read from the command signature
        assertType('array<int, string>', $this->argument('optionalArgumentArray')); // SKIP: console arguments and options are not read from the command signature

        assertType('bool', $this->hasArgument('optionalArgumentArray'));
    }
}

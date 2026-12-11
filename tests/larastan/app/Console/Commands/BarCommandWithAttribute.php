<?php

namespace App\Console\Commands;

use Illuminate\Console\Command;

use Symfony\Component\Console\Attribute\AsCommand;

use function PHPStan\Testing\assertType;

#[AsCommand(
    name: 'bar2',
    description: 'Dummy command used to test console command types.'
)]
class BarCommandWithAttribute extends Command
{
    protected $signature = 'bar2 {argumentArray*} {--optionArray=*}';

    protected $description = 'Dummy command used to test console command types.';

    public function handle(): void
    {
        assertType('array{argumentArray: array<int, string>}', $this->argument()); // SKIP: console arguments and options are not read from the command signature
        assertType('array{argumentArray: array<int, string>}', $this->arguments()); // SKIP: console arguments and options are not read from the command signature
        assertType('array<int, string>', $this->argument('argumentArray')); // SKIP: console arguments and options are not read from the command signature

        assertType('bool', $this->hasArgument('argumentArray'));

//        assertType('array{optionArray: array<int, string|null>, help: bool, quiet: bool, verbose: bool, version: bool, ansi: bool|null, no-interaction: bool, env: string|null}', $this->options());
//        assertType('array{optionArray: array<int, string|null>, help: bool, quiet: bool, verbose: bool, version: bool, ansi: bool|null, no-interaction: bool, env: string|null}', $this->option());
        assertType('array<int, string|null>', $this->option('optionArray')); // SKIP: console arguments and options are not read from the command signature

        assertType('bool', $this->hasOption('optionArray'));
    }
}

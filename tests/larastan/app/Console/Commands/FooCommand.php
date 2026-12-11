<?php

namespace App\Console\Commands;

use Illuminate\Console\Command;

use function PHPStan\Testing\assertType;

class FooCommand extends Command
{
    protected $signature = 'foo {argument} {optionalArg?} {optionalArgWithDefault=1} {--O|option} {--optionWithValue=}';

    protected $description = 'Dummy command used to test console command types.';

    public function handle(): void
    {
        assertType('array{argument: string, optionalArg: string|null, optionalArgWithDefault: string}', $this->argument()); // SKIP: console arguments and options are not read from the command signature
        assertType('array{argument: string, optionalArg: string|null, optionalArgWithDefault: string}', $this->arguments()); // SKIP: console arguments and options are not read from the command signature
        assertType('string', $this->argument('argument'));
        assertType('string|null', $this->argument('optionalArg'));
        assertType('string', $this->argument('optionalArgWithDefault'));
//        assertType('array|bool|string|null', $this->argument('foobar'));

        assertType('bool', $this->hasArgument('argument'));
        assertType('bool', $this->hasArgument('optionalArg'));
        assertType('bool', $this->hasArgument('optionalArgWithDefault'));
        assertType('bool', $this->hasArgument('foobar'));

//        assertType('array{option: bool, optionWithValue: string|null, help: bool, quiet: bool, verbose: bool, version: bool, ansi: bool|null, no-interaction: bool, env: string|null}', $this->options());
//        assertType('array{option: bool, optionWithValue: string|null, help: bool, quiet: bool, verbose: bool, version: bool, ansi: bool|null, no-interaction: bool, env: string|null}', $this->option());
        assertType('bool', $this->option('O')); // SKIP: console arguments and options are not read from the command signature
        assertType('bool', $this->option('option'));
        assertType('string|null', $this->option('optionWithValue'));
        assertType('bool', $this->option('help')); // SKIP: console arguments and options are not read from the command signature
        assertType('bool', $this->option('v')); // SKIP: console arguments and options are not read from the command signature
//        assertType('array|bool|string|null', $this->option('foobar'));

        assertType('bool', $this->hasOption('O'));
        assertType('bool', $this->hasOption('option'));
        assertType('bool', $this->hasOption('optionWithValue'));
        assertType('bool', $this->hasOption('help'));
        assertType('bool', $this->hasOption('v'));
        assertType('bool', $this->hasOption('foobar'));
    }
}

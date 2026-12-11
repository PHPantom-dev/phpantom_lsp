<?php

namespace ConfigFileScope;

use function PHPStan\Testing\assertType;

function callerWithSameVariable(): void
{
    $hosts = 123;

    assertType('non-empty-list<string>', config('scopevars.hosts')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
}

function callerWithoutVariable(): void
{
    assertType('non-empty-list<string>', config('scopevars.hosts')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
}

function phpDocUsesConfigFileImports(): void
{
    assertType('Illuminate\Support\Collection<int, string>', config('scopedoc.items')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
}

function returnInsideClosureIsNotTheConfig(): void
{
    assertType('lowercase-string', config('scopeclosure.v')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
}

function conditionalReturnHasNoSingleValue(): void
{
    // Larastan says `mixed`; both branches of the condition are strings.
    assertType('string', config('scopeconditional.v'));
}

function variableFromIncludeIsUnknown(): void
{
    assertType('mixed', config('scopeinclude.v'));
}

function selfReference(): void
{
    // Larastan says `'larastan'`. PHPantom types a config value by its general type, since config can change at runtime.
    assertType('string', config('scopeself.name'));
    assertType('mixed', config('scopeself.early'));
    assertType("'larastan'", config('scopeself.late')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
}

function readsOtherConfigFile(): void
{
    assertType("'leaf'", config('scopereader.v')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
    assertType("'leaf'", config('scopereader.inline')); // SKIP: a config value computed from the file's variables, closures or conditions is not typed
}

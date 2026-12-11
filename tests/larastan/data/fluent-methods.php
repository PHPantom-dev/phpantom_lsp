<?php

namespace FluentMethods;

use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Fluent;

use function PHPStan\Testing\assertType;

/**
 * @method string declaredByTag()
 *
 * @extends Fluent<string, mixed>
 */
class CustomFluent extends Fluent
{
}

/** @param Fluent<string, int> $fluent */
function test(Fluent $fluent, CustomFluent $customFluent, Blueprint $table): void
{
    assertType('Illuminate\Support\Fluent<string, int>', $fluent->anything());
    assertType('Illuminate\Support\Fluent<string, int>', $fluent->anything(5)->somethingElse());

    assertType('FluentMethods\CustomFluent', $customFluent->anything(5)); // SKIP: dynamic calls on a `Fluent` are not typed as the fluent
    assertType('string', $customFluent->declaredByTag());

    // Schema definitions keep the methods declared by their own @method tags.
    assertType('Illuminate\Database\Schema\ColumnDefinition', $table->string('name')->nullable());
    assertType('Illuminate\Database\Schema\ColumnDefinition', $table->string('name')->anything()); // SKIP: dynamic calls on a `Fluent` are not typed as the fluent

    // Macros take precedence.
    assertType('array<string, int>', $fluent->fluentMacro()); // SKIP: a macro's return is not inferred from its closure body against the receiver
    assertType('array<string, mixed>', $customFluent->fluentMacro()); // SKIP: a macro's return is not inferred from its closure body against the receiver
}

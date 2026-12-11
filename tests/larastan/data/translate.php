<?php

declare(strict_types=1);

namespace Translate;

use function PHPStan\Testing\assertType;

function test(): void
{
    assertType('Illuminate\Contracts\Translation\Translator', trans());
    assertType('(array|string)', trans('foo')); // SKIP: `trans()` and `__()` are typed with an array of values instead of `array`
    assertType('(array|string)', trans('Hi :name', ['name' => 'Niek'])); // SKIP: `trans()` and `__()` are typed with an array of values instead of `array`

    assertType('null', __());
    assertType('(array|string)', __('foo')); // SKIP: `trans()` and `__()` are typed with an array of values instead of `array`
    assertType('(array|string)', __('Hi :name', ['name' => 'Niek'])); // SKIP: `trans()` and `__()` are typed with an array of values instead of `array`
}

<?php

namespace IlluminateView;

use function PHPStan\Testing\assertType;

function test(string $view): void
{
    if (view()->exists($view)) {
        assertType('view-string', $view); // SKIP: `view()->exists()` does not narrow the view name
    }

    assertType('string', $view);
}

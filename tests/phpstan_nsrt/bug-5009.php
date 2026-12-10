<?php

declare(strict_types = 1);

namespace Bug5009;

use Closure;
use function PHPStan\Testing\assertType;

$foo = function (): void {};
$bar = $foo->bindTo(null);
assertType('((Closure(): void)|null)', $bar);

$baz = Closure::bind($foo, null);
assertType('((Closure(): void)|null)', $baz);

$newThis = new \stdClass();
$bound = $foo->bindTo($newThis);
assertType('((Closure(): void)|null)', $bound);

$staticBound = Closure::bind($foo, $newThis);
assertType('((Closure(): void)|null)', $staticBound);

$bound2 = $foo->bindTo($newThis, 'stdClass');
assertType('((Closure(): void)|null)', $bound2);

$static = static function (): void {};
$boundStatic = $static->bindTo($newThis);
assertType('null', $boundStatic); // SKIP: a static closure held in a variable can be rebound as far as the engine knows

$boundStaticNull = $static->bindTo(null);
assertType('static-Closure(): void', $boundStaticNull); // SKIP: a static closure held in a variable can be rebound as far as the engine knows

$staticBound2 = Closure::bind($static, $newThis);
assertType('null', $staticBound2); // SKIP: a static closure held in a variable can be rebound as far as the engine knows

$staticBoundNull = Closure::bind($static, null);
assertType('static-Closure(): void', $staticBoundNull); // SKIP: a static closure held in a variable can be rebound as far as the engine knows

/** @var \stdClass|null $maybeNull */
$maybeNull = null;
$boundMaybe = $foo->bindTo($maybeNull);
assertType('((Closure(): void)|null)', $boundMaybe);

$staticBoundMaybe = $static->bindTo($maybeNull);
assertType('((static-Closure(): void)|null)', $staticBoundMaybe); // SKIP: a static closure held in a variable can be rebound as far as the engine knows

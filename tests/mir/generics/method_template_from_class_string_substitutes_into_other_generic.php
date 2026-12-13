<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/method_template_from_class_string_substitutes_into_other_generic.phpt. See README.md.
//
// A method-level `@template T` bound from a `class-string<T>` argument must
// substitute into a *different* generic class's return type through
// `$this->`, mirroring the standalone-function proof in
// `invalid_return_type/class_string_template_substitution.phpt` but for an
// instance method call.

namespace MirMethodTemplateFromClassStringSubstitutesIntoOtherGeneric;

use function PHPStan\Testing\assertType;

/** @template TValue */
class Box {
    /** @param TValue $v */
    public function __construct($v) {}
}

class Container {
    /**
     * @template TValue
     * @param class-string<TValue> $cls
     * @return Box<TValue>
     */
    public function make(string $cls): Box { return new Box(new $cls()); }
}

class Widget {}

$c = new Container();
$box = $c->make(Widget::class);
assertType('Box<Widget>', $box);

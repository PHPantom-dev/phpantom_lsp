<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/subclass_without_own_template_infers_from_ctor_args.phpt. See README.md.
//
// FN: `new IntBox(42)` correctly infers `Box<int>` from constructor args,
// but `new IntBox(42)` (a plain subclass that doesn't redeclare `@template`)
// lost all inference — `class_template_params(IntBox)` returned empty since
// IntBox declares no template of its own, so infer_new_type_params bailed
// out before ever binding T from the constructor argument.

namespace MirSubclassWithoutOwnTemplateInfersFromCtorArgs;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @var T */
    public $value;
    /** @param T $value */
    public function __construct($value) { $this->value = $value; }
    /** @return T */
    public function get() { return $this->value; }
}
class IntBox extends Box {}

$b = new IntBox(42);
$v = $b->get();
assertType('mixed', $v); // mir says `int`; `IntBox` declares no template; PHPStan also gives `mixed`.
$_ = $v;

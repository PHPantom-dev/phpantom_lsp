<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/instance_fcc_template_binding_collision_by_owner.phpt. See README.md.
//
// An instance-method first-class callable (`$w->getValue(...)`) resolving a
// `@return T` declared on an `@extends`-fixed ANCESTOR (not the receiver
// class itself) must use the ancestor's fixed binding, not the receiver's
// own, same-lettered template.

namespace MirInstanceFccTemplateBindingCollisionByOwner;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
class Box {
    /** @var T */
    public $value;

    /** @return T */
    public function getValue() {
        return $this->value;
    }
}

/**
 * @template T
 * @extends Box<int>
 */
class Wrapper extends Box {
    /** @var T */
    public $extra;
}

/** @param Wrapper<string> $w */
function collision(Wrapper $w): void {
    $f = $w->getValue(...);
    assertType('int', $f());
    $_ = $f();
}

// Cross-directional check: Wrapper's OWN member (`extra`, declared directly
// on Wrapper) must still resolve using Wrapper's own T.
/** @param Wrapper<string> $w */
function ownMemberStillCorrect(Wrapper $w): void {
    assertType('string', $w->extra);
    $_ = $w->extra;
}

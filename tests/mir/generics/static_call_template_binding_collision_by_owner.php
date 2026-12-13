<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/static_call_template_binding_collision_by_owner.phpt. See README.md.
//
// A static call (`$w::make()`) resolving a class-level `@return T` declared
// on an `@extends`-fixed ANCESTOR (not the receiver class itself) must use
// the ancestor's fixed binding, not the receiver's own, same-lettered
// template — the two are unrelated template scopes despite sharing the
// conventional name `T`.

namespace MirStaticCallTemplateBindingCollisionByOwner;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
class Box {
    /** @return T */
    public static function make(): mixed {
        return null;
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
    assertType('int', $w::make());
    $_ = $w::make();
}

// Cross-directional check: Wrapper's OWN member (`extra`, declared directly
// on Wrapper) must still resolve using Wrapper's own T.
/** @param Wrapper<string> $w */
function ownMemberStillCorrect(Wrapper $w): void {
    assertType('string', $w->extra);
    $_ = $w->extra;
}

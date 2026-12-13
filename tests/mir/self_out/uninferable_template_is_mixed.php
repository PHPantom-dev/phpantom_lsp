<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/uninferable_template_is_mixed.phpt. See README.md.
//
// A self-out naming a method template that no parameter mentions (`@template
// TNewParent` without `@param TNewParent`) retypes the receiver with `mixed`
// for it, not the template's bound, so a later typed assignment is not
// rejected.

namespace App;

use function PHPStan\Testing\assertType;

interface ParentNode {}

/**
 * @template TParent of ParentNode|null
 */
class Builder
{
    /**
     * @template TNewParent of ParentNode|null
     * @psalm-this-out static<TNewParent>
     * @return $this
     */
    public function setParent(?ParentNode $parent): static
    {
        return $this;
    }
}

final class Tree implements ParentNode
{
    /** @var Builder<static> */
    private Builder $builder;

    public function __construct()
    {
        $builder = new Builder();
        $builder->setParent($this);
        assertType('Builder<ParentNode|null>', $builder); // mir says `App\Builder<mixed>`; the template's bound, as PHPStan gives it.
        $_ = 1;
        $this->builder = $builder;
    }
}

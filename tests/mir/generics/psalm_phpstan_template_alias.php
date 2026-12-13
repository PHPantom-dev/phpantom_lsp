<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/psalm_phpstan_template_alias.phpt. See README.md.
//
// `@psalm-template`/`@phpstan-template` (and their -covariant/-contravariant
// forms) must be recognized as aliases for `@template`, matching the
// existing psalm-/phpstan- alias support for `@param`, `@return`, `@assert`,
// etc. Libraries authored against Psalm/PHPStan specifically often use the
// prefixed form instead of the bare PHPDoc standard tag.

namespace MirPsalmPhpstanTemplateAlias;

use function PHPStan\Testing\assertType;

/**
 * @psalm-template T
 */
class Box {
    /** @param T $x */
    public function __construct($x) {}
}

/**
 * @phpstan-template T
 */
class OtherBox {
    /** @param T $x */
    public function __construct($x) {}
}

$box = new Box(1);
assertType('Box<int>', $box);
echo "ok";

$other = new OtherBox("s");
assertType('OtherBox<string>', $other);
echo "ok";

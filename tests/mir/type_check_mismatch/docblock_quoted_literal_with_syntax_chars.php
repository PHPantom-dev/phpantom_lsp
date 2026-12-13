<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/docblock_quoted_literal_with_syntax_chars.phpt. See README.md.
//
// A quoted literal in a docblock type may contain type syntax (`>`, `<`,
// `,`, `:`, `{`, `(`, `&`) without ending a generic, shape or callable
// early.

namespace MirDocblockQuotedLiteralWithSyntaxChars;

use function PHPStan\Testing\assertType;

/**
 * @param array{op?: '->'|'::', next: int} $shape
 * @param list<'a,b'|'c>d'> $list
 * @param array<'k:v', '{x}'> $map
 * @param array{sep: '(', join: '&'} $chars
 * @param callable('<'): '>' $cb
 * @return array{arrow: '->', rest: int}
 */
function quoted(array $shape, array $list, array $map, array $chars, callable $cb): array {
    assertType('array{op?: "->"|"::", next: int}', $shape);
    assertType('list<"a,b"|"c>d">', $list);
    assertType('array<"k:v", "{x}">', $map);
    assertType('array{sep: "(", join: "&"}', $chars);
    $r = $cb('<');
    assertType('">"', $r);
    /** @var array{op: '->', n: int} $local */
    $local = ['op' => '->', 'n' => 1];
    assertType('array{op: "->", n: int}', $local);
    return ['arrow' => '->', 'rest' => $shape['next']];
}

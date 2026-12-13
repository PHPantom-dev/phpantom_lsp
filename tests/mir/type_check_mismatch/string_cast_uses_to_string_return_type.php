<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/string_cast_uses_to_string_return_type.phpt. See README.md.
//
// `(string) $obj` runs `__toString()`, so the cast takes its declared return
// type. Covers self/named receivers, inherited and interface `__toString`,
// unions with scalars, and a nullable receiver; an untyped-docblock
// `__toString` stays `string`.

namespace MirStringCastUsesToStringReturnType;

use function PHPStan\Testing\assertType;

interface Label {
    /** @return non-empty-string */
    public function __toString(): string;
}

final class Code {
    /** @var non-empty-string */
    private string $value;

    public function __construct(self|string $value) {
        $this->value = $value instanceof self ? (string) $value : 'default';
    }

    /** @return non-empty-string */
    public function __toString(): string { return $this->value; }
}

class Base {
    /** @return numeric-string */
    public function __toString(): string { return '1'; }
}
final class Child extends Base {}

final class Plain {
    public function __toString(): string { return ''; }
}

function casts(Code $c, Child $ch, Label $l, Code|int $u, ?Code $n, Plain $p, Code|Plain $mixed): void {
    $a = (string) $c;
    assertType('non-empty-string', $a);
    $b = (string) $ch;
    assertType('numeric-string', $b);
    $d = (string) $l;
    assertType('non-empty-string', $d);
    $e = (string) $u;
    assertType('non-empty-string', $e);
    $f = (string) $n;
    assertType('string', $f);
    $g = (string) $p;
    assertType('string', $g);
    $h = (string) $mixed;
    assertType('string', $h);
    $_ = [$a, $b, $d, $e, $f, $g, $h];
}

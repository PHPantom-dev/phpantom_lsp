<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/enum_cases_list_accepted_as_enum_and_self.phpt. See README.md.
//
// `cases()`, case-literal unions and `list<Enum::A|Enum::B>` satisfy
// `list<Enum>` / `list<self>` / `self` / `static` in argument and return
// positions.

namespace MirEnumCasesListAcceptedAsEnumAndSelf;

use function PHPStan\Testing\assertType;

enum Suit {
    case A;
    case B;

    /** @return list<self> */
    public static function all(): array { return self::cases(); }

    /** @return list<Suit::A|Suit::B> */
    public static function allCases(): array { return self::cases(); }

    /** @return list<self> */
    public static function fromCaseList(): array { return self::allCases(); }

    /** @return self */
    public static function pick(bool $x) { return $x ? self::A : self::B; }

    /** @return static */
    public static function pickStatic(bool $x) { return $x ? self::A : self::B; }

    /** @param self $s */
    public static function acceptSelf($s): void {}

    public function test(): void {
        $c = self::cases();
        assertType('list{Suit::A, Suit::B}', $c); // mir says `list<Suit>`.
        self::acceptSelf($c[0]);
        self::acceptSelf(self::pick(true));
    }
}

/** @param list<Suit> $x */
function takeList(array $x): void {}

/** @param Suit $x */
function takeEnum($x): void {}

function check(): void {
    takeList(Suit::cases());
    takeList(Suit::allCases());
    /** @var list<Suit::A|Suit::B> $l */
    $l = [];
    takeList($l);
    /** @var Suit::A|Suit::B $u */
    $u = Suit::A;
    takeEnum($u);
    assertType('list<Suit::A|Suit::B>', $l);
    echo 1;
}

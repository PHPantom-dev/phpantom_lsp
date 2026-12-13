<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/docblock_enum_case_resolves_via_use_alias.phpt. See README.md.
//
// `Alias::Case` in a docblock resolves through an aliased `use`, and a wrong
// enum is still rejected.

namespace App\Data {
    enum Err { case X; }
    enum Other { case X; }
}

namespace App\Util {
    /** @template-covariant F */
    final class Res {
        /** @param \Closure(F): \Throwable $onFailure */
        public function get(\Closure $onFailure): int { return 1; }
    }
}

namespace App\UseCase {
    use App\Data\Err as E;
    use App\Util\Res;

    interface Get {
        /** @return Res<E::X> */
        public function one(): Res;
    }
}

namespace App\App {
    use App\Data\Other;
    use App\UseCase\Get;

    function t(Get $g): void {
        $g->one()->get(static fn(Other $e) => new \Exception());
        $r = $g->one();
        assertType('App\\Util\\Res<App\\Data\\Err::X>', $r);
    }
}

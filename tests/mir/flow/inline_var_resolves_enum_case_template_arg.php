<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/inline_var_resolves_enum_case_template_arg.phpt. See README.md.
//
// An inline `@var` resolves `Enum::CASE` in a generic argument against the
// file's imports

namespace N {
    enum Id: string { case INT = 'int'; }

    /** @template U of Id */
    class Box {
        /** @return U */
        public function id(): Id { return Id::INT; }
    }
}

namespace App {
    use N\Box;
    use N\Id;

    function f(mixed $k): void {
        /** @var Box<Id::INT> $box */
        $box = $k;
        $id = $box->id();
        assertType('N\\Id::INT', $id);
        echo $id->value;
    }
}

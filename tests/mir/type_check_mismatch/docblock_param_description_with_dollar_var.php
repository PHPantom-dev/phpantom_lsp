<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/docblock_param_description_with_dollar_var.phpt. See README.md.
//
// @param description text that contains a $var reference must not bleed into
// the type string or replace the declared param name with the $var from the
// description.

namespace MirDocblockParamDescriptionWithDollarVar;

use function PHPStan\Testing\assertType;

/**
 * @param bool $flag Whether the $option should be checked
 */
function checkFlag($flag): void {
    assertType('bool', $flag);
    echo $flag;
}

/**
 * @param string $name The name of the $item to look up
 * @param int $count How many $items to process
 */
function process($name, $count): void {
    assertType('string', $name);
    assertType('int', $count);
    echo $name . $count;
}

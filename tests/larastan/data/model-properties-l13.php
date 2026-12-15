<?php

namespace ModelPropertiesLaravel13;

use App\MemberWithCustomKey;
use App\MemberWithNonIncrementingStringKey;
use App\MemberWithoutTimestampsTable;

use function PHPStan\Testing\assertType;

function test(
    MemberWithoutTimestampsTable $memberWithoutTimestampsTable,
    MemberWithCustomKey $custom,
    MemberWithNonIncrementingStringKey $nonIncrementing
): void {
    assertType('string', $custom->uuid);
    assertType('int', $custom->id);
    assertType('string', $nonIncrementing->id);
    assertType('string|null', $memberWithoutTimestampsTable->created_at); // SKIP: a model without timestamps still types `created_at` as a date
}

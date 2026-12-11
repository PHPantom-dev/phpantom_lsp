<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/short_circuit_assignment_type_propagation.php.
// Each `Mago\confirm()` became an assertType(), and so did each `return` and
// argument Mago checks against a declared type (or expects an issue on).
// See README.md.
namespace MagoShortCircuitAssignment;

use function PHPStan\Testing\assertType;

function maybe_string(): ?string
{
    return rand(0, 1) ? 'hello' : null;
}

function consume(bool $b): bool
{
    return $b;
}

function test_or(): void
{
    $foo = maybe_string();
    $foo !== null || ($foo = '');
    assertType('string', $foo); // SKIP B1078: the path that skips the right operand is not narrowed by the left one
}

function test_low_or(): void
{
    $foo = maybe_string();
    $foo !== null or ($foo = '');
    assertType('string', $foo); // SKIP B1078: the path that skips the right operand is not narrowed by the left one
}

function test_and(): void
{
    $bar = maybe_string();
    $bar === null && ($bar = 'default');
    assertType('string', $bar); // SKIP B1078: the path that skips the right operand is not narrowed by the left one
}

function test_low_and(): void
{
    $bar = maybe_string();
    $bar === null and ($bar = 'default');
    assertType('string', $bar); // SKIP B1078: the path that skips the right operand is not narrowed by the left one
}

function test_and_keeps_unassigned_variable(): void
{
    $nullable = maybe_string();
    $other = 'constant';
    $nullable === null && ($other = 'assigned');
    assertType('string|null', $nullable);
    assertType("'assigned'|'constant'", $other);
}

/**
 * @phpstan-assert string $value
 * @throws \InvalidArgumentException
 */
function require_string(?string $value): bool
{
    if ($value === null) {
        throw new \InvalidArgumentException();
    }

    return rand(0, 1) === 1;
}

function test_and_preserves_unconditional_assertion(?string $value, bool $flag): void
{
    require_string($value) && consume($flag);
    assertType('string', $value); // SKIP an unconditional assertion in the left operand of a `&&` or `||` statement is not applied
}

function test_or_preserves_unconditional_assertion(?string $value, bool $flag): void
{
    require_string($value) || consume($flag);
    assertType('string', $value); // SKIP an unconditional assertion in the left operand of a `&&` or `||` statement is not applied
}

function test_or_nested_left_assignment(?string $value, bool $flag): void
{
    $value !== null || ($value = 'default') && consume($flag);
    assertType('string', $value); // SKIP B1078: the path that skips the right operand is not narrowed by the left one
}

function test_and_nested_left_assignment(?string $value, bool $flag): void
{
    $value === null && (($value = 'default') && consume($flag));
    assertType('string', $value); // SKIP B1078: the path that skips the right operand is not narrowed by the left one
}

function test_or_keeps_unassigned_variable(bool $flag): void
{
    $value = maybe_string();
    $value !== null || consume($flag);
    assertType('string|null', $value);
}

function test_and_keeps_prior_assignment(bool $flag): void
{
    $value = maybe_string();
    $value === null && consume($flag);
    assertType('string|null', $value);
}

function test_or_keeps_conditional_assignment(?string $value, bool $flag): void
{
    $value !== null || $flag && ($value = 'default');
    assertType('string|null', $value);
}

function test_and_keeps_conditional_assignment(?string $value, bool $flag): void
{
    $value === null && ($flag && ($value = 'default'));
    assertType('string|null', $value);
}

function test_or_in_if(?string $value): void
{
    if ($value !== null || ($value = '')) {
        assertType('string', $value);
    } else {
        assertType("''", $value);
    }
    assertType('string', $value);
}

function test_and_in_if(?string $value): void
{
    if ($value === null && ($value = 'default')) {
        assertType("'default'", $value);
    } else {
        assertType('string', $value);
    }
    assertType('string', $value);
}

function test_or_in_if_keeps_conditional_assignment(?string $value, bool $flag): void
{
    if ($value !== null || $flag && ($value = 'default')) {
    }
    assertType('string|null', $value);
}

function test_and_in_if_keeps_conditional_assignment(?string $value, bool $flag): void
{
    if ($value === null && ($flag && ($value = 'default'))) {
    }
    assertType('string|null', $value);
}

function test_low_or_in_if(?string $value): void
{
    if ($value !== null or ($value = '')) {
        assertType('string', $value);
    } else {
        assertType("''", $value);
    }
    assertType('string', $value);
}

function test_low_and_in_if(?string $value): void
{
    if ($value === null and ($value = 'default')) {
        assertType("'default'", $value);
    } else {
        assertType('string', $value);
    }
    assertType('string', $value);
}

function test_negated_or_in_if(?string $value): void
{
    if (!($value !== null || ($value = ''))) {
        assertType("''", $value);
    } else {
        assertType('string', $value);
    }
    assertType('string', $value);
}

function test_negated_and_in_if(?string $value): void
{
    if (!($value === null && ($value = 'default'))) {
        assertType('string', $value);
    } else {
        assertType("'default'", $value);
    }
    assertType('string', $value);
}

function test_assignment_in_if_body(?string $value): void
{
    if ($value !== null || ($value = '')) {
        $value = null;
    }
    assertType("''|null", $value);
}

function test_nullable_assignment_in_if(?string $value): void
{
    if ($value === null && ($value = maybe_string()) !== null) {
        assertType('string', $value);
    }
    assertType('string|null', $value);
}

function test_or_in_if_with_null_assignment(?string $value): void
{
    if ($value !== null || ($value = null)) {
        assertType('string', $value);
        return;
    }
    assertType('null', $value);
}

function test_nested_or_assignment_in_if(?string $value, bool $flag): void
{
    if ($value !== null || $flag && ($value = 'default')) {
        assertType('string', $value); // SKIP B1078: the path that skips the right operand is not narrowed by the left one
        return;
    }
    assertType('null', $value);
}

function test_nested_and_assignment_in_if(?string $value, bool $flag): void
{
    if ($value === null && ($flag && ($value = 'default'))) {
        assertType("'default'", $value);
        return;
    }
    assertType('string|null', $value);
}

/** @phpstan-assert-if-true !null $value */
function has_string(?string $value): bool
{
    return $value !== null;
}

function test_rhs_assertion_after_assignment(?string $value, bool $flag): void
{
    if ($flag && has_string($value = maybe_string())) {
        assertType('string', $value);
        return;
    }
    assertType('string|null', $value);
}

final class NullableStringBox
{
    public function __construct(public ?string $value) {}
}

/** @phpstan-assert-if-true =string $box->value */
function has_box_value(NullableStringBox $box): bool
{
    return $box->value !== null;
}

function test_overwritten_property_assertion(NullableStringBox $box): void
{
    if (has_box_value($box) && (($box = new NullableStringBox(null)) instanceof NullableStringBox)) {
        assertType('string|null', $box->value);
    }
}

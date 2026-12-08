<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coalesce-scope/scope.php. See README.md.

namespace CoalesceScope;

function copiedOffset(array $values): void
{
    $copy = $values['optional'];
    echo $copy;
}

function optionalWrite(?string $value): void
{
    $value ?? ($created = 1);
    echo $created;

    $existing = 2;
    $value ?? ($existing = 3);
    assertType('2|3', $existing);
}

function requiredWrite(): void
{
    $null = null;
    $null ?? ($required = 1);
    echo $required;

    $absent ?? ($alsoRequired = 1);
    echo $alsoRequired;
    echo $absent;
}

function skippedWrite(): void
{
    $set = 'set';
    $set ?? ($skipped = 1);
    echo $skipped;
}

function selfWrite(bool $flag): void
{
    if ($flag) {
        $value = 'set';
    }
    $value ?? ($value = 'fallback');
    echo $value;
    assertType('\'fallback\'|\'set\'', $value);
}

function terminatingWrite(?string $value): void
{
    $existing = 2;
    $value ?? throw new \RuntimeException((string) ($existing = 3));
    assertType('2', $existing);
    assertType('string', $value);
}

function lhsSideEffect(array $values): void
{
    $index = 0;
    $values[$index++] ?? throw new \RuntimeException();
    assertType('1', $index);
}

function sourceCertaintyIsNotCopied(bool $flag): void
{
    if ($flag) {
        $source = 1;
    }
    $copy = $source;
    echo $copy;
    echo $source;
}

function counterfactualAssignment(): void
{
    $defined = 10;
    $defined ??= $defined;
    assertType('10', $defined);

    $plain = 11;
    $plain ?? $plain;
    $outer = 1;
    $outer += ($plain ?? $plain);
    assertType('11', $plain);
}

function nullableAssignment(?int $nullable): void
{
    $nullable ?? assertType('null', $nullable);
    $nullable ??= $nullable;
    assertType('int|null', $nullable);
}

function optionalAssignment(bool $flag): void
{
    if ($flag) {
        $optional = 13;
    }
    $optional ??= $optional;

    $absent ??= $absent;
}

/** @param array<string, int|null> $values */
function nullableOffsetRhs(array $values, string $key): void
{
    $values[$key] ?? assertType('null', $values[$key]); // PHPStan says `int|null`; where the right side runs the entry is missing or null
    assertType('int|null', $values[$key]);
}

/** @param array<string, int|string|null> $values */
function narrowedOffsetRhs(array $values, string $key): void
{
    if (is_string($values[$key])) {
        $values[$key] ?? assertType('*NEVER*', $values[$key]); // PHPStan says `string`; the string is never null, so the right side never runs
        assertType('string', $values[$key]);
    }
}

/** @param array{first: int|null} $values */
function requiredNullableOffsetRhs(array $values): void
{
    $values['first'] ?? assertType('null', $values['first']);
    assertType('int|null', $values['first']);
    assertType('array{first: int|null}', $values); // PHPStan says `array{first: int}|array{first: null}`; the same values
}

/** @param array{first?: int} $values */
function optionalNonnullableOffsetRhs(array $values): void
{
    $values['first'] ?? assertType('array{}', $values);
    assertType('?int', $values['first']); // PHPStan says `int`; the key may be missing, which reads as null
    assertType('array{}|array{first: int}', $values);
}

/** @param array{first?: int|null} $values */
function optionalNullableOffsetRhs(array $values): void
{
    $values['first'] ?? assertType('array{first?: int|null}', $values);
    $values['first'] ?? assertType('null', $values['first']); // PHPStan says `int|null`; where the right side runs the key is missing or null
    assertType('int|null', $values['first']);
    assertType('array{first?: int|null}', $values);
}

/** @param array{first: int|null} $values */
function variableRequiredNullableOffsetRhs(array $values): void
{
    $key = 'first';
    $values[$key] ?? assertType('null', $values[$key]);
    assertType('int|null', $values[$key]);
}

/** @param array<string, int|null> $values */
function nullableOffsetRhsWrite(array $values, string $key): void
{
    $values[$key] ?? ($values[$key] = 7);
    assertType('int', $values[$key]);
}

/** @param array{first: int|null} $values */
function requiredNullableOffsetRhsWrite(array $values): void
{
    $values['first'] ?? ($values['first'] = 'written');
    assertType('\'written\'|int', $values['first']);
    assertType('array{first: \'written\'}|array{first: int}', $values);
}

function actualNullOffsetRhsWrite(): void
{
    $values = ['first' => null];
    $values['first'] ?? ($values['first'] = 'written');
    assertType('\'written\'', $values['first']);
    assertType('array{first: \'written\'}', $values);
}

/** @param array<string, int|string|null> $values */
function narrowedOffsetRhsNullWrite(array $values, string $key): void
{
    if (is_string($values[$key])) {
        $values[$key] ?? ($values[$key] = null);
        assertType('string', $values[$key]); // PHPStan says `string|null`; the string is never null, so the fallback never runs
    }
}

/** @param array<string, int|string|null> $values */
function narrowedOffsetRhsIntegerWrite(array $values, string $key): void
{
    if (is_string($values[$key])) {
        $values[$key] ?? ($values[$key] = 9);
        assertType('string', $values[$key]); // PHPStan says `9|string`; the string is never null, so the fallback never runs
    }
}

/** @param array<string, int|string|null> $values */
function narrowedOffsetRhsReceiverWrite(array $values, string $key): void
{
    if (is_string($values[$key])) {
        $values[$key] ?? ($values = ['other' => 2]);
        assertType('string', $values[$key]); // PHPStan says `int|string|null`; the string is never null, so the fallback never runs
    }
}

/** @param array<string, int|string|null> $values */
function narrowedOffsetRhsIndexWrite(array $values, string $key): void
{
    if (is_string($values[$key])) {
        $values[$key] ?? ($key = 'other');
        assertType('string', $values[$key]); // PHPStan says `int|string|null`; the string is never null, so the fallback never runs
    }
}

/** @param array{first?: int|null} $values */
function optionalOffsetRhsWrite(array $values): void
{
    $values['first'] ?? ($values['first'] = 7);
    assertType('int', $values['first']);
    assertType('array{first: int}', $values);
}

/** @param array{first: int, second: null} $values */
function postfixOffsetCoalesce(array $values): void
{
    $keys = ['first', 'second'];
    $index = 0;
    $values[$keys[$index++]] ?? assertType('1', $index);
    assertType('1', $index);
    assertType('null', $values['second']);
}

/** @param array{first: int} $values */
function nonnullableOffsetCounterfactualRhs(array $values): void
{
    $values['first'] ?? assertType('*NEVER*', $values['first']);
    assertType('int', $values['first']);
}

/** @param array{0: int, 1?: int} $values */
function optionalListOffsetRhs(array $values): void
{
    $values[1] ?? assertType('array{int}', $values);
    assertType('array{0: int, 1?: int}', $values);
}

/** @param array{0: int, 1?: int|null} $values */
function nullableListOffsetRhs(array $values): void
{
    $values[1] ?? assertType('array{0: int, 1?: int|null}', $values);
    assertType('array{0: int, 1?: int|null}', $values);
}

/** @param array{kind: 'present', first: int}|array{kind: 'absent'} $values */
function constantOffsetAlternativesRhs(array $values): void
{
    $values['first'] ?? assertType('array{kind: \'absent\'}', $values);
    assertType('array{kind: \'absent\'}|array{kind: \'present\', first: int}', $values);
}

/** @param array{kind: 'nonnull', first?: int}|array{kind: 'nullable', first?: null} $values */
function nullableOffsetAlternativesRhs(array $values): void
{
    $values['first'] ?? assertType('array{kind: \'nonnull\'}|array{kind: \'nullable\', first?: null}', $values); // PHPStan says `array{kind: 'nonnull', first?: int}|array{kind: 'nullable', first?: null}`; where the right side runs a `nonnull` row has no `first`
    assertType('array{kind: \'nonnull\', first?: int}|array{kind: \'nullable\', first?: null}', $values);
}

/** @param array{nested?: array{first: int|null}} $values */
function nestedOffsetRhs(array $values): void
{
    $values['nested']['first'] ?? assertType('array{nested?: array{first: int|null}}', $values);
    assertType('array{nested?: array{first: int|null}}', $values);
}

/** @param array<int, int|null> $values */
function generalPostfixOffsetRhs(array $values, int $index): void
{
    $values[$index++] ?? assertType('int', $index);
    assertType('int', $index);
    assertType('array<int, int|null>', $values);
}

function nativeOptionalListOffsetRhs(bool $flag): void
{
    $values = $flag ? [1, 2] : [1];
    $values[1] ?? assertType('array{1}', $values);
    assertType('array{0: 1, 1?: 2}', $values);
}

function nativePossiblyEmptyListOffsetRhs(bool $flag): void
{
    $values = $flag ? [1] : [];
    $values[0] ?? assertType('array{}', $values);
    assertType('array{}|array{1}', $values);
}

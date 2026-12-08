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
    $values[$key] ?? assertType('int|null', $values[$key]);
    assertType('int|null', $values[$key]);
}

/** @param array<string, int|string|null> $values */
function narrowedOffsetRhs(array $values, string $key): void
{
    if (is_string($values[$key])) {
        $values[$key] ?? assertType('string', $values[$key]);
        assertType('string', $values[$key]);
    }
}

/** @param array{first: int|null} $values */
function requiredNullableOffsetRhs(array $values): void
{
    $values['first'] ?? assertType('null', $values['first']); // SKIP: a `??` fallback does not see its offset left side as null
    assertType('int|null', $values['first']);
    assertType('array{first: int|null}', $values); // PHPStan says `array{first: int}|array{first: null}`; the same values
}

/** @param array{first?: int} $values */
function optionalNonnullableOffsetRhs(array $values): void
{
    $values['first'] ?? assertType('array{}', $values); // SKIP: a `??` fallback does not see its offset left side as missing
    assertType('?int', $values['first']); // PHPStan says `int`; the key may be missing, which reads as null
    assertType('array{first?: int}', $values); // PHPStan says `array{}|array{first: int}`; the same values
}

/** @param array{first?: int|null} $values */
function optionalNullableOffsetRhs(array $values): void
{
    $values['first'] ?? assertType('array{first?: int|null}', $values);
    $values['first'] ?? assertType('int|null', $values['first']);
    assertType('int|null', $values['first']);
    assertType('array{first?: int|null}', $values);
}

/** @param array{first: int|null} $values */
function variableRequiredNullableOffsetRhs(array $values): void
{
    $key = 'first';
    $values[$key] ?? assertType('null', $values[$key]); // SKIP: a `??` fallback does not see its offset left side as null
    assertType('int|null', $values[$key]);
}

/** @param array<string, int|null> $values */
function nullableOffsetRhsWrite(array $values, string $key): void
{
    $values[$key] ?? ($values[$key] = 7);
    assertType('int', $values[$key]); // SKIP: a `??` whose fallback writes the offset leaves it nullable
}

/** @param array{first: int|null} $values */
function requiredNullableOffsetRhsWrite(array $values): void
{
    $values['first'] ?? ($values['first'] = 'written');
    assertType('\'written\'|int', $values['first']); // SKIP: a `??` whose fallback writes the offset leaves it nullable
    assertType('array{first: \'written\'}|array{first: int}', $values); // SKIP: a `??` whose fallback writes the offset leaves it nullable
}

function actualNullOffsetRhsWrite(): void
{
    $values = ['first' => null];
    $values['first'] ?? ($values['first'] = 'written');
    assertType('\'written\'', $values['first']); // SKIP: a `??` whose fallback writes the offset leaves it nullable
    assertType('array{first: \'written\'}', $values); // SKIP: a `??` whose fallback writes the offset leaves it nullable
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
    assertType('int', $values['first']); // SKIP: a `??` whose fallback writes the offset leaves it nullable
    assertType('array{first: int}', $values); // SKIP: a `??` whose fallback writes the offset leaves it nullable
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
    $values['first'] ?? assertType('*NEVER*', $values['first']); // SKIP: a `??` fallback is reachable when its offset left side is never null
    assertType('int', $values['first']);
}

/** @param array{0: int, 1?: int} $values */
function optionalListOffsetRhs(array $values): void
{
    $values[1] ?? assertType('array{int}', $values); // SKIP: a `??` fallback does not see its offset left side as missing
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
    $values['first'] ?? assertType('array{kind: \'absent\'}', $values); // SKIP: a `??` fallback does not see its offset left side as missing
    assertType('array{kind: \'absent\'}|array{kind: \'present\', first: int}', $values);
}

/** @param array{kind: 'nonnull', first?: int}|array{kind: 'nullable', first?: null} $values */
function nullableOffsetAlternativesRhs(array $values): void
{
    $values['first'] ?? assertType('array{kind: \'nonnull\', first?: int}|array{kind: \'nullable\', first?: null}', $values);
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
    $values[1] ?? assertType('array{1}', $values); // SKIP: a `??` fallback does not see its offset left side as missing
    assertType('array{1, 2}|array{1}', $values); // PHPStan says `array{0: 1, 1?: 2}`; the same values
}

function nativePossiblyEmptyListOffsetRhs(bool $flag): void
{
    $values = $flag ? [1] : [];
    $values[0] ?? assertType('array{}', $values); // SKIP: a `??` fallback does not see its offset left side as missing
    assertType('array{}|array{1}', $values);
}

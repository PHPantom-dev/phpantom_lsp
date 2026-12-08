<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/branch-property-invalidation/jobs.php. See README.md.

declare(strict_types=1);

namespace BranchInvalidation;


final class Job
{
    public string $status = 'running';

    public ?Job $next = null;

    public function finish(): void
    {
        $this->status = 'done';
    }

    public function peek(): int
    {
        return 1;
    }
}

function finalStatus(Job $job): ?string
{
    if ($job->status !== 'failed') {
        $job->finish();
    }

    return $job->status === 'failed' ? 'failed' : null;
}

function invalidatedInIf(Job $job): void
{
    if ($job->status !== 'failed') {
        $job->finish();
    }
    assertType('string', $job->status);
}

function invalidatedInElse(Job $job): void
{
    if ($job->status === 'failed') {
        assertType('\'failed\'', $job->status);
    } else {
        $job->finish();
    }
    assertType('string', $job->status);
}

function keptByUnknownCall(Job $job): void
{
    if ($job->status !== 'failed') {
        $job->peek();
    }
    assertType('string', $job->status);
}

function narrowedOnBothSides(Job $job): string
{
    if ($job->status === 'failed') {
        assertType('\'failed\'', $job->status);
    } elseif ($job->status === 'done') {
        assertType('\'done\'', $job->status);
    } else {
        return 'other';
    }
    assertType('\'done\'|\'failed\'', $job->status);

    return $job->status;
}

function assignedInOneBranch(Job $job, bool $flag): void
{
    if ($flag) {
        $job->status = 'done';
    }
    assertType('string', $job->status);
}

function nullsafe(Job $job): void
{
    if ($job->next?->status !== 'failed') {
        $job->next?->finish();
    }
    assertType('string|null', $job->next?->status);
}

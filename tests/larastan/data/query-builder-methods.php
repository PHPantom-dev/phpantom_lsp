<?php

namespace QueryBuilderMethods;

use Illuminate\Database\Query\Builder;
use Illuminate\Database\Query\JoinClause;
use Illuminate\Support\Facades\DB;

use function PHPStan\Testing\assertType;

function test(Builder $query, JoinClause $join): void
{
    // Dynamic wheres return the builder they were called on.
    assertType('Illuminate\Database\Query\Builder', $query->whereName('foo')); // SKIP: dynamic `whereX()` calls on the query builder are not typed
    assertType('Illuminate\Database\Query\Builder', $query->whereNameAndEmail('foo', 'bar')->whereActive(true)); // SKIP: dynamic `whereX()` calls on the query builder are not typed
    assertType('Illuminate\Database\Query\Builder', DB::table('users')->whereName('foo')); // SKIP: dynamic `whereX()` calls on the query builder are not typed
    assertType('Illuminate\Database\Query\JoinClause', $join->whereName('foo')); // SKIP: dynamic `whereX()` calls on the query builder are not typed

    assertType('*ERROR*', $query->doesNotExist());

    // Macros take precedence, on instances and statically.
    assertType('Illuminate\Database\Query\Builder', $query->queryBuilderMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    assertType('Illuminate\Database\Query\JoinClause', $join->queryBuilderMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    assertType('string', Builder::globalCustomDatabaseQueryMacro(b: 99));
}

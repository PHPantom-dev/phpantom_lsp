<?php

namespace Illuminate\Database\Eloquent\Relations;

/**
 * The relation runs these itself rather than forwarding them to the query,
 * and hands the callback the rows its `get()` returns, each carrying the
 * pivot under its accessor. Left untyped, they would take the types the
 * builder states, which know nothing of the pivot.
 *
 * @template TRelatedModel of \Illuminate\Database\Eloquent\Model
 * @template TDeclaringModel of \Illuminate\Database\Eloquent\Model
 * @template TPivotModel of \Illuminate\Database\Eloquent\Relations\Pivot = \Illuminate\Database\Eloquent\Relations\Pivot
 * @template TAccessor of string = 'pivot'
 */
class BelongsToMany
{
    /**
     * @param  callable(\Illuminate\Database\Eloquent\Collection<int, TRelatedModel&object{TAccessor: TPivotModel}>, int): mixed  $callback
     */
    public function chunk($count, callable $callback) {}

    /**
     * @param  callable(\Illuminate\Database\Eloquent\Collection<int, TRelatedModel&object{TAccessor: TPivotModel}>, int): mixed  $callback
     */
    public function chunkById($count, callable $callback, $column = null, $alias = null) {}

    /**
     * @param  callable(\Illuminate\Database\Eloquent\Collection<int, TRelatedModel&object{TAccessor: TPivotModel}>, int): mixed  $callback
     */
    public function chunkByIdDesc($count, callable $callback, $column = null, $alias = null) {}

    /**
     * @param  callable(\Illuminate\Database\Eloquent\Collection<int, TRelatedModel&object{TAccessor: TPivotModel}>, int): mixed  $callback
     */
    public function orderedChunkById($count, callable $callback, $column = null, $alias = null, $descending = false) {}

    /**
     * @param  callable(TRelatedModel&object{TAccessor: TPivotModel}, int): mixed  $callback
     */
    public function each(callable $callback, $count = 1000) {}

    /**
     * @param  callable(TRelatedModel&object{TAccessor: TPivotModel}, int): mixed  $callback
     */
    public function eachById(callable $callback, $count = 1000, $column = null, $alias = null) {}
}

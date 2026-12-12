<?php

namespace Illuminate\Database\Eloquent;

/**
 * @template TModel of \Illuminate\Database\Eloquent\Model
 */
class Builder
{
    /**
     * Scopes, macros and the calls forwarded to the query builder all
     * return the builder, so a chain through any of them keeps its type.
     *
     * @return static
     */
    public function __call($method, $parameters) {}

    /**
     * @return static
     */
    public static function __callStatic($method, $parameters) {}

    /**
     * @return \Illuminate\Pagination\LengthAwarePaginator<int, TModel>
     */
    public function paginate() {}

    /**
     * @return \Illuminate\Pagination\Paginator<int, TModel>
     */
    public function simplePaginate() {}

    /**
     * @return \Illuminate\Pagination\CursorPaginator<int, TModel>
     */
    public function cursorPaginate() {}
}

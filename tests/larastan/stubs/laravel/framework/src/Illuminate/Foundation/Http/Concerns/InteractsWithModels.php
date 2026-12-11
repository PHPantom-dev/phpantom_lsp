<?php

namespace Illuminate\Foundation\Http\Concerns;

use Closure;
use Illuminate\Support\Str;

trait InteractsWithModels
{
    /**
     * Retrieve the model identified by the given input.
     *
     * @template TModel of \Illuminate\Database\Eloquent\Model
     *
     * @param  string  $key
     * @param  class-string<TModel>|\Closure|null  $modelClass
     * @param  (\Closure(\Illuminate\Database\Eloquent\Builder<TModel>): mixed)|null  $callback
     * @return TModel|null
     */
    public function model($key, $modelClass = null, ?Closure $callback = null)
    {}

    /**
     * Retrieve the model identified by the given input or throw an exception.
     *
     * @template TModel of \Illuminate\Database\Eloquent\Model
     *
     * @param  string  $key
     * @param  class-string<TModel>|\Closure|null  $modelClass
     * @param  (\Closure(\Illuminate\Database\Eloquent\Builder<TModel>): mixed)|null  $callback
     * @return TModel
     *
     * @throws \Illuminate\Database\Eloquent\ModelNotFoundException<TModel>
     */
    public function modelOrFail($key, $modelClass = null, ?Closure $callback = null)
    {}

    /**
     * Retrieve the models identified by the given input.
     *
     * @template TModel of \Illuminate\Database\Eloquent\Model
     *
     * @param  string  $key
     * @param  class-string<TModel>|\Closure|null  $modelClass
     * @param  (\Closure(\Illuminate\Database\Eloquent\Builder<TModel>): mixed)|null  $callback
     * @return \Illuminate\Database\Eloquent\Collection<int, TModel>
     */
    public function models($key, $modelClass = null, ?Closure $callback = null)
    {}

    /**
     * Get the single model identifier from the given input.
     *
     * @param  string  $key
     * @return mixed
     */
    protected function modelIdentifier($key)
    {}

    /**
     * Get the model identifiers from the given input.
     *
     * @param  string  $key
     * @return array<int, mixed>
     */
    protected function modelIdentifiers($key)
    {}

    /**
     * Create a model query for the given input key.
     *
     * @template TModel of \Illuminate\Database\Eloquent\Model
     *
     * @param  string  $key
     * @param  class-string<TModel>|\Closure|null  $modelClass
     * @param  (\Closure(\Illuminate\Database\Eloquent\Builder<TModel>): mixed)|null  $callback
     * @return \Illuminate\Database\Eloquent\Builder<TModel>
     */
    protected function newModelQuery($key, $modelClass = null, ?Closure $callback = null)
    {}

    /**
     * Guess the model class for the given input key.
     *
     * @param  string  $key
     * @return class-string<\Illuminate\Database\Eloquent\Model>
     */
    protected function guessModelClass($key)
    {}
}

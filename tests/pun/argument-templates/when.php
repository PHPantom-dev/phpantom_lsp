<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/argument-templates/when.php. See README.md.

declare(strict_types=1);

namespace ArgumentTemplates;

class Model {}

final class User extends Model {}

/** @template TModel of Model */
class Query
{
    /**
     * @template TReturn
     *
     * @param  callable($this): TReturn  $callback
     * @return (TReturn is void|null ? $this : TReturn)
     */
    public function when(callable $callback): mixed
    {
        return $callback($this) ?? $this;
    }

    /** @return $this */
    public function where(): static
    {
        return $this;
    }
}

interface Picker
{
    /**
     * @template TPicked
     *
     * @param  callable(TPicked): void  $callback
     * @return TPicked
     */
    public function picked(callable $callback): mixed;
}

/** @template TRow of Model */
abstract class Rows
{
    /** @return Query<TRow> */
    abstract public function rows(): Query;

    public function classTemplate(): void
    {
        assertType('ArgumentTemplates\\Query<TRow of ArgumentTemplates\\Model (class ArgumentTemplates\\Rows, argument)>', $this->rows()->when(static function (Query $rows): void {})); // SKIP: a conditional return on a callback's template is not resolved for a void callback
        assertType('ArgumentTemplates\\Query<TRow of ArgumentTemplates\\Model (class ArgumentTemplates\\Rows, argument)>', $this->rows()->when(static fn (Query $rows): Query => $rows->where()));
        assertType('ArgumentTemplates\\Query<TRow of ArgumentTemplates\\Model (class ArgumentTemplates\\Rows, argument)>', $this->rows()->when(static fn ($rows) => $rows->where()));
    }

    /**
     * @template TQuery of Query<TRow>
     *
     * @param  TQuery  $rows
     * @return TQuery
     */
    public static function methodTemplate(Query $rows, bool $again): Query
    {
        assertType('TQuery of ArgumentTemplates\\Query<TRow of ArgumentTemplates\\Model (class ArgumentTemplates\\Rows, argument)> (method ArgumentTemplates\\Rows::methodTemplate(), argument)', $rows->when(static fn (Query $rows): Query => $rows->where()));
        if ($again) {
            assertType('TQuery of ArgumentTemplates\\Query<TRow of ArgumentTemplates\\Model (class ArgumentTemplates\\Rows, argument)> (method ArgumentTemplates\\Rows::methodTemplate(), argument)', self::methodTemplate($rows, false));
        }

        return $rows;
    }

    /** @param Query<User> $users */
    public function concrete(Query $users, Picker $picker): void
    {
        assertType('ArgumentTemplates\\Query<ArgumentTemplates\\User>', $users->when(static function (Query $rows): void {})); // SKIP: a conditional return on a callback's template is not resolved for a void callback
        assertType('ArgumentTemplates\\User', $picker->picked(static function (User $user): void {}));
    }
}

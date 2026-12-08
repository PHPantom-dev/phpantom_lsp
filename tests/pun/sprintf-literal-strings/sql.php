<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/sprintf-literal-strings/sql.php. See README.md.

declare(strict_types=1);

namespace SprintfLiteralStrings;


final class Sql
{
    private const string TABLE = 'orders';

    private const string QUERY = 'SELECT * FROM %s';

    /** @param literal-string $sql */
    public function run(string $sql): void
    {
    }

    public function fromConstants(): void
    {
        assertType('\'SELECT * FROM orders\'', sprintf(self::QUERY, self::TABLE));
        $this->run(sprintf(self::QUERY, self::TABLE));
    }

    public function concatenated(): void
    {
        $sql = 'WITH '.sprintf(self::QUERY, self::TABLE);
        assertType('\'WITH SELECT * FROM orders\'', $sql);
        $this->run("({$sql}) AS o");
    }

    public function dynamic(string $table): void
    {
        assertType('\'5-x%\'', sprintf('%d-%s%%', 5, 'x'));
        assertType('string', sprintf('%s', $table));
        $this->run(sprintf('%s', $table));
    }
}

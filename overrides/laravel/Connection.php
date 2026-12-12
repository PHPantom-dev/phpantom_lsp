<?php

namespace Illuminate\Database;

class Connection
{
    /**
     * @return \stdClass|null
     */
    public function selectOne($query) {}

    /**
     * @return array<int, \stdClass>
     */
    public function selectFromWriteConnection($query) {}

    /**
     * @return array<int, \stdClass>
     */
    public function select($query) {}

    /**
     * @return array<int, array<int, \stdClass>>
     */
    public function selectResultSets($query) {}
}

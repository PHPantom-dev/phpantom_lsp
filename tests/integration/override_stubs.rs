//! The override stubs PHPantom ships under `overrides/`, laid over the
//! framework classes they correct.  Each test declares the real class the
//! way the framework does and checks the corrected type through hover.

use crate::common::{
    absolute_uri, block_on, complete_labels_at, create_psr4_workspace, create_test_backend,
    file_uri, hover_at, hover_text,
};

/// The hover text on the first occurrence of `needle` in `content`.
fn hover_on(content: &str, needle: &str) -> String {
    let backend = create_test_backend();
    let (line, column) = content
        .lines()
        .enumerate()
        .find_map(|(line, text)| text.find(needle).map(|column| (line, column)))
        .unwrap_or_else(|| panic!("{needle} not in the source"));
    let hover = hover_at(
        &backend,
        "file:///override_stubs.php",
        content,
        line as u32,
        column as u32 + 1,
    )
    .unwrap_or_else(|| panic!("no hover on {needle}"));
    hover_text(&hover).to_string()
}

#[test]
fn a_call_through_the_eloquent_builders_call_keeps_the_builder() {
    let content = r#"<?php
namespace Illuminate\Database\Eloquent {
    /** @template TModel of \Illuminate\Database\Eloquent\Model */
    class Builder {
        /**
         * @param  string  $method
         * @param  array  $parameters
         * @return mixed
         */
        public function __call($method, $parameters) {}
    }
    class Model {}
}
namespace App {
    function run(\Illuminate\Database\Eloquent\Builder $query): void {
        $scoped = $query->published();
        $scoped;
    }
}
"#;
    let text = hover_on(content, "$scoped;");
    assert!(
        text.contains("Builder"),
        "a scope called through __call keeps the builder, got: {text}"
    );
}

/// `sum()` returns what the query builder's own method does, not the
/// builder the scopes and the chain calls hand back.
#[test]
fn a_mixed_method_the_eloquent_builder_forwards_stays_mixed() {
    let content = r#"<?php
namespace Illuminate\Database\Query {
    class Builder {
        /** @return mixed */
        public function sum($column) {}
        /** @return $this */
        public function orderBy($column) {}
    }
}
namespace Illuminate\Database\Eloquent {
    /**
     * @template TModel of \Illuminate\Database\Eloquent\Model
     * @mixin \Illuminate\Database\Query\Builder
     */
    class Builder {
        /** @return mixed */
        public function __call($method, $parameters) {}
    }
    class Model {}
}
namespace App {
    function run(\Illuminate\Database\Eloquent\Builder $query): void {
        $total = $query->sum('amount');
        $total;
        $chained = $query->orderBy('amount');
        $chained;
    }
}
"#;
    let total = hover_on(content, "$total;");
    assert!(
        total.contains("mixed") && !total.contains("Builder"),
        "sum() is declared mixed, got: {total}"
    );
    let chained = hover_on(content, "$chained;");
    assert!(
        chained.contains("Builder"),
        "a fluent call keeps the builder, got: {chained}"
    );
}

/// Declared in their own files, as the framework's classes are.
#[test]
fn the_db_facade_and_connection_return_rows_of_stdclass() {
    let composer = r#"{"autoload":{"psr-4":{"Illuminate\\":"framework/","App\\":"app/"}}}"#;
    let connection = r#"<?php
namespace Illuminate\Database;

class Connection {
    /**
     * @param  string  $query
     * @param  array  $bindings
     * @param  bool  $useReadPdo
     * @return array
     */
    public function select($query, $bindings = [], $useReadPdo = true, array $fetchUsing = []) {}

    /**
     * @param  string  $query
     * @param  array  $bindings
     * @param  bool  $useReadPdo
     * @return mixed
     */
    public function selectOne($query, $bindings = [], $useReadPdo = true) {}
}
"#;
    let facade = r#"<?php
namespace Illuminate\Support\Facades;

/**
 * @method static array select(string $query, array $bindings = [], bool $useReadPdo = true, array $fetchUsing = [])
 */
class DB {}
"#;
    let run = r#"<?php
namespace App;

use Illuminate\Database\Connection;
use Illuminate\Support\Facades\DB;

function run(Connection $db): void {
    $rows = DB::select('select 1', [], true, []);
    $rows;
    $row = $db->selectOne('select 1');
    $row;
}
"#;
    let (backend, dir) = create_psr4_workspace(
        composer,
        &[
            ("framework/Database/Connection.php", connection),
            ("framework/Support/Facades/DB.php", facade),
            ("app/run.php", run),
        ],
    );
    let uri = file_uri(&dir.path().join("app/run.php"));

    let rows = hover_at(&backend, &uri, run, 8, 5).expect("hover $rows");
    let rows = hover_text(&rows);
    assert!(
        rows.contains("array<int, stdClass>"),
        "DB::select() returns rows, got: {rows}"
    );
    let row = hover_at(&backend, &uri, run, 10, 5).expect("hover $row");
    let row = hover_text(&row);
    assert!(
        row.contains("stdClass|null"),
        "selectOne() returns one row or null, got: {row}"
    );
}

#[test]
fn the_cache_facade_returns_what_the_callback_returns() {
    let content = r#"<?php
namespace Illuminate\Support\Facades {
    /**
     * @method static mixed remember(\UnitEnum|string $key, \Closure|\DateTimeInterface|\DateInterval|int|null $ttl, \Closure $callback)
     * @method static mixed get(string $key)
     */
    class Cache {}
}
namespace App {
    use Illuminate\Support\Facades\Cache;

    class Order {}

    function run(): void {
        $order = Cache::remember('order', 60, fn () => new Order());
        $order;
        $other = Cache::get('order');
        $other;
    }
}
"#;
    let order = hover_on(content, "$order;");
    assert!(
        order.contains("Order"),
        "remember() returns the callback's value, got: {order}"
    );
    let other = hover_on(content, "$other;");
    assert!(
        other.contains("mixed"),
        "a tag the override leaves alone keeps its type, got: {other}"
    );
}

#[test]
fn an_override_does_not_add_a_member_the_real_class_lacks() {
    let content = r#"<?php
namespace Illuminate\Database {
    class Connection {
        public function table(string $table): mixed {}
    }
}
namespace App {
    function run(\Illuminate\Database\Connection $db): void {
        $db->sel
    }
}
"#;
    let backend = create_test_backend();
    let uri = absolute_uri("override_stubs_missing.php");
    let labels = block_on(complete_labels_at(&backend, &uri, content, 7, 16));
    assert!(
        !labels.iter().any(|label| label.starts_with("select")),
        "the override's select() is not offered on a Connection that lacks it, got: {labels:?}"
    );
}

#[test]
fn an_override_holds_inside_the_file_that_declares_the_class() {
    let content = r#"<?php
namespace Illuminate\Database {
    class Connection {
        /** @return mixed */
        public function selectOne($query) {}
    }
}
namespace App {
    function run(\Illuminate\Database\Connection $db): void {
        $row = $db->selectOne('select 1');
        $row;
    }
}
"#;
    let row = hover_on(content, "$row;");
    assert!(
        row.contains("stdClass|null"),
        "selectOne() returns one row or null, got: {row}"
    );
}

#[test]
fn an_override_holds_for_this_inside_the_class_it_corrects() {
    let content = r#"<?php
namespace Illuminate\Database {
    class Connection {
        /** @return mixed */
        public function selectOne($query) {}

        public function first(): void {
            $row = $this->selectOne('select 1');
            $row;
        }
    }
}
"#;
    let row = hover_on(content, "$row;");
    assert!(
        row.contains("stdClass|null"),
        "selectOne() returns one row or null, got: {row}"
    );
}

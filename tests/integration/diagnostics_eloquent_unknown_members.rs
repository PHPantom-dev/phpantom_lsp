//! Unknown-member diagnostics on Eloquent models and builders.
//!
//! Eloquent's `__call` accepts a closed set of names (the builder's methods,
//! scopes, macros and `where{Column}` calls) and throws for the rest, so a
//! name outside that set is reported even though the class has `__call`.
//! With `Model::preventAccessingMissingAttributes()` turned on, the same
//! holds for an unknown attribute.

use crate::common::{create_initialized_psr4_workspace, message_text};
use tower_lsp_server::gen_lsp_types::Diagnostic;

const COMPOSER: &str = r#"{
    "require": { "laravel/framework": "^11.0" },
    "autoload": { "psr-4": { "App\\": "app/", "Illuminate\\": "illuminate/" } }
}"#;

const MODEL_PHP: &str = r#"<?php
namespace Illuminate\Database\Eloquent;
use Illuminate\Database\Eloquent\Relations\HasMany;
abstract class Model {
    /** @return \Illuminate\Database\Eloquent\Builder<static> */
    public static function query() {}
    /** @return \Illuminate\Database\Eloquent\Builder<static> */
    public function newQuery() {}
    public function save(): bool { return true; }
    /**
     * @template TRelatedModel of Model
     * @param class-string<TRelatedModel> $related
     * @return HasMany<TRelatedModel, $this>
     */
    public function hasMany($related) {}
    public static function preventAccessingMissingAttributes($value = true) {}
    public static function resolveRelationUsing($name, $callback) {}
    public function __get($key) {}
    public function __set($key, $value) {}
    public function __call($method, $parameters) {}
    public static function __callStatic($method, $parameters) {}
}
"#;

const BUILDER_PHP: &str = r#"<?php
namespace Illuminate\Database\Eloquent;
/**
 * @template TModel of \Illuminate\Database\Eloquent\Model
 * @mixin \Illuminate\Database\Query\Builder
 */
class Builder {
    /** @return \Illuminate\Database\Eloquent\Collection<int, TModel> */
    public function get($columns = ['*']) {}
    /** @return TModel|null */
    public function first($columns = ['*']) {}
    public static function macro($name, $macro) {}
    public function __call($method, $parameters) {}
    public static function __callStatic($method, $parameters) {}
}
"#;

const COLLECTION_PHP: &str = r#"<?php
namespace Illuminate\Database\Eloquent;
/**
 * @template TKey of array-key
 * @template TModel
 */
class Collection {}
"#;

const HAS_MANY_PHP: &str = r#"<?php
namespace Illuminate\Database\Eloquent\Relations;
/**
 * @template TRelatedModel of \Illuminate\Database\Eloquent\Model
 * @template TDeclaringModel of \Illuminate\Database\Eloquent\Model
 */
class HasMany {}
"#;

const QUERY_BUILDER_PHP: &str = r#"<?php
namespace Illuminate\Database\Query;
class Builder {
    /** @return $this */
    public function where($column, $operator = null, $value = null) {}
    /** @return $this */
    public function join($table, $first, $second) { return $this; }
    /** @return $this */
    public function orderBy($column, $direction = 'asc') {}
    public function count($columns = '*'): int { return 0; }
    public function __call($method, $parameters) {}
}
"#;

const SOFT_DELETES_PHP: &str = r#"<?php
namespace Illuminate\Database\Eloquent;
/**
 * @method static \Illuminate\Database\Eloquent\Builder<static> withTrashed(bool $withTrashed = true)
 */
trait SoftDeletes {
    public function restore(): bool { return true; }
}
"#;

const ORDER_PHP: &str = r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\SoftDeletes;
class Order extends Model {
    use SoftDeletes;
    public function total(): int { return 0; }
    public function scopePaid(Builder $query): void {}
    /** @return HasMany<Line, $this> */
    public function lines(): HasMany { return $this->hasMany(Line::class); }
}
"#;

const LINE_PHP: &str = r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Model;
class Line extends Model {}
"#;

/// The framework stubs and the two models every case shares.
fn framework() -> Vec<(&'static str, &'static str)> {
    vec![
        ("illuminate/Database/Eloquent/Model.php", MODEL_PHP),
        ("illuminate/Database/Eloquent/Builder.php", BUILDER_PHP),
        (
            "illuminate/Database/Eloquent/Collection.php",
            COLLECTION_PHP,
        ),
        (
            "illuminate/Database/Eloquent/SoftDeletes.php",
            SOFT_DELETES_PHP,
        ),
        (
            "illuminate/Database/Eloquent/Relations/HasMany.php",
            HAS_MANY_PHP,
        ),
        ("illuminate/Database/Query/Builder.php", QUERY_BUILDER_PHP),
        ("app/Models/Order.php", ORDER_PHP),
        ("app/Models/Line.php", LINE_PHP),
    ]
}

/// Lay out the framework, `extra` files and `consumer` at `app/Consumer.php`,
/// run the startup scans, and collect the consumer's unknown-member
/// diagnostics.
async fn diagnostics(extra: &[(&str, &str)], consumer: &str) -> Vec<Diagnostic> {
    let mut files = framework();
    files.extend_from_slice(extra);
    files.push(("app/Consumer.php", consumer));
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(COMPOSER, &files, "app/Consumer.php").await;
    let mut out = Vec::new();
    backend.collect_unknown_member_diagnostics(uri.as_str(), consumer, &mut out);
    out
}

fn messages(diags: &[Diagnostic]) -> Vec<String> {
    diags
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

/// Wrap `body` in a method of `App\Consumer` that receives an `Order`.
fn consumer(body: &str) -> String {
    format!(
        "<?php
namespace App;
use App\\Models\\Order;
use Illuminate\\Database\\Eloquent\\Builder;
use Illuminate\\Database\\Eloquent\\Model;
class Consumer {{
    public function go(Order $order, Model $model, Builder $builder): void {{
{body}
    }}
}}
"
    )
}

#[tokio::test]
async fn reports_unknown_method_on_model_instance() {
    let diags = diagnostics(&[], &consumer("        $order->getTotl();")).await;
    assert_eq!(
        messages(&diags),
        vec!["Method App\\Models\\Order::getTotl() not found"],
    );
}

#[tokio::test]
async fn reports_unknown_static_method_on_model() {
    let diags = diagnostics(&[], &consumer("        Order::findPaid();")).await;
    assert_eq!(
        messages(&diags),
        vec!["Method App\\Models\\Order::findPaid() not found"],
    );
}

#[tokio::test]
async fn reports_unknown_method_on_model_builder() {
    let diags = diagnostics(&[], &consumer("        Order::query()->paidd();")).await;
    assert_eq!(
        messages(&diags),
        vec!["Method Illuminate\\Database\\Eloquent\\Builder::paidd() not found"],
    );
}

#[tokio::test]
async fn accepts_names_eloquent_forwards() {
    let body = "\
        $order->total();
        $order->where('status', 'paid');
        $order->whereStatsu('paid');
        Order::whereAnything(1);
        Order::paid();
        Order::query()->paid()->orderBy('id')->count();
        Order::query()->whereStatus('paid')->get();
        $order->newQuery()->restore();
        Order::withTrashed()->get();
        $order->throughLines();";
    let diags = diagnostics(&[], &consumer(body)).await;
    assert!(diags.is_empty(), "got: {:?}", messages(&diags));
}

#[tokio::test]
async fn stays_silent_when_the_model_is_not_known() {
    let body = "\
        $model->anything();
        $builder->anyScope();";
    let diags = diagnostics(&[], &consumer(body)).await;
    assert!(diags.is_empty(), "got: {:?}", messages(&diags));
}

#[tokio::test]
async fn stays_silent_when_the_model_overrides_call() {
    let custom = r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Model;
class Flexible extends Model {
    public function __call($method, $parameters) {}
}
"#;
    let body = "        (new \\App\\Models\\Flexible())->anything();";
    let diags = diagnostics(&[("app/Models/Flexible.php", custom)], &consumer(body)).await;
    assert!(diags.is_empty(), "got: {:?}", messages(&diags));
}

#[tokio::test]
async fn stays_silent_when_a_custom_builder_overrides_call() {
    let builder = r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Builder;
/**
 * @template TModel of \App\Models\Ticket
 * @extends Builder<TModel>
 */
class TicketBuilder extends Builder {
    public function __call($method, $parameters) {}
}
"#;
    let model = r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Attributes\UseEloquentBuilder;
use Illuminate\Database\Eloquent\Model;
#[UseEloquentBuilder(TicketBuilder::class)]
class Ticket extends Model {}
"#;
    let body = "\
        \\App\\Models\\Ticket::query()->anything();
        (new \\App\\Models\\Ticket())->anything();";
    let diags = diagnostics(
        &[
            ("app/Models/TicketBuilder.php", builder),
            ("app/Models/Ticket.php", model),
        ],
        &consumer(body),
    )
    .await;
    assert!(diags.is_empty(), "got: {:?}", messages(&diags));
}

const PROVIDERS_PHP: &str = "<?php\nreturn [\n    App\\Providers\\AppServiceProvider::class,\n];\n";

/// An `AppServiceProvider` whose `boot()` runs `body`.
fn provider(body: &str) -> String {
    format!(
        "<?php
namespace App\\Providers;
use App\\Models\\Order;
use Illuminate\\Database\\Eloquent\\Builder;
use Illuminate\\Database\\Eloquent\\Model;
class AppServiceProvider {{
    public function boot(): void {{
{body}
    }}
}}
"
    )
}

#[tokio::test]
async fn accepts_names_registered_in_ways_the_scan_cannot_type() {
    let provider = provider(
        "\
        Builder::macro('fromCallable', [Helpers::class, 'run']);
        Order::resolveRelationUsing('customer', fn (Order $order) => null);",
    );
    let body = "\
        Order::query()->fromCallable();
        $order->fromCallable();
        $order->customer();
        $order->stillUnknown();";
    let diags = diagnostics(
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("app/Providers/AppServiceProvider.php", &provider),
        ],
        &consumer(body),
    )
    .await;
    assert_eq!(
        messages(&diags),
        vec!["Method App\\Models\\Order::stillUnknown() not found"],
    );
}

#[tokio::test]
async fn stays_silent_when_a_macro_name_cannot_be_read() {
    let provider = provider(
        "\
        foreach (['a', 'b'] as $name) {
            Builder::macro($name, fn () => $this);
        }",
    );
    let body = "        Order::query()->anything();";
    let diags = diagnostics(
        &[
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("app/Providers/AppServiceProvider.php", &provider),
        ],
        &consumer(body),
    )
    .await;
    assert!(diags.is_empty(), "got: {:?}", messages(&diags));
}

// ─── Missing attributes ─────────────────────────────────────────────────────

const DATABASE_CONFIG_PHP: &str = "<?php\nreturn ['default' => 'mysql'];\n";

const ORDERS_MIGRATION: &str = r#"<?php
use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;
return new class extends Migration {
    public function up(): void {
        Schema::create('orders', function (Blueprint $table) {
            $table->id();
            $table->string('status');
        });
    }
};
"#;

/// Unknown-member diagnostics on attribute reads, with `boot` as the
/// provider's body.
async fn attribute_diagnostics(boot: &str) -> Vec<String> {
    let provider = provider(boot);
    let body = "\
        $order->status;
        $order->lines;
        $order->statsu;";
    messages(
        &diagnostics(
            &[
                ("bootstrap/providers.php", PROVIDERS_PHP),
                ("app/Providers/AppServiceProvider.php", &provider),
                ("config/database.php", DATABASE_CONFIG_PHP),
                (
                    "database/migrations/2024_01_01_000000_create_orders.php",
                    ORDERS_MIGRATION,
                ),
            ],
            &consumer(body),
        )
        .await,
    )
}

#[tokio::test]
async fn reports_unknown_attribute_when_missing_attributes_throw() {
    assert_eq!(
        attribute_diagnostics("        Model::preventAccessingMissingAttributes();").await,
        vec!["Property App\\Models\\Order::$statsu not found"],
    );
}

#[tokio::test]
async fn strict_mode_turns_missing_attribute_reports_on() {
    assert_eq!(
        attribute_diagnostics("        Model::shouldBeStrict(! app()->isProduction());").await,
        vec!["Property App\\Models\\Order::$statsu not found"],
    );
}

#[tokio::test]
async fn unknown_attribute_is_silent_when_missing_attributes_read_null() {
    assert!(attribute_diagnostics("").await.is_empty());
    assert!(
        attribute_diagnostics("        Model::preventAccessingMissingAttributes(false);")
            .await
            .is_empty()
    );
}

/// Exercise the Laravel collector through the same slow pass used by the editor and CLI.
#[tokio::test]
async fn eloquent_query_names_check_only_the_bound_columns_and_relations() {
    let body = r#"
        Order::query()->where('statsu', 'status');
        Order::WhErE(column: 'bad_named', value: 'literal');
        Order::select('orders.bad_selected', 'id', 'count(*) as total', '*');
        Order::addSelect(['bad_array', 'alias' => $builder]);
        Order::pluck('bad_value', 'bad_key');
        Order::whereColumn('id', 'bad_compare');
        Order::whereColumn('id', '=', 'bad_rhs');
        Order::whereColumn([['id', '=', 'bad_tuple'], 'bad_left' => 'id']);
        Order::where(['bad_condition' => 'literal', ['bad_nested', 'literal']]);
        Order::whereNull(['id', 'bad_null']);
        Order::orWhereDate('bad_date', '=', '2020-01-01');
        Order::whereBetweenColumns('id', ['bad_start', 'id']);
        Order::orWhereBetweenColumns(values: ['id', 'bad_end'], column: 'id');
        Order::whereValueNotBetween('some_value', ['id', 'bad_bound']);
        Order::whereValueBetween(columns: ['bad_bound_named', 'id'], value: 'some_value');
        Order::orWhereToday('bad_timestamp');
        Order::with(['lines', 'bad_relation' => fn ($q) => $q]);
        $order?->load('lines.bad_nested_relation');
        Order::withCount('lines as lines_total');
        Order::withSum('bad_sum_relation', 'unrelated_column');
        Order::whereHas(relation: 'bad_has', callback: null);
        Order::with('lines:id', 'bad_variadic_relation');
        Order::with(['lines' => ['bad_nested_array'], 'bad_parent' => ['child'], ...$other]);
        Order::withExists('bad_exists');
        Order::query()->where('bad_joined', 1)->join('notes as n', 'n.id', 'orders.id');
        Order::query()->where('n.bad_qualified', 1)->join('notes as n', 'n.id', 'orders.id');
        Order::query()->where('body', 1)->join('notes as n', 'n.id', 'orders.id');
        Order::query()->where('body', 1)->join($dynamic, 'notes.id', 'orders.id');
        Order::query()->where('body', 1)->join('notes', 'notes.id', 'orders.id');
        Order::query()->where('body', 1)->join('unknown', 'unknown.id', 'orders.id');
        Order::query()->where('body', 1)->from('another_table');
        Order::whereColumn(operator: 'bad_operator', first: 'id');
        Order::pluck(key: 'bad_named_key', column: 'id');
        $order->loadMissing('lines', 'bad_load');
        \App\Models\Bundle::with('items.children.bad_grandchild');
        Order::with('registered.unknown_target');
        Order::with('total.unknown_return', 'lines.');
        Order::query()->where('body', 1)->join('notes extra tokens', 'x', 'y');
        Order::where([['id'], 'ignored']);
        touch('plain function');
        \App\Models\AbstractOrder::with('unknown_subclass');
        \App\Models\DynamicOrder::with('runtime_relation');
        \App\Models\CustomOrder::where('application_parameter', 42);
        /** @var \Illuminate\Database\Eloquent\Collection<int, Order> $orders */
        $orders->load('bad_collection_relation');
        $orders->where('collection_filter', 1);
        /** @var \Illuminate\Database\Eloquent\Builder<Order> $external */
        $external?->where('unproven_table', 1)?->where('other_unproven', 1);
        (new Missing())->where('x', 1);
        Order::query()->where('id', 'status');
        Order::orderBy('computed_alias');
        Order::with('lines')->having('lines_count', '>', 2);
        Order::where('elsewhere.unknown', 1);
        Order::where('options->enabled', true);
        Order::where($variable, 1);
        Order::where(...$args);
        Order::with('lines.' . $dynamic);
        Order::with('');
        $builder->where('unknown_builder_model', 1);
        $model->with('unknown_concrete_model');
        \App\Other::where('unrelated', 1);
        \App\Models\Partial::where('unknown_schema', 1);
        \App\Models\Altered::where('unknown_original_schema', 1);
        \App\Models\Line::where('no_table', 1);
        \App\Models\Overridden::where('custom_parameter', 1);
        \App\Models\Unloaded::with('from_unknown_trait');
        Order::with('registered');
        Order::withCount('lines')->pluck('lines_count', 'id');
        Order::query()->select('id', 'status as state')->value('state');
"#;
    let source = consumer(body);
    let registration = provider("Order::resolveRelationUsing('registered', fn () => null);");
    let mut files = framework();
    files.extend([
        ("config/database.php", DATABASE_CONFIG_PHP),
        ("database/migrations/2024_01_01_create_orders.php", ORDERS_MIGRATION),
        ("database/migrations/2024_01_02_extra.php", r"<?php
use Illuminate\Support\Facades\Schema;
return new class { function up() {
    Schema::create('notes', function ($t) { $t->string('body'); });
    Schema::create('partials', function ($t) { $t->string($column); });
    Schema::table('altereds', function ($t) { $t->string('added'); });
}};"),
        ("app/Models/Bundle.php", r"<?php namespace App\Models;
use Illuminate\Database\Eloquent\Relations\HasMany;
class Bundle extends Order {
    /** @return HasMany<ItemA|ItemB, $this> */ public function items(): HasMany {}
}
class ItemA extends Order { /** @return HasMany<Line, $this> */ public function children(): HasMany {} }
class ItemB extends ItemA {}"),
        ("app/Models/AbstractOrder.php", r"<?php namespace App\Models; abstract class AbstractOrder extends Order {}"),
        ("app/Models/DynamicOrder.php", r"<?php namespace App\Models; class DynamicOrder extends Order { public function __call($name, $args) {} }"),
        ("app/Models/CustomOrder.php", r"<?php namespace App\Models;
#[\Illuminate\Database\Eloquent\Attributes\UseEloquentBuilder(OrderBuilder::class)] class CustomOrder extends Order {}
class OrderBuilder extends \Illuminate\Database\Eloquent\Builder { public function where($context, $value) {} }"),
        ("app/Models/Partial.php", r"<?php namespace App\Models; class Partial extends \Illuminate\Database\Eloquent\Model {}"),
        ("app/Models/Altered.php", r"<?php namespace App\Models; class Altered extends \Illuminate\Database\Eloquent\Model {}"),
        ("app/Models/Overridden.php", r"<?php namespace App\Models; class Overridden extends Order { public static function where($custom, $value) {} }"),
        ("app/Models/Unloaded.php", r"<?php namespace App\Models; class Unloaded extends Order { use MissingTrait; }"),
        ("app/Other.php", r"<?php namespace App; class Other { public static function where($key, $value) {} }"),
        ("bootstrap/providers.php", PROVIDERS_PHP),
        ("app/Providers/AppServiceProvider.php", registration.as_str()),
        ("app/Consumer.php", source.as_str()),
    ]);
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(COMPOSER, &files, "app/Consumer.php").await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), &source, &mut out);
    let mut marked = Vec::new();
    for d in out {
        let code = d.code.as_ref().and_then(|v| match v {
            tower_lsp_server::gen_lsp_types::Code::String(s) => Some(s.as_str()),
            _ => None,
        });
        if matches!(
            code,
            Some("invalid_eloquent_column" | "invalid_eloquent_relation")
        ) {
            let line = source.lines().nth(d.range.start.line as usize).unwrap();
            let marked_name =
                &line[d.range.start.character as usize..d.range.end.character as usize];
            assert!(message_text(&d.message).contains(marked_name));
            marked.push(marked_name);
        }
    }
    assert_eq!(
        marked,
        [
            "statsu",
            "bad_named",
            "bad_selected",
            "bad_array",
            "bad_value",
            "bad_key",
            "bad_compare",
            "bad_rhs",
            "bad_tuple",
            "bad_left",
            "bad_condition",
            "bad_nested",
            "bad_null",
            "bad_date",
            "bad_start",
            "bad_end",
            "bad_bound",
            "bad_bound_named",
            "bad_timestamp",
            "bad_relation",
            "bad_nested_relation",
            "bad_sum_relation",
            "bad_has",
            "bad_variadic_relation",
            "bad_nested_array",
            "bad_parent",
            "bad_exists",
            "bad_joined",
            "bad_qualified",
            "bad_operator",
            "bad_named_key",
            "bad_load",
            "bad_grandchild",
            "bad_collection_relation"
        ]
    );
}

#[tokio::test]
async fn eloquent_query_names_stay_silent_past_a_relation_to_an_unspecific_model() {
    let body = r#"
        \App\Models\Comment::with('commentable.author', 'owner.author', 'bad_root');
"#;
    let source = consumer(body);
    let mut files = framework();
    files.extend([
        (
            "illuminate/Database/Eloquent/Relations/MorphTo.php",
            r"<?php namespace Illuminate\Database\Eloquent\Relations;
/**
 * @template TRelatedModel of \Illuminate\Database\Eloquent\Model
 * @template TDeclaringModel of \Illuminate\Database\Eloquent\Model
 */
class MorphTo {}",
        ),
        (
            "app/Models/Comment.php",
            r"<?php namespace App\Models;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphTo;
use Illuminate\Database\Eloquent\Relations\HasMany;
abstract class Owner extends Model {}
class Comment extends Model {
    /** @return MorphTo<Model, $this> */ public function commentable(): MorphTo {}
    /** @return HasMany<Owner, $this> */ public function owner(): HasMany {}
}",
        ),
        ("app/Consumer.php", source.as_str()),
    ]);
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(COMPOSER, &files, "app/Consumer.php").await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), &source, &mut out);
    let relations: Vec<_> = out
        .iter()
        .filter(|d| {
            matches!(&d.code, Some(tower_lsp_server::gen_lsp_types::Code::String(s)) if s == "invalid_eloquent_relation")
        })
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert_eq!(
        relations,
        ["Relation 'bad_root' is not declared by model App\\Models\\Comment"]
    );
}

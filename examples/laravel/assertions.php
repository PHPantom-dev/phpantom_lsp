<?php
/**
 * Laravel Demo Assertions
 *
 * Run: php examples/laravel/assertions.php
 *
 * These assertions verify that our assumptions about Laravel's runtime
 * behaviour are correct, so the LSP can model them accurately.
 * Requires no external database or full application boot.
 */

require_once __DIR__ . '/vendor/autoload.php';

// Boot Eloquent with an in-memory SQLite database
$capsule = new \Illuminate\Database\Capsule\Manager();
$capsule->addConnection([
    'driver'   => 'sqlite',
    'database' => ':memory:',
]);
$capsule->setAsGlobal();
$capsule->bootEloquent();

$passed = 0;
$failed = 0;

function check(string $label, bool $condition): void
{
    global $passed, $failed;
    if ($condition) {
        $passed++;
    } else {
        $failed++;
        echo "FAIL: $label\n";
    }
}

function assertMethodVisibility(string $class, string $method, string $expected): void
{
    $ref = new ReflectionMethod($class, $method);
    $actual = $ref->isPublic() ? 'public' : ($ref->isProtected() ? 'protected' : 'private');
    check("$class::$method() is $expected", $actual === $expected);
}

function assertMethodReturnType(string $class, string $method, string $expected): void
{
    $ref = new ReflectionMethod($class, $method);
    $type = $ref->getReturnType();
    $actual = $type ? (string) $type : 'mixed';
    check("$class::$method() returns $expected (got $actual)", $actual === $expected);
}

// ─── Model settings inherited from a base model ─────────────────────────────

// Danish declares no $fillable or $casts of its own, so PHP hands it Pastry's.
$danish = new \App\Models\Danish();
check('Danish inherits $fillable from Pastry', $danish->getFillable() === ['sku']);
check(
    'Danish inherits $casts from Pastry',
    ($danish->getCasts()['is_vegan'] ?? null) === 'boolean'
);

// ─── Eloquent attribute arrays and column arguments ─────────────────────────

\Illuminate\Support\Facades\Schema::swap($capsule->schema());
(require __DIR__ . '/database/migrations/2024_01_01_000000_create_customers.php')->up();
check('The customer email filter runs against the migrated table',
    \App\Models\Customer::firstWhere('email', 'ada@example.test') === null);
check('The nested posts.author relation returns to BlogAuthor',
    (new \App\Models\BlogAuthor())->posts()->getRelated()->author()->getRelated() instanceof \App\Models\BlogAuthor);
$attributes = ['title' => 'First draft'];
$post = new \App\Models\BlogPost();
$post->fill($attributes);
check('BlogPost accepts a fillable title', $post->getAttributes()['title'] === 'First draft');
try {
    (new \App\Models\Review())->fill($attributes);
    check('Review rejects mass assignment', false);
} catch (\Illuminate\Database\Eloquent\MassAssignmentException) {
    check('Review rejects mass assignment', true);
}

$customerDraft = \App\Models\Customer::make(['name' => 'Ada', 'email' => 'ada@example.test']);
$profile = \App\Models\CustomerProfile::make(['full_name' => 'Ada']);
check('A modern setter writes the backing name column', $profile->getAttributes() === ['name' => 'Ada']);
$profile->fill(['full_name' => 'Grace']);
check('fill accepts a computed attribute with a setter', $profile->getAttributes() === ['name' => 'Grace']);
check('A read-only accessor can override a real column', $profile->name === 'GRACE' && $capsule->schema()->hasColumn('customers', 'name'));
check('Read-only computed attributes remain readable', $profile->display_name === 'GRACE' && $profile->initials === 'G');
check('Read-only computed attributes have no setters', !$profile->hasSetMutator('display_name') && !$profile->hasAttributeSetMutator('initials'));
check('Appended attributes are serialized without becoming columns', $profile->toArray() === ['name' => 'GRACE', 'display_name' => 'GRACE', 'initials' => 'G']);
foreach (['display_name', 'initials', 'full_name'] as $computed) {
    check("$computed has no backing database column", !$capsule->schema()->hasColumn('customers', $computed));
}
check(
    'Fillable combines class attributes with the model property',
    $customerDraft->getFillable() === ['email', 'name']
        && $customerDraft->isFillable('name')
        && $customerDraft->isFillable('email')
);
check(
    'Guarded replaces the default guarded property',
    $customerDraft->getGuarded() === ['id'] && ! $customerDraft->isFillable('id')
);
check(
    'Visible and Appends supply the serialized model attributes',
    $customerDraft->getVisible() === ['name', 'email', 'display_name']
        && $customerDraft->getAppends() === ['display_name']
        && $customerDraft->toArray() === ['name' => 'Ada', 'display_name' => 'Ada']
);
check(
    'The Hidden model attribute accepts column names',
    $customerDraft->getHidden() === ['email']
        && ! array_key_exists('email', $customerDraft->toArray())
        && $customerDraft->toArray()['name'] === 'Ada'
);
check(
    'Model::make fills an unsaved model from attribute-array keys',
    $customerDraft instanceof \App\Models\Customer
        && ! $customerDraft->exists
        && $customerDraft->name === 'Ada'
        && $customerDraft->email === 'ada@example.test'
);
check(
    'Model::fill returns the model and applies its fillable attributes',
    $customerDraft->fill(['name' => 'Ada Lovelace']) === $customerDraft
        && $customerDraft->name === 'Ada Lovelace'
);
$customerRecord = \App\Models\Customer::create(['name' => 'Ada', 'email' => 'ada@example.test']);
check(
    'Model::create persists the attribute array',
    $customerRecord->exists && \App\Models\Customer::firstWhere('email', 'ada@example.test')->is($customerRecord)
);
check(
    'Model::update saves its attribute array',
    $customerRecord->update(['name' => 'Ada Lovelace'])
        && $customerRecord->fresh()->name === 'Ada Lovelace'
);
$updatedCustomer = \App\Models\Customer::updateOrCreate(['email' => 'ada@example.test'], ['name' => 'Ada']);
check(
    'updateOrCreate matches its first array and saves its second array',
    $updatedCustomer->is($customerRecord)
        && $updatedCustomer->name === 'Ada'
        && \App\Models\Customer::count() === 1
);
check(
    'whereColumn treats both arguments as column names',
    \App\Models\Customer::whereColumn('name', 'email')->count() === 0
        && \App\Models\Customer::whereColumn('name', '!=', 'email')->count() === 1
);
$fillableBakery = \App\Models\Bakery::make(['flour' => 'whole wheat']);
check(
    'Bakery appends the computed warmth accessor',
    $fillableBakery->warmth === 'warm'
        && in_array('warmth', $fillableBakery->getAppends(), true)
        && $fillableBakery->makeVisible('warmth')->toArray()['warmth'] === 'warm'
);
check(
    'Bakery exposes flour as fillable and kitchen_id as guarded',
    $fillableBakery->isFillable('flour')
        && ! $fillableBakery->isFillable('kitchen_id')
        && $fillableBakery->flour === 'whole wheat'
);
$capsule->schema()->create('bakeries', function (\Illuminate\Database\Schema\Blueprint $table) {
    $table->id();
    $table->integer('egg_count');
});
\App\Models\Bakery::query()->insert([['egg_count' => 2], ['egg_count' => 4]]);
check(
    'Eloquent aggregates accept a column name',
    \App\Models\Bakery::min('egg_count') === 2
        && \App\Models\Bakery::max('egg_count') === 4
        && \App\Models\Bakery::sum('egg_count') === 6
        && (float) \App\Models\Bakery::avg('egg_count') === 3.0
);
$capsule->schema()->drop('customers');
$capsule->schema()->drop('bakeries');

// ─── Scope vs Model method shadowing ────────────────────────────────────────

// Model::fresh() is public — a subclass CANNOT define a #[Scope] named "fresh"
// because PHP forbids changing the signature of an inherited public method.
// Our demo uses "freshlyBaked" instead.
check(
    'Model::fresh() exists',
    method_exists(\Illuminate\Database\Eloquent\Model::class, 'fresh')
);
assertMethodVisibility(\Illuminate\Database\Eloquent\Model::class, 'fresh', 'public');

// Our Bakery uses "freshlyBaked" to avoid the conflict
check(
    'Bakery::freshlyBaked() exists',
    method_exists(\App\Models\Bakery::class, 'freshlyBaked')
);
assertMethodVisibility(\App\Models\Bakery::class, 'freshlyBaked', 'protected');

// Verify #[Scope] attribute is present on freshlyBaked
$ref = new ReflectionMethod(\App\Models\Bakery::class, 'freshlyBaked');
$attrs = $ref->getAttributes(\Illuminate\Database\Eloquent\Attributes\Scope::class);
check('Bakery::freshlyBaked() has #[Scope] attribute', count($attrs) === 1);

// ─── Convention-based scopes ────────────────────────────────────────────────

// scopeXxx methods are public and accessible via __call as xxx()
check(
    'Bakery::scopeUnbaked() exists',
    method_exists(\App\Models\Bakery::class, 'scopeUnbaked')
);
assertMethodVisibility(\App\Models\Bakery::class, 'scopeUnbaked', 'public');

check(
    'Bakery::scopeTopping() exists',
    method_exists(\App\Models\Bakery::class, 'scopeTopping')
);
assertMethodVisibility(\App\Models\Bakery::class, 'scopeTopping', 'public');

// ─── Relationship methods ───────────────────────────────────────────────────

check(
    'Bakery::baguettes() exists',
    method_exists(\App\Models\Bakery::class, 'baguettes')
);
check(
    'Bakery::headBaker() exists',
    method_exists(\App\Models\Bakery::class, 'headBaker')
);
check(
    'Bakery::masterRecipe() exists',
    method_exists(\App\Models\Bakery::class, 'masterRecipe')
);
$masterRecipe = (new \App\Models\Bakery())->masterRecipe();
check(
    'Bakery::masterRecipe() keeps the default pivot accessor',
    $masterRecipe->getPivotAccessor() === 'pivot'
);
check(
    'Bakery::masterRecipe() uses RecipeIngredient as its pivot model',
    $masterRecipe->getPivotClass() === \App\Models\RecipeIngredient::class
);
check(
    'Bakery::seasonalRecipes() exists',
    method_exists(\App\Models\Bakery::class, 'seasonalRecipes')
);
$seasonalRecipes = (new \App\Models\Bakery())->seasonalRecipes();
check(
    'Bakery::seasonalRecipes() renames the pivot accessor to ingredient',
    $seasonalRecipes->getPivotAccessor() === 'ingredient'
);
check(
    'Bakery::seasonalRecipes() uses RecipeIngredient as its pivot model',
    $seasonalRecipes->getPivotClass() === \App\Models\RecipeIngredient::class
);

// ─── Model PHPDoc types (builder-of / collection-of / relation-of) ──────────

// What `Demo::modelDocblockTypes()` and `Demo::relationDocblockTypes()` claim
// those types resolve to, checked against the classes Eloquent really builds.

check(
    'builder-of<BlogAuthor> is the Eloquent builder',
    \App\Models\BlogAuthor::query() instanceof \Illuminate\Database\Eloquent\Builder
);
check(
    'collection-of<BlogAuthor> is AuthorCollection, via #[CollectedBy]',
    (new \App\Models\BlogAuthor())->newCollection() instanceof \App\Models\AuthorCollection
);

// relation-of<BlogAuthor, 'posts'> — the relationship itself, not its result.
$posts = (new \App\Models\BlogAuthor())->posts();
check(
    "relation-of<BlogAuthor, 'posts'> is a HasMany",
    $posts instanceof \Illuminate\Database\Eloquent\Relations\HasMany
);
check(
    "relation-of<BlogAuthor, 'posts'> relates BlogPost",
    $posts->getRelated() instanceof \App\Models\BlogPost
);
check(
    "relation-of<BlogAuthor, 'posts'> is declared by BlogAuthor",
    $posts->getParent() instanceof \App\Models\BlogAuthor
);

// A dotted path follows one relation on to the next: 'posts.author' walks
// BlogAuthor::posts() to BlogPost, then BlogPost::author() back to BlogAuthor.
$writer = (new \App\Models\BlogPost())->author();
check(
    "relation-of<BlogAuthor, 'posts.author'> is a BelongsTo",
    $writer instanceof \Illuminate\Database\Eloquent\Relations\BelongsTo
);
check(
    "relation-of<BlogAuthor, 'posts.author'> relates BlogAuthor",
    $writer->getRelated() instanceof \App\Models\BlogAuthor
);

// The builder form of the same path ends on the related model instead.
check(
    "builder-of<BlogAuthor, 'posts'> queries BlogPost",
    \App\Models\BlogPost::query()->getModel() instanceof \App\Models\BlogPost
);

// ─── view-string ────────────────────────────────────────────────────────────

// `view-string` lives only in the docblock: PHP sees the native `string`
// hint, so `Demo::renderTemplate()` is an ordinary string parameter at
// runtime and the extra promise costs nothing there.
$renderTemplate = new ReflectionMethod(\App\Demo::class, 'renderTemplate');
check(
    'Demo::renderTemplate() declares a plain string parameter',
    (string) $renderTemplate->getParameters()[0]->getType() === 'string'
);

// The promise it does make is that the argument names a template, so the
// names the demo passes have to be templates this project ships.
foreach (['welcome' => 'resources/views', 'theme.dashboard' => 'resources/theme/views'] as $view => $root) {
    check(
        "view-string argument '$view' names a template under $root",
        is_file(__DIR__ . '/' . $root . '/' . str_replace('.', '/', $view) . '.blade.php')
    );
}

// ─── Accessor methods ───────────────────────────────────────────────────────

// Legacy accessor
check(
    'Bakery::getLoafNameAttribute() exists (legacy accessor)',
    method_exists(\App\Models\Bakery::class, 'getLoafNameAttribute')
);

// Modern Attribute accessor
check(
    'Bakery::sprinkle() exists (modern accessor)',
    method_exists(\App\Models\Bakery::class, 'sprinkle')
);

// ─── Runtime scope behaviour ────────────────────────────────────────────────

// Convention-based scopes via __call on instance return Builder
$bakery = new \App\Models\Bakery();
$result = $bakery->unbaked();
check(
    '$bakery->unbaked() returns Builder via __call',
    $result instanceof \Illuminate\Database\Eloquent\Builder
);

$result = $bakery->topping('choc');
check(
    '$bakery->topping("choc") returns Builder via __call',
    $result instanceof \Illuminate\Database\Eloquent\Builder
);

// #[Scope] attribute scopes are available on the query builder
$result = \App\Models\Bakery::query()->freshlyBaked();
check(
    'Bakery::query()->freshlyBaked() returns Builder',
    $result instanceof \Illuminate\Database\Eloquent\Builder
);

// Static scope forwarding
$result = \App\Models\Bakery::where('flour', 'rye');
check(
    'Bakery::where() returns Builder',
    $result instanceof \Illuminate\Database\Eloquent\Builder
);

// #[UseEloquentBuilder] hands the query off to the custom builder, and the
// builder keeps a reference to the model it was built for — which is why the
// analyzer can name the concrete model at the end of the chain even though
// LoafBuilder declares no `@template` of its own.
$result = \App\Models\Loaf::query();
check(
    'Loaf::query() returns LoafBuilder (#[UseEloquentBuilder])',
    $result instanceof \App\Models\LoafBuilder
);
check(
    'LoafBuilder::stale() keeps the chain on LoafBuilder',
    $result->stale() instanceof \App\Models\LoafBuilder
);
check(
    'LoafBuilder holds the Loaf model it queries',
    $result->getModel() instanceof \App\Models\Loaf
);

$result = \App\Models\Baker::query();
check(
    'Baker::query() returns BakerBuilder (#[UseEloquentBuilder])',
    $result instanceof \App\Models\BakerBuilder
);
check(
    'BakerBuilder holds the Baker model it queries',
    $result->getModel() instanceof \App\Models\Baker
);
check(
    'Convention and attribute scopes preserve BakerBuilder and its model',
    $result->employed()->available()->active() === $result
    && $result->getModel() instanceof \App\Models\Baker
);
check(
    'Static scope forwarding preserves BakerBuilder',
    \App\Models\Baker::employed()->available()->active() instanceof \App\Models\BakerBuilder
);
check(
    'The scoped builder demo returns BakerBuilder<Baker>',
    ($scopedBakers = (new \App\Demo())->scopedBakers()) instanceof \App\Models\BakerBuilder
    && $scopedBakers->getModel() instanceof \App\Models\Baker
);

check(
    'Inherited where/orderBy calls preserve the LoafBuilder instance',
    ($query = \App\Models\Loaf::query())->where('crust', 'sourdough')->orderBy('id')->stale() === $query
);
check(
    'Static where/orderBy forwarding returns LoafBuilder',
    \App\Models\Loaf::where('crust', 'sourdough')->orderBy('id')->stale() instanceof \App\Models\LoafBuilder
);
check(
    'Query-builder forwarding preserves BakerBuilder and its model',
    ($query = \App\Models\Baker::query())->whereIn('id', [1])->lockForUpdate()->active() === $query
    && $query->getModel() instanceof \App\Models\Baker
);

foreach (['newQuery', 'newModelQuery', 'newQueryWithoutScopes'] as $factory) {
    $loafQuery = (new \App\Models\Loaf())->$factory();
    $bakerQuery = (new \App\Models\Baker())->$factory();
    check(
        "Model::$factory preserves custom builders and their models",
        $loafQuery instanceof \App\Models\LoafBuilder
        && $loafQuery->stale()->getModel() instanceof \App\Models\Loaf
        && $bakerQuery instanceof \App\Models\BakerBuilder
        && $bakerQuery->active()->getModel() instanceof \App\Models\Baker
    );
}

$callbackModels = [];
\App\Models\BlogPost::whereHas('author.posts', function ($query) use (&$callbackModels) {
    $callbackModels[] = get_class($query->getModel());
    $query->where('published', true);
});
check(
    'Dotted whereHas callback queries the last related model',
    $callbackModels === [\App\Models\BlogPost::class]
);

$relatedBuilders = [];
\App\Models\Bakery::whereHas('baguettes', function (\Illuminate\Database\Eloquent\Builder $query) use (&$relatedBuilders) {
    $relatedBuilders[] = get_class($query->stale());
});
\App\Models\Bakery::query()->whereHas('headBaker', function ($query) use (&$relatedBuilders) {
    $relatedBuilders[] = get_class($query->active());
});
check(
    'Relation constraints select each related model custom builder',
    $relatedBuilders === [\App\Models\LoafBuilder::class, \App\Models\BakerBuilder::class]
);

$callbackModels = [];
\App\Models\BlogAuthor::has('posts.author', '>=', 1, 'and', function ($query) use (&$callbackModels) {
    $callbackModels[] = get_class($query->active()->getModel());
});
check(
    'The fifth has argument receives the final related model builder and scopes',
    $callbackModels === [\App\Models\BlogAuthor::class]
);
check(
    'An arrow callback in the fifth has argument preserves the outer query',
    ($query = \App\Models\BlogAuthor::query())->has('posts.author', '>=', 1, 'and', fn ($related) => $related->active()) === $query
);

$namedCallbackModels = [];
\App\Models\BlogAuthor::query()->has(callback: function ($query) use (&$namedCallbackModels) {
    $namedCallbackModels[] = get_class($query->active()->getModel());
}, relation: 'posts.author');
check('Reordered named relation arguments preserve the callback model', $namedCallbackModels === [\App\Models\BlogAuthor::class]);

$relationName = 'headBaker';
foreach (['whereHas', 'orWhereRelation', 'whereDoesntHaveRelation', 'orWhereDoesntHaveRelation'] as $method) {
    foreach ([$relationName, (new \App\Models\Bakery())->headBaker()] as $relationArgument) {
        $seen = [];
        \App\Models\Bakery::$method($relationArgument, function ($query) use (&$seen) {
            $seen[] = [get_class($query->active()), get_class($query->getModel())];
        });
        check("$method accepts a relation name or object with the custom builder", $seen === [[\App\Models\BakerBuilder::class, \App\Models\Baker::class]]);
    }
}
foreach (['headBaker', 'baguettes'] as $relationArgument) {
    $seen = [];
    $query = \App\Models\Bakery::withWhereHas($relationArgument, function ($query) use (&$seen) {
        $seen[] = [get_class($query->where('id', '>', 0)), get_class($query->getModel())];
    });
    $query->getEagerLoads()[$relationArgument]((new \App\Models\Bakery())->$relationArgument());
    $isBaker = $relationArgument === 'headBaker';
    $expectedModel = $isBaker ? \App\Models\Baker::class : \App\Models\Loaf::class;
    check('Every alternative relation name supplies its builder and relation', $seen === [
        [$isBaker ? \App\Models\BakerBuilder::class : \App\Models\LoafBuilder::class, $expectedModel],
        [$isBaker ? \Illuminate\Database\Eloquent\Relations\HasOne::class : \Illuminate\Database\Eloquent\Relations\HasMany::class, $expectedModel],
    ]);
}
$seen = [];
$query = \App\Models\Bakery::query()->with(callback: function (\Illuminate\Database\Eloquent\Relations\Relation $query) use (&$seen) {
    $seen[] = [get_class($query->where('active', true)), get_class($query->getModel()), is_string($query->getModel()->getName())];
}, relations: $relationName);
check('Direct eager constraints are deferred until eager loading', $seen === []);
$query->getEagerLoads()[$relationName]((new \App\Models\Bakery())->headBaker());
check('Named direct eager callbacks retain their relation and model', $seen === [[\Illuminate\Database\Eloquent\Relations\HasOne::class, \App\Models\Baker::class, true]]);
$seen = [];
\App\Models\Review::whereHasMorph((new \App\Models\Review())->reviewable(), \App\Models\Loaf::class, function ($query, $type) use (&$seen) {
    $seen[] = [get_class($query->stale()), $type];
});
check('Morph relation objects retain candidate builders and the type string', $seen === [[\App\Models\LoafBuilder::class, \App\Models\Loaf::class]]);

$seen = [];
\App\Models\Bakery::whereHas('leadBaker', function ($query) use (&$seen) {
    $seen[] = get_class($query->active());
});
$query = \App\Models\Bakery::with(['leadBaker' => function ($relation) use (&$seen) {
    $seen[] = [get_class($relation), get_class($relation->getModel()), is_string($relation->getModel()->getName())];
}]);
$query->getEagerLoads()['leadBaker']((new \App\Models\Bakery())->leadBaker());
check('Custom relation names retain their related builder and eager relation', $seen === [
    \App\Models\BakerBuilder::class,
    [\App\Models\BakerRelation::class, \App\Models\Baker::class, true],
]);
$seen = [];
\App\Models\Bakery::WHEREHAS('headBaker', function ($query) use (&$seen) {
    $seen[] = get_class($query);
});
\App\Models\Bakery::query()->WhereHas('headBaker', function ($query) use (&$seen) {
    $seen[] = get_class($query);
});
check('Relation query methods ignore letter case', $seen === [\App\Models\BakerBuilder::class, \App\Models\BakerBuilder::class]);
$seen = [];
$query = \App\Models\BlogPost::query()->with(['author' => ['posts' => function ($relation) use (&$seen) {
    $model = $relation->getModel();
    $model->title = 'Example';
    $seen[] = [get_class($relation), get_class($model), $model->getTitle()];
}]]);
$query->getEagerLoads()['author.posts']((new \App\Models\BlogAuthor())->posts());
check('Nested eager arrays use the terminal relationship', $seen === [[\Illuminate\Database\Eloquent\Relations\HasMany::class, \App\Models\BlogPost::class, 'Example']]);
$seen = [];
foreach ([[\App\Models\Bakery::query(), 'headBaker'], [\App\Models\BlogAuthor::query(), 'posts']] as [$query, $relation]) {
    $query->whereHas($relation, function ($related) use (&$seen) {
        $seen[] = [get_class($related->where('id', '>', 0)), get_class($related->getModel())];
    });
}
check('Receiver alternatives each contribute their own related model and builder', $seen === [
    [\App\Models\BakerBuilder::class, \App\Models\Baker::class],
    [\Illuminate\Database\Eloquent\Builder::class, \App\Models\BlogPost::class],
]);
$ownCallback = new class extends \App\Models\Bakery {
    /** @param \Closure(\App\Models\Loaf): mixed $callback */
    public static function whereHas($relation, ?\Closure $callback = null, $operator = '>=', $count = 1)
    {
        return $callback(new \App\Models\Loaf());
    }
};
check('Application declarations control their callback contract', $ownCallback::whereHas('headBaker', fn ($model) => get_class($model)) === \App\Models\Loaf::class);

// Check both callback invocations without executing the eager-load SQL.
$callbackClasses = [];
$query = \App\Models\BlogAuthor::withWhereHas('posts', function ($related) use (&$callbackClasses) {
    $callbackClasses[] = get_class($related);
});
$query->getEagerLoads()['posts']((new \App\Models\BlogAuthor())->posts());
check(
    'withWhereHas supplies a builder for existence and a relation for eager loading',
    $callbackClasses === [\Illuminate\Database\Eloquent\Builder::class, \Illuminate\Database\Eloquent\Relations\HasMany::class]
);

foreach (['withWhereHas', 'withWhereRelation'] as $method) {
    $seen = [];
    $constraint = function (\Illuminate\Database\Eloquent\Builder|\Illuminate\Database\Eloquent\Relations\Relation $query) use (&$seen) {
        $seen[] = [get_class($query), get_class($query->where('weight_grams', '>', 500)), get_class($query->getModel())];
    };
    $query = \App\Models\Bakery::$method('baguettes', $constraint);
    $query->getEagerLoads()['baguettes']((new \App\Models\Bakery())->baguettes());
    check("$method preserves the custom builder and relation through fluent calls", $seen === [
        [\App\Models\LoafBuilder::class, \App\Models\LoafBuilder::class, \App\Models\Loaf::class],
        [\Illuminate\Database\Eloquent\Relations\HasMany::class, \Illuminate\Database\Eloquent\Relations\HasMany::class, \App\Models\Loaf::class],
    ]);
}
$seen = [];
$query = \App\Models\BlogPost::withWhereRelation('author.posts', function ($query) use (&$seen) {
    $seen[] = [get_class($query), get_class($query->getModel())];
});
$terminal = (new \App\Models\BlogAuthor())->posts();
$query->getEagerLoads()['author.posts']($terminal);
check('Dotted eager callbacks use the terminal relation and declaring model', $seen === [
    [\Illuminate\Database\Eloquent\Builder::class, \App\Models\BlogPost::class],
    [\Illuminate\Database\Eloquent\Relations\HasMany::class, \App\Models\BlogPost::class],
] && $terminal->getParent() instanceof \App\Models\BlogAuthor);
$seen = [];
$query = \App\Models\Bakery::withWhereHas(callback: function ($query) use (&$seen) {
    $seen[] = get_class($query);
}, relation: 'baguettes:id,weight_grams');
check('withWhereHas strips column selections for its existence query', $seen === [\App\Models\LoafBuilder::class]);

$morphCallbacks = [];
\App\Models\Review::whereHasMorph('reviewable', [\App\Models\BlogPost::class, \App\Models\Loaf::class], function ($related, $type) use (&$morphCallbacks) {
    $morphCallbacks[] = [get_class($related), get_class($related->getModel()), $type];
});
check(
    'Morph callbacks receive each candidate builder, its model, and the class-string type',
    $morphCallbacks === [
        [\Illuminate\Database\Eloquent\Builder::class, \App\Models\BlogPost::class, \App\Models\BlogPost::class],
        [\App\Models\LoafBuilder::class, \App\Models\Loaf::class, \App\Models\Loaf::class],
    ]
);

$morphCandidate = \App\Models\Loaf::class;
foreach (['hasMorph', 'doesntHaveMorph', 'whereHasMorph', 'orWhereHasMorph', 'whereDoesntHaveMorph', 'orWhereDoesntHaveMorph'] as $method) {
    $seen = [];
    \App\Models\Review::$method(callback: function ($query, $type) use (&$seen) {
        $seen[] = [get_class($query->stale()), $type];
    }, types: $morphCandidate, relation: 'reviewable');
    check("$method binds named candidates and preserves the custom builder", $seen === [[\App\Models\LoafBuilder::class, $morphCandidate]]);
}
foreach (['whereMorphRelation', 'orWhereMorphRelation', 'whereMorphDoesntHaveRelation', 'orWhereMorphDoesntHaveRelation'] as $method) {
    $seen = [];
    \App\Models\Review::$method(column: function ($query) use (&$seen) {
        $seen[] = get_class($query->stale()->getModel());
    }, types: $morphCandidate, relation: 'reviewable');
    check("$method passes the candidate builder to its column closure", $seen === [$morphCandidate]);
}

// Model::fresh() on instance (non-existing model returns null)
$result = $bakery->fresh();
check(
    '$bakery->fresh() returns null (Model::fresh on non-persisted)',
    $result === null
);

// ─── Auth user model (config/auth.php) ───────────────────────────────────────

// The default `web` guard's provider model is App\Models\Customer and the
// `admin` guard's provider model is App\Models\Administrator, so the analyzer
// resolves Request::user() to Customer and auth('admin')->user() to
// Administrator.
$authConfig = require __DIR__ . '/config/auth.php';
check(
    'config/auth.php default guard is web',
    $authConfig['defaults']['guard'] === 'web'
);
check(
    'web guard provider model is Customer',
    $authConfig['providers'][$authConfig['guards']['web']['provider']]['model']
        === \App\Models\Customer::class
);
check(
    'admin guard provider model is Administrator',
    $authConfig['providers'][$authConfig['guards']['admin']['provider']]['model']
        === \App\Models\Administrator::class
);
check(
    'Customer is an Authenticatable',
    is_subclass_of(\App\Models\Customer::class, \Illuminate\Contracts\Auth\Authenticatable::class)
);
check(
    'Administrator is an Authenticatable',
    is_subclass_of(\App\Models\Administrator::class, \Illuminate\Contracts\Auth\Authenticatable::class)
);

// ─── Config-backed Laravel resource names ──────────────────────────────────

$namedResourceConfigs = [
    'auth.php' => ['guards', 'admin'],
    'cache.php' => ['stores', 'memory'],
    'logging.php' => ['channels', ['daily', 'stderr']],
    'filesystems.php' => ['disks', 'pantry'],
    'database.php' => ['connections', 'mysql'],
    'queue.php' => ['connections', 'redis'],
    'mail.php' => ['mailers', 'transactional'],
    'broadcasting.php' => ['connections', 'internal'],
];
$previousContainer = \Illuminate\Container\Container::getInstance();
$configContainer = new class extends \Illuminate\Container\Container {
    public function storagePath(string $path = ''): string
    {
        return __DIR__ . '/storage' . ($path === '' ? '' : "/$path");
    }
};
\Illuminate\Container\Container::setInstance($configContainer);
foreach ($namedResourceConfigs as $file => [$subtree, $names]) {
    $config = require __DIR__ . "/config/$file";
    foreach ((array) $names as $name) {
        check(
            "$file declares $subtree.$name",
            isset($config[$subtree]) && array_key_exists($name, $config[$subtree])
        );
    }
}
\Illuminate\Container\Container::setInstance($previousContainer);

$databaseManager = (new ReflectionClass(
    \Illuminate\Database\DatabaseManager::class
))->newInstanceWithoutConstructor();
foreach ([
    \Illuminate\Database\DatabaseManager::class => \Illuminate\Database\ConnectionResolverInterface::class,
    \Illuminate\Queue\QueueManager::class => \Illuminate\Contracts\Queue\Factory::class,
    \Illuminate\Broadcasting\BroadcastManager::class => \Illuminate\Contracts\Broadcasting\Factory::class,
] as $managerClass => $contract) {
    check("$managerClass implements $contract", is_subclass_of($managerClass, $contract));
    check("$contract selects its connection by name", (new ReflectionMethod($contract, 'connection'))->getParameters()[0]->getName() === 'name');
}
$reportJob = new \App\Jobs\SendBakeryReport();
check('SendBakeryReport selects the redis queue connection', $reportJob->connection === 'redis');
check('SendBakeryReport selects the bakery-reports queue', $reportJob->queue === 'bakery-reports');
check('Queueable accepts a new queue name', $reportJob->onQueue('overnight') === $reportJob && $reportJob->queue === 'overnight');
check('Queueable::onConnection retains the job and selects its connection', $reportJob->onConnection('redis') === $reportJob && $reportJob->connection === 'redis');
check('ReportingCustomer selects the mysql database connection', (new \App\Models\ReportingCustomer())->getConnectionName() === 'mysql');
$parseConnectionName = new ReflectionMethod($databaseManager, 'parseConnectionName');
foreach (['read', 'write', 'direct'] as $role) {
    check(
        "database role suffix ::$role selects the mysql config",
        $parseConnectionName->invoke($databaseManager, "mysql::$role") === ['mysql', $role]
    );
}

foreach ([
    \Illuminate\Cache\CacheManager::class,
    \Illuminate\Queue\QueueManager::class,
] as $managerClass) {
    $manager = (new ReflectionClass($managerClass))->newInstanceWithoutConstructor();
    $getConfig = new ReflectionMethod($manager, 'getConfig');
    check(
        "$managerClass supplies the null driver without config",
        $getConfig->invoke($manager, 'null') === ['driver' => 'null']
    );
}

$injectedResources = new ReflectionMethod(\App\Demo::class, 'injectedNamedResources');
$attributeCases = [
    'guard' => [\Illuminate\Container\Attributes\Auth::class, 'guard', 'admin'],
    'user' => [\Illuminate\Container\Attributes\Authenticated::class, 'guard', 'admin'],
    'cache' => [\Illuminate\Container\Attributes\Cache::class, 'store', 'memory'],
    'logger' => [\Illuminate\Container\Attributes\Log::class, 'channel', 'daily'],
    'disk' => [\Illuminate\Container\Attributes\Storage::class, 'disk', 'pantry'],
    'database' => [\Illuminate\Container\Attributes\Database::class, 'connection', 'mysql'],
];
foreach ($injectedResources->getParameters() as $parameter) {
    [$attributeClass, $property, $expected] = $attributeCases[$parameter->getName()];
    $attributes = $parameter->getAttributes($attributeClass);
    check("{$parameter->getName()} has its contextual attribute", count($attributes) === 1);
    if ($attributes !== []) {
        check(
            "{$parameter->getName()} contextual attribute selects $expected",
            $attributes[0]->newInstance()->$property === $expected
        );
    }
}

// ─── Paginator element types ─────────────────────────────────────────────────

// paginate()/simplePaginate()/cursorPaginate() exist on the Eloquent Builder
// and the paginators they build are iterable, so a foreach over the result
// yields the model instances. The analyzer parameterises the return with
// <int, TModel> to recover the element type.
foreach (['paginate', 'simplePaginate', 'cursorPaginate'] as $m) {
    check(
        "Builder::$m() exists",
        method_exists(\Illuminate\Database\Eloquent\Builder::class, $m)
    );
}
check(
    'LengthAwarePaginator is iterable (IteratorAggregate)',
    is_subclass_of(\Illuminate\Pagination\LengthAwarePaginator::class, \IteratorAggregate::class)
);
check(
    'Paginator is iterable (IteratorAggregate)',
    is_subclass_of(\Illuminate\Pagination\Paginator::class, \IteratorAggregate::class)
);
check(
    'CursorPaginator is iterable (IteratorAggregate)',
    is_subclass_of(\Illuminate\Pagination\CursorPaginator::class, \IteratorAggregate::class)
);

// ─── Storage::fake() concrete adapter ────────────────────────────────────────

// fake() declares the Filesystem contract but always constructs a concrete
// FilesystemAdapter, which is where the test assertion helpers live. The
// analyzer corrects the return type to the adapter so these resolve.
check(
    'FilesystemAdapter implements the Filesystem contract',
    is_subclass_of(
        \Illuminate\Filesystem\FilesystemAdapter::class,
        \Illuminate\Contracts\Filesystem\Filesystem::class
    )
);
check(
    'FilesystemAdapter::assertExists() exists',
    method_exists(\Illuminate\Filesystem\FilesystemAdapter::class, 'assertExists')
);
check(
    'FilesystemAdapter::assertMissing() exists',
    method_exists(\Illuminate\Filesystem\FilesystemAdapter::class, 'assertMissing')
);
// The contract deliberately lacks the assertion helpers — this is why the
// precise adapter return type matters.
check(
    'Filesystem contract does NOT declare assertExists()',
    !method_exists(\Illuminate\Contracts\Filesystem\Filesystem::class, 'assertExists')
);

// ─── Storage::disk() / cloud() concrete adapter ──────────────────────────────

// disk()/cloud() declare the Filesystem/Cloud contract, but every driver
// config/filesystems.php configures ('local', 's3') builds a
// FilesystemAdapter. The analyzer only corrects the return type when it can
// confirm what every configured disk is built from: a framework-shipped
// driver, or a Storage::extend() closure whose return type it can read.
check(
    'FilesystemAdapter::download() exists',
    method_exists(\Illuminate\Filesystem\FilesystemAdapter::class, 'download')
);
check(
    'FilesystemAdapter implements the Cloud contract',
    is_subclass_of(
        \Illuminate\Filesystem\FilesystemAdapter::class,
        \Illuminate\Contracts\Filesystem\Cloud::class
    )
);
// The Cloud contract deliberately lacks download() — this is why the
// precise adapter return type matters for cloud() too.
check(
    'Cloud contract does NOT declare download()',
    !method_exists(\Illuminate\Contracts\Filesystem\Cloud::class, 'download')
);

// ─── View contract → concrete binding ────────────────────────────────────────

// The object bound for the View contract is the concrete Illuminate\View\View,
// which uses the Macroable trait (and therefore has __call). The analyzer binds
// the concrete to the contract as a mixin so concrete-only methods resolve and
// macro calls no longer report as unknown.
check(
    'Concrete View uses Macroable (has __call)',
    method_exists(\Illuminate\View\View::class, '__call')
);
check(
    'Concrete View::getName() exists',
    method_exists(\Illuminate\View\View::class, 'getName')
);
check(
    'Concrete View::fragment() exists',
    method_exists(\Illuminate\View\View::class, 'fragment')
);
// The contract deliberately lacks these — this is why binding the concrete
// as a mixin on the contract matters.
check(
    'View contract does NOT declare getName()',
    !method_exists(\Illuminate\Contracts\View\View::class, 'getName')
);

// ─── Model factory dynamic methods (has*/for*/trashed) ───────────────────────

// Factory routes has{Rel}()/for{Rel}()/trashed() through __call — none of
// them are declared methods, which is why the analyzer must synthesize them.
check(
    'Factory uses __call (has*/for*/trashed are magic)',
    method_exists(\Illuminate\Database\Eloquent\Factories\Factory::class, '__call')
);
check(
    'Factory does NOT declare hasPosts()',
    !method_exists(\Illuminate\Database\Eloquent\Factories\Factory::class, 'hasPosts')
);

// Convention resolves App\Models\BlogAuthor → Database\Factories\BlogAuthorFactory
// without a generic annotation, even through the shared BaseFactory parent.
$authorFactory = \App\Models\BlogAuthor::factory();
check(
    'BlogAuthor::factory() resolves to BlogAuthorFactory by convention',
    $authorFactory instanceof \Database\Factories\BlogAuthorFactory
);
check(
    'BlogAuthorFactory inherits through the shared BaseFactory',
    is_subclass_of(
        \Database\Factories\BlogAuthorFactory::class,
        \Database\Factories\BaseFactory::class
    )
);
check(
    'BlogAuthor::factory()->makeOne() builds one BlogAuthor',
    $authorFactory->makeOne() instanceof \App\Models\BlogAuthor
);

// EditorialFactory cannot be paired by name. Laravel reads its explicit
// protected $model property before trying that convention.
$editorialFactory = \Database\Factories\EditorialFactory::new();
check(
    'EditorialFactory declares BlogAuthor through its model property',
    $editorialFactory->modelName() === \App\Models\BlogAuthor::class
);
check(
    'EditorialFactory::makeOne() builds one BlogAuthor',
    $editorialFactory->makeOne() instanceof \App\Models\BlogAuthor
);
check(
    'EditorialFactory count builds the BlogAuthor collection',
    $editorialFactory->count(2)->make() instanceof \App\Models\AuthorCollection
);

// has{Relationship} is valid because posts() is a real relationship, and it
// returns the factory so the chain continues into create()/make().
check(
    'BlogAuthor::posts() is a HasMany relationship',
    (new \App\Models\BlogAuthor())->posts() instanceof \Illuminate\Database\Eloquent\Relations\HasMany
);
check(
    'BlogAuthor::factory()->hasPosts(3) returns a Factory',
    $authorFactory->hasPosts(3) instanceof \Illuminate\Database\Eloquent\Factories\Factory
);

// for{Relationship} is valid because author() is a BelongsTo relationship.
check(
    'BlogPost::author() is a BelongsTo relationship',
    (new \App\Models\BlogPost())->author() instanceof \Illuminate\Database\Eloquent\Relations\BelongsTo
);
check(
    'BlogPost::factory()->forAuthor() returns a Factory',
    \App\Models\BlogPost::factory()->forAuthor() instanceof \Illuminate\Database\Eloquent\Factories\Factory
);

// trashed() is only synthesized when the model is soft-deletable.
check(
    'BlogPost uses SoftDeletes',
    in_array(
        \Illuminate\Database\Eloquent\SoftDeletes::class,
        class_uses_recursive(\App\Models\BlogPost::class),
        true
    )
);
check(
    'BlogAuthor is NOT soft-deletable (no trashed())',
    ! \App\Models\BlogAuthor::isSoftDeletable()
);
check(
    'BlogPost::factory()->trashed() returns a Factory',
    \App\Models\BlogPost::factory()->trashed() instanceof \Illuminate\Database\Eloquent\Factories\Factory
);

// AnnotatedPostFactory carries `@extends Factory<BlogPost>`. The generic
// binding resolves create()/make() on its own; forAuthor()/trashed() still
// come from BlogPost's relationships and SoftDeletes trait through __call().
$annotatedPostFactory = \Database\Factories\AnnotatedPostFactory::new();
check(
    'AnnotatedPostFactory::forAuthor() returns a Factory despite the @extends generic',
    $annotatedPostFactory->forAuthor() instanceof \Illuminate\Database\Eloquent\Factories\Factory
);
check(
    'AnnotatedPostFactory::trashed() returns a Factory despite the @extends generic',
    $annotatedPostFactory->trashed() instanceof \Illuminate\Database\Eloquent\Factories\Factory
);
check(
    'AnnotatedPostFactory::make() builds a BlogPost via the generic binding',
    $annotatedPostFactory->make() instanceof \App\Models\BlogPost
);

// ─── Factory count-conditional return types ──────────────────────────────────

// create()/make() hand back a single model until the chain sets a count, at
// which point they hand back a collection — the one the model itself builds,
// so BlogAuthor's #[CollectedBy(AuthorCollection::class)] applies here too.
check(
    'BlogAuthor::factory()->make() builds one model',
    \App\Models\BlogAuthor::factory()->make() instanceof \App\Models\BlogAuthor
);
check(
    'an array argument to factory() is state, not a count',
    \App\Models\BlogAuthor::factory(['name' => 'Ada'])->make() instanceof \App\Models\BlogAuthor
);
check(
    'BlogAuthor::factory(3)->make() builds the model collection',
    \App\Models\BlogAuthor::factory(3)->make() instanceof \App\Models\AuthorCollection
);
check(
    'BlogAuthor::factory()->count(2)->make() builds two models',
    \App\Models\BlogAuthor::factory()->count(2)->make()->count() === 2
);
check(
    'BlogAuthorFactory::times(2)->make() builds the model collection',
    \Database\Factories\BlogAuthorFactory::times(2)->make() instanceof \App\Models\AuthorCollection
);
check(
    'count(null) clears a count set through factory($count)',
    \App\Models\BlogAuthor::factory(3)->count(null)->make() instanceof \App\Models\BlogAuthor
);
check(
    'hasPosts() counts related models, not the ones being built',
    \App\Models\BlogAuthor::factory()->hasPosts(3)->make() instanceof \App\Models\BlogAuthor
);

// ─── Carbon macro closure scope binding ──────────────────────────────────────

// Carbon binds macro closures with the target class as scope, so `self::`
// inside the closure refers to CarbonImmutable (not the class that lexically
// encloses the registration) and the protected `Mixin::this()` helper — the
// instance the macro is called on — is accessible.
\Carbon\CarbonImmutable::macro('phpantomScopeProbe', function (): string {
    return self::this()->format('Y');
});
check(
    'self::this() inside a Carbon macro returns the bound instance',
    \Carbon\CarbonImmutable::create(2020, 1, 1)->phpantomScopeProbe() === '2020'
);
check(
    'Mixin::this() is protected static (only reachable via rebound scope)',
    (new ReflectionMethod(\Carbon\CarbonImmutable::class, 'this'))->isProtected()
);

// ─── Validation rules are the request's input contract ──────────────────────

// Demo::requestInputKeys() claims these keys complete inside
// `$request->input('…')`.  They come straight from rules(), so assert the
// rule set the demo comments describe is the one the class actually declares.
$bakeryRules = (new \App\Http\Requests\StoreBakeryRequest())->rules();
check(
    'StoreBakeryRequest::rules() declares the demoed keys',
    array_keys($bakeryRules) === [
        'name',
        'apricot',
        'dough_temp',
        'notes',
        'notes.*.body',
        'owner.email',
        'photo',
        'gallery',
        'gallery.*',
        'flavor',
        'batch_size',
    ]
);
check(
    'FormRequest extends Request, so its input accessors are inherited',
    is_subclass_of(
        \Illuminate\Foundation\Http\FormRequest::class,
        \Illuminate\Http\Request::class
    )
);
// `safe()` has no native return type — its docblock says
// `ValidatedInput|array` — so the demo's `safe()->only([…])` relies on
// ValidatedInput declaring the narrowing methods.
check(
    'ValidatedInput narrows with only()/except()',
    method_exists(\Illuminate\Support\ValidatedInput::class, 'only')
        && method_exists(\Illuminate\Support\ValidatedInput::class, 'except')
);

// ─── Validated arrays only carry keys the rules named ───────────────────────

// Demo::validatedArrayShape() reads StoreBakeryRequest's rules as an array
// shape.  Two claims it makes are worth pinning to the real validator: that
// the result carries only keys the rules named, and — the reason `apricot`
// and `dough_temp` are *optional* keys rather than nullable ones — that a
// field which is merely allowed is absent when it was not sent.
//
// Built directly rather than through the facade, which needs a booted
// container.
$translator = new \Illuminate\Translation\Translator(
    new \Illuminate\Translation\ArrayLoader(),
    'en'
);
$validated = (new \Illuminate\Validation\Validator(
    $translator,
    [
        'name' => 'Sourdough',
        'owner' => ['email' => 'baker@example.com'],
        'flavor' => 'strawberry',
        'batch_size' => 12,
        'unlisted' => 'ignored',
    ],
    (new \App\Http\Requests\StoreBakeryRequest())->rules()
))->validated();
check(
    'validated() drops input the rules do not name',
    ! array_key_exists('unlisted', $validated)
);
check(
    'validated() keeps the fields that were supplied',
    ($validated['name'] ?? null) === 'Sourdough'
);
check(
    'an unsent optional field is absent from validated()',
    ! array_key_exists('apricot', $validated)
);
// `dough_temp` is `nullable|numeric`.  `nullable` permits a null value; it
// does not make the key appear, which is why the shape marks it optional
// (`dough_temp?: ?int|float`) rather than merely nullable.
check(
    'an unsent nullable field is absent, not present-and-null',
    ! array_key_exists('dough_temp', $validated)
);
// An enum rule validates the raw input and hands it back unchanged, which is
// why the shape types `flavor` as `string` and `batch_size` as `int` rather
// than as the enum itself.
check(
    'an enum rule validates to the raw scalar, not the enum case',
    ($validated['flavor'] ?? null) === 'strawberry'
        && ($validated['batch_size'] ?? null) === 12
);
check(
    'the demoed enums are backed by the types the shape claims',
    (string) (new ReflectionEnum(\App\Models\JamFlavor::class))->getBackingType() === 'string'
        && (string) (new ReflectionEnum(\App\Models\BatchSize::class))->getBackingType() === 'int'
);

// ─── Validation string references and custom rules ──────────────────────────

$validationRequest = new \App\Http\Requests\ValidationDemoRequest();
$validationRules = $validationRequest->rules();
$validationFactory = new \Illuminate\Validation\Factory($translator);
$validationFactory->setPresenceVerifier(
    new \Illuminate\Validation\DatabasePresenceVerifier($capsule->getDatabaseManager())
);

// Run the provider's actual registration against a standalone validator.
$previousValidator = \Illuminate\Support\Facades\Validator::getFacadeRoot();
\Illuminate\Support\Facades\Validator::swap($validationFactory);
$validationProvider = new \App\Providers\DemoServiceProvider(new \Illuminate\Container\Container());
$validationProvider->registerValidationRules();

$schema = $capsule->getConnection()->getSchemaBuilder();
$schema->create('customers', static function (\Illuminate\Database\Schema\Blueprint $table): void {
    $table->string('email');
});
$schema->create('bakeries', static function (\Illuminate\Database\Schema\Blueprint $table): void {
    $table->string('jam_flavor');
});
$capsule->getConnection()->table('customers')->insert(['email' => 'existing@bakery.test']);
foreach (\App\Models\JamFlavor::cases() as $flavor) {
    $capsule->getConnection()->table('bakeries')->insert(['jam_flavor' => $flavor->value]);
}

$validationData = [
    'email' => 'new@bakery.test',
    'password' => 'Sourdough!',
    'password_confirmation' => 'Sourdough!',
    'jam_flavor' => 'blueberry',
    'featured_flavor' => 'strawberry',
    'code' => 'BREAD',
    'booking_code' => 'BAK-2026',
];
$validateDemo = static function (array $data) use ($validationFactory, $validationRequest, $validationRules) {
    return $validationFactory->make(
        $data,
        $validationRules,
        $validationRequest->messages(),
        $validationRequest->attributes()
    );
};
check('ValidationDemoRequest accepts its demonstrated values', $validateDemo($validationData)->passes());
check(
    'exists and unique name the model tables and declared columns',
    (new \App\Models\Customer())->getTable() === 'customers'
        && in_array('email', (new \App\Models\Customer())->getFillable(), true)
        && (new \App\Models\Bakery())->getTable() === 'bakeries'
        && ((new \App\Models\Bakery())->getCasts()['jam_flavor'] ?? null) === \App\Models\JamFlavor::class
);
check(
    'in values are the backing values of the column enum',
    explode(',', substr(explode('|', $validationRules['jam_flavor'])[2], 3))
        === array_map(static fn (\App\Models\JamFlavor $flavor): string => $flavor->value, \App\Models\JamFlavor::cases())
);
check(
    'Rule::in accepts the same enum-backed column values',
    $validateDemo(array_replace($validationData, ['featured_flavor' => 'raspberry']))->passes()
        && $validateDemo(array_replace($validationData, ['featured_flavor' => 'blueberry']))->errors()->has('featured_flavor')
);
check(
    'same refers to the sibling password field',
    $validateDemo(array_replace($validationData, ['password_confirmation' => 'Different!']))->errors()->has('password_confirmation')
);
check(
    'exists rejects a value absent from the named column',
    $validateDemo(array_replace($validationData, ['jam_flavor' => 'apricot']))->errors()->has('jam_flavor')
);
check(
    'messages() selects the named field and rule',
    $validateDemo(array_replace($validationData, ['email' => 'existing@bakery.test']))->errors()->first('email')
        === 'That email address is already registered.'
        && $validateDemo(array_replace($validationData, ['email' => '']))->errors()->first('email')
        === 'Please provide your email address.'
);
$translator->addLines(['validation.same' => 'The :attribute must match :other.'], 'en');
check(
    'attributes() labels a field declared in rules()',
    $validateDemo(array_replace($validationData, ['password_confirmation' => 'Different!']))->errors()->first('password_confirmation')
        === 'The repeated password must match password.'
);
check(
    'the custom ValidationRule object rejects lowercase input',
    $validationRules['code'][1] instanceof \Illuminate\Contracts\Validation\ValidationRule
        && $validateDemo(array_replace($validationData, ['code' => 'bread']))->errors()->first('code')
        === 'The code must be uppercase.'
);
check(
    'the provider registers bakery_code as a usable string rule',
    $validateDemo(array_replace($validationData, ['booking_code' => 'OTHER-2026']))->errors()->has('booking_code')
);
$conditionalValidator = $validationFactory->make(['email' => 'baker@bakery.test'], ['email' => ['required', 'email']]);
$conditionalValidator->sometimes('email', 'max:255', static fn (): bool => true);
check(
    'sometimes() adds its rule to the named field',
    in_array('max:255', $conditionalValidator->getRules()['email'], true)
        && $conditionalValidator->passes()
);
$requiredRule = new ReflectionMethod(\Illuminate\Validation\Validator::class, 'validateRequired');
$maximumRule = new ReflectionMethod(\Illuminate\Validation\Validator::class, 'validateMax');
check(
    'installed validator methods expose rule parameter requirements',
    array_map(static fn (ReflectionParameter $parameter): string => $parameter->getName(), $requiredRule->getParameters())
        === ['attribute', 'value']
        && array_map(static fn (ReflectionParameter $parameter): string => $parameter->getName(), $maximumRule->getParameters())
        === ['attribute', 'value', 'parameters']
);
$schema->drop('customers');
$schema->drop('bakeries');
if ($previousValidator !== null) {
    \Illuminate\Support\Facades\Validator::swap($previousValidator);
} else {
    \Illuminate\Support\Facades\Validator::clearResolvedInstance('validator');
}

// ─── Composed rules and excluded fields ─────────────────────────────────────

// Demo::inheritedRequestInputKeys() claims a child request that writes
// `array_merge(parent::rules(), […])` carries both arrays' keys, and that an
// `exclude` rule keeps its field out of validated() while `exclude_if` only
// sometimes does.
$updateRules = (new \App\Http\Requests\UpdateBakeryRequest())->rules();
check(
    'UpdateBakeryRequest::rules() carries its own keys and the inherited ones',
    array_key_exists('slug', $updateRules)
        && array_key_exists('name', $updateRules)
        && array_key_exists('apricot', $updateRules)
);
$updateValidated = (new \Illuminate\Validation\Validator(
    $translator,
    [
        'slug' => 'sourdough',
        'confirm_slug' => 'sourdough',
        'reason' => 'renamed',
        'name' => 'Sourdough',
        'owner' => ['email' => 'baker@example.com'],
        'flavor' => 'strawberry',
        'batch_size' => 12,
    ],
    $updateRules
))->validated();
check(
    'an inherited rule still validates on the child request',
    ($updateValidated['name'] ?? null) === 'Sourdough'
);
check(
    'an `exclude` field is validated and then dropped',
    ! array_key_exists('confirm_slug', $updateValidated)
);
check(
    'an `exclude_if` field is kept when its condition does not hold',
    ($updateValidated['reason'] ?? null) === 'renamed'
);

// ─── Resource route URIs ────────────────────────────────────────────────────

// Route::resource() names no URI; the registrar derives one from the resource
// name, singularizing every segment into a {parameter}.  These assertions pin
// down the derivation the LSP reimplements, including the nested form used by
// routes/web.php and the ->parameters() override.
$resourceUris = static function (string $name, ?callable $configure = null): array {
    $router = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher());
    $registration = $router->resource($name, \App\Http\Controllers\BakeryController::class);
    if ($configure !== null) {
        $configure($registration);
    }
    $registration->register();

    $uris = [];
    foreach ($router->getRoutes() as $route) {
        $uris[$route->getName()] = $route->uri();
    }

    return $uris;
};

$photoUris = $resourceUris('photos');
check(
    'photos.show is photos/{photo}',
    ($photoUris['photos.show'] ?? null) === 'photos/{photo}'
);
check(
    'photos.edit is photos/{photo}/edit',
    ($photoUris['photos.edit'] ?? null) === 'photos/{photo}/edit'
);
check(
    'photos.create is photos/create',
    ($photoUris['photos.create'] ?? null) === 'photos/create'
);

$nestedUris = $resourceUris('bakeries.ovens');
check(
    'a nested resource singularizes each parent segment',
    ($nestedUris['bakeries.ovens.show'] ?? null) === 'bakeries/{bakery}/ovens/{oven}'
);
check(
    'the parent wildcard is kept on the collection route',
    ($nestedUris['bakeries.ovens.index'] ?? null) === 'bakeries/{bakery}/ovens'
);

$overriddenUris = $resourceUris('photos', static function ($registration): void {
    $registration->parameters(['photos' => 'grid']);
});
check(
    '->parameters() replaces the derived wildcard',
    ($overriddenUris['photos.show'] ?? null) === 'photos/{grid}'
);

$shallowUris = $resourceUris('bakeries.ovens', static function ($registration): void {
    $registration->shallow();
});
// Shallow member routes lose the parent segments from their *name* too.
check(
    '->shallow() drops the parent segments from the member routes',
    ($shallowUris['ovens.show'] ?? null) === 'ovens/{oven}'
);
check(
    '->shallow() leaves the collection routes nested',
    ($shallowUris['bakeries.ovens.index'] ?? null) === 'bakeries/{bakery}/ovens'
);

// A slash in the resource name is a URI prefix, not a name separator.
$prefixedUris = $resourceUris('bakeries/ovens');
check(
    'a slashed resource name becomes a URI prefix',
    ($prefixedUris['ovens.show'] ?? null) === 'bakeries/ovens/{oven}'
);

// Keep malformed registrations on isolated routers, away from the demo routes.
foreach (['' => '', '/photos/' => 'photos', 'photos/' => 'photos'] as $name => $prefix) {
    $degenerateUris = $resourceUris($name);
    check(
        "resource '$name' retains its empty final segment",
        $degenerateUris === [
            'index' => $prefix === '' ? '/' : $prefix,
            'create' => ltrim($prefix . '/create', '/'),
            'store' => $prefix === '' ? '/' : $prefix,
            'show' => ltrim($prefix . '/{}', '/'),
            'edit' => ltrim($prefix . '/{}/edit', '/'),
            'update' => ltrim($prefix . '/{}', '/'),
            'destroy' => ltrim($prefix . '/{}', '/'),
        ]
    );
}
check(
    'a leading slash preserves the resource route name',
    $resourceUris('/photos') === $photoUris
);
$doubledDotUris = $resourceUris('photos..comments');
check(
    'doubled dots preserve an empty parent parameter and the route name',
    ($doubledDotUris['photos..comments.index'] ?? null) === 'photos/{photo}//{}/comments'
        && ($doubledDotUris['photos..comments.show'] ?? null) === 'photos/{photo}//{}/comments/{comment}'
        && ! isset($doubledDotUris['photos.comments.show'])
);

// ─── Resource registrations written as a chain link ─────────────────────────

// `ResourceRegistrar` builds its action from as/uses/middleware/where/missing,
// so a `->prefix()` on the registration's own chain is discarded while an
// `->as()` on the same chain reaches every generated name.  Registering on the
// router directly cannot express those, so they get their own helper.
$chainUris = static function (callable $build): array {
    $router = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher());
    $build($router)->register();

    $uris = [];
    foreach ($router->getRoutes() as $route) {
        $uris[$route->getName()] = $route->uri();
    }

    return $uris;
};

$controller = \App\Http\Controllers\BakeryController::class;

$chainPrefixed = $chainUris(
    static fn ($router) => $router->prefix('admin')->resource('photos', $controller)
);
check(
    'a chain prefix does not reach the resource URI',
    ($chainPrefixed['photos.show'] ?? null) === 'photos/{photo}'
);

$chainNamed = $chainUris(
    static fn ($router) => $router->as('admin')->resource('photos', $controller)
);
check(
    'a chain ->as() prefixes every generated route name',
    ($chainNamed['admin.photos.show'] ?? null) === 'photos/{photo}'
);

// The registrar appends its own separator, so the trailing dot people write
// out of habit doubles up rather than being absorbed.
$chainDotted = $chainUris(
    static fn ($router) => $router->name('admin.')->resource('photos', $controller)
);
check(
    'a trailing dot in a chain name prefix is not absorbed',
    isset($chainDotted['admin..photos.show'])
);

// `->as()` is replaced by a later one on the same chain rather than appended.
$chainReplaced = $chainUris(
    static fn ($router) => $router->as('a')->as('b')->resource('photos', $controller)
);
check(
    'the last ->as() on a chain wins',
    isset($chainReplaced['b.photos.show'])
);

// ─── Plural resources and singletons ────────────────────────────────────────

$demoResourceController = \App\Http\Controllers\ResourceDemoController::class;
foreach ([
    'resources' => ['index', 'create', 'store', 'show', 'edit', 'update', 'destroy'],
    'apiResources' => ['index', 'store', 'show', 'update', 'destroy'],
] as $method => $actions) {
    $pluralRouter = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher());
    $pluralRouter->name('catalog.')->prefix('catalog')->group(static function ($router) use ($method, $demoResourceController): void {
        $router->$method([
            'collections' => $demoResourceController,
            'menus' => $demoResourceController,
        ]);
    });
    $pluralUris = [];
    foreach ($pluralRouter->getRoutes() as $route) {
        $pluralUris[$route->getName()] = $route->uri();
    }
    $expectedNames = [];
    foreach (['collections', 'menus'] as $resource) {
        foreach ($actions as $action) {
            $expectedNames[] = "catalog.$resource.$action";
        }
    }
    check("$method generates each resource's conventional names", array_keys($pluralUris) === $expectedNames);
    check(
        "$method keeps group prefixes and singularizes each resource",
        ($pluralUris['catalog.collections.show'] ?? null) === 'catalog/collections/{collection}'
            && ($pluralUris['catalog.menus.show'] ?? null) === 'catalog/menus/{menu}'
    );
}

foreach ([
    ['singleton', null, ['show', 'edit', 'update']],
    ['singleton', 'creatable', ['show', 'edit', 'update', 'create', 'store', 'destroy']],
    ['singleton', 'destroyable', ['show', 'edit', 'update', 'destroy']],
    ['apiSingleton', null, ['show', 'update']],
    ['apiSingleton', 'creatable', ['show', 'update', 'store', 'destroy']],
    ['apiSingleton', 'destroyable', ['show', 'update', 'destroy']],
] as [$method, $modifier, $actions]) {
    $singletonRouter = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher());
    $singletonRouter->name('catalog.')->prefix('catalog')->group(static function ($router) use ($method, $modifier, $demoResourceController): void {
        $registration = $router->$method('bakeries.profile', $demoResourceController);
        if ($modifier !== null) {
            $registration->$modifier();
        }
        $registration->register();
    });
    $singletonUris = [];
    foreach ($singletonRouter->getRoutes() as $route) {
        $singletonUris[$route->getName()] = $route->uri();
    }
    $expectedUris = [];
    foreach ($actions as $action) {
        $expectedUris["catalog.bakeries.profile.$action"] = 'catalog/bakeries/{bakery}/profile'
            . (in_array($action, ['create', 'edit'], true) ? "/$action" : '');
    }
    check(
        "$method " . ($modifier ?? 'defaults') . ' keeps only the parent parameter and its expected actions',
        $singletonUris === $expectedUris
    );
}
foreach (['index', 'create', 'store', 'show', 'edit', 'update', 'destroy'] as $action) {
    assertMethodVisibility($demoResourceController, $action, 'public');
}

// ─── Resource modifiers ─────────────────────────────────────────────────────

// getResourceMethods() intersects with only() and *then* subtracts except(),
// so the two combine instead of cancelling out.
$narrowed = $resourceUris('photos', static function ($registration): void {
    $registration->only(['index', 'create'])->except(['create']);
});
check(
    'only() and except() are both applied',
    array_keys($narrowed) === ['photos.index']
);

// An empty only() restricts to nothing, which is not the same as never
// having called it.
check(
    'an empty only() registers no routes',
    $resourceUris('photos', static function ($registration): void {
        $registration->only([]);
    }) === []
);

// apiResource() is expressed as an implicit only() of the five API methods,
// so an explicit only() replaces it and can bring `create` back.
$apiWidened = $chainUris(
    static fn ($router) => $router->apiResource('photos', $controller)->only(['create'])
);
check(
    'an explicit only() replaces the apiResource restriction',
    ($apiWidened['photos.create'] ?? null) === 'photos/create'
);

// shallow() takes an argument, so shallow(false) leaves a nested resource
// nested.
$notShallow = $resourceUris('bakeries.ovens', static function ($registration): void {
    $registration->shallow(false);
});
check(
    '->shallow(false) keeps the parent segments',
    ($notShallow['bakeries.ovens.show'] ?? null) === 'bakeries/{bakery}/ovens/{oven}'
);

// names() renames the resource every route is derived from; a per-method
// name() replaces one whole route name and skips the ->as() prefix.
$renamed = $resourceUris('photos', static function ($registration): void {
    $registration->names('images');
});
check(
    '->names() renames every generated route',
    ($renamed['images.show'] ?? null) === 'photos/{photo}'
);

$perMethod = $resourceUris('photos', static function ($registration): void {
    $registration->name('index', 'photos.list');
});
check(
    '->name($method, $name) replaces one whole route name',
    isset($perMethod['photos.list']) && !isset($perMethod['photos.index'])
);

// parameters() replaces the whole map while parameter() appends to it, so
// whichever came last on the chain applies.
$lastOverride = $resourceUris('photos', static function ($registration): void {
    $registration->parameters(['photos' => 'grid'])->parameter('photos', 'other');
});
check(
    'the last parameter override for a segment wins',
    ($lastOverride['photos.show'] ?? null) === 'photos/{other}'
);

// getResourceUri() deletes the last segment's wildcard from the nested URI
// without anchoring the deletion, so segments that singularize alike lose
// both wildcards.
$repeated = $resourceUris('company.companies');
check(
    'a repeated wildcard collapses the nested URI',
    ($repeated['company.companies.show'] ?? null) === 'company/companies/{company}'
);

// ─── Resource wildcard singularization ──────────────────────────────────────

// The wildcard is `Str::singular()` of the segment, which is Doctrine's
// inflector rather than a trailing-`s` rule.  These are the shapes a
// hand-rolled singularizer gets wrong.
$singulars = [
    'photos' => 'photo',
    'categories' => 'category',
    'addresses' => 'address',
    'leaves' => 'leaf',
    'cookies' => 'cookie',
    'viruses' => 'virus',
    'bonuses' => 'bonus',
    'heroes' => 'hero',
    'knives' => 'knife',
    'ties' => 'ty',
    'statuses' => 'status',
    'series' => 'series',
    'Photos' => 'Photo',
];
$wrong = [];
foreach ($singulars as $plural => $expected) {
    if (\Illuminate\Support\Str::singular($plural) !== $expected) {
        $wrong[] = $plural;
    }
}
check(
    'the resource wildcards we model match Str::singular()',
    $wrong === []
);

// ─── Router macros ──────────────────────────────────────────────────────────

// A macro body registers on the router the closure is bound to, so its routes
// belong to whichever file called the macro and inherit the group prefixes in
// force there.  This is how `laravel/ui` ships `Route::auth()`, and it is what
// the LSP reproduces when it walks a macro body from a route file.
\Illuminate\Routing\Router::macro('demoAuth', function (): void {
    $this->get('login', fn () => 'login')->name('login');
    $this->demoPasswordReset();
});
\Illuminate\Routing\Router::macro('demoPasswordReset', function (): void {
    $this->post('password/reset', fn () => 'reset')->name('password.update');
});

$macroRouter = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher());
$macroRouter->demoAuth();
$macroRouter->name('admin.')->prefix('admin')->group(static function ($router): void {
    $router->demoAuth();
});

$macroUris = [];
foreach ($macroRouter->getRoutes() as $route) {
    $macroUris[$route->getName()] = $route->uri();
}

check(
    'a macro body registers its routes on the router',
    ($macroUris['login'] ?? null) === 'login'
);
check(
    'a macro called from inside another macro registers its routes too',
    ($macroUris['password.update'] ?? null) === 'password/reset'
);
check(
    'the group prefixes at the call site reach the macro routes',
    ($macroUris['admin.login'] ?? null) === 'admin/login'
        && ($macroUris['admin.password.update'] ?? null) === 'admin/password/reset'
);

// ─── Route names built in a loop ────────────────────────────────────────────

// routes/web.php registers one route per entry of a literal array and names
// each of them by interpolation.  The LSP unrolls that loop statically, so the
// names and URIs it records have to be the ones the router really ends up
// with, including the order and the trimmed leading slash.
$loopRouter = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher());
$campaigns = ['black-friday' => ['perfume', 'skincare'], 'valentines' => ['gifts']];
foreach ($campaigns as $campaign => $sections) {
    $loopRouter->get("/{$campaign}", [$controller, 'index'])
        ->name("campaigns.{$campaign}.landing");

    foreach ($sections as $section) {
        $loopRouter->get("/{$campaign}/{$section}", [$controller, 'index'])
            ->name("campaigns.{$campaign}.{$section}");
    }
}

$loopUris = [];
foreach ($loopRouter->getRoutes() as $route) {
    $loopUris[$route->getName()] = $route->uri();
}
check(
    'a loop over a literal array names one route per entry',
    array_keys($loopUris) === [
        'campaigns.black-friday.landing',
        'campaigns.black-friday.perfume',
        'campaigns.black-friday.skincare',
        'campaigns.valentines.landing',
        'campaigns.valentines.gifts',
    ]
);
check(
    'an interpolated URI keeps the loop variables it was built from',
    ($loopUris['campaigns.black-friday.skincare'] ?? null) === 'black-friday/skincare'
);

// ─── Higher-order collection proxies ────────────────────────────────────────

$projectionReview = (new \App\Models\Review())->setRawAttributes(['id' => 3, 'title' => 'Sourdough', 'rating' => '5']);
$projectionReview->setRelation('reviewable', (new \App\Models\Loaf())->setRawAttributes(['id' => 7]));
$projectionReviews = new \App\Models\ReviewCollection(['first' => $projectionReview]);
check('Review casts title to string and rating to int', $projectionReview->title === 'Sourdough' && $projectionReview->rating === 5);
$byTitle = $projectionReviews->keyBy('title');
check('keyBy uses a property as the key and keeps the custom collection', $byTitle::class === \App\Models\ReviewCollection::class && $byTitle->all() === ['Sourdough' => $projectionReview]);
check('keyBy follows a dotted relation property', $projectionReviews->keyBy('reviewable.id')->all() === [7 => $projectionReview]);
$pluckedTitles = $projectionReviews->pluck('title', 'id');
check('Eloquent pluck returns a base collection with typed keys and values', $pluckedTitles::class === \Illuminate\Support\Collection::class && $pluckedTitles->all() === [3 => 'Sourdough']);
$ratingGroups = $projectionReviews->groupBy('rating');
check('groupBy resets item keys by default', $ratingGroups::class === \App\Models\ReviewCollection::class && $ratingGroups->keys()->all() === [5] && $ratingGroups[5]::class === \App\Models\ReviewCollection::class && $ratingGroups[5]->all() === [$projectionReview]);
check('groupBy can preserve the original item keys', $projectionReviews->groupBy('rating', preserveKeys: true)[5]->all() === ['first' => $projectionReview]);
$nestedGroups = $projectionReviews->groupBy(['rating', 'title'], true);
check('multiple groupers nest groups and preserve only the innermost keys', $nestedGroups::class === \Illuminate\Support\Collection::class && $nestedGroups->keys()->all() === [5] && $nestedGroups[5]::class === \App\Models\ReviewCollection::class && $nestedGroups[5]->keys()->all() === ['Sourdough'] && $nestedGroups[5]['Sourdough']->all() === ['first' => $projectionReview]);
check('keyBy property and method proxies keep string keys', $projectionReviews->keyBy->title->all() === $byTitle->all() && $projectionReviews->keyBy->getTitle()->keys()->all() === ['']);
check('groupBy method proxies keep string group keys', $projectionReviews->groupBy->getTitle()->keys()->all() === ['']);


// Every proxy the LSP knows how to type must actually be proxyable, and
// every proxyable method must be one the LSP knows how to type — otherwise
// `$reviews->somethingElse->x` would resolve against a proxy Laravel never
// creates, or a real proxy would fall through to `mixed`.
$proxiesProperty = new ReflectionProperty(
    \Illuminate\Support\Collection::class,
    'proxies'
);
$runtimeProxies = $proxiesProperty->getValue();
$typedProxies = [
    'average', 'avg', 'contains', 'doesntContain', 'each', 'every', 'filter',
    'first', 'flatMap', 'groupBy', 'hasMany', 'hasSole', 'keyBy', 'last',
    'map', 'max', 'min', 'partition', 'percentage', 'reject', 'skipUntil',
    'skipWhile', 'some', 'sortBy', 'sortByDesc', 'sum', 'takeUntil',
    'takeWhile', 'unique', 'unless', 'until', 'when',
];
sort($runtimeProxies);
sort($typedProxies);
check(
    'the LSP types exactly the collection methods Laravel proxies',
    $runtimeProxies === $typedProxies
);

// `map` collects the accessed member, so a proxy over a scalar member
// produces a collection of scalars rather than of the original items.
$proxied = new \Illuminate\Support\Collection([
    (object) ['rating' => 3],
    (object) ['rating' => 5],
]);
check(
    'map proxies the member access onto every item',
    $proxied->map->rating->all() === [3, 5]
);
check(
    'filter proxies the member as a predicate and keeps the items',
    $proxied->filter->rating->count() === 2
);
check(
    'sum proxies the member and returns its total',
    $proxied->sum->rating === 8
);
check(
    'first proxies the member as a predicate and returns one item',
    $proxied->first->rating->rating === 3
);
check(
    'contains proxies the member as a predicate and returns a bool',
    $proxied->contains->rating === true
);

// `sum` seeds its reduction with `0` and adds each member to it, so a
// nullable member still totals to a number.  This is why the LSP types
// `$reviews->sum->discount` as `float` rather than `?float`: reporting the
// null would flag correct code that passes the total to a `float` parameter.
$nullable = new \Illuminate\Support\Collection([
    (object) ['discount' => 1.5],
    (object) ['discount' => null],
]);
check(
    'sum over a nullable member is still a number',
    $nullable->sum->discount === 1.5
);

// `min` / `max` reduce with *no* initial value, so an empty collection has
// no extremum at all — which is why the LSP types them nullable even when
// the member itself is not.
check(
    'max over an empty collection is null',
    (new \Illuminate\Support\Collection())->max->rating === null
);
check(
    'min over an empty collection is null',
    (new \Illuminate\Support\Collection())->min->rating === null
);

// `Eloquent\Collection::map()` degrades to the base collection as soon as
// the mapped values stop being models — which is why the LSP types
// `$reviews->map->getTitle()` as `Support\Collection`, not `ReviewCollection`.
$models = new \App\Models\ReviewCollection([new \App\Models\Review()]);
check(
    'mapping an Eloquent collection to a scalar degrades to the base collection',
    $models->map->getTitle()::class === \Illuminate\Support\Collection::class
);
check(
    'filtering an Eloquent collection keeps the custom collection class',
    $models->filter->getTitle()::class === \App\Models\ReviewCollection::class
);

// `Eloquent\Collection` overrides `partition()` with an explicit `->toBase()`
// but does not override `groupBy()`, which keeps `Support\Collection`'s
// `static<…, static<…>>` annotation.  The two therefore differ, which is why
// the LSP degrades only one of them.
check(
    'grouping an Eloquent collection keeps the custom collection class',
    $models->groupBy->getTitle()::class === \App\Models\ReviewCollection::class
);
check(
    'partitioning an Eloquent collection degrades to the base collection',
    $models->partition->getTitle()::class === \Illuminate\Support\Collection::class
);
check(
    'a partitioned Eloquent collection still nests the custom collection',
    $models->partition->getTitle()->first()::class === \App\Models\ReviewCollection::class
);

// ─── Blade component scope ──────────────────────────────────────────────────

// Laravel puts two variables in scope of every component view that no caller
// passes: `$attributes` (the tag's attributes) and `$slot` (its body).  The
// LSP declares both in a component template, so their concrete classes have
// to be the ones the framework actually hands over.
$component = new class extends \Illuminate\View\Component {
    public function render(): string { return ''; }
};
$component->withAttributes(['class' => 'alert']);
check(
    '$attributes in a component view is a ComponentAttributeBag',
    $component->attributes::class === \Illuminate\View\ComponentAttributeBag::class
);
check(
    'ComponentAttributeBag::merge() returns another attribute bag',
    $component->attributes->merge(['role' => 'alert']) instanceof \Illuminate\View\ComponentAttributeBag
);

// `Factory::renderComponent()` builds `['slot' => new ComponentSlot(...)]`,
// so an empty component body still gives the template a real object.
$slot = new \Illuminate\View\ComponentSlot();
check('$slot in a component view is empty when the tag has no body', $slot->isEmpty());
check(
    'ComponentSlot renders its contents as HTML',
    (new \Illuminate\View\ComponentSlot('<b>hi</b>'))->toHtml() === '<b>hi</b>'
);

// A named slot (`<x-slot:title>`) files under the component it is written
// inside, via ManagesComponents::slot()/endSlot(), and lands in the data
// componentData() hands the view keyed by exactly the name given — the
// same variable the LSP declares in the receiving component's template,
// never in the caller that writes the tag.
$factory = (new ReflectionClass(\Illuminate\View\Factory::class))->newInstanceWithoutConstructor();
$factory->startComponent('components.alert');
$factory->slot('title');
echo 'Latest update';
$factory->endSlot();
// `renderComponent()` pops the component off the stack before reading
// `componentData()`, which indexes by the stack's count; mimic that pop
// without going through `renderComponent()` itself, which would try to
// actually render the (unregistered) view.
(new ReflectionProperty(\Illuminate\View\Factory::class, 'componentStack'))->setValue($factory, []);
$componentData = new ReflectionMethod(\Illuminate\View\Factory::class, 'componentData');
$data = $componentData->invoke($factory);
check(
    'a named slot is handed to the component view as a ComponentSlot keyed by its name',
    $data['title'] instanceof \Illuminate\View\ComponentSlot
        && (string) $data['title'] === 'Latest update'
);

// `AnonymousComponent::data()` merges every tag attribute into the view
// data, whether or not `@props` names it — this is the runtime fact the
// LSP's call-site inference for `<x-…>` tags relies on: a component with
// no `@props` at all still receives every attribute as a variable.
$anonymous = new \Illuminate\View\AnonymousComponent('components.alert', ['messages' => ['hi']]);
$anonymous->withAttributes(['class' => 'mt-4']);
check(
    'AnonymousComponent::data() exposes every attribute, @props or not',
    array_key_exists('class', $anonymous->data()) && array_key_exists('messages', $anonymous->data())
);

// A provider that keeps its container key in a static property on the base
// class it extends reads that key through late static binding, so the value
// the subclass registers under is the one declared up the parent chain.
check(
    'static::$abstract on a subclass reads the base provider\'s declared key',
    \App\Providers\DemoServiceProvider::$abstract === 'pastry.oven'
        && \App\Providers\BaseDemoServiceProvider::$abstract === 'pastry.oven'
);

// `alias($abstract, $alias)` registers the *second* argument as the new name,
// the reverse of `bind()`, and `make()` follows the alias before it looks at
// the bindings.
$container = new \Illuminate\Container\Container();
$container->singleton('pastry.oven', fn () => new \App\Support\BakeryService());
$container->alias('pastry.oven', 'pastry.oven.alias');
check(
    'alias() names its second argument, which make() follows to the binding',
    $container->make('pastry.oven.alias') instanceof \App\Support\BakeryService
);

// Two providers binding one key: each `register()` replaces what the key held,
// so the key ends up with whatever the provider registered last put there.
// That is how an application swaps a default implementation out, and it is the
// answer PHPantom has to give for `app('pastry.oven')`.
$providers = new \Illuminate\Container\Container();
foreach (require __DIR__ . '/bootstrap/providers.php' as $provider) {
    if (is_subclass_of($provider, \App\Providers\BaseDemoServiceProvider::class)
        || $provider === \App\Providers\BaseDemoServiceProvider::class
    ) {
        (new $provider($providers))->register();
    }
}
check(
    'the provider registered last decides a key two providers bind',
    $providers->make('pastry.oven') instanceof \App\Support\BakeryService
);

// `Application::register()` applies a provider's `$bindings` / `$singletons`
// arrays itself, *after* calling `register()`, so a key in one of the arrays
// binds like any other and beats what `register()` bound it to.
$app = new \Illuminate\Foundation\Application(__DIR__);
$app->register(\App\Providers\DemoServiceProvider::class);
check(
    'a $bindings entry binds its key',
    $app->make('pastry.counter') instanceof \App\Support\PastryCounter
);
check(
    'a $singletons entry binds its key',
    $app->make('pastry.plain-oven') instanceof \App\Support\PlainOven
);
check(
    'a factory that declares a return type hands back that class',
    $app->make('pastry.tally') instanceof \App\Support\PastryCounter
);

// The `#[Signature]` attribute (Laravel 13) is read by the Command
// constructor exactly like a `$signature` property, so the attribute is the
// command's effective name and parameter list.
$prune = new \App\Console\Commands\PruneStaleLoavesCommand();
check(
    '#[Signature] declares the command name',
    $prune->getName() === 'bakery:prune-stale'
);
check(
    '#[Signature] declares the command options',
    $prune->getDefinition()->hasOption('days')
        && $prune->getDefinition()->getOption('days')->getDefault() === '7'
);

// `Artisan::command()` builds a `ClosureCommand` from the signature string,
// so the closure command routes/console.php registers answers to the name
// and parameters `Demo::artisanCommands()` passes.
$closureCommands = [];
\Illuminate\Support\Facades\Artisan::swap(new class($closureCommands) {
    public function __construct(private array &$commands) {}
    public function command(string $signature, \Closure $callback): \Illuminate\Foundation\Console\ClosureCommand
    {
        return $this->commands[] = new \Illuminate\Foundation\Console\ClosureCommand($signature, $callback);
    }
});
require __DIR__ . '/routes/console.php';
$greet = $closureCommands[0] ?? null;
check(
    'Artisan::command() declares the closure command name',
    $greet?->getName() === 'bakery:greet'
);
check(
    'Artisan::command() declares the closure command parameters',
    $greet?->getDefinition()->hasArgument('baker') && $greet->getDefinition()->hasOption('loud')
);

// `Facade::__callStatic()` forwards to whatever the accessor resolves to, so
// every public instance method of that class is reachable as a static call on
// the facade even though the facade declares none of them.  This is what lets
// PHPantom list the concrete class's members on a facade that never had a
// `@method static` docblock generated.
\App\Facades\Oven::swap(new \App\Support\BakeryService());
check(
    'a facade forwards a static call to a public instance method of its accessor class',
    \App\Facades\Oven::bake('sourdough') === 'a fresh sourdough'
);
check(
    'a `static` return on the concrete class hands back the concrete instance',
    \App\Facades\Oven::heatedTo('hot') instanceof \App\Support\BakeryService
);
// An accessor that returns a container binding key forwards exactly the same
// way: `__callStatic()` asks the container for the key and calls the instance
// it hands back.  Nothing in the facade names the class, which is why PHPantom
// has to go through the binding to know what its members are.
\App\Facades\PastryOven::swap(new \App\Support\BakeryService());
check(
    'a facade whose accessor is a container binding key forwards to the bound instance',
    \App\Facades\PastryOven::bake('brioche') === 'a fresh brioche'
);
\Illuminate\Support\Facades\Facade::clearResolvedInstances();

// ─── Component class members reaching the view ──────────────────────────────

// Blade renders a class component's view with the data `Component::data()`
// returns, which is every public property plus every public method. An
// argument-less method arrives as an InvokableComponentVariable (so the view
// can both print it and call it) and one that takes an argument as a plain
// Closure, which is why only the argument-less ones are variables a template
// can read. Framework members declared on Component itself are ignored.
$summary = new \App\View\Components\PostSummary(new \App\Models\BlogPost());
$viewData = $summary->data();
check(
    'a public property reaches the component view',
    array_key_exists('post', $viewData) && array_key_exists('heading', $viewData)
);
check(
    'an argument-less public method reaches the view as an invokable variable',
    ($viewData['wordCount'] ?? null) instanceof \Illuminate\View\InvokableComponentVariable
);
check(
    'calling the featuredPost view variable returns the BlogPost the component holds',
    $viewData['featuredPost']() === $summary->post
);
check(
    'a method that takes an argument is a bare closure, not a readable variable',
    ($viewData['excerpt'] ?? null) instanceof \Closure
);
check(
    'framework members of Component are not view data',
    !array_key_exists('render', $viewData) && !array_key_exists('data', $viewData)
);

// ─── Index components ───────────────────────────────────────────────────────

// `<x-card>` names a directory rather than a class. Blade's tag compiler
// falls back to the class inside that directory which repeats its name, so
// the tag reaches App\View\Components\Card\Card. Nothing in the tag name
// says so, which is why the component namespaces have to be indexed from
// the filesystem rather than guessed from the name.
// `componentClass()` itself needs a booted application, so the rule is
// checked one piece at a time: the class name the tag formats to, the fact
// that it names nothing, and the `$class . '\' . class_basename($class)`
// fallback the compiler tries next.
$compiler = new \Illuminate\View\Compilers\ComponentTagCompiler();
check(
    'a tag name formats to a studly class path',
    $compiler->formatClassName('card') === 'Card'
        && $compiler->formatClassName('forms.date-picker') === 'Forms\\DatePicker'
);
$guessed = 'App\\View\\Components\\' . $compiler->formatClassName('card');
check(
    'a bare directory name is not itself a component class',
    !class_exists($guessed)
);
check(
    'the class repeating its directory name is what the tag reaches',
    class_exists($guessed . '\\' . \Illuminate\Support\Str::afterLast($guessed, '\\'))
        && $guessed . '\\Card' === \App\View\Components\Card\Card::class
);

// ─── Blade component libraries ──────────────────────────────────────────────

// resources/views/ui-libraries.blade.php writes Flux and Filament components.
// Flux's own precompiler rewrites `<flux:button>` to the component
// `flux::button` before Blade's tag compiler runs, so the tag names what
// `<x-flux::button>` names. `componentString()` would look the component up
// through a booted application; the name it is handed is all the claim needs.
$fluxCompiler = new class extends \Flux\FluxTagCompiler {
    public function componentString(string $component, array $attributes)
    {
        return "[component $component]";
    }
};
check(
    '<flux:button> compiles to the flux::button component',
    str_contains(
        $fluxCompiler->compile('<flux:button variant="primary">Save</flux:button>'),
        '[component flux::button]'
    )
);

// Flux registers its templates with `Blade::anonymousComponentPath(…, 'flux')`,
// a directory outside the application's view roots, which Laravel reads as a
// view namespace of its own. A tag under the prefix reaches them, and so does
// a tag naming no namespace at all, since every path is tried for one.
$fluxSource = file_get_contents(__DIR__ . '/vendor/livewire/flux/src/FluxServiceProvider.php');
check(
    "Flux registers its templates as an anonymous component path under 'flux'",
    str_contains($fluxSource, "Blade::anonymousComponentPath(dirname(__DIR__).'/stubs/resources/views/flux', 'flux')")
);
$previousContainer = \Illuminate\Container\Container::getInstance();
$viewContainer = new \Illuminate\Container\Container();
$viewFactory = new \Illuminate\View\Factory(
    new \Illuminate\View\Engines\EngineResolver(),
    new \Illuminate\View\FileViewFinder(new \Illuminate\Filesystem\Filesystem(), [__DIR__ . '/resources/views']),
    new \Illuminate\Events\Dispatcher($viewContainer)
);
$viewContainer->instance(\Illuminate\Contracts\View\Factory::class, $viewFactory);
\Illuminate\Container\Container::setInstance($viewContainer);
$libraryBlade = new \Illuminate\View\Compilers\BladeCompiler(new \Illuminate\Filesystem\Filesystem(), sys_get_temp_dir());
$libraryBlade->anonymousComponentPath(__DIR__ . '/vendor/livewire/flux/stubs/resources/views/flux', 'flux');
$libraryTags = new \Illuminate\View\Compilers\ComponentTagCompiler([], [], $libraryBlade);
$usingPaths = new ReflectionMethod(\Illuminate\View\Compilers\ComponentTagCompiler::class, 'guessAnonymousComponentUsingPaths');
$fluxNamespace = hash('xxh128', 'flux');
check(
    "flux::button reaches Flux's own button template",
    $usingPaths->invoke($libraryTags, $viewFactory, 'flux::button') === "$fluxNamespace::button.index"
);
check(
    'a tag naming no namespace reaches a path registered under a prefix',
    $usingPaths->invoke($libraryTags, $viewFactory, 'badge') === "$fluxNamespace::badge.index"
);
check(
    'a tag under another namespace does not',
    $usingPaths->invoke($libraryTags, $viewFactory, 'other::badge') === null
);

// Filament's packages register their views through spatie's package tools,
// whose `hasViews()` calls `loadViewsFrom()` under the package's short name:
// `filament` for filament/support. `<x-filament::button>` then names
// `filament::components.button`, the `components.` convention after the
// namespace.
$filamentPackage = new \Spatie\LaravelPackageTools\Package();
(new ReflectionClass(\Filament\Support\SupportServiceProvider::class))
    ->newInstanceWithoutConstructor()
    ->configurePackage($filamentPackage);
check(
    "filament/support registers its views under the 'filament' namespace",
    $filamentPackage->viewNamespace() === 'filament'
);
$viewFactory->addNamespace('filament', __DIR__ . '/vendor/filament/support/resources/views');
$usingNamespaces = new ReflectionMethod(\Illuminate\View\Compilers\ComponentTagCompiler::class, 'guessAnonymousComponentUsingNamespaces');
check(
    'filament::button names the button template in the components directory',
    $usingNamespaces->invoke($libraryTags, $viewFactory, 'filament::button') === 'filament::components.button.index'
);
\Illuminate\Container\Container::setInstance($previousContainer);

// ─── Shared data and view composers ─────────────────────────────────────────

// `View::composer('partials.*', …)` matches view names with `Str::is()`, so a
// `*` stands for any run of characters and nothing else is a wildcard.  This is
// the rule PHPantom applies when deciding which templates a composer reaches.
check(
    'a composer pattern matches view names through Str::is()',
    \Illuminate\Support\Str::is('partials.*', 'partials.sidebar')
        && \Illuminate\Support\Str::is('*', 'partials.sidebar')
        && !\Illuminate\Support\Str::is('partials.*', 'emails.blog_published')
        && !\Illuminate\Support\Str::is('profile', 'profiles')
);

// A composer body writes its data with `$view->with()`, which takes either a
// key and a value or a whole array, and returns the view so the calls chain.
// PHPantom reads both forms, and follows the chain.
$withParameters = (new ReflectionMethod(\Illuminate\View\View::class, 'with'))->getParameters();
check(
    'View::with() takes a key-or-array first argument and an optional value',
    count($withParameters) === 2
        && $withParameters[0]->getName() === 'key'
        && $withParameters[1]->isOptional()
);

// Shared data is merged *under* the view's own data, so a variable a caller
// passes wins over one `View::share()` registered.  A composer runs after both
// and writes straight into the view's data, so its value wins over either.
check(
    'the view factory keeps shared data in its own bag',
    method_exists(\Illuminate\View\Factory::class, 'share')
        && method_exists(\Illuminate\View\Factory::class, 'getShared')
);

// ─── Mailable render sites ───────────────────────────────────────────────────

// A mailable names its template through the Content its content() returns,
// whose data argument is named `with:` rather than sitting after the view
// name.  PHPantom pairs the two by name, so the constructor's parameter names
// are what the demo in app/Mail/OrderShipped.php depends on.
$contentParameters = array_map(
    fn (ReflectionParameter $p) => $p->getName(),
    (new ReflectionMethod(\Illuminate\Mail\Mailables\Content::class, '__construct'))->getParameters()
);
check(
    'Content names its template in view/html/text/markdown and its data in with',
    array_slice($contentParameters, 0, 5) === ['view', 'html', 'text', 'markdown', 'with']
);

// app/Mail/BlogPublished.php passes nothing to emails.blog_published, yet the
// template declares $post and $author: a mailable merges every public property
// it declares into the view data, skipping the ones Mailable itself declares.
$blogPublished = new \App\Mail\BlogPublished(
    new \App\Models\BlogPost(),
    new \App\Models\BlogAuthor()
);
// `buildViewData()` is protected; since PHP 8.1 reflection reaches it without
// being asked to.
$buildViewData = new ReflectionMethod(\Illuminate\Mail\Mailable::class, 'buildViewData');
$viewData = $buildViewData->invoke($blogPublished);
check(
    'a mailable hands its view the public properties it declares',
    array_key_exists('post', $viewData) && array_key_exists('author', $viewData)
);
check(
    'the properties Mailable itself declares stay out of the view data',
    !array_key_exists('callbacks', $viewData) && !array_key_exists('subject', $viewData)
);

// ─── Data arguments that are not arrays ──────────────────────────────────────

// The view factory accepts an Arrayable where a data array goes and converts
// it with toArray() before rendering, so `view('welcome', new WelcomeData())`
// hands the template what that method returns.  PHPantom reads the same
// return shape, which is only correct because the conversion happens.
$factory = (new ReflectionClass(\Illuminate\View\Factory::class))->newInstanceWithoutConstructor();
$parseData = new ReflectionMethod(\Illuminate\View\Factory::class, 'parseData');
$arrayable = new class implements \Illuminate\Contracts\Support\Arrayable {
    public function toArray(): array
    {
        return ['user' => null, 'posts' => []];
    }
};
check(
    'the view factory converts an Arrayable data argument with toArray()',
    $parseData->invoke($factory, $arrayable) === ['user' => null, 'posts' => []]
);

// ─── The scope an @include inherits ──────────────────────────────────────────

// @include compiles to a render of the partial with the variables defined at
// that point in the including template, so a partial's declared variable can
// arrive from the surrounding scope with no data passed at all — and with
// whatever type that scope holds, which is what PHPantom checks it against.
$compiler = new \Illuminate\View\Compilers\BladeCompiler(
    new \Illuminate\Filesystem\Filesystem(),
    sys_get_temp_dir()
);
check(
    '@include hands the partial the variables the including template holds',
    str_contains(
        $compiler->compileString("@include('partials.author_badge')"),
        'get_defined_vars()'
    )
);

// ─── Escaped Blade echoes ───────────────────────────────────────────────────

// A leading @ makes either echo form literal template text. PHPantom must
// keep their frontend-only contents out of the virtual PHP for the same reason.
check(
    'an @-escaped Blade echo stays literal',
    $compiler->compileString('@{{.Image}}') === '{{.Image}}'
);
check(
    'an @-escaped raw Blade echo stays literal',
    $compiler->compileString('@{!! $name !!}') === '{!! $name !!}'
);

// ─── @each item and key variables ────────────────────────────────────────────

// `@each('partial', $rows, 'row')` compiles to Factory::renderEach(), which
// renders the partial once per entry with only two variables in scope: the
// entry, under the name the third argument spells, and $key.  PHPantom types
// both from the collection, so a partial declaring them is checked against
// what the directive actually iterates.
$renderEach = new ReflectionMethod(\Illuminate\View\Factory::class, 'renderEach');
check(
    'Factory::renderEach() names the iteration variable in its third argument',
    array_map(
        fn (ReflectionParameter $p) => $p->getName(),
        $renderEach->getParameters()
    ) === ['view', 'data', 'iterator', 'empty']
);

// The item's type is the collection's element type and $key's is its key
// type, exactly as a foreach over the same collection binds them.
$collection = new \App\Models\PostCollection([new \App\Models\BlogPost()]);
foreach ($collection as $key => $post) {
    check(
        'iterating a PostCollection yields BlogPost entries',
        $post instanceof \App\Models\BlogPost
    );
    check(
        'a PostCollection entry key is an array key',
        is_int($key) || is_string($key)
    );
}

// ─── Authorization abilities and policies ───────────────────────────────────

// PHPantom resolves a model's policy without booting the app, so the order it
// checks — explicit registration, then `#[UsePolicy]`, then the naming
// convention — has to be the order the Gate itself uses.
$gate = new \Illuminate\Auth\Access\Gate(
    new \Illuminate\Container\Container(),
    fn () => null
);

check(
    'the naming convention finds a policy with no registration',
    $gate->getPolicyFor(\App\Models\Bakery::class) instanceof \App\Policies\BakeryPolicy
);
check(
    'the #[UsePolicy] attribute names the policy for a model',
    $gate->getPolicyFor(\App\Models\Review::class) instanceof \App\Policies\ReviewModerationPolicy
);

$previousContainer = \Illuminate\Container\Container::getInstance();
$authContainer = new \Illuminate\Container\Container();
$authContainer->instance(\Illuminate\Contracts\Auth\Access\Gate::class, $gate);
\Illuminate\Container\Container::setInstance($authContainer);
try {
    $customer = new \App\Models\Customer();
    check('Customer::can checks update through BakeryPolicy', $customer->can('update', new \App\Models\Bakery()));
} finally {
    \Illuminate\Container\Container::setInstance($previousContainer);
}

$gate->policy(\App\Models\BlogPost::class, \App\Policies\PublishingPolicy::class);
check(
    'an explicit registration wins over the naming convention',
    $gate->getPolicyFor(\App\Models\BlogPost::class) instanceof \App\Policies\PublishingPolicy
);

$gate->define('manage-bakery-network', fn () => true);
check('Gate::define() registers an ability by name', $gate->has('manage-bakery-network'));

// A callback array is the policy method the ability calls.
$gate->define('publish-post', [\App\Policies\PublishingPolicy::class, 'publish']);
$premium = new \App\Models\Customer();
check(
    'Gate::define() with a policy method calls that method',
    $gate->forUser($premium)->allows('publish-post', new \App\Models\BlogPost())
        === (new \App\Policies\PublishingPolicy())->publish($premium, new \App\Models\BlogPost())
);

// `Gate::resource()` expands to one ability per CRUD verb, which is the set
// PHPantom synthesizes for the shorthand.
$gate->resource('photos', \App\Policies\BakeryPolicy::class);
check(
    'Gate::resource() registers one ability per CRUD verb',
    $gate->has([
        'photos.viewAny',
        'photos.view',
        'photos.create',
        'photos.update',
        'photos.delete',
    ])
);

// ─── URL helper conditional return ──────────────────────────────────────────

$previousContainer = \Illuminate\Container\Container::getInstance();
$helperContainer = new \Illuminate\Container\Container();
$urlGenerator = new \Illuminate\Routing\UrlGenerator(
    new \Illuminate\Routing\RouteCollection(),
    \Illuminate\Http\Request::create('https://example.test')
);
$helperContainer->instance(
    \Illuminate\Contracts\Routing\UrlGenerator::class,
    $urlGenerator
);
\Illuminate\Container\Container::setInstance($helperContainer);

check('url() returns the URL generator', url() === $urlGenerator);
check('url(null) returns the URL generator', url(null) === $urlGenerator);
check("url('/login') returns a string", is_string(url('/login')));

$helperContainer->instance('config', new \Illuminate\Config\Repository([
    'inertia' => ['pages' => ['ensure_pages_exist' => true], 'devtools' => ['enabled' => false]],
]));
$helperContainer->instance('inertia.view-finder', new \Illuminate\View\FileViewFinder(
    new \Illuminate\Filesystem\Filesystem(), [__DIR__ . '/resources/js/Pages'], ['vue', 'jsx', 'svelte']
));
$helperContainer->instance('session', new \Illuminate\Session\Store(
    'inertia-demo', new \Illuminate\Session\ArraySessionHandler(1)
));
$previousFacadeApp = \Illuminate\Support\Facades\Facade::getFacadeApplication();
\Illuminate\Support\Facades\Facade::setFacadeApplication($helperContainer);
$page = (new \App\Demo())->bakeryPage($urlGenerator);
check('Bakery renders with the public logo URL', (new ReflectionProperty($page, 'props'))->getValue($page)
    === ['logo' => 'https://example.test/images/logo.svg']);
$menu = (new \App\Demo())->bakeryMenu();
check('The React menu receives the daily special', (new ReflectionProperty($menu, 'props'))->getValue($menu)
    === ['special' => 'Croissant']);
$hours = (new \App\Demo())->bakeryHours();
check('The Svelte page receives the opening time', (new ReflectionProperty($hours, 'props'))->getValue($hours)
    === ['opensAt' => '08:00']);
\Inertia\Inertia::clearResolvedInstance(\Inertia\ResponseFactory::class);
\Illuminate\Support\Facades\Facade::setFacadeApplication($previousFacadeApp);

\Illuminate\Container\Container::setInstance($previousContainer);

// ─── Translation resources ─────────────────────────────────────────────────

$translationLoader = new \Illuminate\Translation\FileLoader(
    new \Illuminate\Filesystem\Filesystem(),
    [__DIR__ . '/lang', __DIR__ . '/resources/lang']
);
$translationDemo = new \Illuminate\Translation\Translator($translationLoader, 'en');
$translationContainer = new \Illuminate\Container\Container();
$translationContainer->instance('translator', $translationDemo);
$translationProvider = new \App\Providers\DemoServiceProvider($translationContainer);
$loadTranslations = new ReflectionMethod($translationProvider, 'loadTranslationsFrom');
$loadTranslations->invoke($translationProvider, __DIR__ . '/resources/bakery-lang');

check(
    'loadTranslationsFrom() without a namespace registers PHP translation keys',
    $translationDemo->get('bakery.greeting', ['name' => 'Ada']) === 'Welcome to the bakery, Ada!'
);

check(
    'JSON translation keys resolve with replacements',
    $translationDemo->get('Fresh bread for :name', ['name' => 'Ada']) === 'Fresh bread for Ada'
);

check(
    'Locale and named replacements resolve in resources/lang',
    $translationDemo->get(
        locale: 'fr',
        replace: ['name' => 'Ada'],
        key: 'Fresh bread for :name'
    ) === 'Du pain frais pour Ada'
);

check(
    'Translator::string() replaces the name in the French translation',
    $translationDemo->string('Fresh bread for :name', replace: ['name' => 'Ada'], locale: 'fr')
        === 'Du pain frais pour Ada'
);

// ─── UUID and ULID primary keys ─────────────────────────────────────────────

$uuidOrder = new \App\Models\BakeryOrder();
$ulidDelivery = new \App\Models\Delivery();
$uuidOrder->setUniqueIds();
$ulidDelivery->setUniqueIds();

check('HasUuids generates a string id', is_string($uuidOrder->id));
check('HasUuids generates a valid UUID', \Illuminate\Support\Str::isUuid($uuidOrder->id));
check('HasUuids overrides the default key type', $uuidOrder->getKeyType() === 'string');
check('HasUuids disables incrementing', $uuidOrder->getIncrementing() === false);
check('HasUlids respects a custom primary key', $ulidDelivery->getKeyName() === 'tracking_id');
check('HasUlids generates a string key', is_string($ulidDelivery->tracking_id));
check('HasUlids generates a valid ULID', \Illuminate\Support\Str::isUlid($ulidDelivery->tracking_id));
check('HasUlids overrides the default key type', $ulidDelivery->getKeyType() === 'string');
check('HasUlids disables incrementing', $ulidDelivery->getIncrementing() === false);
check(
    'Unique identifier demo reads both string keys',
    (new \App\Demo())->uniqueIdentifiers($uuidOrder, $ulidDelivery)
        === $uuidOrder->id . ':' . $ulidDelivery->tracking_id
);

$membership = new \App\Models\Membership();
$membership->uuid = 'f348d500-ef37-4f0f-a3dc-e48a8964709f';
check('Table sets the primary key name', $membership->getKeyName() === 'uuid');
check('Table sets the primary key type', $membership->getKeyType() === 'string');
check('The membership demo reads the primary key', (new \App\Demo())->membershipKey($membership) === $membership->getKey());

// ─── Class-based casts ──────────────────────────────────────────────────────

check(
    'AsEnumCollection::of stores class:enum',
    \Illuminate\Database\Eloquent\Casts\AsEnumCollection::of(\App\Models\OrderStatus::class)
        === \Illuminate\Database\Eloquent\Casts\AsEnumCollection::class . ':' . \App\Models\OrderStatus::class
);
check(
    'AsEnumArrayObject::of stores class:enum',
    \Illuminate\Database\Eloquent\Casts\AsEnumArrayObject::of(\App\Models\JamFlavor::class)
        === \Illuminate\Database\Eloquent\Casts\AsEnumArrayObject::class . ':' . \App\Models\JamFlavor::class
);
check(
    'AsCollection::of stores an empty collection class and the item',
    \Illuminate\Database\Eloquent\Casts\AsCollection::of(\App\Models\Frosting::class)
        === \Illuminate\Database\Eloquent\Casts\AsCollection::class . ':,' . \App\Models\Frosting::class
);
check(
    'AsCollection::using stores the collection class and an empty map',
    \Illuminate\Database\Eloquent\Casts\AsCollection::using(\App\Models\PostCollection::class)
        === \Illuminate\Database\Eloquent\Casts\AsCollection::class . ':' . \App\Models\PostCollection::class . ','
);
check(
    'AsBinary::uuid stores class:uuid',
    \Illuminate\Database\Eloquent\Casts\AsBinary::uuid()
        === \Illuminate\Database\Eloquent\Casts\AsBinary::class . ':uuid'
);

$castSample = new \App\Models\CastSample();
$castSampleCasts = $castSample->getCasts();
check(
    'CastSample::statuses is an AsEnumCollection of OrderStatus',
    ($castSampleCasts['statuses'] ?? null) === \Illuminate\Database\Eloquent\Casts\AsEnumCollection::class . ':' . \App\Models\OrderStatus::class
);
check(
    'CastSample::toppings is an AsCollection of Frosting',
    ($castSampleCasts['toppings'] ?? null) === \Illuminate\Database\Eloquent\Casts\AsCollection::class . ':,' . \App\Models\Frosting::class
);

// ─── Morph aliases in maps, type arrays, and column comparisons ──────────────

$previousMorphMap = \Illuminate\Database\Eloquent\Relations\Relation::morphMap();
$previousRequiresMorphMap = \Illuminate\Database\Eloquent\Relations\Relation::requiresMorphMap();
\Illuminate\Database\Eloquent\Relations\Relation::morphMap([
    'blog_post' => \App\Models\BlogPost::class,
]);
\Illuminate\Database\Eloquent\Relations\Relation::enforceMorphMap([
    'bakery' => \App\Models\Bakery::class,
]);
check(
    'Morph map keys register aliases and enforced maps merge them',
    \Illuminate\Database\Eloquent\Relations\Relation::getMorphedModel('blog_post') === \App\Models\BlogPost::class
        && \Illuminate\Database\Eloquent\Relations\Relation::getMorphedModel('bakery') === \App\Models\Bakery::class
        && \Illuminate\Database\Eloquent\Relations\Relation::requiresMorphMap()
);
\Illuminate\Database\Eloquent\Relations\Relation::requireMorphMap($previousRequiresMorphMap);
$morphAliasCandidates = [];
$morphAliasQuery = \App\Models\Review::whereHasMorph('reviewable', ['blog_post', 'bakery'], function ($query, $type) use (&$morphAliasCandidates) {
    $morphAliasCandidates[] = [get_class($query->getModel()), $type];
});
check(
    'Morph type arrays resolve aliases to their mapped models',
    $morphAliasCandidates === [
        [\App\Models\BlogPost::class, \App\Models\BlogPost::class],
        [\App\Models\Bakery::class, \App\Models\Bakery::class],
    ]
);
check('Morph type arrays bind their registered aliases', $morphAliasQuery->getBindings() === ['blog_post', 'bakery']);
$review = new \App\Models\Review();
$review->reviewable()->associate(new \App\Models\BlogPost());
check('Review declares its morph type column', $review->reviewable()->getMorphType() === 'reviewable_type');
check('An associated review stores the mapped alias', $review->reviewable_type === 'blog_post');
check(
    'The column alias resolves to BlogPost',
    \Illuminate\Database\Eloquent\Relations\Relation::getMorphedModel($review->reviewable_type) === \App\Models\BlogPost::class
);
check(
    'A morph column query binds its literal alias',
    \App\Models\Review::where('reviewable_type', 'blog_post')->getBindings() === ['blog_post']
);
\Illuminate\Database\Eloquent\Relations\Relation::morphMap($previousMorphMap, false);

// ─── Eloquent rejects names its builder does not answer ─────────────────────
// Demo::eloquentQuery() claims a typo in a model or builder call throws, and
// that any where...() call is a column filter instead.

$throwsBadMethodCall = function (callable $call): bool {
    try {
        $call();
    } catch (BadMethodCallException) {
        return true;
    }
    return false;
};
check(
    'An unknown method on a model throws',
    $throwsBadMethodCall(fn () => (new \App\Models\Bakery())->freshlyBakd())
);
check(
    'An unknown method on a model builder throws',
    $throwsBadMethodCall(fn () => \App\Models\Bakery::query()->freshlyBakd())
);
check(
    'A where...() call on a model builder is a column filter',
    !$throwsBadMethodCall(fn () => \App\Models\Bakery::query()->whereFreshlyBakd(true))
);

// ─── Middleware names ───────────────────────────────────────────────────────
// `Demo::middlewareNames()` relies on the aliases and groups bootstrap/app.php
// registers sitting next to the framework's defaults, and on a group being
// able to list an alias.

$middlewareApp = require __DIR__ . '/bootstrap/app.php';
$middlewareKernel = $middlewareApp->make(\Illuminate\Contracts\Http\Kernel::class);
check(
    'BakeryController protects cancel with the admin guard',
    (new \App\Http\Controllers\BakeryController())->getMiddleware() === [
        ['middleware' => 'auth:admin', 'options' => ['only' => ['cancel']]],
    ]
);
$middlewareAliases = $middlewareKernel->getMiddlewareAliases();
$middlewareGroups = $middlewareKernel->getMiddlewareGroups();
check(
    'bootstrap/app.php registers the bakery.open alias',
    ($middlewareAliases['bakery.open'] ?? null) === \App\Http\Middleware\EnsureBakeryIsOpen::class
);
check(
    'The framework\'s auth alias stays registered next to the application\'s',
    ($middlewareAliases['auth'] ?? null) === \Illuminate\Auth\Middleware\Authenticate::class
);
check(
    'bootstrap/app.php registers the storefront group, which lists an alias',
    ($middlewareGroups['storefront'] ?? null) === ['web', 'bakery.open']
);
check(
    'The framework\'s web group stays registered',
    isset($middlewareGroups['web'])
);

// ─── Scheduled commands ─────────────────────────────────────────────────────
// `withSchedule()` hands bootstrap/app.php the schedule itself, and the name
// its `command()` takes is the Artisan command the event runs.

$middlewareApp->instance(
    \Illuminate\Console\Scheduling\EventMutex::class,
    new class implements \Illuminate\Console\Scheduling\EventMutex {
        public function create(\Illuminate\Console\Scheduling\Event $event) { return true; }
        public function exists(\Illuminate\Console\Scheduling\Event $event) { return false; }
        public function forget(\Illuminate\Console\Scheduling\Event $event) {}
    }
);
$middlewareApp->instance(
    \Illuminate\Console\Scheduling\SchedulingMutex::class,
    new class implements \Illuminate\Console\Scheduling\SchedulingMutex {
        public function create(\Illuminate\Console\Scheduling\Event $event, \DateTimeInterface $time) { return true; }
        public function exists(\Illuminate\Console\Scheduling\Event $event, \DateTimeInterface $time) { return false; }
    }
);
new \Illuminate\Console\Application($middlewareApp, new \Illuminate\Events\Dispatcher($middlewareApp), 'demo');
$scheduled = $middlewareApp->make(\Illuminate\Console\Scheduling\Schedule::class)->events();
check(
    'bootstrap/app.php schedules bakery:sync through $schedule->command()',
    count($scheduled) === 1 && str_contains((string) $scheduled[0]->command, 'bakery:sync')
);
check(
    'bakery.closed is not a registered alias or group',
    !isset($middlewareAliases['bakery.closed']) && !isset($middlewareGroups['bakery.closed'])
);
check(
    'EnsureBakeryIsOpen::handle() takes a day after the request and the next closure',
    (new ReflectionMethod(\App\Http\Middleware\EnsureBakeryIsOpen::class, 'handle'))->getParameters()[2]->getName() === 'day'
);

// ─── Named rate limiters ────────────────────────────────────────────────────

$limiterContainer = \Illuminate\Container\Container::getInstance();
$limiter = new \Illuminate\Cache\RateLimiter(new \Illuminate\Cache\Repository(new \Illuminate\Cache\ArrayStore()));
$previousLimiter = \Illuminate\Support\Facades\RateLimiter::getFacadeRoot();
$previousRouter = \Illuminate\Support\Facades\Route::getFacadeRoot();
\Illuminate\Support\Facades\RateLimiter::swap($limiter);
$limiterContainer->instance(\Illuminate\Cache\RateLimiter::class, $limiter);
$limiterRouter = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher());
\Illuminate\Support\Facades\Route::swap($limiterRouter);
(new \App\Providers\DemoServiceProvider($limiterContainer))->registerRateLimiters();
$queueLimiter = (new \App\Demo())->rateLimiterNames();
$uploadLimit = $limiter->limiter('bakery-uploads');
check('The provider registers bakery-uploads with ten attempts per minute',
    $uploadLimit !== null && $uploadLimit()->maxAttempts === 10 && $uploadLimit()->decaySeconds === 60);
$throttles = [];
foreach ($limiterRouter->getRoutes() as $route) {
    $throttles[$route->uri()] = $route->middleware();
}
check('The route names the registered limiter', ($throttles['bakery/uploads'] ?? []) === ['throttle:bakery-uploads']);
check('The numeric throttle stays an inline limit', ($throttles['bakery/inline-limit'] ?? []) === ['throttle:60,1']);
check('The queue middleware uses the same named limiter',
    (new ReflectionProperty($queueLimiter, 'limiterName'))->getValue($queueLimiter) === 'bakery-uploads');
\Illuminate\Support\Facades\RateLimiter::swap($previousLimiter);
\Illuminate\Support\Facades\Route::swap($previousRouter);
$limiterContainer->forgetInstance(\Illuminate\Cache\RateLimiter::class);

// ─── Routes on controller methods ───────────────────────────────────────────

// BakeryController's "Try:" comment counts the routes routes/web.php points
// at each of its actions.  Load the real route file onto a fresh router and
// count them the way the code lens does: one per registered route.
$actionApp = new \Illuminate\Foundation\Application(__DIR__);
$actionRouter = new \Illuminate\Routing\Router(new \Illuminate\Events\Dispatcher(), $actionApp);
$actionApp->instance('router', $actionRouter);
$previousFacadeApp = \Illuminate\Support\Facades\Facade::getFacadeApplication();
\Illuminate\Support\Facades\Facade::setFacadeApplication($actionApp);
\Illuminate\Support\Facades\Facade::clearResolvedInstances();
\Illuminate\Support\Facades\Route::macro('bakeryAuth', function (): void {});
// Livewire's service provider registers `Route::livewire()`, which the route
// file calls; the routes it adds point at no controller.
\Illuminate\Support\Facades\Route::macro('livewire', function (): void {});
(new \Illuminate\Routing\RouteFileRegistrar($actionApp['router']))->register(__DIR__ . '/routes/web.php');
$routes = $actionRouter->getRoutes();
$routes->refreshNameLookups();
check(
    'the aliased Route facade registers the users route under both URI prefixes',
    $routes->getByName('api.v1.users.index')?->uri() === 'api/v1/users'
);
$bakeryActionRoutes = [];
foreach ($routes as $route) {
    $action = $route->getActionName();
    if (str_starts_with($action, \App\Http\Controllers\BakeryController::class . '@')) {
        $method = substr($action, strlen(\App\Http\Controllers\BakeryController::class) + 1);
        $bakeryActionRoutes[$method][] = $route->getName();
    }
}
\Illuminate\Support\Facades\Facade::setFacadeApplication($previousFacadeApp);
\Illuminate\Support\Facades\Facade::clearResolvedInstances();
check(
    'show() is reached by its own route and by the nested resource',
    ($bakeryActionRoutes['show'] ?? []) === ['bakeries.show', 'bakeries.ovens.show']
);
check(
    'index() is reached by its own route, the nested resource, and the campaign loop',
    in_array('bakeries.index', $bakeryActionRoutes['index'] ?? [], true)
        && in_array('bakeries.ovens.index', $bakeryActionRoutes['index'] ?? [], true)
        && in_array('campaigns.valentines.gifts', $bakeryActionRoutes['index'] ?? [], true)
);
check(
    'cancel() is reached by one route',
    ($bakeryActionRoutes['cancel'] ?? []) === ['bakeries.cancel']
);

foreach (['legacy.bakeries.index', 'legacy.group', 'legacy.registrar', 'legacy.named', 'legacy.router'] as $name) {
    check("$name calls BakeryController::index()", in_array($name, $bakeryActionRoutes['index'] ?? [], true));
}

// ─── Related classes ────────────────────────────────────────────────────────

// The code lens above BlogPost links it to the factory `HasFactory` guesses
// and the observer its `#[ObservedBy]` attribute registers.
check(
    'BlogPost::factory() guesses Database\\Factories\\BlogPostFactory',
    \Illuminate\Database\Eloquent\Factories\Factory::resolveFactoryName(\App\Models\BlogPost::class)
        === \Database\Factories\BlogPostFactory::class
);
$observedBy = (new ReflectionClass(\App\Models\BlogPost::class))
    ->getAttributes(\Illuminate\Database\Eloquent\Attributes\ObservedBy::class);
check(
    'BlogPost is observed by BlogPostObserver',
    count($observedBy) === 1
        && (array) $observedBy[0]->newInstance()->classes === [\App\Observers\BlogPostObserver::class]
);

// Event discovery pairs NotifyBlogAuthor with the event its handle() names,
// which is what the lenses on BlogPostPublished and the listener show.
\Illuminate\Foundation\Events\DiscoverEvents::guessClassNamesUsing(
    fn (SplFileInfo $file) => 'App\\Listeners\\' . $file->getBasename('.php')
);
$discovered = \Illuminate\Foundation\Events\DiscoverEvents::within(__DIR__ . '/app/Listeners', __DIR__);
check(
    'event discovery registers NotifyBlogAuthor@handle for BlogPostPublished',
    ($discovered[\App\Events\BlogPostPublished::class] ?? [])
        === [\App\Listeners\NotifyBlogAuthor::class . '@handle']
);

check(
    'container call forwards parameter keys to the callable',
    new \App\Demo()->containerInvocation() === '/books:2'
);

// ─── Livewire components ───────────────────────────────────────────────────

// resources/views/livewire-demo.blade.php and routes/web.php name the
// component `counter`. Livewire's finder reaches App\Livewire\Counter from
// its class location, and nothing from the misspelt `countr`.
$livewireFinder = new \Livewire\Finder\Finder();
$livewireFinder->addLocation(classNamespace: 'App\\Livewire');
check(
    "Livewire's finder resolves 'counter' to App\\Livewire\\Counter",
    $livewireFinder->resolveClassComponentClassName('counter') === \App\Livewire\Counter::class
);
check(
    "Livewire's finder resolves nothing for 'countr'",
    $livewireFinder->resolveClassComponentClassName('countr') === null
);
check(
    'Livewire 4 registers the Route::livewire() macro',
    str_contains(
        file_get_contents(__DIR__ . '/vendor/livewire/livewire/src/Mechanisms/HandleRouting/HandleRouting.php'),
        "Route::macro('livewire'"
    )
);

// resources/views/livewire/counter.blade.php binds and calls members of
// Counter: the ones it reports are the ones Counter does not declare
// publicly.
$counter = new ReflectionClass(\App\Livewire\Counter::class);
$isPublicMethod = fn (string $name) => $counter->hasMethod($name) && $counter->getMethod($name)->isPublic();
$isPublicProperty = fn (string $name) => $counter->hasProperty($name) && $counter->getProperty($name)->isPublic();
check(
    'Counter declares the actions its view calls',
    $isPublicMethod('increment') && $isPublicMethod('resetCount') && ! $isPublicMethod('decrement')
);
check(
    'Counter declares the properties its view binds',
    $isPublicProperty('label') && ! $isPublicProperty('labell')
);

// resources/views/livewire/todo-list.blade.php is a single-file component:
// Livewire's finder reaches it by name, cuts its class out of the template
// the way the preprocessor reads it, and the class declares the members
// the rest of the template uses.
$livewireViews = new \Livewire\Finder\Finder();
$livewireViews->addLocation(viewPath: __DIR__ . '/resources/views/livewire');
$todoListPath = $livewireViews->resolveSingleFileComponentPath('todo-list');
check(
    "Livewire's finder resolves 'todo-list' to its template",
    $todoListPath === __DIR__ . '/resources/views/livewire/todo-list.blade.php'
);
$todoListSource = file_get_contents($todoListPath);
$todoListClass = \Livewire\Compiler\Parser\SingleFileParser::extractClassPortion($todoListSource);
$todoList = new ReflectionClass(eval(
    preg_replace('/^new class/m', 'return new class', substr(trim($todoListClass), 5, -2))
));
check(
    'The todo-list class declares the members its template uses',
    $todoList->isSubclassOf(\Livewire\Component::class)
        && $todoList->getMethod('add')->isPublic()
        && $todoList->getProperty('todos')->isPublic()
        && $todoList->getProperty('draft')->isPublic()
);
check(
    'The todo-list class is cut out of the template it is written in',
    ! str_contains($todoListSource, 'new class')
);

// resources/views/livewire/⚡checklist/ is a multi-file component: Livewire's
// finder reaches the directory by name, and the class file beside the view
// declares the members the view uses.
$checklistPath = $livewireViews->resolveMultiFileComponentPath('checklist');
check(
    "Livewire's finder resolves 'checklist' to its directory",
    $checklistPath === __DIR__ . "/resources/views/livewire/\u{26A1}checklist"
);
$checklist = new ReflectionClass(eval(preg_replace(
    '/^new class/m',
    'return new class',
    substr(trim(file_get_contents($checklistPath . '/checklist.php')), 5)
)));
check(
    'The checklist class declares the members its view uses',
    $checklist->isSubclassOf(\Livewire\Component::class)
        && $checklist->getMethod('add')->isPublic()
        && $checklist->getProperty('items')->isPublic()
        && $checklist->getProperty('draft')->isPublic()
);

// ─── Filament pages ────────────────────────────────────────────────────────

// app/Filament/Pages/BakerySettings.php names its template through `$view`,
// which the `render()` it inherits renders, and the template reads the
// page's public properties and calls its `getTitle()`.
$bakerySettings = (new ReflectionClass(\App\Filament\Pages\BakerySettings::class))->newInstanceWithoutConstructor();
check(
    'A Filament page renders the view its $view property names',
    $bakerySettings->getView() === 'filament.pages.bakery-settings'
        && is_file(__DIR__ . '/resources/views/filament/pages/bakery-settings.blade.php')
);
check(
    'BakerySettings writes no render() of its own',
    (new ReflectionMethod(\App\Filament\Pages\BakerySettings::class, 'render'))->getDeclaringClass()->getName()
        === \Filament\Pages\BasePage::class
);
$bakerySettingsClass = new ReflectionClass(\App\Filament\Pages\BakerySettings::class);
check(
    'BakerySettings declares the members its view uses',
    $bakerySettingsClass->getProperty('bakeryName')->isPublic()
        && $bakerySettingsClass->getProperty('openingHour')->isPublic()
        && $bakerySettingsClass->getMethod('save')->isPublic()
        && $bakerySettingsClass->getMethod('getTitle')->isPublic()
);

// ─── Module service providers ──────────────────────────────────────────────

$moduleContainer = new \Illuminate\Container\Container();
$moduleContainer->instance('config', new \Illuminate\Config\Repository());
(new \App\Modules\Reviews\ReviewsServiceProvider($moduleContainer))->register();
check(
    'The Reviews module merges its config under the name its property holds',
    $moduleContainer->make('config')->get('reviews.per_page') === 20
);

// ─── Summary ────────────────────────────────────────────────────────────────

echo "\n";
if ($failed === 0) {
    echo "\033[32m✓ All $passed assertions passed.\033[0m\n";
} else {
    echo "\033[31m✗ $failed failed, $passed passed.\033[0m\n";
    exit(1);
}

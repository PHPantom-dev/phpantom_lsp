# PHPantom — Bug Fixes

Every bug below must be fixed at its root cause. "Detect the
symptom and suppress the diagnostic" is not an acceptable fix.
If the type resolution pipeline produces wrong data, fix the
pipeline so it produces correct data. Downstream consumers
(diagnostics, hover, completion, definition) should never need
to second-guess upstream output.

Each entry below carries an **Impact · Complexity** rating using the same
scale defined in [`docs/todo.md`](../todo.md), but a bug's row lives
**here only** — do not add or link a bug entry to `docs/todo.md`'s sprint
or backlog tables. This file is its own list, not a domain document
sprint items draw from: whenever it holds anything, that is actively
addressed, independently of sprint planning.

Bugs land here from wherever they surface: found while working on another
task, or sweeps of the sample projects under `projects/`. Entries are
grouped by the mechanism that has to change, not by the symptom that
surfaced: one entry is one root cause, however many shapes it shows up in.

## Crashes

No outstanding items.

## Type comparison

No outstanding items.

## Conditional return types

No outstanding items.

## Standard-library return types

No outstanding items.

## Narrowing

### B999. `instanceof` an interface with `@phpstan-require-extends` drops the interface

**Impact: Medium · Complexity: Low**

```php
abstract class Base { public function id(): int { return 1; } }

/** @phpstan-require-extends Base */
interface Tagged { public function tag(): string; }

interface Loose {}

function narrowed(Base $b): void {
    if ($b instanceof Tagged) {
        $b;          // Base, should be Base&Tagged
        $b->tag();   // reported: Method Base::tag() not found
    }
    if ($b instanceof Loose) {
        $b;          // Base&Loose, correct
    }
}
```

Narrowing `Base` by an interface without the tag gives the intersection.
When the interface requires `Base` through `@phpstan-require-extends`
(or `@psalm-require-extends`), the narrowed type collapses to `Base`
alone, so the interface's members go missing and calls to them are
reported as unknown. The requirement says every `Tagged` is a `Base`;
it does not make `Base&Tagged` equal to `Base`. Negated narrowing
(`if (!$b instanceof Tagged) { throw …; }`) loses it the same way.

## Array types

### B998. `@property` and `@method` keep `Collection|Item[]` as a union

**Impact: Medium · Complexity: Low**

```php
/**
 * @property-read Coll|Item[] $children
 * @method static Coll|Item[] all()
 */
class Holder { /* __get, __callStatic */ }

/** @param Coll|Item[] $items */
function test(Coll $items, Holder $h): void {
    $items;           // Coll&iterable<Item>, as PHPStan
    $h->children;     // Coll|array<Item>, should be Coll&iterable<Item>
    Holder::all();    // Coll|array<Item>, should be Coll&iterable<Item>
}
```

The old `Collection|Item[]` spelling (a non-generic iterable class
together with an array of its items) means a collection of `Item`.
`@param` and `@return` already read it that way. `@property`,
`@property-read` and `@method` keep the raw union instead, so
`$h->children->first()` loses the item type. Laravel models documented
by laravel-ide-helper use this form for every relation
(`@property-read Collection|Comment[] $comments`). The same reading
has to apply to every tag that carries a type.

## Laravel

### B1000. A model inherits its parent's `HasFactory` binding instead of its own factory

**Impact: Low · Complexity: Low**

```php
/** @extends Factory<Animal> */ class AnimalFactory extends Factory { … }
/** @extends Factory<Dog> */    class DogFactory extends Factory {
    public function trained(): static { … }
}

class Animal extends Model { /** @use HasFactory<AnimalFactory> */ use HasFactory; }
class Dog extends Animal {}

Dog::factory();                      // AnimalFactory, should be DogFactory
Dog::factory()->trained()->create(); // reported: type of ...->trained() could not be resolved
```

`HasFactory::factory()` calls `static::newFactory()` and then
`Factory::factoryForModel(static::class)`, so a subclass without its own
`newFactory()`, `$factory` property or `#[UseFactory]` attribute gets the
factory of its own conventional name (`Database\Factories\DogFactory`).
The parent's `@use HasFactory<AnimalFactory>` is a PHPDoc binding for the
parent and does not survive into the subclass at runtime. Resolve the
convention against the called class first, and fall back to the
inherited binding only when no factory of that name exists.

## Blade

No outstanding items.

## Templates

No outstanding items.

## Framework names in strings

### B997. Renaming or moving a class leaves the Magento object manager's strings behind

**Impact: Low · Complexity: Low**

```php
$cart = $objectManager->create('Acme\Shop\Model\Cart');   // still `Cart` after renaming the class
```

Find References on a class lists the strings Magento's object manager is
given (`StringKeyKind::MagentoObjectType`), but the class rename and move
in `rename/class/` edit only class references and the framework resource
index, so the strings keep the old name. A virtual type's rename already
edits them (`magento/object_types.rs`), by the part after the last `\`.
A class rename can do the same, and a move has to write the whole new name
in the string's own escaping.

### B1005. Completion in Magento's XML offers PHP class names where no class is taken

**Impact: Low-Medium · Complexity: Low**

```xml
<!-- etc/adminhtml/system.xml -->
<section id="cata|">
```

Where none of the Magento XML completions applies, such as a `system.xml`
section's `id`, a `config.xml` default's element name, or a `db_schema.xml`
constraint's `referenceColumn`, completion still offers PHP class short
names matching the word being typed (95 for `cata` on Magento core:
`Catalog` from `Magento\CatalogSearch\Model\Search\Catalog`, `CatalogView`,
…), inserted as the bare short name. The magento class completion
(`class_typing_start` in `magento/xml_names.rs`) rightly declines there,
so the items come from PHP's own class-name completion running on the XML
document. An XML document should get only the completions of its sites,
and nothing where it has none.

## Name resolution

No outstanding items.

## Code actions

### B996. Generated method stubs write another file's return type as it was written there

**Impact: Medium · Complexity: Medium**

```php
namespace App\Contracts;
use App\Models\Item;
interface Finder { public function find(): Item; }

namespace App\Views;
class Page implements Finder {}   // Implement methods: `find(): Item`, which is App\Views\Item
```

The parser keeps a method's native return type as written in its file,
where its parameter hints are resolved. `format_return_type` in
`signature_render.rs` then shortens that text against the file the stub
goes into, so a class the declaring file imports or reaches through its
namespace is written unqualified and unimported. Implement methods and
override completion share it. Write the return type from the resolved
names, through the imports of the file the stub goes into.

## Miscellaneous

### B1001. A subclass's `@property` does not override a property declared in its parent

**Impact: High · Complexity: Low**

```php
class Rec {}
class ProductRec extends Rec { public function sku(): string { return ''; } }

class Page { public ?Rec $record = null; }

/** @property ProductRec $record */
class CreatePage extends Page {
    public function after(): void {
        $this->record;         // ?Rec, should be ProductRec (PHPStan: ProductRec)
        $this->record->sku();  // reported: Method Rec::sku() not found
    }
}
```

A class's own `@property` tag is one of its own members and wins over the
parent chain, but a property the parent declares natively keeps its type
in the subclass. Filament resource pages are written exactly this way
(`/** @property Product $record */` on a page whose base class declares
`$record`), so every member call on the record is reported as unknown
there.

### B1002. Reading an inaccessible property from outside the class ignores `__get`

**Impact: Medium · Complexity: Medium**

```php
class Magic {
    /** @var array<string, mixed> */
    protected array $changes = [];
    public function __get(string $name): int { return 1; }
}

function outside(Magic $m): void {
    $m->changes;   // array<string, mixed>, runtime: int (from __get)
}
```

Outside the class's scope, PHP cannot read a protected or private
property, so it calls `__get` and the value is whatever `__get` returns.
We type the read with the declared property instead. PHPStan does the
same, so this is a case where PHP is the reference, not PHPStan.
Eloquent models are where it shows up most: `Model` declares
`protected $changes`, `$hidden`, `$visible`, `$table`, `$connection`,
`$attributes` and more, so a column or relation with one of those names
(`$changeSet->changes` for a `changes()` relation) types as the
framework's internal array instead of the relation or attribute.
Inside the class, the declared property is correct. Only an access that
`member_visibility` would reject should go through the magic method, and
only when the class has one.

### B1003. A nullsafe short-circuit is lost after the next link in the chain

**Impact: Medium · Complexity: Medium**

```php
class Leaf { public function sorted(): Leaf { return $this; } }
class Mid  { public Leaf $leaf; }
class Top {
    public ?Mid $mid = null;
    public function run(): void {
        $this->mid?->leaf;            // ?Leaf, correct
        $this->mid?->leaf->sorted();  // Leaf, should be Leaf|null
    }
}
```

When `$this->mid` is null, `?->` skips the rest of the chain and the
whole expression is `null`. The `null` is added to the link straight
after `?->`, but the following `->sorted()` resolves on the non-null
type and drops it. Every link after a nullsafe one has to keep the
`null` the short-circuit adds. In Laravel this is the usual
`$this->relation?->items->sortBy(...)` chain, which hover and the
argument checks then treat as never null.

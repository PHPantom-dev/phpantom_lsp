# PHPantom — Magento

Known gaps and missing features in PHPantom's Magento 2 support. Today
PHPantom detects a Magento project, analyses its `.phtml` templates as
PHP with the variables Magento's template engine hands them, and keeps the modules and themes it registers (`src/magento/`: each
module's folder, each theme's parent chain, and the area a file belongs
to), and builds the classes Magento generates (`ProductFactory`,
`Product\Proxy`) from the classes they are generated for
(`src/magento/generated.rs`). The object manager returns the class it is
asked for, and the result factory the class its `TYPE_*` constant names.
The `di.xml` files are read for their preferences, virtual types,
constructor arguments, and plugins (`src/magento/di.rs`,
`src/magento/di_document.rs`, `src/magento/plugins.rs`), the
`events.xml` files for the event names they attach observers to
(`src/magento/events.rs`),
and the layouts for the blocks that render each template, which type its
`$block` and the data the layouts' arguments give it
(`src/magento/layout.rs`), and for the block names, aliases, and handles
they declare, which type `getBlock()` and lead the PHP and the layouts
that name them to their declarations (`src/magento/layout_names.rs`). The template names a block or a
layout writes lead to every version of the file
(`src/magento/template_names.rs`). The methods a cron job, a web API
route, and a queue handler name beside their class are references to
them, complete, and are reported when Magento cannot call them, and a
class an XML file or a GraphQL schema names in a module's namespace that
is not there is reported (`src/magento/xml_names.rs`).
The configuration paths `system.xml` and `config.xml` declare link to the
`getValue()` calls and constants that read them
(`src/magento/config_paths.rs`), and the URL paths `getUrl()`,
`setPath()`, an admin menu item, and a layout's URL argument take lead
through `routes.xml` to the action classes they reach
(`src/magento/routes.rs`). Module names lead to the
`registration.php` that registers the module (`src/magento/module_names.rs`),
ACL resources to the `acl.xml` that declares them (`src/magento/acl.rs`),
database tables and columns to the `db_schema.xml` that declares them
(`src/magento/db_schema.rs`), and a layout's UI component names to the
component's files (`src/magento/ui_components.rs`). A few configuration
mistakes Magento accepts and then misbehaves on are reported
(`src/magento/runtime_checks.rs`), and the magic accessors a data object's
`__call` answers are typed, and a name it throws for is reported
(`src/magento/data_object.rs`). The generated extension interfaces and
classes have the accessors of the attributes each module's
`extension_attributes.xml` adds (`src/magento/extension_attributes.rs`).
A method the project's web API routes reach, as the service method or a
data interface's, that Magento cannot describe from its docblock is
reported (`src/magento/webapi_docblocks.rs`).
The items that read module XML read it for every
module the map lists, since core's and third-party modules live in a
`vendor/` no workspace walk enters.

Four tools already support Magento, and each is a source for this
document:

- **Tusk PHP** (MIT) is the basis. Its support is narrow and sound:
  detection, the generated classes built on a lookup miss from the class
  they are generated for, `.phtml` templates as included files, and a
  baseline of what it reports on Magento core at a pinned commit
  (`testdata/field/magento.baseline`).
- **Phoxite** (Apache-2.0) covers far more: a project model read from the
  module XML, the names PHP strings spell (events, configuration paths,
  ACL resources, templates, blocks, routes, tables), plugins, layout-typed
  template variables, and the XML files as documents. Its design notes
  (`docs/engine/magento.md`) are a useful map of what a Magento developer
  touches, but it was built fast: check each rule against Magento's own
  code before copying it.
- **PHPStan's Magento extension** (`bitexpert/phpstan-magento`, MIT) is
  the checklist of what a Magento developer expects from types, and the
  source of tests (see [MG11](#mg11-port-phpstans-magento-extension-tests)).
- **Magento's PhpStorm plugin** (`magento/magento2-phpstorm-plugin`,
  OSL-3.0) is what a Magento developer's editor does today: class and
  method names completed and checked in the XML, line markers on the
  methods plugins intercept and the services a web API route exposes,
  generators for plugins, observers, preferences, and view models, a
  template or layout copied into a theme to override it, and inspections
  of mistakes Magento only shows at runtime.

Magento's XML is read with the shared parser in `src/xml.rs`: core alone
ships about 8,800 XML files of a dozen kinds, so items that read module XML
build on it rather than on a hand-written tag scanner per kind.

`examples/magento/` is the playground, and two baselines measure the items
on real code. **Magento core** at the commit Tusk PHP's baseline pins
(`dfbf53de`), checking `app/code` and `lib/internal/Magento` without their
`Test` folders, gets 26,164 diagnostics on 13,500 PHP files and 957
templates, in 60 s and 1.2 GB on a debug build. About 12,200 are core's own
use of its deprecated APIs (4,700 of them the templates'
`$block->escapeHtml()` and its siblings), and most of the rest the declared
types core itself
breaks: members of a model called on its service contract interface
(`getUrl()` on a `ProductInterface`), and values its docblocks type more
loosely than its callers expect. **Smile ElasticSuite**, a large module
that sees Magento only through `vendor/`, gets 1,410 outside its `Test`
folders. The items below quote their share of each. Once the core baseline is clean, Magento core is a candidate for
[T72](type-inference.md#t72-diagnostic-changes-on-real-projects-are-only-caught-by-hand)'s
pinned projects, as it is for Tusk PHP's.

Left out: Magento 1, which is a different framework, and the JavaScript
side (RequireJS configuration, Knockout and UI component templates). So
are the elements and attributes Magento's XML schemas allow, which an XML
language server completes and validates from the catalog
`bin/magento dev:urn-catalog:generate` writes, and the PhpStorm plugin's
wizards that scaffold a whole module, controller, command, admin grid or
form, cron job, data patch, message queue, email template, GraphQL
resolver, or model with its resource model, collection, and repository.

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## MG10. Magento core's docblocks that are too loose

**Impact: Medium-High · Complexity: Low**

```php
$select = $connection->select()->from('sales_order')->where('state = ?', $state);
```

`Magento\Framework\DB\Select` inherits `from()`, `join*()`, `where()`,
`group()`, `order()`, and the rest from `Zend_Db_Select`, whose docblocks
return `Zend_Db_Select`, so a chain loses Magento's own methods after the
first call. PHPStan's extension ships corrected copies of a few core
classes for this (its `src/Magento/` folder): `Select`'s fluent methods,
`Escaper::escapeHtml()` returning `string[]` for an array and `string`
otherwise, and members missing from `RequestInterface`, the message
manager's interfaces, `StoreInterface`, and `ButtonList`. Port each
correction to `src/stub_patches/` as Drupal's are, keyed on the exact FQN
and left alone when core's declaration has changed. In core's baseline
these are 316 `Zend_Db_Select`s passed where a `Select` is expected and
511 members missing on `RequestInterface` (`getPost()`, `getPostValue()`,
`isPost()`, `isAjax()`, …).

Core also passes a `Phrase` (what `__()` returns) wherever its docblocks
say `string`: page titles (`Title::set()`, `prepend()`), breadcrumbs,
exception and message helpers, 204 times in its baseline. PHP takes it,
since those parameters have no native type and `Phrase` is `Stringable`,
and PHPStan without the extension reports them too. Decide whether to
correct each such method or to accept a `Stringable` object for a
`string` that only a docblock declares.

`AbstractExtensibleModel::_getExtensionAttributes()` returns an
`ExtensionAttributesInterface`, which every extensible model's
`getExtensionAttributes()` returns as its own `FooExtensionInterface`, so
each such getter is reported as returning a wider type than it declares:
91 in core's baseline, and the same in any module whose models follow the
pattern. Type the call by the extension interface of the class it is made
on, as Magento's extension attributes factory creates it.

A template's `$this->helper(Foo::class)` returns the helper it names.
Core's development branch declares that with a `@template` on
`TemplateEngine\Php::helper()`, but the release ElasticSuite installs
(2.4.8-p5) returns only `AbstractHelper`, so each member of the helper is
reported as unknown: 3 in its baseline. The same branch gives
`LayoutInterface::createBlock()`, `addBlock()`, and `getBlockSingleton()`
a `@template` too, where the release returns a `BlockInterface`, so
`$this->getLayout()->createBlock(Renderer::class)->setTemplate(…)` knows
nothing of the block it made (14 such calls in ElasticSuite). Port the
`@template`s to the releases that lack them.

---

## MG33. Plugin and observer declarations

**Impact: Medium · Complexity: Low-Medium**

```xml
<!-- Acme_Shop's etc/events.xml -->
<event name="catalog_product_save_after">
    <observer name="inventory" instance="Acme\Shop\Observer\Sync"/>
</event>
```

A plugin is known by its name on its type, and an observer by its name on
its event, and the configuration is merged by those names: a module that
declares a name another module already uses on the same type or event
replaces that declaration, as `Magento_CatalogInventory`'s `inventory`
observer is replaced above, and a second declaration in the same file
replaces the first. The PhpStorm plugin reports both, and an XML language
server cannot, since the other declaration is in another file. Report
them too, naming the module whose declaration is replaced, and leave
alone a declaration that replaces one on purpose with the same class or
`disabled="true"`. The name of a disabling or replacing declaration goes
to the declaration it replaces, and Find References on a plugin's or an
observer's name lists every declaration of that name on its type or
event, as the PhpStorm plugin's `PluginReferenceProvider` and
`ObserverNameReferenceProvider` do. A plugin registered on a class that
implements `NoninterceptableInterface` is reported where it is
registered, as one on a final class is: Magento's interceptor skips it.

---

## MG11. Port PHPStan's Magento extension tests

**Impact: Medium · Complexity: Medium**

PHPStan's Magento extension is this document's checklist, and its tests
are not ported, as the Symfony, Doctrine, and WordPress extensions' are
(`tests/phpstan_symfony/`, `tests/phpstan_doctrine/`,
`tests/wordpress_stubs/`). Its tests are PHPUnit tests of the extension's
classes rather than `assertType()` fixtures, so port what each one
asserts, not the test itself, into `tests/phpstan_magento/`:

- the generated classes' tests and its real-codebase fixture
  (`fixtures/real-codebase/`, which must analyse with no diagnostics) as
  fixtures for the generated classes and their extension attributes;
- the object manager and result factory type tests as `assertType()`
  fixtures for the return types PHPantom already gives them. PHPStan adds
  `null` to the object manager's result, which never returns `null`:
  follow the code, not the extension;
- the data object and session manager tests as `assertType()` fixtures
  for the magic accessors' return types, and as `.fixture` files for the
  names `__call` rejects;
- the service contract, resource model, and collection rules as
  `.fixture` files. They report `AbstractModel::load()`, `save()`,
  `delete()`, `getResource()`, and `getCollection()`, which Magento core
  marks `@deprecated` with the same reasons, so check that the native
  deprecation diagnostic already reports them before writing anything.

A slice of Magento's framework, copied by
`scripts/extract-framework-stubs.php`, is the project. Until the items
that cover them ship, assertions are a `// SKIP` pointing at the item;
file any that no item covers. The ExtDN rule against `setTemplate()` in a
block is a style rule for PHPStan to report, and is listed in the README
as not ported. Phoxite's `fixtures/magento-app` and Tusk PHP's generated
class tests cover cases PHPStan's do not; port those that add something.

---

## MG23. Models, resource models, and collections linked by `_init()`

**Impact: Medium · Complexity: Medium**

```php
class Review extends AbstractModel {
    protected function _construct() { $this->_init(ResourceModel\Review::class); }
}
$this->getResource()->getTotalReviews($id);        // ResourceModel\Review
foreach ($collection as $review) { $review->… }    // Review
```

A model's `_construct()` names its resource model with `_init()`, and a
collection's names its model and resource model. `AbstractModel`'s
`getResource()` and `_getResource()` return `AbstractDb`, so a call to a
method of the model's own resource model is reported, and a collection's
items and `getFirstItem()` are a `DataObject`, so they complete nothing of
the model. Type them by the classes `_init()` names. Core's baseline
reports 237 members as missing on the `AbstractDb` that `getResource()`
returns today. `getResource()` stays `@deprecated`, so a call to it is
still reported as one
([MG11](#mg11-port-phpstans-magento-extension-tests)); typing it only
keeps the rest of the chain checked.

---

## MG25. Event data typed from the dispatch sites

**Impact: Medium · Complexity: Medium**

```php
$this->eventManager->dispatch('acme_cart_checked_out', ['cart' => $cart]);

// In an observer `events.xml` attaches to acme_cart_checked_out:
$cart = $observer->getEvent()->getCart();
$cart = $observer->getData('cart');
```

What `dispatch()` passes becomes the data of the `Event` and of the
`Observer` an observer's `execute()` receives, the `Observer` holding the
`Event` under `event` as well. Both are `mixed` today. Type `getData('cart')`
and the matching magic getter on both by the types the dispatch sites give
that key, for the events the observer's class is attached to (a union when
they differ), and complete the keys after `getData('`. An observer of an
event no dispatch site in the project fires (core's, dispatched from
`vendor/`) keeps `mixed`, and so does one attached to a name core builds at runtime
(`$this->_eventPrefix . '_save_after'`, which
[MG26](#mg26-events-a-models-event-prefix-fires) covers).

---

## MG26. Events a model's event prefix fires

**Impact: Medium · Complexity: Medium**

```php
class Review extends AbstractModel {
    protected $_eventPrefix = 'acme_review';
    protected $_eventObject = 'review';
}

// In an observer `events.xml` attaches to acme_review_save_after:
$review = $observer->getEvent()->getReview();   // Review
$review = $observer->getEvent()->getDataObject(); // Review
```

`AbstractModel` dispatches `{prefix}_load_before`, `_load_after`,
`_save_before`, `_save_after`, `_save_commit_after`, `_delete_before`,
`_delete_after`, `_delete_commit_after`, and `_clear` with the prefix its
`$_eventPrefix` holds, passing the model under `data_object` and under the
name its `$_eventObject` holds. A collection's `AbstractCollection`
dispatches `{prefix}_load_before` and `_load_after` with the collection
under its `$_eventObject`, when both are set. These are most of the events
a module observes on its own data: core observes 87 distinct events of
this shape, and 114 of its classes set a prefix. None is a name PHPantom
knows today, since no `dispatch()` spells it.

Treat each prefix property's value as the dispatch site of those events:
an `events.xml` observing one goes to the class that sets the prefix,
completes the names the project's prefixes give, and the observer's lens
and Find References on the event list the class. Type the event data the
way [MG25](#mg25-event-data-typed-from-the-dispatch-sites) does, with the
class for `data_object` and the `$_eventObject` key. The two share where
event data is typed, so whichever ships first builds it. A prefix set in a
subclass wins over its parent's, and a model whose prefix is not a literal
fires nothing PHPantom can name. The events stay unrenamable, as they are
put together at run time.

---

## MG24. Factories an area's `di.xml` gives another class

**Impact: Medium · Complexity: Medium-High**

```php
// An admin controller with a PageFactory injected.
$resultPage = $this->resultPageFactory->create();
$resultPage->setActiveMenu('Magento_Customer::customer_manage');
```

`Magento_Backend`'s `etc/adminhtml/di.xml` gives
`Magento\Framework\View\Result\PageFactory` an `instanceName` argument of
the backend's `Page`, so in the admin area the factory a controller injects
makes the backend's `Page`. The result factory and an admin action's
`$this->resultRedirectFactory` are typed by the admin area already, through
the action's own class; a factory the controller injects itself is typed by
its own constructor, and its `create()` returns the framework's `Page`
wherever it runs. Type a generated or framework factory's `create()` by the
`instanceName` the call site's area gives it, the area being the one the
calling class runs in (an admin action, or a class under an `Adminhtml`
folder). Core's baseline reports 9 `setActiveMenu()` calls on the
framework's `Page` this way, and 11 admin actions that declare the
backend's `Page` and get the framework's.

---

## MG28. Layout classes Magento refuses

**Impact: Low-Medium · Complexity: Low**

```xml
<block class="Acme\Shop\ViewModel\Cart" name="acme.cart"/>
<block class="Magento\Framework\View\Element\Template" name="acme.summary">
    <arguments>
        <argument name="view_model" xsi:type="object">Acme\Shop\Model\Cart</argument>
    </arguments>
</block>
```

`BlockFactory::createBlock()` throws when a `<block>`'s class does not
implement `BlockInterface`, and the layout's `object` argument interpreter
(`layoutObjectArgumentInterpreter` in `app/etc/di.xml`) throws when an
argument's class is not a `Magento\Framework\View\Element\Block\ArgumentInterface`.
Either breaks every page that loads the layout, and a view model written
without the interface is the usual way to hit the second. Report both in
the layout, a virtual type judged by the class it is of, and leave alone a
class whose ancestors do not all load, as the GraphQL resolver check does.

---

## MG34. Module, ACL, and area declarations

**Impact: Low-Medium · Complexity: Low**

Three checks the PhpStorm plugin makes that PHPantom does not:

- A module's name is its folder's: `app/code/Acme/Shop` is `Acme_Shop`.
  PHPantom reports a `module.xml` that names its module differently from
  its `registration.php`, but not a `registration.php` that names it
  differently from its folder, which the PhpStorm plugin checks. Report
  it, and offer the quick fix that writes
  the folder's name, in `registration.php` and in `module.xml`. A module
  under `vendor/` is named by its package, not its folder, and is left
  alone.
- An ACL resource an `acl.xml` declares (one no other `acl.xml` declares
  first) with no `title` shows as a blank line in the role editor, and
  one with an empty `id` cannot be granted. Report both. A `<resource>`
  that only nests others under a resource another module declares, as
  every module does with `Magento_Backend::admin`, needs no title: the
  PhpStorm plugin reports those too, which is a false positive to avoid.
- A configuration file under `etc/<folder>/` where the folder names no
  area (`etc/storefront/events.xml`) is never read. Report it, naming the
  areas Magento has (`adminhtml`, `frontend`, `crontab`, `webapi_rest`,
  `webapi_soap`, `graphql`).

---

## MG35. Names the XML writes that lead nowhere yet

**Impact: Low-Medium · Complexity: Low**

```xml
<route id="acme" frontName="acme">
    <module name="Acme_Shop"/>
</route>
<add id="Acme_Shop::orders" module="Acme_Shop" …/>
<remove name="catalog.compare.sidebar"/>
```

PHPantom follows a module name in `module.xml` and the module part of a
template name, but not in a `routes.xml` route's `<module>`, a `menu.xml`
item's `module`, or the other attributes that hold one, and not the keys
of `app/etc/config.php`'s `modules` array, which the PhpStorm plugin
navigates and completes. A layout's `<remove name>` names a block as
`<referenceBlock>` does, and leads nowhere. Make each go to its
declaration, complete, and show up in Find References and renames, as
their siblings do.

---

## MG27. Admin menu items

**Impact: Low-Medium · Complexity: Low-Medium**

```php
$resultPage->setActiveMenu('Acme_Shop::orders');
```

```xml
<!-- etc/adminhtml/menu.xml -->
<add id="Acme_Shop::orders" title="Orders" parent="Magento_Sales::sales"
     action="acme/order/index" resource="Acme_Shop::orders"/>
```

A menu item's `id` looks like an ACL resource and is often the same
string, but it is a name of its own, which another item's `parent` and a
`menu.xml`'s `<update id>` and `<remove id>` take. Core declares its
items in 35 `menu.xml` files. Make the item ids a name like the ACL
resources: in a `menu.xml` they complete, go to the `<add>` that declares
them, core's modules included, show the item's title and its path through
its parents on hover, and Find References lists every place that names
one. The PhpStorm plugin navigates and completes a `parent` (its
`MenuReferenceProvider` and `MenuCompletionProvider`).
[MG32](#mg32-admin-menu-items-in-php-and-a-parent-that-is-not-there)
takes the ids into PHP and reports one that is not there.

---

## MG32. Admin menu items in PHP, and a parent that is not there

**Impact: Low-Medium · Complexity: Low-Medium**

```php
$resultPage->setActiveMenu('Acme_Shop::orders');
```

`setActiveMenu()` takes a menu item's id, 122 times in core. Once the ids
are a name ([MG27](#mg27-admin-menu-items)), make them one in PHP too:
completion, go to definition, hover, and Find References. A `parent` no
`menu.xml` declares makes the menu builder throw `OutOfRangeException`,
which breaks the whole admin menu: report it once core's `menu.xml` files
can be read. Report an id `setActiveMenu()` takes that no item declares
under the rule the ACL resources follow, where the module it names has a
`menu.xml`. Neither the PhpStorm plugin nor Phoxite does either.

---

## MG37. Names that complete where they are declared

**Impact: Low-Medium · Complexity: Low-Medium**

```xml
<constraint xsi:type="foreign" referenceTable="catalog_product_entity" referenceColumn="entity_id" …/>
<section id="catalog"><group id="frontend">…</group></section>
<default><catalog><frontend><acme_enabled>1</acme_enabled></frontend></catalog></default>
```

A `db_schema.xml` constraint's `referenceTable` and `referenceColumn` go
to their declarations but do not complete, and neither do the `id`s of a
`system.xml` section, group, and field, which a module writes to add its
fields to a section another module declares, nor the elements of a
`config.xml` default, which spell a configuration path one element at a
time. The PhpStorm plugin completes all of them (`TableNameCompletionProvider`,
`ColumnNameCompletionProvider`, and its `SystemConfigurationContributor`).
Complete the tables and columns `db_schema.xml` declares (a
`referenceColumn` from the `referenceTable`'s), and the sections, groups,
and fields `system.xml` declares at the depth being written, in both
files.

---

## MG39. Integration test data fixtures

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/**
 * @magentoDataFixture Magento/Catalog/_files/product_simple.php
 * @magentoDataFixture Acme_Shop::Test/Integration/_files/cart.php
 */
```

A `@magentoDataFixture` or `@magentoApiDataFixture` tag names a PHP file
that sets up the test's data, relative to
`dev/tests/integration/testsuite/`, or relative to a module's folder when
written after its name and `::` (`LegacyDataFixturePathResolver`). The
PhpStorm plugin puts a marker on the tag that leads to the file. Make the
path go to the file and complete, and report one with no file, in a
module the project has. A tag that names a method (`fixtureMethod` or
`Class::method`) leads to the method. The `#[DataFixture(…)]` attribute
names a class, which already navigates.

---

## MG29. Translated phrases

**Impact: Low-Medium · Complexity: Medium**

```php
throw new LocalizedException(__('The cart is empty.'));
```

```csv
"The cart is empty.","Kurven er tom."
```

`__()` and `new Phrase()` look their text up in the `i18n/<locale>.csv`
files of the modules, the themes, and the installed language packs (a
`language.xml` beside the CSV files, under `app/i18n/` or `vendor/`).
Core writes 11,195 literal phrases and ships 118 CSV files. PHPantom knows
none of it, though it follows Symfony's and Laravel's translations. Make a
literal phrase a name: hover lists its translation in each locale, go to
definition leads to its row in every CSV that has one, and Find References
on a row lists the `__()` calls, `Phrase`s, and templates that write it.
Completion and rename are not offered, since a phrase is its own text and
the text is what a translator matches. A phrase no CSV translates is not
reported: Magento shows the phrase itself, and most stores run in the
language the code is written in. The `translate` attributes of the XML
and the JavaScript's `$t()` are left out.

---

## MG36. Asset and email template paths

**Impact: Low-Medium · Complexity: Medium**

```xml
<css src="Acme_Shop::css/cart.css"/>
<script src="Acme_Shop::js/cart.js"/>
<template id="acme_shop_cart_reminder" file="cart_reminder.html" module="Acme_Shop" area="frontend"/>
```

A layout's `<css>`, `<script>`, `<link>`, and `<remove>` in `<head>`
name a static file under a module's `view/<area>/web/` (or a theme's
`Vendor_Module/web/`) after `Vendor_Module::`, or under `lib/web` and the
theme's `web/` without one. An `email_templates.xml` template names its
file under the module's `view/<area>/email/`. The PhpStorm plugin follows
both (its `FilePathReferenceProvider`). Make each go to every version of
the file, a theme's first, as template names do, complete the files below
what is written, and report one with no file in a module the project has.
A URL (`src_type="url"`) and a path a theme alone provides without a
module are left alone.

---

## MG40. Web API routes and interfaces written for a method or class

**Impact: Low-Medium · Complexity: Medium**

The PhpStorm plugin has two actions for exposing code through the web
API. On a public method of a service interface, one writes a `<route>` in
the module's `webapi.xml` for it, asking for the URL, the HTTP method, and
the ACL resource. On a class, the other writes a service interface of its
public methods, makes the class implement it, and registers it as the
interface's preference in `di.xml`. Offer both as code actions. A code
action cannot ask questions, so the route gets a URL from the module's
and the method's names (`/V1/acme-shop/cart/:cartId` for
`CartRepositoryInterface::get($cartId)`), `GET` for a getter and `POST`
otherwise, and the module's first ACL resource, all left for the user to
edit, and the docblocks Magento needs to describe the method are written
with them, from the native types, as the quick fix of
`src/magento/webapi_docblocks.rs` writes them. A route's service method
that is not public, which is reported already, also gets the plugin's
quick fix that makes it public.

---

## MG41. A constructor argument given through `di.xml`

**Impact: Low-Medium · Complexity: Medium**

```php
public function __construct(private LoggerInterface $logger) {}
// "Give $logger through di.xml" writes, in the module's etc/di.xml:
// <type name="Acme\Shop\Model\Cart"><arguments>
//     <argument name="logger" xsi:type="object">Psr\Log\LoggerInterface</argument>
// </arguments></type>
```

The PhpStorm plugin's "Inject argument" action, on a constructor
parameter, writes the `<argument>` that gives it a value in the module's
`di.xml`, with the `xsi:type` the parameter's type takes (`object` for a
class, `string`, `number`, `boolean`, `array`, `const`, or
`init_parameter` otherwise). Offer it as a code action, creating the
`di.xml` or the `<type>` when the module has none, as the plugin and
preference actions do, with the parameter's class or its default as the
value to edit.

---

## MG30. Configuration files in a folder Magento never reads

**Impact: Low · Complexity: Low**

A module's configuration file is read from `etc/` or from an area's
`etc/<area>/` folder, depending on the file: `system.xml` and `menu.xml`
only from `etc/adminhtml/`, `acl.xml` and `crontab.xml` only from `etc/`,
`di.xml` and `events.xml` from both. One put where its reader never looks
is silently ignored, so its observers, routes, or menu items never appear.
Take each kind's folders from its reader and the scope it is read with
(the config file resolvers and the readers' callers, not the readers'
default scope, which is `global` for most), and report a file of a known
kind in a folder its reader never reads. A folder that names no area at
all is [MG34](#mg34-module-acl-and-area-declarations)'s.

---

## MG31. A theme's parent

**Impact: Low · Complexity: Low**

```xml
<!-- app/design/frontend/Acme/luma_child/theme.xml -->
<theme xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <title>Acme Luma Child</title>
    <parent>Magento/luma</parent>
</theme>
```

The themes and their parents are read already, to type `$block` and to
find a template's versions, but the name a `theme.xml`'s `<parent>` writes
leads nowhere. Make it go to the parent theme's `theme.xml`, core's
included, and complete the themes of the file's area. Report a parent no
theme registers, which Magento drops without a word, registering the theme
with nothing to fall back to, and a chain that leads back to the theme,
which theme registration throws on.

---

## MG38. Plugin and web API lenses on a class

**Impact: Low · Complexity: Low**

The lenses on an intercepted method and on a web API service method have
no counterpart on the class. The PhpStorm plugin marks a class that
plugins are registered on, leading to the plugin classes; a plugin class,
leading to the types it is registered on; and a class or interface whose
methods web API routes serve, leading to the routes. Add those lenses,
counting what each leads to, as the method lenses do.

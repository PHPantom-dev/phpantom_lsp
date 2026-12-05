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
wizards that scaffold a whole module, controller, command, or admin grid.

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
reported as unknown: 3 in its baseline. Port the `@template` to the
releases that lack it.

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
(`$this->_eventPrefix . '_save_after'`).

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

## MG27. A disabled observer or plugin that names none

**Impact: Low-Medium · Complexity: Low**

```xml
<!-- etc/frontend/events.xml -->
<event name="checkout_cart_add_product_complete">
    <observer name="wishlist_cart_add_product_complete" disabled="true"/>
</event>
```

A module turns off another module's observer or plugin by declaring it
again under the same name with `disabled="true"`. A name that is
misspelt, or that belongs to another event, type, or area, turns nothing
off, and Magento says nothing. Report a disabled observer whose name no
`events.xml` gives an observer of that event in the same scope (the
global one or the file's area), and a disabled plugin whose name no
`di.xml` gives a plugin on that type or on one of its ancestors, whose
plugins it inherits. The observers and plugins are already merged by name
per scope (`src/magento/events.rs`, `src/magento/di.rs`), so the check
reads what they keep. Core's and the installed modules' XML count, since
those are the declarations a project turns off.

---

## MG28. Add a view model to a layout block

**Impact: Low-Medium · Complexity: Low**

Magento's PhpStorm plugin offers, on a `<block>` or `<referenceBlock>` in
a layout, to write a view model and give it to the block. Offer the same
code action: write a class under the module's `ViewModel` namespace that
implements `Magento\Framework\View\Element\Block\ArgumentInterface`, and
add an `<argument name="view_model" xsi:type="object">` naming it to the
block's `<arguments>`, creating the element when the block has none. The
template's `$block->getViewModel()` is then typed by the layout as it is
today. The module is the one the layout belongs to, or for a theme's
layout the module that holds the block's class among the project's own;
when none is the project's own, offer nothing.

---

## MG29. Override a layout in a theme

**Impact: Low-Medium · Complexity: Low**

A theme changes a module's layout either by extending it, with a file of
the same name in `<theme>/<Vendor_Module>/layout/` that Magento merges
with the module's, or by replacing it, with a copy in
`layout/override/base/` (or `layout/override/theme/<Vendor>/<parent>/`
for a parent theme's version). The template override code action
(`src/code_actions/override_magento_template.rs`) has no equivalent for
layouts, which Magento's PhpStorm plugin offers. In a module's or a
parent theme's layout, offer for each of the project's own themes of that
area an empty `<page>` file that extends it and a copy that overrides it,
when the theme has neither yet.

The layout reading (`layout_paths` in `src/magento/layout.rs`) reads an
override file beside the file it replaces, so the blocks of the replaced
file still type `$block` and `getBlock()`. Read an override as replacing
the file of its handle in that theme's chain, as Magento does.

---

## MG30. Replace a class with a preference

**Impact: Low-Medium · Complexity: Medium**

Magento's PhpStorm plugin generates a preference: on a class or an
interface, it writes a class in one of the project's modules that extends
or implements it and registers it with `<preference for="…" type="…"/>`
in the module's `di.xml`. Offer the same code action on a class or
interface name in PHP and in `di.xml`, for each of the project's own
modules. For an interface, the new class gets its methods as the
implement-methods code action writes them. Preferences of the same scope
are resolved by module load order, so when the module that declares the
current preference is not already before the chosen one, add it to the
chosen module's `<sequence>` in `module.xml`. Writing `di.xml` reuses
what the plugin and observer action
(`src/code_actions/create_magento_hook.rs`) does, creating the file when
the module has none.

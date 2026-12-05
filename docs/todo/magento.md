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
(`src/magento/config_paths.rs`), and the URL paths `getUrl()` and
`setPath()` take lead through `routes.xml` to the action classes they
reach (`src/magento/routes.rs`). Module names lead to the
`registration.php` that registers the module (`src/magento/module_names.rs`),
ACL resources to the `acl.xml` that declares them (`src/magento/acl.rs`),
and database tables and columns to the `db_schema.xml` that declares them
(`src/magento/db_schema.rs`).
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
  generators for plugins and observers, a template copied into a theme to
  override it, and inspections of mistakes Magento only shows at runtime.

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

## MG3. Data object magic methods

**Impact: Medium-High · Complexity: Medium**

```php
$model->setStatus('pending')->setCustomerId($id)->save();
if ($quote->hasCouponCode()) { … }
$quote->setCouponCod('X');     // works: any set* stores a value
$quote->applyCoupon('X');      // throws: __call only answers get/set/uns/has
```

`Magento\Framework\DataObject::__call()` answers any method whose name
starts with `get`, `set`, `uns`, or `has`, mapping the rest of the name to
a snake_case data key, and throws for any other name. PHPantom sees only
that `__call` exists, so every such call is `mixed`, a chain of setters
loses the class, and a name `__call` rejects is never reported. Type them
as `__call` answers them: `set*()` and `uns*()` return the object
(`static`), `has*()` returns `bool`, `get*()` stays `mixed`, since what a
data object holds is declared nowhere. A method the class or its
`@method` tags declare keeps its own signature, and a getter on a
template's `$block` that reads an argument the layouts give keeps the
argument's type.

Report a method that matches none of the four prefixes, the way
`unknown_members/eloquent.rs` and `unknown_members/doctrine.rs` report a
name outside the closed set their `__call` accepts. A subclass that
overrides `__call` is left alone. `SessionManager` forwards every call
to its storage, which is a data object, so it answers the same four
prefixes; PHPStan's extension covers both classes.

---

## MG7. Extension attributes

**Impact: Medium-High · Complexity: Medium**

```xml
<extension_attributes for="Magento\Catalog\Api\Data\ProductInterface">
    <attribute code="stock_item" type="Magento\CatalogInventory\Api\Data\StockItemInterface"/>
</extension_attributes>
```

```php
$stock = $product->getExtensionAttributes()->getStockItem();
```

Every module's `etc/extension_attributes.xml` adds attributes to a data
interface. Magento generates a getter and a setter for each on
`ProductExtensionInterface` and `ProductExtension`: `getStockItem()`
returns `?StockItemInterface` and `setStockItem()` returns `$this`. A
`type` ending in `[]` is an array of it, and a scalar type is kept as
written. Give the generated classes (`src/magento/generated.rs`) these
members, merged across every module that extends the same interface,
complete and navigate the attribute to its declaration, and report a
getter nothing declares. Find References on an attribute lists the XML
that declares it and the PHP that calls its accessors. Core's baseline
reports 252 accessors as missing on the generated classes today
(`getShippingAssignments()` on a `CartExtensionInterface`).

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

## MG26. Class names complete in Magento's XML

**Impact: Medium-High · Complexity: Low-Medium**

```xml
<preference for="Acme\Shop\Api\CartRepositoryInterface" type="Acme\Shop\Model\Cart|"/>
<observer name="acme_notify" instance="Acme\Shop\Obs|"/>
```

Every place Magento's XML names a class navigates, renames, and reports a
missing class already (`src/magento/xml_names.rs`), but typing one
completes nothing: a `di.xml` completes only virtual types and argument
names, and an `events.xml` observer, a layout's block `class`, a
`system.xml` source model, a cron job, a web API service, and a queue
handler complete nothing at all. Both Phoxite and the PhpStorm plugin
complete them. Offer the classes and namespaces below what is typed at
each site `read_xml_names` reads a class from, the way Doctrine's XML
mappings do (`src/completion/doctrine_fields.rs`), with the virtual types
beside them where `di.xml` takes one, and the backslashes doubled in a
GraphQL schema.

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
  fixtures for the generated classes and [MG7](#mg7-extension-attributes);
- the object manager and result factory type tests as `assertType()`
  fixtures for the return types PHPantom already gives them. PHPStan adds
  `null` to the object manager's result, which never returns `null`:
  follow the code, not the extension;
- the data object and session manager tests for
  [MG3](#mg3-data-object-magic-methods);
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
and the matching magic getter ([MG3](#mg3-data-object-magic-methods)) on
both by the types the dispatch sites give that key, for the events the
observer's class is attached to (a union when they differ), and complete the
keys after `getData('`. An observer of an event no dispatch site in the
project fires (core's, dispatched from `vendor/`) keeps `mixed`, and so does
one attached to a name core builds at runtime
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

## MG28. URL paths in `menu.xml` and layouts

**Impact: Low-Medium · Complexity: Low**

```xml
<add id="Acme_Shop::carts" title="Carts" action="acme/cart/index" resource="Acme_Shop::carts"/>
<argument name="checkout_url" xsi:type="url" path="acme/cart/checkout"/>
```

A URL path in `getUrl()` or `setPath()` leads to the action class its
route reaches (`src/magento/routes.rs`), but the same path in an admin
menu item's `action` or a layout argument of `xsi:type="url"` is plain
text. Read both as URL paths, the menu's in the admin area, so they go to
the action, complete, show the action on hover, and appear in Find
References on the action class.

---

## MG29. UI component names

**Impact: Low-Medium · Complexity: Low**

```xml
<referenceContainer name="content">
    <uiComponent name="acme_cart_listing"/>
</referenceContainer>
```

A layout's `<uiComponent name>` loads the `ui_component/<name>.xml` files
of that name, merged across every module, of the layout's area and of
`view/base`. The name is read as a block name today
(`src/magento/layout_names.rs`), so it leads only to itself. Make it lead
to those files, complete the names the modules have, list the layouts that
place a component in Find References on its file, and report a name no
module has a file for, which Magento fails to render. Phoxite goes to the
file.

---

## MG30. Configuration mistakes Magento shows only at runtime

**Impact: Low-Medium · Complexity: Low**

```xml
<!-- view/frontend/layout/default.xml -->
<block class="Acme\Shop\Block\MiniCart" name="acme.minicart" cacheable="false"/>
```

A few declarations are valid XML that Magento accepts and then misbehaves
on, which the PhpStorm plugin reports. Report them the way an observer
that does not implement `ObserverInterface` is reported
(`src/magento/events.rs`):

- a block with `cacheable="false"` in a `default.xml` layout, which every
  page loads, so the full page cache is off for the whole store;
- a class a GraphQL schema's `@resolver` names that implements none of
  the resolver interfaces Magento's GraphQL query processor accepts;
- a `module.xml` whose module name differs from the one its
  `registration.php` registers. Check how `ModuleList\Loader` and the
  component registrar combine the two before choosing what to report.

---

## MG31. Lenses on intercepted methods and web API services

**Impact: Low-Medium · Complexity: Low-Medium**

```php
interface CartRepositoryInterface {
    // GET /V1/acme/carts/:cartId
    public function getById(int $cartId): CartInterface;
}
```

The PhpStorm plugin marks the methods plugins intercept and the service
methods a web API route exposes, each leading to the other side. PHPantom
lists a method's plugins in hover and Find References, and leads a web API
route's `method` to the PHP, but nothing on the declaration says either is
there. Add a lens to a method some plugin intercepts, naming how many and
leading to their methods, and one to a service method a `webapi.xml` route
exposes, with its HTTP method and URL, leading to the route. The observer
lens (`push_magento_observer_lenses` in `src/code_lens.rs`) is the
pattern.

---

## MG32. Override a template in a theme

**Impact: Low-Medium · Complexity: Low-Medium**

A theme overrides a module's template by holding a file at
`<theme>/<Vendor_Module>/templates/<path>`, which every template name
already leads to (`src/magento/template_names.rs`). Overriding one means
copying the module's file to that path by hand. Offer a code action, in a
module's template and on a template name, that copies it into each of the
project's own themes of the template's area that has no version of it yet
(every area's themes for one under `view/base`), as the PhpStorm plugin's
"Override in theme" does.

---

## MG33. Rename events, ACL resources, and templates

**Impact: Low-Medium · Complexity: Medium**

A block name renames across the layouts and the PHP, but an event, an ACL
resource, and a template refuse to rename, though Phoxite renames all
three. Rename each where the project's own files declare it, and refuse
where a file in `vendor/` declares or uses it, as the WordPress hook
rename does:

- an event in every `dispatch()` and every `events.xml` `<event name>`;
- an ACL resource, the part after `Vendor_Module::`, in `acl.xml`,
  `ADMIN_RESOURCE`, `isAllowed()`, `system.xml`, `menu.xml`, and
  `webapi.xml`;
- a template, the path after `Vendor_Module::`, in the PHP and the
  layouts, moving its file in the module and in every theme that has a
  version of it.

---

## MG34. Create a plugin or an observer

**Impact: Low-Medium · Complexity: Medium-High**

Hooking into core means writing a class and registering it in the right
XML file with the right signature, and the PhpStorm plugin generates both.
Offer code actions, in a file of a module the project has:

- on a call to a public method, or on its declaration in a module of the
  project, create a `before`, `after`, or `around` plugin for it: the
  plugin class in the module's `Plugin` namespace, with the parameters
  Magento passes (the subject, then `$result` for `after` or
  `callable $proceed` for `around`, then the method's own), and its
  `<type><plugin>` in the module's `etc/di.xml`, which the action creates
  when the module has none. The checks on plugin parameters
  (`src/magento/plugins.rs`) say what Magento passes;
- on an event name, create an observer implementing `ObserverInterface`
  in the module's `Observer` namespace and attach it in the module's
  `etc/events.xml`.

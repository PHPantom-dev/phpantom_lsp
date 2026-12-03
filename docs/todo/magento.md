# PHPantom — Magento

Known gaps and missing features in PHPantom's Magento 2 support. Today
there is none: a Magento project is indexed as plain Composer PHP, so the
classes Magento generates (`ProductFactory`, `Product\Proxy`) are unknown,
`.phtml` templates are not read, and nothing reads the XML a module
declares itself in (`di.xml`, `events.xml`, layouts, `system.xml`).

Three tools already support Magento, and each is a source for this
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

Magento's XML is read best with a real parser, which
[X23](indexing.md#x23-read-xml-files-with-a-parser) adds: core alone ships
about 8,800 XML files of a dozen kinds, and a hand-written tag scanner per
kind would be the wrong start. Items that read module XML depend on it.

`examples/magento/` is the playground, and two baselines measure the items
on real code. **Magento core** at the commit Tusk PHP's baseline pins
(`dfbf53de`), checking `app/code` and `lib/internal/Magento` without their
`Test` folders, gets 29,139 diagnostics on 13,500 files, in 56 s and
1.2 GB on a debug build. About 9,100 are the generated classes of
[MG4](#mg4-generated-classes), 7,100 core's own use of its deprecated
APIs, and most of the rest the declared types core itself breaks: members
of a model called on its service contract interface (`getUrl()` on a
`ProductInterface`), and values its docblocks type more loosely than its
callers expect. **Smile ElasticSuite**, a large module that sees Magento
only through `vendor/`, gets 1,810 outside its `Test` folders, 510 of them
generated factories. The items below quote their share of each. Once the
core baseline is clean, Magento core is a candidate for
[T72](type-inference.md#t72-diagnostic-changes-on-real-projects-are-only-caught-by-hand)'s
pinned projects, as it is for Tusk PHP's.

Left out: Magento 1, which is a different framework, and the JavaScript
side (RequireJS configuration, Knockout and UI component templates).

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## MG2. Detect a Magento project and read its modules

**Impact: High · Complexity: Low-Medium**

```
app/code/Acme/Shop/registration.php
app/code/Acme/Shop/etc/module.xml
app/code/Acme/Shop/view/frontend/templates/cart.phtml
app/design/frontend/Acme/luma_child/theme.xml
```

A project is Magento when it has `bin/magento` beside `app/etc/di.xml`, or
its `composer.json` requires `magento/framework` or a product package
(Magento's or Mage-OS's). A module opened on its own is one too: a
`registration.php` beside an `etc/module.xml`. Every later item asks this.

- **`.phtml` templates are PHP.** They are neither indexed, analysed, nor
  given to the diagnostics today: neither baseline reports anything in
  core's 957 templates or the module's. Read them as PHP files that another
  file includes: their top-level variables come from the includer (see
  [MG5](#mg5-the-variables-every-template-is-given)), and the functions and
  closures in them are checked as usual.
- **Modules and themes.** A module is the folder whose `registration.php`
  calls `ComponentRegistrar::register(ComponentRegistrar::MODULE,
  'Vendor_Module', __DIR__)`, under `app/code` or in `vendor/`; a theme is
  the same with `THEME` and `'frontend/Vendor/name'`, and its `theme.xml`
  names its parent. Keep the map from module name to folder and each
  theme's parent chain: template names, layout files, and the XML items
  below all start from it.
- **Areas.** A file belongs to the area its folders name (`etc/frontend/`,
  `view/adminhtml/`, `app/design/frontend/`), or to none. Record it with
  each declaration the later items read, since a `di.xml` or layout file
  only applies to its area.
- **Module XML past `.gitignore`.** Core and third-party modules live in
  `vendor/`, so their XML is never walked. The items that read `di.xml`,
  `events.xml`, and the rest read it for every module the map lists, the
  way Drupal reads core's and contributed extensions' YAML.

Also check what Magento's root `composer.json` already gives: it maps
`app/code/` and `generated/code/` as PSR-0 with an empty prefix, which
the Composer support reads as a classmap of both folders.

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
`@method` tags declare keeps its own signature.

Report a method that matches none of the four prefixes, the way
`unknown_members/eloquent.rs` and `unknown_members/doctrine.rs` report a
name outside the closed set their `__call` accepts. A subclass that
overrides `__call` is left alone. `SessionManager` forwards every call
to its storage, which is a data object, so it answers the same four
prefixes; PHPStan's extension covers both classes.

---

## MG4. Generated classes

**Impact: High · Complexity: Medium-High**

```php
public function __construct(
    private ProductFactory $productFactory,
    private CustomerSession\Proxy $session,
) {}

$product = $this->productFactory->create();   // Product
```

Magento writes some classes into `generated/code` when it compiles
dependency injection (`bin/magento setup:di:compile`), or on first use in
developer mode. Code names them long before they exist, and `generated/`
is git-ignored, so in a fresh checkout every factory is an unknown class
and every `create()` is `mixed`. This is the largest single source of
false positives in any Magento code: 9,130 of core's baseline (8,109
factories, 1,016 extension interfaces and their factories, a few proxies
and interceptors) and 510 of ElasticSuite's, before counting what goes
untyped behind them.

Build each one from the class it is generated for, on a lookup miss, with
the members Magento's generator gives it:

| Class | Is |
| --- | --- |
| `FooFactory` | `create(array $data = []): Foo`, for a class or an interface `Foo` |
| `Foo\Proxy` | a subclass of `Foo`; for an interface, a class implementing it |
| `Foo\Interceptor` | a subclass of `Foo` that implements `InterceptorInterface` |
| `FooSearchResults` | a `SearchResults` whose `getItems()` returns `Foo[]` |
| `FooExtensionInterface` | an `ExtensionAttributesInterface` for `FooInterface` (members from [MG7](#mg7-extension-attributes)) |
| `FooExtension` | the class implementing `FooExtensionInterface` |

A class the project declares under that name (a factory written by hand)
always wins. Decide whether to index `generated/code` at all when it
exists: what it holds is what these rules build, but it goes stale
whenever the source class changes, and it doubles every intercepted class.
Building them every time, and dropping one when its source class changes,
keeps them current. Go-to-definition on a generated class goes to the
class it is generated for.

The class loader has no hook for a class built on a miss today. Add one
that a framework can fill and that every consumer (completion, hover,
diagnostics, `analyze`) reaches through the normal lookup, rather than
patching the unknown-class diagnostic.

**Where to look:** Tusk PHP's `internal/framework/magento/generated.go`
and its tests, PHPStan's extension's `Autoload/*Autoloader.php`, and
Magento's own generators (`Magento\Framework\ObjectManager\Code\Generator`,
`Magento\Framework\Api\Code\Generator`).

---

## MG5. The variables every template is given

**Impact: Medium-High · Complexity: Low-Medium**

```php
<?php /** app/code/Acme/Shop/view/frontend/templates/cart.phtml */ ?>
<h2><?= $escaper->escapeHtml($block->getTitle()) ?></h2>
```

A template is included from `Magento\Framework\View\TemplateEngine\Php`,
which gives it these variables:

| Variable | Is |
| --- | --- |
| `$block` | the block rendering it, at least `Magento\Framework\View\Element\Template` |
| `$this` | the template engine, which forwards unknown calls to the block |
| `$escaper` | `Magento\Framework\Escaper` |
| `$secureRenderer` | `Magento\Framework\View\Helper\SecureHtmlRenderer` |

Give a `.phtml` file under a module's `view/<area>/templates` or a theme's
`Vendor_Module/templates` these variables, so they are typed and never
reported as undefined. A `/** @var \Acme\Shop\Block\Cart $block */` in the
template wins, as it does today for any variable. The block's real class
comes from the layout ([MG9](#mg9-block-typed-by-the-layout)); until then
`Template` is the floor.

---

## MG6. Object manager and result factory return types

**Impact: Medium-High · Complexity: Low-Medium**

```php
$repo = $this->objectManager->get(ProductRepositoryInterface::class);
$json = $this->resultFactory->create(ResultFactory::TYPE_JSON);   // Json
```

`ObjectManagerInterface::get()` and `create()` return `mixed`, so a
service fetched from the object manager has no members. Make both generic
over the class string they are given, the way `stub_patches/drupal.rs`
makes Drupal's `extend()` generic: the result is that class (an interface
stays the interface, since the preference is what runs, not what the code
may rely on). Do the same for the unit test helper's `getObject()`
(`Magento\Framework\TestFramework\Unit\Helper\ObjectManager`), and give
its `getCollectionMock()` a `class-string` of a
`Magento\Framework\Data\Collection`, which turns PHPStan's rule for that
method into an ordinary argument check.

`ResultFactory::create()` takes one of its `TYPE_*` constants and returns
`Json`, `Raw`, `Redirect`, `Forward`, `Layout`, or `Page`. Give it a
conditional return type on the constant's value; core's baseline reports
46 members as missing on the `ResultInterface` it returns today. Check how
the `adminhtml` area wires the result classes first: Tusk PHP's baseline
on core reports `setActiveMenu()` (a member of the backend's own `Page`)
as unknown on the framework's `Page`, and ours has 39 admin actions that
return what `$this->resultRedirectFactory->create()` gives where they
declare the backend's `Redirect`, which suggests the type an admin
controller gets is the backend's. If so, the area-aware answer belongs to
[MG8](#mg8-preferences-and-virtual-types-from-dixml).

PHPStan adds `null` to the object manager's result. It never returns
`null`; follow the code, not the extension, when porting its tests.

---

## MG7. Extension attributes

**Impact: Medium-High · Complexity: Medium** (depends on MG4)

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
written. Give the generated classes of [MG4](#mg4-generated-classes) these
members, merged across every module that extends the same interface,
complete and navigate the attribute to its declaration, and report a
getter nothing declares. Find References on an attribute lists the XML
that declares it and the PHP that calls its accessors.

---

## MG8. Preferences and virtual types from `di.xml`

**Impact: Medium-High · Complexity: Medium-High** (depends on X23)

```xml
<preference for="Acme\Shop\Api\CartRepositoryInterface" type="Acme\Shop\Model\CartRepository"/>
<virtualType name="Acme\Shop\Model\Logger" type="Magento\Framework\Logger\Monolog">
    <arguments>
        <argument name="name" xsi:type="string">acme</argument>
    </arguments>
</virtualType>
<type name="Acme\Shop\Model\Cart">
    <arguments>
        <argument name="logger" xsi:type="object">Acme\Shop\Model\Logger</argument>
    </arguments>
</type>
```

`app/etc/di.xml` and each module's `etc/di.xml` and `etc/<area>/di.xml`
declare which class implements an interface, virtual types (a name for a
class with its own constructor arguments), and the arguments a class's
constructor is given. Class names in these files already navigate, through
the resource symbol maps that read any XML; what is missing is the
meaning:

- **Preferences.** Go to implementation on an interface reaches the class
  its preference names, the area's own before the global one. Hover on an
  interface says which class runs. The type of a value stays the
  interface.
- **Virtual types.** A virtual type's name is not a class, so it must not
  be reported as one, wherever a `di.xml` or the object manager names it.
  It navigates to its declaration, completes in `di.xml`, and in the
  object manager ([MG6](#mg6-object-manager-and-result-factory-return-types))
  is the class it is of, following chains of virtual types.
- **Constructor arguments.** An `<argument name="…">` names a constructor
  parameter of the type: navigate to it, complete it, and report one the
  constructor does not take. An `xsi:type="object"` value is a class or
  virtual type, and is reported when it is neither.

Areas follow Magento's order: the area's own `di.xml` wins over the global
ones, and among equals the last loaded wins, which is the order the
modules' `<sequence>` in `module.xml` gives.

---

## MG9. `$block` typed by the layout

**Impact: Medium-High · Complexity: Medium-High** (depends on MG2, MG5, X23)

```xml
<!-- view/frontend/layout/checkout_cart_index.xml -->
<block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml"/>
```

A layout file declares which block class renders a template. Type
`$block` in the template by every block class the layouts give it, a union
when several do, preferring the template's own area. A template no layout
names, or one a block's `$_template` or `setTemplate()` names, takes the
class that names it. A `referenceBlock` that sets a template or class
changes the block it refers to. Layouts come from a module's
`view/<area>/layout/*.xml` and a theme's `Vendor_Module/layout/*.xml`,
and template names resolve through the theme chain of
[MG2](#mg2-detect-a-magento-project-and-read-its-modules): a theme before
its parents, then the module's area folder, then `view/base`.

When a template is shared by more block classes than a union stays
useful for (core's generic templates), keep `Template` rather than
picking some of them: a wrong narrow type is worse than a wide right one.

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
  [MG4](#mg4-generated-classes) and [MG7](#mg7-extension-attributes) fixtures;
- the object manager and result factory type tests as `assertType()`
  fixtures for [MG6](#mg6-object-manager-and-result-factory-return-types);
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

## MG12. Plugins

**Impact: Medium · Complexity: Medium** (depends on MG8)

```xml
<type name="Magento\Checkout\Model\Cart">
    <plugin name="acme_cart_limit" type="Acme\Shop\Plugin\CartLimit"/>
</type>
```

```php
public function beforeAddProduct(Cart $subject, $productInfo, $requestInfo = null): array
public function aroundSave(Cart $subject, callable $proceed): Cart
```

A plugin's `before*`, `after*`, and `around*` methods intercept the
method of the type they are registered on whose name follows the prefix.
Go-to-definition on a plugin method reaches the method it intercepts, in
each type the plugin is registered on, and hover on an intercepted method
lists its plugins. Find References on a method includes the plugin
methods that intercept it.

Report a plugin method whose types have no method of that name, and one
whose signature cannot match: the first parameter is the subject, an
`around` method's second is `callable $proceed`, an `after` method's
second is the result, and the rest are the intercepted method's
parameters. Magento cannot intercept a `final` class or method, a static
or non-public method, a constructor, or a virtual type, so a plugin on
one is reported too. Phoxite treats a virtual type as the class it is of;
Magento's documentation says such a plugin never runs, so check which is
true before choosing.

---

## MG13. Template names

**Impact: Medium · Complexity: Medium** (depends on MG2)

```php
$this->setTemplate('Acme_Shop::cart/summary.phtml');
protected $_template = 'cart/summary.phtml';
```

A template is named `Vendor_Module::path`, or by its path alone, in which
case it belongs to the module of the class or file naming it. Complete,
navigate, and find references for template names in `setTemplate()`,
`$_template`, and the layout's `template` attributes and `template`
arguments, resolving through the theme chain to every theme's version of
the file. Report a name with no file anywhere along the chain, only where
the module it names is one the project has.

---

## MG14. Event names

**Impact: Medium · Complexity: Medium** (depends on X23)

```php
$this->eventManager->dispatch('acme_cart_checked_out', ['cart' => $cart]);
```

```xml
<event name="acme_cart_checked_out">
    <observer name="acme_notify" instance="Acme\Shop\Observer\Notify"/>
</event>
```

`events.xml` (global or per area) attaches observers to an event name.
Complete, navigate, and find references for event names between
`dispatch()` and `events.xml`, and from an observer to the places that
dispatch its event. Never report an event name nothing observes: an event
is dispatched for observers that may not exist yet. Report an observer
whose `instance` does not implement `ObserverInterface`. The keys
`dispatch()` passes are what `$observer->getData()` and
`$observer->getEvent()->getCart()` return in the observer; typing those
from the dispatch sites is worth a follow-up item once this ships.

---

## MG15. Configuration paths

**Impact: Medium · Complexity: Medium** (depends on X23)

```php
$this->scopeConfig->getValue('acme_shop/checkout/limit', ScopeInterface::SCOPE_STORE);
$this->scopeConfig->isSetFlag('acme_shop/checkout/enabled');
```

A configuration path is `section/group/field`: an admin field in
`etc/adminhtml/system.xml` (where groups nest, so a path can be longer)
and a default in `etc/config.xml`. Complete, navigate to both, and find
references for paths in `getValue()` and `isSetFlag()` of
`ScopeConfigInterface`, and in the constants that hold them. Hover shows
the field's label and the default. A path may be read with neither a
field nor a default, so an unknown one is not reported.

---

## MG16. Routes and URL paths

**Impact: Medium · Complexity: Medium** (depends on X23)

```php
$this->getUrl('acme/cart/add', ['id' => $id]);
$resultRedirect->setPath('checkout/cart');
```

A URL path is `frontName/controller/action`, where `etc/<area>/routes.xml`
maps the front name to modules, and the action is the class
`Vendor\Module\Controller\[Adminhtml\]Controller\Action`. A missing part
is `index`, and an underscore in the controller part is a folder
(`product_view` is `Product\View`). Complete paths from each route's
controller classes, navigate to the action class, and find references
from it. A `*` stands for the current request's part and names nothing.
Routers that match without `routes.xml` (CMS pages, URL rewrites) mean an
unknown path is not reported.

---

## MG17. Methods and classes Magento's XML names

**Impact: Medium · Complexity: Medium** (depends on X23)

```xml
<job name="acme_cleanup" instance="Acme\Shop\Cron\Cleanup" method="execute"/>
<route url="/V1/acme/carts/:id" method="GET">
    <service class="Acme\Shop\Api\CartRepositoryInterface" method="getById"/>
</route>
```

`crontab.xml`, `webapi.xml`, `communication.xml`, and the queue files name
a method in its own attribute beside the class. The class already
navigates; the method does not, and neither renames nor appears in Find
References. Read the pair as one member reference. GraphQL schemas
(`etc/schema.graphqls`) name resolvers as `@resolver(class: "…")` with
the backslashes doubled; read those the same way and write them back
doubled on rename.

Report a class an XML file names that nothing declares, Magento does not
generate ([MG4](#mg4-generated-classes)), and no virtual type names, where
its namespace belongs to a module the project has. Phoxite found a dozen
such names in core's own `di.xml` files, all real.

---

## MG18. Layout arguments and view models

**Impact: Medium · Complexity: Medium** (depends on MG9)

```xml
<block class="Magento\Framework\View\Element\Template" name="acme.cart" template="Acme_Shop::cart.phtml">
    <arguments>
        <argument name="view_model" xsi:type="object">Acme\Shop\ViewModel\Cart</argument>
    </arguments>
</block>
```

```php
$cart = $block->getViewModel();    // or $block->getData('view_model')
```

A layout's `<arguments>` become the block's data. Type `getData('name')`
and the matching magic getter ([MG3](#mg3-data-object-magic-methods)) on
`$block` in a template by the `xsi:type` the layouts give that argument
for the template's blocks (`object` is the class, `string`, `boolean`, and
`number` their scalars, `array` an array), a union when they differ.
Complete the argument names after `getData('`.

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

## MG19. Layout handles and block names

**Impact: Medium · Complexity: Medium-High** (depends on MG9)

```php
$layout->getBlock('checkout.cart.totals');
$block->getChildHtml('totals');
$resultPage->addHandle('acme_cart_compact');
```

A layout file is a handle, and declares blocks and containers by name,
each child by its alias in its parent (`as`). Type what `getBlock()` and
`getChildBlock()` return by the class the layouts give that name (a union
when several do), as [MG9](#mg9-block-typed-by-the-layout) types `$block`:
core's baseline reports 186 members as missing on the `BlockInterface`
they return today (`$layout->getBlock('page.title')->setPageTitle()`). Complete, navigate, and find
references for block names in `getBlock()`, `getChildBlock()`, and
`getChildHtml()` (which take an alias), handles in `addHandle()`, and both
in layout XML (`referenceBlock`, `referenceContainer`, `<move>`, `before`,
`after`, `<update handle>`). Rename a block name across them. A
`referenceBlock` to a block nothing declares is common and harmless (a
theme removing an optional block), so it is not reported.

---

## MG20. Module names

**Impact: Low-Medium · Complexity: Low** (depends on MG2)

```php
$this->moduleManager->isEnabled('Acme_Shop');
```

```xml
<module name="Acme_Shop">
    <sequence><module name="Magento_Checkout"/></sequence>
</module>
```

Complete and navigate module names to their `registration.php` in
`isEnabled()`, `getDir()`, `getModuleDir()`, a `module.xml`'s
`<sequence>`, and the module part of a template name or ACL resource.
Report a name the project lacks only where it has another module of the
same vendor: a module of a vendor that is not installed is not known to
be wrong.

---

## MG21. ACL resources

**Impact: Low-Medium · Complexity: Low-Medium** (depends on X23)

```php
const ADMIN_RESOURCE = 'Acme_Shop::carts';
$this->authorization->isAllowed('Acme_Shop::carts_delete');
```

`etc/acl.xml` declares the admin resources. Complete, navigate, and find
references for resources in `isAllowed()`, a backend action's
`ADMIN_RESOURCE` constant, and the `resource` attributes of `system.xml`,
`menu.xml`, and `webapi.xml`. Hover shows the title. Report a resource
`acl.xml` lacks where some `acl.xml` declares a resource of that module.

---

## MG22. Database tables and columns

**Impact: Low-Medium · Complexity: Medium** (depends on X23)

```php
protected function _construct() {
    $this->_init('acme_cart', 'cart_id');
}
$connection->select()->from($this->getTable('acme_cart'));
```

`etc/db_schema.xml` declares tables and their columns. Complete and
navigate table names in `getTable()`, `getTableName()`, and a resource
model's `_init()`, and the column `_init()` takes second. A table may come
from an install script rather than `db_schema.xml`, so an unknown name is
not reported.

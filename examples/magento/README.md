# Magento Demo Project for PHPantom LSP

A standalone editor playground for PHPantom on Magento 2.4. It is a
`magento/project-community-edition` store with one module, `Acme_Shop`
under `app/code/Acme/Shop`, and one theme, `Acme/luma_child` under
`app/design/frontend/Acme/luma_child`. The module declares a model with a
resource model and a collection, a repository behind a service contract, a
factory and a proxy it injects without declaring them, extension
attributes, preferences, a virtual type, a plugin, an observer, a cron
job, a web API route, frontend and admin controllers with their routes,
ACL resources, configuration fields, layouts with blocks, a view model, a
handle one loads, static files, an email template, a template the theme
overrides, and an integration test with its data fixtures, the way a real
Magento module declares them.

Run `composer install` here first. It installs Magento from
[Mage-OS's mirror](https://mirror.mage-os.org/) of Magento's packages,
which needs no Marketplace keys, and deploys the rest of the application
(`bin/magento`, `app/etc`, `pub/`) into this folder. Everything apart from
the module, the theme, and the files beside this README is git-ignored.

## What to try

- Class names in the module's XML navigate, core's included. In
  `app/code/Acme/Shop/etc/di.xml`, go to the definition of
  `Acme\Shop\Model\CartRepository`, or of `Magento\Framework\Logger\Monolog`
  in the virtual type. The observer in `etc/events.xml` and the block and
  view model in `view/frontend/layout/acme_cart_index.xml` do the same.
- Core's classes type what the module injects. In
  `app/code/Acme/Shop/Model/CartRepository.php`, hover `load()` in
  `$this->resource->load()`, which the resource model inherits from core's
  `AbstractDb`. In `Model/Config.php`, complete after
  `$this->scopeConfig->`. In `Plugin/CartLimit.php`, go to the definition
  of `getItemsCount()`, which lands in core's `Quote`.
- Core's docblocks that are looser than the call are corrected. In
  `app/code/Acme/Shop/Model/ResourceModel/Cart.php`, hover `$select`: the
  chain keeps Magento's `Select`, though core declares `from()` and
  `where()` to return the `Zend_Db_Select` it extends. In
  `Controller/Cart/Checkout.php`, the message manager takes the `Phrase`
  that `__()` returns, where core's docblock says `string`.
- The classes Magento generates are known before `generated/` holds
  them. In `app/code/Acme/Shop/Model/CartRepository.php`, hover `create()`
  on the `CartFactory`, which returns a `Cart`, or go to the definition of
  `CartFactory`, which lands in `Cart`. In `Model/Checkout.php`, complete
  after `$this->customerSession->`, a `Session\Proxy`.
- The object manager returns the class it is asked for. In
  `app/code/Acme/Shop/Model/Checkout.php`, hover `$logger` where the
  constructor fetches the `Logger` virtual type with
  `ObjectManager::getInstance()->get()`: it is core's `Monolog`, the class
  `etc/di.xml` makes the virtual type of. Go to the definition of `Logger`,
  which lands in `etc/di.xml`. Find References on it, there or here, lists
  every place that names it, as `::class` or as a string the object manager
  is given, and a rename renames them all. In `Controller/Adminhtml/Cart/Index.php`,
  hover `$page`: the result factory gives the backend's `Page`, which the
  admin area builds for `TYPE_PAGE`, so `setActiveMenu()` is known.
- Data objects and sessions answer the methods their `__call` answers. In
  `app/code/Acme/Shop/Model/Checkout.php`, complete after
  `setAcmeLastCartId($cartId)->`: a setter returns the session, so its
  methods are offered, and `hasAcmeLastCartId()` is a `bool`. A method
  whose name starts with none of `get`, `set`, `uns`, and `has` throws, and
  is reported.
- Extension attributes have the accessors Magento generates for them. In
  `app/code/Acme/Shop/Model/Checkout.php`, complete after `$extension->`,
  which offers the getter and the setter of each attribute
  `etc/extension_attributes.xml` adds to `CartInterface`, hover
  `getGiftNote()`, or go to its definition, which lands on the attribute in
  `etc/extension_attributes.xml`. Find References on the attribute's code
  there lists the getter and the setter. A getter no module declares is
  reported.
- `di.xml` says which class runs. In `app/code/Acme/Shop/Model/Checkout.php`,
  hover `CartRepositoryInterface`, which names the class its preference
  gives, or go to its implementation. In `Controller/Cart/Checkout.php`,
  hover `getPostValue()`, which `RequestInterface` lacks: it is the method
  of core's `Request\Http`, the class `app/etc/di.xml` prefers for the
  interface, and its definition is where `Http` inherits it from. In
  `etc/di.xml`, go to the definition
  of an argument's name (`logger`), which lands on the constructor
  parameter it fills, complete inside `name=""`, or rename the parameter in
  PHP and see the argument follow. An argument the constructor does not
  take is reported. The virtual type's `name` is the constant
  `Config::LOG_CHANNEL`: hover it, which shows its value, go to its
  definition, or complete after the `::`. A constant the class lacks is
  reported.
- Plugins lead to the methods they intercept. In
  `app/code/Acme/Shop/Plugin/CartLimit.php`, go to the definition of
  `beforeAddProduct`, which lands on core's `Quote::addProduct()`, where
  Find References and the lens above the method list the plugin method. A plugin method whose type has no such method, one Magento
  cannot intercept, and parameters that cannot take what Magento passes
  are reported.
- Event names link a `dispatch()` to the observers of the event. In
  `app/code/Acme/Shop/Model/Checkout.php`, hover `acme_cart_checked_out`,
  which lists the observers, go to its definition, which lands in
  `etc/events.xml`, or complete inside the quotes, which offers the events
  core's modules observe too. In `etc/events.xml`, go to the definition of
  the event name, which lands back on the `dispatch()`, and the lens above
  `Observer/Notify.php`'s class does the same. Rename the event in either
  place and the other follows. An observer that does not implement
  `ObserverInterface` is reported, and so is an observer or a plugin
  disabled by a name no module gives one: misspell `wishlist`, the core
  observer `etc/events.xml` turns off.
- A plugin is known by its name on its type, and an observer by its name on
  its event. In `app/code/Acme/Shop/etc/events.xml`, go to the definition
  of `wishlist`, which lands on the observer `Magento_Wishlist` declares,
  and Find References on it lists both. A plugin or an observer that gives
  another class under a name another module, or the same file, already
  uses replaces it, and is reported: rename the event to
  `sales_quote_save_after` and the observer to `set_checkout_quote_id`. A
  plugin on a class Magento generates no interceptor for, a final class or
  one that implements `NoninterceptableInterface`, is reported where it is
  registered.
- A method named beside its class in the module's XML is a reference to
  it. In `app/code/Acme/Shop/etc/crontab.xml`, go to the definition of
  `execute`, which lands in `Cron/PurgeCarts.php`, where Find References
  lists the job and a rename of the method renames the attribute too. In
  `etc/webapi.xml`, `getById` lands on the repository interface, where the
  lens above `getById()` shows the route and leads back to it. The
  method attribute completes the class's public methods, and a method the
  class lacks, or has but not public, is reported: make `execute()` in
  `Cron/PurgeCarts.php` protected, and the quick fix on the job makes it
  public again. Magento builds a route's
  input and output from docblocks, so a method a route reaches that it
  cannot describe is reported, in the service or in a data interface the
  service takes or returns, at the method and at the route: in
  `Api/CartRepositoryInterface.php`, delete the `@return` line of
  `getById()`, and the quick fix writes it back from the native type. A
  class the module's XML
  names in the namespace of a module the project has that is not there is
  reported. Every place the module's XML names a class completes it: in
  `etc/events.xml`, delete the end of the observer's `instance` and complete
  inside the quotes, which offers the classes and namespaces below what is
  left. In `etc/di.xml` the virtual types come with them. The module's
  other `etc` files do the same: in `etc/cache.xml`, go to the definition
  of the cache type's `instance`, or rename `CartType` in
  `Model/Cache/CartType.php` and see it follow.
- Template names lead to every version of the template. In
  `app/code/Acme/Shop/Block/Cart.php`, go to the definition of
  `'cart.phtml'` in `$_template`, which lands in the module's template and
  the theme's override, find its references, which list the layout too, or
  complete inside the quotes. The `template` in
  `view/frontend/layout/acme_cart_index.xml` does the same. Rename it and
  the layout's `template` follows, and the module's file and the theme's
  move with it. A template with no file in a module the project has is
  reported.
- A template can be overridden in a theme. Open core's
  `vendor/magento/module-theme/view/frontend/templates/html/title.phtml`
  and run the "Override in theme 'frontend/Acme/luma_child'" code action,
  which copies it to `Magento_Theme/templates/html/title.phtml` in the
  theme. The same action is offered on a template name the theme has no
  version of yet.
- A layout can be extended or overridden in a theme. Open
  `app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml` and run the
  "Extend layout in theme 'frontend/Acme/luma_child'" code action, which
  writes an empty `Acme_Shop/layout/acme_cart_index.xml` in the theme for
  Magento to merge with the module's, or "Override layout in theme
  'frontend/Acme/luma_child'", which copies the file to
  `Acme_Shop/layout/override/base/` to be loaded instead.
- A plugin or an observer is a code action away. In
  `app/code/Acme/Shop/Model/Checkout.php`, run "Create around plugin for
  CartRepositoryInterface::save()" on `save`, which writes
  `Plugin/CartRepositorySavePlugin.php` with the parameters Magento passes
  and registers it in `etc/di.xml`. On the event name in `dispatch()`,
  "Create observer for acme_cart_checked_out" writes an observer in
  `Observer/` and attaches it in `etc/events.xml`. In a file under
  `vendor/`, such as core's own `dispatch()` of an event, each action is
  offered once for each of the store's modules.
- A layout block gets a view model with a code action. In
  `app/code/Acme/Shop/view/frontend/layout/acme_cart_notes.xml`, run "Add
  view model to block 'acme.cart.note'" on the block's tag, which writes
  `ViewModel/AcmeCartNote.php` and gives it to the block as its
  `view_model` argument, which the template's `getViewModel()` returns.
- A class or an interface can be replaced with a preference. In
  `app/code/Acme/Shop/Model/Checkout.php`, run "Create preference for
  Session" on `Session` in the imports, which writes
  `Model/Session.php` extending core's session and registers it with a
  `<preference>` in `etc/di.xml`. On an interface the new class implements
  it, with its methods. When a module Magento loads later declares the
  preference in effect, it is added to the module's `<sequence>` in
  `etc/module.xml`. The action is offered on class names in `di.xml` too.
- A constructor parameter can be given its value in `di.xml`. In
  `app/code/Acme/Shop/Model/Checkout.php`, run "Give $eventManager through
  di.xml" on `$eventManager`, which writes an `<argument>` of `xsi:type`
  `object` naming `ManagerInterface` in a `<type>` for `Checkout` in
  `etc/di.xml`, ready to point at another class. A scalar parameter gets
  `string`, `number`, `boolean` or `array` with its default, and a default
  naming a class constant gets `const`.
- A service method gets a web API route, and a class a service interface,
  with a code action. In `app/code/Acme/Shop/Api/CartRepositoryInterface.php`,
  run "Add web API route for CartRepositoryInterface::save()" on `save`,
  which writes a `POST` route for it in `etc/webapi.xml`, its URL made of
  the module's, the interface's and the method's names and guarded by the
  module's first ACL resource, all for you to edit, and adds the `@return`
  Magento needs to the method's docblock. In `Model/Config.php`, run
  "Create service interface for Config" on the class name, which writes
  `Api/ConfigInterface.php` with its public methods and their docblocks,
  makes `Config` implement it, and registers `Config` as its preference in
  `etc/di.xml`.
- Configuration paths lead to their admin field and their default. In
  `app/code/Acme/Shop/Model/Config.php`, hover `acme_shop/checkout/limit`
  in `getValue()`, which shows the field's label and its default, go to its
  definition, which lands in `etc/adminhtml/system.xml` and
  `etc/config.xml`, or complete inside the quotes, which offers core's
  paths too. The `XML_PATH_*` constants do the same, and Find References on
  a field in `system.xml` lists them. In `etc/adminhtml/system.xml`, complete
  a `<section>`, `<group>`, or `<field>` `id`, which offers the ones the
  `system.xml` files declare at that depth, core's included, and in
  `etc/config.xml` complete an element name under `<default>`, which offers
  the next part of a path.
- URL paths lead to the action their route reaches. In
  `app/code/Acme/Shop/Block/Cart.php`, go to the definition of
  `acme/cart/checkout` in `getUrl()`, which lands on
  `Controller/Cart/Checkout.php`, hover it, or complete inside the quotes,
  which offers core's paths too. A `setPath()` on a redirect does the same,
  and Find References on an action class lists the paths that reach it.
  The `action` of the menu item in `etc/adminhtml/menu.xml` leads to the
  admin action, and the `checkout_url` argument in
  `view/frontend/layout/acme_cart_index.xml` to the storefront's.
- Admin menu items lead to the `<add>` that declares them. In
  `app/code/Acme/Shop/etc/adminhtml/menu.xml`, go to the definition of
  `sales` in `parent`, which lands in core's `Magento_Sales` module in
  `vendor/`, hover the item's own id, which shows its path through the
  menu, or complete inside the quotes of `parent`, which offers core's
  items. Find References on an item lists every `menu.xml` that names it.
- Module names lead to the `registration.php` that registers the module.
  In `app/code/Acme/Shop/Model/Config.php`, go to the definition of
  `Magento_Catalog` in `isEnabled()`, which lands in core's module in
  `vendor/`, hover it, which shows its folder, or complete inside the
  quotes. The module names in `etc/module.xml` do the same, and so does
  `Acme_Shop` in the template name `Acme_Shop::cart.phtml` in
  `view/frontend/layout/acme_cart_index.xml`.
  A module the project lacks is reported where Magento needs it to be
  there, such as `getDir()`, when the project has another module of the
  same vendor.
- Configuration Magento accepts and then misbehaves on is reported: an
  `etc/module.xml` that names its module differently from its
  `registration.php`, a block with `cacheable="false"` in a storefront
  `default.xml` layout, which turns the full page cache off for every page,
  and a GraphQL `@resolver` class that implements none of Magento's
  resolver interfaces.
- ACL resources lead to the `acl.xml` that declares them. In
  `app/code/Acme/Shop/Controller/Adminhtml/Cart/Index.php`, go to the
  definition of `carts` in `ADMIN_RESOURCE` or of `carts_delete` in
  `isAllowed()`, which land in `etc/acl.xml`, hover them, which shows their
  titles, or complete inside the quotes, which offers core's resources too.
  The resources `etc/webapi.xml` and `etc/adminhtml/system.xml` name do the
  same, and Find References on a resource in `etc/acl.xml` lists them.
  Rename `carts` and every one of them follows. A resource of a module
  whose `acl.xml` lacks it is reported.
- Database tables and columns lead to the `db_schema.xml` that declares
  them. In `app/code/Acme/Shop/Model/ResourceModel/Cart.php`, go to the
  definition of `acme_cart` or `cart_id` in `_init()`, which land in
  `etc/db_schema.xml`, hover them, which shows the table's columns and the
  column's type, or complete inside the quotes. `getTable('quote')` leads
  to core's table in `vendor/`, and Find References on a table in
  `etc/db_schema.xml` lists the PHP that names it. In `etc/db_schema.xml`,
  the foreign key's `referenceTable` completes the tables and its
  `referenceColumn` the columns of `customer_entity`.
- UI component names lead to the component's files. In
  `app/code/Acme/Shop/view/adminhtml/layout/acme_shop_cart_index.xml`, go
  to the definition of `acme_cart_listing`, which lands in
  `view/adminhtml/ui_component/acme_cart_listing.xml`, hover it, or
  complete inside the quotes, which offers core's components too. Find
  References anywhere in the component's file lists the layouts that place
  it. A name no module has a file for is reported.
- Static files and email templates lead to every version of their file. In
  `app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml`, go to the
  definition of `Acme_Shop::js/cart.js` in the `<head>`, which lands in the
  theme's version and the module's `view/frontend/web/js/cart.js`, or of
  `Acme_Shop::css/cart.css`, which lands in the `cart.less` Magento compiles
  it from. Complete inside the quotes, a folder at a time. In
  `etc/email_templates.xml`, go to the definition of `cart_reminder.html`,
  which lands in `view/frontend/email/cart_reminder.html`, or complete
  inside its quotes. A file neither the module nor a theme has is
  reported.
- Integration test data fixtures lead to their file or method. In
  `app/code/Acme/Shop/Test/Integration/CartRepositoryTest.php`, go to the
  definition of `Magento/Catalog/_files/product_simple.php`, which lands in
  core's fixture below `dev/tests/integration/testsuite`, of
  `Test/Integration/_files/cart.php`, the module's own, or of `closeCarts`,
  a method of the test. Hover a file's path, or delete its end and complete
  it again, a folder at a time. Find References on a path lists every test
  that names it. A file the module or the test suite lacks is reported.
- Block names, aliases, and layout handles lead to the layouts that
  declare them. In `app/code/Acme/Shop/Controller/Cart/Index.php`, hover
  `$heading`: `getBlock('page.main.title')` returns core's `Title` block,
  the class Magento_Theme's `default.xml` gives the name, so
  `setPageTitle()` is known. Go to the definition of `'page.main.title'`,
  which lands there, or complete inside the quotes. In `Block/Cart.php`,
  hover `$note`, the `Text` block `view/frontend/layout/acme_cart_notes.xml`
  gives the cart as its `note` child, and go to the definition of `'note'`.
  In `view/frontend/layout/acme_cart_index.xml`, go to the definition of the
  `acme_cart_notes` handle or the `content` container, or rename
  `acme.cart` and see the reference in `acme_cart_notes.xml` follow.
- The methods a layout calls lead to their PHP. In
  `view/frontend/layout/acme_cart_notes.xml`, go to the definition of
  `setHeading` in the `<action>`, which lands in `Block/Cart.php`, the class
  `acme_cart_index.xml` gives `acme.cart`, or complete inside its quotes. Go
  to the definition of `getHeading` in the `helper` argument, which lands in
  `Model/Config.php`. Find References on either method lists the layout,
  and renaming it renames it there. A method Magento cannot call is
  reported, unless the block stores it as data.
- Templates know the variables Magento's template engine hands them. In
  `app/code/Acme/Shop/view/frontend/templates/cart.phtml`, complete after
  `$escaper->` or `$secureRenderer->`, which no `@var` tag declares. Hover
  `getTitle()`: `$block` is the `Block\Cart` the layout renders the
  template with, and the theme's version of the template gets the same
  block. Templates are checked like any other PHP file.
- The arguments a layout gives a block type its data. In the same
  template, hover `$viewModel`, which `getViewModel()` reads as the
  `CartSummary` the layout gives the block as `view_model`, or complete
  inside the quotes of `$block->getData('')`, which offers the arguments.
- A `@var` tag in a plain comment types its variable as one in a docblock
  does, as Magento writes it throughout its templates and models. In
  `Cron/PurgeCarts.php`, hover `$cart`, which the collection's iterator
  says nothing of and `/* @var $cart \Acme\Shop\Model\Cart */` types as the
  `Cart` the collection holds.

## Not yet supported

Magento support is tracked in `docs/todo/magento.md`. None of the gaps
left there shows in this module: `phpantom_lsp analyze --project-root
examples/magento --no-colour examples/magento/app
examples/magento/assertions.php` reports nothing, the templates included.
(Analysing the whole folder also checks `setup/`, Magento's installer,
which Composer deploys beside the module.)

## Runtime assertions

`php assertions.php` checks the module's declarations against Magento
itself, without a database. It reads the module's XML with Magento's own
converters, generates the factory, proxy, and extension attribute classes
with Magento's own code generators, and checks with reflection that every
name the module declares and every claim its comments make holds.

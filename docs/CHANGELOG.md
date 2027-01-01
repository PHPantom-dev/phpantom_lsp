# Changelog

All notable changes to PHPantom will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

#### Command line

- **`fix` can apply PHPStan's findings.** `phpantom_lsp fix --with-phpstan` runs PHPStan once and fixes what it reports. Its rules remove a type a function never returns from its return type and its `@return` tag (`phpstan.return.unusedType`), and remove the private properties, methods and constants PHPStan reports unused (`phpstan.property.unused`, `phpstan.method.unused`, `phpstan.classConstant.unused`).
- **See what every reference resolves to.** `phpantom_lsp analyze --resolutions` lists each class, function and member reference in the project with the declaration it resolves to, and prints how many member accesses resolve. Diffing the output of two versions shows which references a change sends somewhere else or stops resolving, even when no diagnostic changes.

#### Editing and navigation

- **Remove a parameter.** A parameter the body never reads can be removed from its function or method, from every override and implementation, and from every call, along with its `@param` tag. It is the quick fix of the unused-parameter diagnostic, and is also offered on the argument a call passes. A call that cannot be updated, such as one that unpacks its arguments, is left alone and counted.
- **Inline a call.** A call of a function or method can be replaced with its body, the arguments taking the parameters' places and `$this` becoming the receiver. On the declaration, or a call, every call can be inlined at once and the declaration removed. It is not offered where the result would behave differently, such as for a method a subclass overrides or a recursive one.
- **Pull a method up.** A method can be moved to its parent class, docblock and attributes included, with the imports it needs added there. A sibling class with an identical copy of the method loses its copy. It is not offered when the method needs other members of its class moved along with it.
- **Completion offers the values the expected type allows.** An argument typed with an enum lists the enum's cases first, importing the enum when the file needs it, and a literal union lists its values. A new `match` arm offers the cases or values no arm covers yet, and `Book::$` offers only static properties.
- **Functions the file already calls complete first.** A function the current file already calls is offered above other functions matching what you typed, so it stays in a long list that would otherwise be cut short alphabetically.
- **Array keys complete on any expression.** The keys of an array shape are now offered when indexing a call, a property or another array element directly, such as `getConfig()['` or `$this->options['`, not only on a variable. Reported by @ging-dev.
- **Copy Reference.** The `phpantom.symbolReference` command, given a document URI and a cursor position, returns the fully qualified reference of the symbol there the way PhpStorm's Copy Reference writes it, such as `\App\User::save()` or `\App\User::$name`. On a usage it names the declaration the usage resolves to, so `$admin->save()` gives the class that declares `save()`. In VS Code it is "PHPantom: Copy Reference". Contributed by @tim-bezhashvyly.
- **Moving a file moves its class.** Renaming or moving a PHP file in the editor's file tree updates the class it declares to the namespace and name its new path gives it, and every reference to it. Renaming or moving a directory does the same for its namespace. This needs an editor that sends file renames to the language server, such as VS Code.
- **Remove members PHPStan reports unused.** A private property, method or constant PHPStan reports as unused can be removed with a quick fix, docblock and attributes included.
- **Function names in callable strings.** A function named in a string that PHP calls, such as `array_map('App\format_price', $prices)`, `usort($rows, 'by_name')` or WordPress's `add_action('init', 'my_boot')` and `'permission_callback' => 'my_boot'`, now goes to the function, is listed among its references, follows a rename, and is reported when no such function exists. The name `is_callable('my_boot')` asks about does the same, without being reported. A string passed where a parameter takes a callable completes the function names, and after `Class::` the class's static methods. An array callable whose object is a `new` expression completes its methods too.
- **Find References on code a package declares.** A class, function, constant or member declared in a Composer package now finds its uses inside that package and in every installed package built on it, including their XML and YAML configuration, not only the project's. This makes reading a Sylius or Magento module from `vendor/` work as it does for project code.
- **`@link` tags that name code.** A class, member or function named in a `@link` tag, such as `{@link Order::total()}`, now goes to its declaration, shows up in its references, is renamed with it and counts as a use of its import, as in a `@see` tag. A hover links to the declaration. An address is left alone. Contributed by @whallysson.
- **Magic method stubs complete in a class body.** Typing `__` in a class or trait body, or `function __` after the `function` keyword, offers PHP's built-in magic methods such as `__construct`, `__get` and `__toString` as snippets with their full signatures, leaving out any the class already declares. One a parent class declares keeps the parent's parameters. Contributed by @Savilka.

#### Type inference

- **Functions that only check a type narrow their argument.** Calling a function, method or closure whose whole body is one type check, such as `return $value instanceof User;`, now narrows the variable passed to it as the check itself would, with no `@phpstan-assert-if-true` tag needed. `array_filter()` reads such a callable the same way. Reported by @davidmcguiredesign.
- **`@var` in a plain comment.** An inline `@var` written in a `/* */` comment, such as `/* @var $item \Magento\Wishlist\Model\Item */` in a Magento template or `/* @var $this yii\web\View */` in a Yii view, now types its variable as a `/** */` docblock does, and the class it names navigates and keeps its import in use. Only a comment that is that one tag counts, so one that mentions `@var` in its text is left alone.
- **`class_alias()` names.** A name that `class_alias()` gives a class now reads as that class: the name itself completes where a class name of that kind is expected, its members complete, hover and go-to-definition show the class, it and a class that extends or implements it are accepted where the class is expected, and it is no longer reported as an unknown class. Find References on a class or its constructor includes the uses of its aliases. A class that extends or implements another by an alias counts as its subclass in Go to Implementation and Find References. Legacy code that keeps its old class names alive this way, such as Moodle, benefits most.
- **Globals at the top level of a file.** A file's top level now reads a global the project's `@global` tags document, such as `$OUTPUT` after a Moodle script includes `config.php`, with the type the tags give it until the file assigns it. A `@var` above the read still wins.
- **Globals typed from what they are assigned.** A global no `@global` tag documents now takes the type the project assigns it, at the top level of a file or in a function that imports it with `global`, such as Moodle's `$CFG` and `$DB`. A tag still wins where there is one.
- **Loosely declared properties typed from what their class assigns.** A property declared as `object`, `mixed`, a union of those, or with no type at all now also reads as the classes its class and its parents assign to it in their methods, as each method sees the value it assigns. Every WooCommerce email's `$object` now reads as the order its `trigger()` stores there, so members complete on it in the email's other methods and in its templates. A property declared with a class keeps its declared type.
- **`@phpstan-assert` on property hooks.** Reading a hooked property in a condition now narrows what its `get` hook's `@phpstan-assert-if-true` and `@phpstan-assert-if-false` tags name, as calling an asserting method does. The tags can sit above the hook or above the property, including on an interface's property.
- **Generic type aliases.** A `@phpstan-type` or `@psalm-type` alias can take parameters, such as `@phpstan-type Pair<A, B = A> array{A, B}`, and `Pair<int, string>` stands for the alias with the arguments in their place, a missing one taking its default. This works for imported aliases too, and with a method's own template as an argument. The classes named in such an alias can be navigated to, and one that does not exist is reported.

#### Testing

- **Codeception test metadata is navigable.** Ctrl+Click the method named in a Cest's `#[Before]`, `#[After]`, `#[Prepare]`, `#[DataProvider]` or `#[Depends]`, or in the `@before`, `@after` and `@prepare` annotations, to jump to it, including a provider or test of another class written `'Fixtures::rows'` or `SignupCest::class . ':signUp'`. Renaming the method updates these references, and a name that matches no method is reported. Reported by @Hamid-Alizadeh.

#### Blade templates

- **Flux and Filament components.** Flux's `<flux:button>` tags complete, offer the attributes the component declares, jump to its template in the package, and are reported when no component has the name. Components a package registers by directory, such as Flux's, now work under their `<x-prefix::…>` spelling too.
- **Livewire components beyond the class.** Single-file and multi-file components, and Volt's, complete after `<livewire:` and jump to their file. The component named in `Route::livewire()` and `Volt::route()` completes, navigates, and is reported when nothing has the name. In a component's view, `wire:model` completes the component's public properties and `wire:click` and the other event listeners its public methods, each jumps to the member, and a name the component does not declare is reported.
- **Component attributes, slots and directives navigate.** An attribute on a component tag jumps to the constructor parameter or `@props` entry it fills and hovers with it, a tag (opening or closing) hovers with its class, view and attributes, and a named slot completes and jumps to where the component reads it. `<x-dynamic-component component="…">`, `@includeWhen` and `@includeUnless` reach their target, `@aware` completes the props of the components around it, a custom directive jumps to its registration, and a quick fix adds an attribute the component does not declare to its `@props` or constructor.
- **View-based Livewire components read their own class.** A Livewire 4 or Volt component written with `new class`, at the top of its template or in the PHP file beside its view, renders the view with that class as `$this` and its public properties as variables, so they resolve, complete and hover instead of being reported undefined. The `wire:` checks and completions apply to it, and a `<livewire:…>` tag naming it offers its properties as attributes.
- **Filament pages and widgets back their views.** The template a page's or widget's `$view` property names renders with the class as `$this` and its public properties as variables, so they resolve, complete and hover instead of being reported undefined. The view name itself completes, jumps to the template, and is reported when no template has it.

#### Laravel

- **Service providers of application modules.** `[laravel.modules] paths = ["modules/*"]` in `.phpantom.toml` names the module directories of a modular application. The config, views, translations, bindings and macros their service providers register are then known, even when the application registers the providers in a loop. Contributed by @saeedhosseiinii.
- **Config keys on the repository from the container.** Keys in `$this->app['config']->get('app.name')`, `app('config')` and `$app->make('config')` complete, navigate, and are reported when unknown, and a key such a call sets counts as declared. Contributed by @saeedhosseiinii.
- **Service providers that keep their namespace in a property.** `$this->mergeConfigFrom($path, $this->name)`, `loadViewsFrom()` and `loadTranslationsFrom()` now register under the string the property or constant holds. Contributed by @saeedhosseiinii.
- **Translation keys in `Lang::string()`.** Complete a key, hover over it to read the translation or jump to its definition, just as in `Lang::get()`. PHPantom also suggests locales and replacement keys and flags missing translations. Contributed by @lleviathe.
- **Laravel queue names.** `onQueue()` completes the queue names the project already uses, and go-to-definition and find references connect every call that selects the same queue. Contributed by @shuvroroy.
- **Eloquent query diagnostics.** PHPantom flags misspelled column and relation names in queries, including individual segments of nested relationship paths. Contributed by @shuvroroy.
- **Inertia page props and asset paths.** Render calls complete prop keys declared by Vue, React, and Svelte pages. Asset paths on injected URL generators complete, navigate to the public file, and report missing files. Contributed by @shuvroroy.
- **Mass assignment on totally guarded models.** PHPantom warns when a call such as `Post::create($attributes)` can throw `MassAssignmentException` because the model uses Eloquent's default guards. Contributed by @shuvroroy.
- **A notice when laravel-ide-helper is installed.** PHPantom understands Laravel without it, and the types ide-helper writes into model docblocks are read like any other PHPDoc, wrong ones included. When `composer.json` lists it, PHPantom says so once at startup. `[laravel] ide-helper-notice = false` hides the notice.
- **An `@method` tag that widens the method it redeclares is reported.** The `query()`, `newQuery()` and `newModelQuery()` tags laravel-ide-helper writes on every model, and its `withTrashed()` and `onlyTrashed()` tags, say the call can return the model itself, which breaks typed callbacks such as `->each(fn (User $user) => ...)`. A quick fix removes the tag when the inherited declaration already says everything it does, and `phpantom_lsp fix --rule incompatible_method_tag` removes them across a project. A hand-written tag that widens an inherited method is reported the same way.
- **Service providers of a package opened on its own.** In a Laravel package's own repository, the providers its `composer.json` declares under `extra.laravel.providers` and the ones its `testbench.yaml` lists are now read, so the view namespaces, config, bindings and macros they register resolve as they do in an application that installs the package.
- **Route names through aliased Laravel facades.** With `use Illuminate\Support\Facades\Route as Routes;`, `Routes::resource('photos', PhotoController::class)` now makes `photos.show` available in completion and go-to-definition without an unknown-route warning. This also works for `Auth::routes()` when `Auth` is aliased. Calls on unrelated classes named `Route` no longer register routes. Contributed by @lleviathe.
- **Route groups on the router variable.** `$router->group(['prefix' => 'admin', 'as' => 'admin.'], …)` now applies its prefixes to the routes inside, as `Route::group()` does. Groups on a router taken from the container, such as `app('router')`, `$this->app['router']` or Lumen's `$app->router`, register their routes too.
- **Complete and navigate to controller methods in Laravel route strings.** In `Route::get('/orders', 'App\Http\Controllers\OrderController@show')`, type after `@` to complete the method or jump to its definition. PHPantom reads the `namespace` of enclosing route groups and reports missing methods. Contributed by @lleviathe.
- **Artisan commands on a `$schedule` instance.** A command name in `$schedule->command('orders:sync')`, in the console kernel or `withSchedule()`, now completes, navigates, hovers, and is reported when unknown, as in `Schedule::command()`. Its parameter array completes too. Reported by @niksteklo34.

#### Symfony

- **Environment variables.** The variable a `%env(…)%` placeholder or `#[Autowire(env: …)]` reads completes, jumps to the line of the dotenv file that declares it, shows its value on hover, and lists its uses across YAML, XML and PHP configuration. Contributed by @shuvroroy. Reported by @emilmolner.
- **Sylius resource services.** The repository, factory, manager and controller Sylius registers for each resource, such as `sylius.repository.promotion` or an application's `app.repository.book`, now resolve, complete, and navigate to the resource's configuration. The repository and factory know the resource's model, so `find()` and `createNew()` return it, and an application's own resource services are no longer reported as unknown.
- **Service arguments, bindings, listener methods and factories navigate.** In Symfony service configuration, go to definition on a named argument or a `_defaults` binding opens the constructor or factory parameter it fills, and on a listener tag's `method` or a factory's method opens that method. Find references on the PHP side lists them. Contributed by @shuvroroy. Reported by @emilmolner.
- **Translation keys from installed bundles.** A key the catalogues of an installed bundle such as Sylius declare now completes, jumps to its entry, and shows its catalogue on hover. A key the project's own catalogues also declare goes to the project's entry.
- **Templates from installed bundles.** A name such as `@SyliusAdmin/dashboard/index.html.twig` now completes and jumps to the template the bundle ships. The project's override under `templates/bundles/` wins, and `@!SyliusAdmin/…` reaches the bundle's own template past it.

#### Doctrine

- **Navigate Doctrine XML fields.** A field or association name in an XML mapping goes to the property it maps and shows its hover, and find references and rename on the property include the mapping. Contributed by @shuvroroy. Reported by @emilmolner.

#### Twig templates

- **Format Twig templates.** Formatting a Twig template indents its lines by the HTML elements and Twig blocks around them and writes the spacing inside its tags the way Twig's coding standards ask for, so `{{post.title | upper}}` becomes `{{ post.title|upper }}`. No line is wrapped or joined. A project that uses twig-cs-fixer gets its templates formatted by that instead, and a `[twig.formatter]` table in `mago.toml` is followed. See [Code Formatting](configuration.md#code-formatting).

#### Magento

- **Magento templates are checked.** In a Magento store, a module, or a project that requires Magento's framework, `.phtml` templates are indexed and analysed as PHP, in the editor and by `analyze`.
- **The classes Magento generates are known.** Factories, proxies, interceptors, search results and extension attribute classes are built from the class each is generated for, so they are no longer unknown classes and a factory's `create()` returns the class it makes. They need no `generated/` folder and stay current as the code changes. Go to definition on one goes to the class it is generated for.
- **Magento templates know the variables they are given.** A module's or theme's template has `$block`, `$this`, `$escaper`, `$secureRenderer` and `$localeFormatter` typed without a `@var` tag.
- **The object manager returns the class it is asked for.** `$objectManager->get(Foo::class)` and `create()` return a `Foo`, as does the unit test helper's `getObject()`, and the result factory's `create(ResultFactory::TYPE_JSON)` returns the result class its constant names.
- **Magento core's loose docblocks are corrected.** A `Select` chain such as `->from()->where()` keeps Magento's `Select`, `createBlock(Renderer::class)` and a template's `helper(Data::class)` return the class they are named, a model's `_getExtensionAttributes()` returns its own extension interface, and a GraphQL resolver's `$context` is the context Magento passes it, whose extension attributes have the store and the customer. The escaper returns a string for a string, and it, the message manager and page titles take the `Phrase` that `__()` returns.
- **Preferences and virtual types from `di.xml`.** Hover on an interface says which class Magento runs for it, and go to implementation lists that class first, the area's own before the global one. A virtual type is not reported as an unknown class, goes to its declaration, completes in `di.xml`, and is the class it is of when the object manager builds it. In an admin controller the result factory and `$this->resultRedirectFactory` give the backend's result classes, so `setActiveMenu()` is known.
- **`$block` is the block the layout renders the template with.** A template's `$block` is the class the layout files give the blocks that render it, a theme's version of the template included, or the class whose own code sets the template. When several blocks render it, `$block` is any of them, and a template many blocks share stays a `Template`. A `@var` tag in the template still wins.
- **Methods an interface lacks come from its preference.** A call to a method a Magento interface does not declare, such as `getPostValue()` on `RequestInterface`, is looked up on the class `di.xml` prefers for it: it completes, shows on hover, goes to its declaration, and its return type carries the chain on. The `subtype-members` setting still reports that the interface does not promise it.
- **Constructor arguments in `di.xml`.** An argument's name goes to the constructor parameter it fills, completes, and shows up in Find References and renames of the parameter. An argument the constructor does not take, and an object value that is neither a class nor a virtual type, are reported.
- **Magento plugins.** Go to definition on a plugin's `before`, `after` or `around` method goes to the method it intercepts, hover on a call lists the plugins that intercept the method, and Find References on a method includes them. A plugin method Magento never calls (no such method, or one it cannot intercept), parameters that cannot take what Magento passes, and a plugin on a class Magento never intercepts (a final class, a proxy, or a virtual type) are reported.
- **Plugin and web API lenses on a class.** A class that plugins are registered on shows a lens to their classes, a plugin class a lens to the types it is registered on, and a class or interface that web API routes serve a lens to the routes.
- **Magento event names.** The event name a `dispatch()` takes completes, goes to every `events.xml` that observes it, core's modules included, and shows its observers on hover. From an `events.xml`, go to definition leads to the places that dispatch the event, and Find References lists both. An observer class has a lens to the places that dispatch its event, and an observer that does not implement `ObserverInterface` is reported.
- **Methods and classes Magento's XML names.** The method a cron job, a web API route or a queue handler names beside its class goes to the method, shows up in its Find References, and follows its rename, also when the class is a virtual type, and GraphQL resolver classes navigate and rename too. A missing class in the namespace of one of the project's modules is reported, and the rest of a module's `etc` files, such as `config.xml` and `indexer.xml`, are checked and complete class names as well.
- **Module, ACL and area declarations are checked.** A module of your own named differently from its folder in `registration.php` or `module.xml`, an `acl.xml` resource with no id or no title, and a configuration file in an `etc/` folder that is no area are reported, and a quick fix names the module after its folder.
- **More module names and layout blocks lead somewhere.** A module named in a `routes.xml` route, a `menu.xml` item or the `modules` list of `app/etc/config.php` goes to its registration, completes, and shows up in Find References. A layout's `<remove name>` goes to the block it removes, like `<referenceBlock>`.
- **Magento template names.** A template a block's `setTemplate()` or `$_template` names, or a layout gives a block, goes to every version of the file, the module's and each theme's, completes, and lists the files on hover. Find References lists every place that names the template. A template with no file is reported, in a module the project has.
- **Magento configuration paths.** A path the scope configuration's `getValue()` or `isSetFlag()` reads, or an `XML_PATH_` constant holds, completes, goes to its admin field in `system.xml` and its defaults in `config.xml`, core's modules included, and shows the field's label and the default on hover. Find References lists every place that reads or declares the path. In `system.xml` a section's, group's, or field's ID completes the ones declared at that depth, and in `config.xml` a default's element names complete the path one part at a time.
- **Magento URL paths.** A path a `getUrl()`, a redirect's `setPath()`, an action's `_redirect()`, an admin menu item, or a layout's URL argument takes goes to the action class its route reaches, core's modules included, completes, and shows the action on hover. Find References on an action class lists the paths that lead to it.
- **Layout arguments type a block's data.** In a template, `$block->getData('view_model')` and `$block->getViewModel()` are the type the layouts give that argument of the blocks that render it, such as the view model's class, so a view model needs no `@var` tag. The argument names complete inside `getData('')`.
- **Magento block names and layout handles.** `$layout->getBlock('page.title')` returns the class the layouts give the block, and `getChildBlock()` the class of the child it names. Block names, the aliases `getChildHtml()` takes, and the handles `addHandle()` and `<update>` load complete and go to the layouts that declare them, core's modules included, in PHP and in layout files. Find References lists every place that names one, and renaming a block renames it across the layouts and PHP.
- **Rename Magento events, ACL resources, and templates.** An event renames in its `dispatch()` calls and the `events.xml` files that observe it, an ACL resource in the PHP and every XML file that names it, and a template in the PHP and the layouts, with its files moving in the module and every theme. Names that core or another installed package declares or uses are left alone.
- **Magento module names.** A module name in `isEnabled()`, `getDir()`, `getModuleDir()`, a `module.xml`, or the module part of a template name completes, goes to the `registration.php` that registers the module, core's modules included, and shows its folder on hover. Find References lists every place that names it. A module the project lacks is reported where Magento needs it to be there, such as `getDir()` or a template name, when the project has another module of the same vendor.
- **Magento ACL resources.** A resource `isAllowed()` checks, an `ADMIN_RESOURCE` constant holds, or `system.xml`, `menu.xml` or `webapi.xml` names completes, goes to the `acl.xml` that declares it, core's modules included, and shows its title on hover. Find References lists every place that names it. A resource the module's `acl.xml` lacks is reported.
- **Magento admin menu items.** In a `menu.xml`, an item another item names as its `parent`, or an `<update>` or `<remove>` names, completes, goes to the `<add>` that declares it, core's modules included, and shows its title and its place in the menu on hover. Find References lists every place that names it.
- **Magento XML methods are checked.** The method a cron job, a web API route, or a queue handler names beside its class completes the class's public methods, and a method the class lacks, or has but not public, is reported.
- **Magento database tables and columns.** A table `getTable()`, `getTableName()`, or a resource model's `_init()` names, and the ID column `_init()` takes second, completes, goes to the `db_schema.xml` that declares it, core's modules included, and shows its columns or its type on hover. Find References on a table or a column in `db_schema.xml` lists every place that names it, foreign keys included. A foreign key's table and column complete in `db_schema.xml`, and so do the columns of a constraint or an index.
- **Magento configuration mistakes are reported.** A block with `cacheable="false"` in a storefront `default.xml` layout, which turns the full page cache off for the whole store, a GraphQL `@resolver` class that implements none of Magento's resolver interfaces, and a `module.xml` that names its module differently from its `registration.php` are reported.
- **Class names complete in Magento's XML.** Wherever Magento's XML names a class, such as a `di.xml` preference or plugin, an observer, a layout block, a source model, a cron job, a web API service or a queue handler, completion offers the classes and namespaces below what is typed, with the virtual types beside them in `di.xml`. A GraphQL schema's resolver classes complete with their backslashes doubled.
- **Magento UI component names.** A layout's `<uiComponent name>` goes to the component's `ui_component` files of the layout's area, core's modules included, completes, and lists the files on hover. Find References on a component's file lists the layouts that place it. A component no module or theme has a file for is reported.
- **Magento static files and email templates.** A stylesheet or script a layout's `<head>` adds, and the file an `email_templates.xml` template names, go to every version of the file (a theme's first, and a stylesheet's LESS source), complete a folder at a time, and list the files on hover. Find References lists every layout that names a file, and a file the module and its themes all lack is reported.
- **Magento integration test data fixtures.** The file a `@magentoDataFixture` or `@magentoApiDataFixture` tag names, below the test suite or a module, goes to the file, completes a folder at a time, and shows the file on hover, and Find References lists every test that names it. A fixture method goes to the method. A file missing from a module the project has is reported.
- **Lenses on Magento plugins and web API services.** A method that plugins intercept has a lens saying how many, which leads to their methods, and a service method a `webapi.xml` route serves has one with the route's HTTP method and URL, which leads to the route.
- **Override a Magento template in a theme.** On a template name, or in a module's template, a code action copies the version a theme renders into each of the project's own themes that has none yet, ready to edit.
- **Extend or override a Magento layout in a theme.** In a module's layout, or a parent theme's, code actions write an empty file of the same name for each of the project's own themes to merge with it, or a copy that replaces it. A theme's override now replaces the file it overrides instead of adding to it when `$block` and `getBlock()` are typed.
- **Create a Magento plugin or observer.** On a call to a method Magento intercepts, or on its declaration, a code action writes a `before`, `after`, or `around` plugin with the parameters Magento passes and registers it in the module's `di.xml`. On an event name, one writes an observer and attaches it in the module's `events.xml`, creating either file when the module has none. From a package's file, such as core's, each of the project's modules is offered to hold the new class.
- **Add a view model to a Magento layout block.** On a `<block>` or `<referenceBlock>`, a code action writes a view model class in the project's module that owns the layout or the block's class, and gives it to the block as its `view_model` argument.
- **Replace a Magento class with a preference.** On a class or interface name in PHP or in `di.xml`, a code action writes a class in the project's module the file is in, or in one of the project's modules when the file is a package's, that extends the class, or implements the interface with its methods, and registers it as the preference in the module's `di.xml`. When another module's preference would still win, the module is made to load after it.
- **Give a Magento constructor argument through `di.xml`.** On a constructor parameter of a class in one of the project's modules, a code action writes the `<argument>` that gives it a value in the module's `di.xml`, typed from the parameter, with its class or its default as the value to edit. The file, the `<type>`, or its `<arguments>` is created when the module has none.
- **Expose Magento code through the web API.** On a method of a service interface, a code action writes a route for it in the module's `webapi.xml`, with a URL, an HTTP method, and an ACL resource to edit, and adds the docblock Magento needs to describe the method. On a class, one writes a service interface of its public methods, makes the class implement it, and registers the class as its preference in `di.xml`. A method a route, a cron job, or a queue handler names that is not public gets a quick fix that makes it public.
- **Magento data objects' magic methods.** On a data object or a session, a `set*()` or `uns*()` call returns the object, so a chain of setters keeps its class, and `has*()` returns a `bool`. A method whose name starts with none of `get`, `set`, `uns` and `has`, which Magento throws for, is reported.
- **Magento extension attributes.** The extension interface and class Magento generates for a data interface have the getter and setter of each attribute the modules' `extension_attributes.xml` files add to it, typed as Magento types them, so they complete and are checked. An accessor goes to the attribute in every `extension_attributes.xml` that declares it, and Find References there lists the calls of its getter and setter. A getter no module declares is reported.
- **Constants in Magento's `di.xml`.** A `const` or `init_parameter` value's class constant goes to its declaration, shows its value on hover, completes after the `::`, and shows up in Find References and renames of the constant. A constant the class lacks, or has but not public, is reported, as is a class that is not there.
- **Magento plugin and observer names.** A plugin's name in `di.xml`, or an observer's in `events.xml`, goes to the declarations of that name on the same type or event that it replaces or disables, core's modules included, and lists them on hover. Find References lists every declaration of the name. A plugin or an observer that gives another class under a name another module, or the same file, already uses is reported, since the earlier one then never runs.
- **Magento disables that turn nothing off are reported.** An observer or a plugin declared with `disabled="true"` under a name no installed module gives an observer of that event, or a plugin of that type or its parents, is reported, since Magento silently ignores it.
- **Web API services Magento cannot describe are reported.** Magento builds a web API route's input and output from docblocks, so a service method, or a method of a data interface it takes or returns, with no docblock, no `@return`, or a `@param` type starting with `null` fails every request. Such a method is reported where it is declared and at each route that reaches it, and a quick fix writes the docblock from the native types.
- **Find References and rename of a Magento virtual type.** Find References on a virtual type, in `di.xml`, on its `::class`, or in the string the object manager's `get()` or `create()` is given, lists every place that names it, core's declarations included, and one the project's own `di.xml` declares can be renamed from any of them. Such a string also goes to its class or virtual type, shows what it builds on hover, completes virtual types, and follows a rename or move of the class.
- **Methods a Magento layout calls.** The method of a layout's `<action>` goes to the method of its block, the class a `<referenceBlock>` gets from the layout that declares the block, and a `helper` argument's method goes to the helper's. Both complete the class's public methods, show up in Find References, and follow a rename. A method Magento cannot call is reported, except where a block's data accessors answer it.

#### WordPress

- **WooCommerce templates know the variables they are given.** A template rendered with `wc_get_template()` or `wc_get_template_html()`, and a theme's override of it, has each key of the array the calls pass typed as what they pass, so `$order` completes and hovers without a `@var` tag. Go-to-definition on such a variable lands on the keys that pass it. A `@var` tag or an assignment in the template still wins.
- **Constants defined through a wrapper.** A function or method that passes its parameters to `define()`, as WooCommerce's `$this->define('WC_ABSPATH', …)` does, declares a constant at each call that names one. The constant goes to that call, hovers with its value, completes, and renames there.

#### Configuration and indexing

- **PHP version and include paths from the editor.** An editor with its own PHP settings, such as an IDE's PHP language level and include paths, can pass them to PHPantom (see [Editor-supplied PHP version](configuration.md#editor-supplied-php-version)). `.phpantom.toml` still decides the version when it sets one, and include paths from both apply.
- **Bundled libraries can be left unchecked.** Paths listed under `[diagnostics] exclude` stay indexed, so the classes and functions in them still resolve, but `analyze`, workspace diagnostics and the editor report nothing in their files. This suits projects that keep third-party libraries inside the source tree instead of in `vendor/`.
- **A new PHP version applies without a restart.** Changing `[php] version` in `.phpantom.toml`, or the version the editor sends, updates the built-in functions, classes and diagnostics in open files straight away.
- **Mago's extension hosts can be turned off.** Set `mago-extensions = false` under `[trust]` in the global config and every Mago check PHPantom runs gets `--no-extensions` (Mago 1.47 or later), so the programs a project's `mago.toml` declares as extension hosts never start. A project's own `.phpantom.toml` cannot turn them back on. Contributed by @whallysson.

### Changed

#### Behaviour

- **Return type errors can point to a single array entry.** When PHPantom can identify the first key or value of the wrong type in a returned array literal, the editor highlights it and names the key in the message. Contributed by @lleviathe.
- **`@phpstan-ignore` silences PHPantom's matching diagnostics.** A line whose `@phpstan-ignore` comment lists an identifier, such as `argument.type`, no longer shows the PHPantom diagnostic that reports the same problem. `@phpstan-ignore-line` and `@phpstan-ignore-next-line` cover every PHPantom diagnostic PHPStan reports too. Reported by @Grldk.
- **A problem PHPStan and PHPantom both find is shown once.** With PHPStan on, its report of a missing method, an argument of the wrong type and the like is dropped when PHPantom reports the same thing on that line, and PHPantom's diagnostic takes PHPStan's severity. A different problem PHPStan finds on the same line is still shown. Reported by @Grldk.
- **Project tools only run in a trusted workspace.** PHPStan, PHP_CodeSniffer, PHPMD, Mago and external formatters execute the project's code, so the language server now runs them only once the workspace is trusted. VS Code and Zed answer from their own workspace trust, other editors ask once per project, and `phpantom_lsp trust` covers editors that cannot show the question. See [Project tools and workspace trust](configuration.md#project-tools-and-workspace-trust). Reported by @bhavyamalhotra2210.
- **Building from source needs Rust 1.100.** The updated Mago crates require it.
- **`decimal-int-string` is checked as a numeric string.** A parameter typed `decimal-int-string` now rejects an `int` or a non-numeric string, and `non-decimal-int-string` reads as `string`.
- **php-cs-fixer is found from its config file.** A project with a `.php-cs-fixer.php` or `.php-cs-fixer.dist.php` at its root formats with php-cs-fixer even when it is not in `require-dev`, using a copy on `PATH` when Composer's bin-dir has none. When a project's formatter is not installed anywhere, PHPantom leaves the file alone instead of formatting it in a different style.
- **Docblock members in the outline.** Properties and methods a class declares with `@property` and `@method` tags are listed under the class in the outline and in Go to Symbol in Editor. Reported by @nguyentranchung.
- **Fuzzy workspace symbol search.** Go to Symbol in Workspace finds a symbol from an abbreviation such as `AcmeBlogSett` for `Acme\Blog\Schema\Setting`, ranking matches on word starts above scattered ones. A query such as `Setting::label` searches the members of the classes matching the part before `::`. Reported by @cappuc.
- **A member only a subclass declares is no longer reported as unknown.** An object typed as an interface or a base class is often one of its implementations, and code calls what that implementation adds, such as `getCustomerId()` on Magento's `CartInterface`. Such a call is now left alone, as PhpStorm does, and the new `subtype-members` setting shows it as a hint that names the subclass. A member that no subclass declares is still reported.
- **A subclass that declares no templates stays itself after a `static<…>` return.** On `/** @extends Collection<int, Book> */ class BookCollection extends Collection {}`, a call such as `$books->map(…)` or `$books->keyBy(…)` returns a plain `BookCollection` with the types its `@extends` binds, as PHPStan has it, instead of a `BookCollection<…>` carrying arguments the class does not take.
- **A stub class corrects the class it overrides instead of replacing it.** A class in a `[stubs]` path now only needs to declare the members it changes: each takes the stub's types while keeping the real declaration's parameters and location, and every member the stub leaves out stays as the real class declares it. See [`[stubs]`](configuration.md#stubs).
- **`analyze` checks the whole project.** Files Composer does not autoload, such as a WordPress plugin's main file and templates, a legacy application's own class tree, or a Laravel project's `config/`, `routes/` and `database/`, are now analysed too, the way the editor already reported them. `fix` and `format` cover the same files. Set `[indexing] strategy = "composer"` to keep to the PSR-4 directories.
- **`format` covers Twig templates.** `phpantom_lsp format` now formats a project's Twig templates along with its PHP files and Blade templates, so `format --check` also fails for a Twig template that is not formatted. Pass `--indent-size 2` if yours indent by two spaces.
- **The WebAssembly module ships compressed with Brotli.** The release asset is now `phpantom_lsp-wasm32-wasip1.wasm.br` instead of a `.tar.gz`, about 30% smaller, and a web server can send it as it is with `Content-Encoding: br`. See [wasm.md](wasm.md#prebuilt-module).
- **Static closures show as `static-Closure`.** Hover shows a closure that takes no `$this`, such as a `static` closure or the first-class callable of a static method, as `static-Closure(…)`, as PHPStan does. Docblocks PHPantom writes keep the plain `Closure(…)`, which PHPDoc reads.
- **Narrower docblock types are asked for their `null` too.** The hint on a `@param` or `@return` tag that leaves out the `null` its nullable native type allows now also covers a tag that narrows the type, such as `@param list<int> $items` on `?array $items`, and "Update docblock" adds the `|null`.
- **A refused file watcher is logged.** When the editor refuses PHPantom's request to watch files, after which changes made outside the editor can go unnoticed, the log now says so and why.
- **Tags in a plain comment are no longer read.** A `// @see Foo::bar()` is ordinary text again, as it is to PHPStan. It no longer navigates or keeps the import of `Foo` in use. Write it as `/** @see Foo::bar() */` to keep the reference.
- **Updated embedded phpstorm-stubs.** Adds more of PHP 8.6, including its new deprecations and signatures, records the PHP version of many more constants, and corrects types such as `ReflectionIntersectionType::getTypes()`.

#### Performance and memory

- **Lower memory use for large workspaces.** Set `sleep-workspace-files = true` under `[indexing]` to release parse data for closed files. A search may need to read them again. Contributed by @whallysson
- **WordPress sites use less memory.** A closed file that fires or listens to a hook no longer stays parsed for that reason alone. This applies to WordPress core installed by Composer outside `vendor/`, as Bedrock does, and with `sleep-workspace-files` to the project's own files.
- **Diagnostics appear sooner.** A file's diagnostics show as soon as it is opened, and after an edit they arrive 250 ms after the last keystroke instead of 500 ms.
- **Faster startup.** Finding a project's files and reading its configuration files and templates now use every CPU core, which most helps large Drupal and Laravel projects.
- **Faster workspace indexing.** Indexing a project's files keeps every CPU core busy instead of waiting on each batch to be recorded, which shortens startup most on projects with installed packages in the workspace, such as Drupal core. A large Drupal site indexes about 40% faster.
- **Less memory at startup.** The built-in PHP declarations bundled with PHPantom are no longer read in full when the server starts, only once something uses them. An idle server takes about 30 MB of memory instead of 43 MB.
- **Less memory after startup.** Memory used while indexing a project is returned to the system once the background work is done. A small Symfony application settles about 3 MB lower.
- **`analyze` finishes sooner on large projects.** It checks the biggest files first, so a slow one no longer runs alone at the end, and it exits without waiting to free its index. A large Laravel application finishes about 6% sooner.
- **`analyze` checks Blade templates faster.** Finding the component class behind a template no longer re-reads the whole project for each one. On a large Laravel application, checking a directory of templates takes about half the time.
- **Built-in constants no longer slow down analysis.** Using a constant such as `JSON_THROW_ON_ERROR` for the first time no longer re-checks every class that implements an interface declared next to it, such as `JsonSerializable` on Eloquent models. In the editor it no longer marks open files' diagnostics as stale either.
- **A `match` over a large enum no longer stalls analysis.** A `match` arm listing hundreds of an enum's cases took minutes to analyse. It is now quick.
- **An array appended to itself no longer stalls analysis.** Code that conditionally appends an array to itself again and again, such as `if ($x) { $row[] = $row; }` repeated, took minutes to analyse after a handful of statements and never finished after more. Past a size limit the array is now typed as a general array, as PHPStan types it.
- **Many checks on the keys of an object or array no longer stall analysis.** Each `if (!empty($data['key']))` on another key of a parameter such as `stdClass|array<string, mixed>` doubled the work, so a function with a few dozen of them, like WordPress's `wp_insert_post()`, could take minutes. It is now quick.
- **Faster analysis of functions with many `return`s.** Working out what a function without a useful declared return type gives back reads its body once, instead of once per `return`. Checking a file full of such functions that call each other, like the parser in Symfony's YAML component, takes a fraction of the time it did.
- **WordPress core no longer stalls analysis.** A loop that nests an array in itself beside many differently keyed arrays, as WordPress does in `class-wp-theme-json.php`, never finished analysing. It now does, in the editor and in `analyze`.
- **Deeply nested `for` loops no longer stall analysis.** Each level of `for` loops with their own counters made analysis, hover and completion several times slower than the level before, so a ten-level nest took minutes. It now takes about as long as the same nest of `foreach` loops.
- **Faster indexing and diagnostics in files with many docblocks.** Each docblock in a file is read once while indexing it instead of twice, and the undefined-variable check reads the file's inline `@var` annotations once per file instead of once per function.
- **Faster links in files with many includes.** An autoload file with thousands of `require` lines no longer makes its document links, or go-to-definition on one of its paths, take hundreds of milliseconds.
- **Large renames stay responsive.** An edit that changes hundreds of places in a large open file at once, such as a rename or a multi-cursor edit, is taken in a millisecond or two instead of holding up other requests for up to a second.
- **Laravel projects with many macros are ready sooner.** In a project whose packages add many macros to Eloquent's relations, such as `kirschbaum-development/eloquent-power-joins`, the views, components, config keys and routes that installed packages register became available long after startup, since working out those macros' return types took most of it. That step is now about 17 times faster.
- **Globals assigned all over a project no longer stall the server.** Opening or saving a file, or the first Find References, in a project whose scripts all set up the same globals no longer waits on reading every one of those scripts. A global takes the type it is assigned only when two dozen files or fewer assign it; one assigned in more places keeps the type its `@global` tags give it, if any. Contributed by @whallysson.
- **Find References and rename use less CPU in large workspaces.** Once the workspace is indexed, Find References, rename and go-to-implementation answer as quickly as before while keeping far fewer cores busy, about a quarter of the CPU on a 14-core machine. Contributed by @whallysson
- **Find References no longer re-reads Blade templates on every request.** In a project with HTML files, every Find References, rename and go-to-implementation re-read all Blade templates, even when nothing had changed since the last request. On a large Laravel project each request now answers in a fraction of the time.
- **Find References skips the project scan in editors that watch files.** Once the editor has agreed to report files created on disk, Find References, rename and go-to-implementation stop scanning the project for new files before they answer.
- **Faster go-to-implementation on a package's interfaces.** Go-to-implementation on an interface or class a Composer package declares no longer reads the installed packages from disk on every request. On a Magento module, finding the 916 implementations of Magento's `ActionInterface` is about ten times faster, and the first request after startup takes under a second instead of half a minute.
- **Workspace diagnostics arrive sooner.** With `[diagnostics] workspace = true`, each project file is now analysed once at startup for both its diagnostics and Find References, instead of once for each.
- **Workspace diagnostics follow your edits.** With `[diagnostics] workspace = true`, saving a file, or changing files on disk such as by switching branches, now updates the problems of every file the change affects, not only the open ones. Renaming a method reports its callers across the project, and undoing it clears them.
- **Faster Find References on a package's symbols.** Find References on a class, method, function or constant a Composer package declares no longer walks the installed packages on every request. On a Magento module a search that took about a second answers in under 50 ms, and the first one after startup is several times faster.
- **A smaller WebAssembly module.** The module is built without framework support, which a plain-PHP host such as the PHPStan playground never uses, and downloads in 3.0 MiB instead of 4.2 MiB.
- **Less disk reading at startup.** Each class file is read once while the project is indexed, instead of a second time right after to learn which classes extend which. Contributed by @whallysson.

### Fixed

#### Type inference

- **`&` and `>>` keep a non-negative range.** `$bits & 0x3fff` is now `int<0, 16383>`, and `$bits >> 14` stays non-negative when `$bits` is, so passing either where an `int<0, max>` is expected is no longer reported. Contributed by @kr1shhna. Reported by @giuscris.
- **Integer ranges fit a list of values that covers them.** An `int<0, 3>` passed where `0|1|2|3` is expected is no longer reported.
- **Class checks on a value that may not be a string.** `class_exists()`, `is_subclass_of()` and similar checks now narrow the string half of an `int|string`, `array-key`, `?string` or `Foo|string` to a `class-string`, so passing a checked array key where a `class-string<Foo>` is expected is no longer reported. Contributed by @ducnt3. Reported by @giuscris.
- **Objects built from a computed class name.** `(new ($job->getClass()))->run()` and `(new $job->class)->run()` now resolve to an instance of the class the value names.
- **Generic objects built from an empty array.** After `$map = new Map([]);`, a call such as `$map->add('name', 'value')` is no longer reported as expecting `never`, and neither is a write to one of its properties. What can never fit is still reported: anything outside the bound when the template is `T of Animal`, and any value on an object declared as `Map<never, never>`. Reported by @devnix.
- **Assertions on classes that are not installed.** An `@phpstan-assert` tag, or a function that only checks a type, now narrows to a class that cannot be loaded, as writing the `instanceof` check does.
- **Classes that share a short name.** A variable assigned `App\Pen` on one path and `Lib\Pen` on another now holds either, instead of only the first. The same goes for a global `Pen` beside `App\Pen`.
- **Loops carry every value, and the bounds that hold.** A value a loop passes down a chain of variables (`$e = $d; $d = $c; …`) now reaches the last of them, and a counter compared as it steps keeps its bound: `while ($i-- > 0)` reads `int<0, 9>` inside and `-1` after. A `foreach` over an array of a known few entries counts only as far as the array goes, and an array filled under a counter keeps non-negative keys (`array<int<0, max>, …>`).
- **Docblocks an override inherits combine with its own.** An override that documents some of its parameters still takes the ancestor's types and templates for the rest, an inherited `@param-out` applies to an override with no docblock, and an inherited `@return` is narrowed to what the override's native return type allows. `self` in an `@extends` or `@implements` argument, or in an inherited `@phpstan-self-out`, names the class that wrote it, a templated `@mixin` declared before a named one wins over it, and a magic property read after a write the setter converts gives its `@property-read` type. An `@psalm-param` naming no known type no longer hides a valid `@param`, an imported alias the source class does not declare is `mixed`, and `@phpstan-self-out` on a static method leaves the object it is called on alone.
- **Top-level variables in a file that uses `global`.** In such a file, a variable at the top level now reads as it is at the cursor, not as the file leaves it, so hover no longer shows a value it is only given later, or nothing for one unset further down.
- **Dropping a copy keeps what a check proved.** After `$copy = $a;`, unsetting or reassigning `$copy` no longer forgets what an earlier check proved about the variables tested together with `$a`, such as `$b` past `if ($a === null && $b === null) { return; }`.
- **Loops keep every value a variable can reach.** A check made on a loop's first passes no longer narrows later passes it does not hold for, so the value after the loop keeps the iterations that run to the end. A counter that climbs toward a range it can reach, such as one a `goto` steps up inside a `foreach`, now includes every value in between.
- **Loops that count in a condition, call afresh, or jump through `finally`.** A counter a loop steps inside a condition, such as `while ($i-- > 0)` or `if (++$tries > 3)`, keeps counting past the first passes, and a call made on every pass, such as `if (isFinished())`, no longer carries what the last pass found into the next. A `do`-`while` condition no longer narrows the first pass, which runs before it is tested, and a `break` or `continue` out of a `try` takes what its `finally` block assigns.
- **Array keys PHP casts.** A `null`, bool or float key, as in `$arr[null] = 1` or `[true => $v] = $row`, now names the entry PHP stores it under when an array is read, written, unset or destructured.
- **An array literal with a runtime key is not empty.** `[$key => 1]` is now `non-empty-array<string, 1>`, so passing it where an empty array is not allowed is no longer in doubt.
- **Arrays holding an `int` or a `float` stay apart.** `$flag ? ['v' => 1] : ['v' => $float]` now keeps the array with the `int` beside the one with the `float`, instead of reading both as `float`.
- **Values a loop wraps in arrays.** A variable that loops nested in each other keep wrapping in an array no longer stalls analysis, and one a loop wraps in one of several arrays now has a type that holds every depth the loop can build.
- **Faster analysis of arrays filled under many `if`s.** A long function that sets one array key after another, each under a condition, is analysed several times faster.
- **`self::` constants passed to a function in an anonymous class.** `array_flip(self::PREFIXES)` and other calls whose return type follows their argument now read the constant inside an anonymous class, such as a Laravel migration, as they already did in a named class, instead of falling back to the function's declared return type.
- **Generics on an anonymous class.** An `@implements`, `@extends` or `@use` tag in the docblock between `new` and `class` now fills in the templates of the interface, parent class or trait, so `new /** @implements Rule<ClassNode> */ class implements Rule` reads the `Rule`'s `T` as `ClassNode`.
- **Mocks from a helper keep the class their property declares.** A helper that returns a plain `MockObject`, stored in a property declared `Product|MockObject` or `Product&MockObject`, is now read as a mock of `Product`, so the method names given to `method('…')` navigate and show up in find references, as with Magento's `createPartialMockWithReflection()`.
- **Objects stored in a property typed with an intersection.** After writing an object to a property declared `Reader&Writer`, the property no longer reads as `never`.
- **`static` on an intersection keeps every part.** A method returning `static`, such as a mock's `makePartial()`, called on a `Foo&MockInterface` value now returns `Foo&MockInterface` instead of the interface alone.
- **`use` clauses that adapt a method of a nested trait.** `as` and `insteadof` now apply to the methods a used trait gets from its own traits, so an alias of one is no longer reported as an unknown method, and completes and navigates. A trait's own method also wins over one of the same name from a trait it uses. Reported by @giuscris.
- **A trait method that implements another trait's abstract one.** When one used trait declares a method abstract and another, or a parent class, implements it, hover, go-to-definition and the inferred return type now follow the implementation, as PHP does, whatever the order of the `use` list.
- **Closure parameters inside `array( … )`.** A closure passed to a call inside an `array( … )` literal, such as `array( 'items' => array_map( fn( Item $item ) => $item->name(), $items ) )`, now types its parameters, as it already did inside `[ … ]`.
- **A template's `@var` in its own PHP block.** `<?php /** @var $item \Product */ ?>` on the line above `<?php foreach ($items as $item): ?>` now types `$item`, as Magento and WordPress templates write it. The tags between them no longer hide the annotation.
- **A value sent into a generator has its type.** With `@return Generator<int, string, int, void>`, `$n = yield 'x';` now gives `$n` the type `int`. Only a class sent in was typed before.
- **A property written through another variable holding the same object.** After `$c = $a`, writing `$c->v`, or an entry of it with `$c->v['k'] = 1`, changes what `$a->v` reads, and a method called on `$c`, or a function `$c` is passed to, makes `$a`'s properties unknown again. A variable that only may hold the object, such as one assigned in a ternary, makes the property go back to its declared type.
- **Calls that may change a property forget what was known about it.** Calling a closure the code did not define in view, such as a parameter, now makes `$this`'s properties unknown again, as a method returning nothing already did, and an arrow function stored in a variable forgets the properties it writes when called. A call that assigns a static property, directly or through the functions, methods and closures it runs, including methods of other objects however many calls away and the installed packages' own code, forgets what was known about that property, while other static properties keep what they were shown to hold.
- **Static properties of classes that share a short name are kept apart.** Inside a namespace, what is known about `\Store::$value` no longer applies to `Store::$value`, which is another class.
- **A compound assignment used as a value counts once.** `$k = ($j += 1)` with `$j` at `5` now gives `$k` the value `6`, and `$t = ($s .= 'a')` appends once, where the operator was applied a second time.
- **Keys of an iterable object.** An object passed to an `iterable<K, V>` parameter, or to `iterator_to_array()`, keeps the key type its class iterates with, so a collection that implements `IteratorAggregate<int, T>` converts to `array<int, T>` rather than losing its keys (or, for a class without type arguments, its values too).
- **Constants built from values that are not known exactly have a type.** A constant such as `const LINE = 'bar' . PHP_EOL;`, `const KEY = ~'aa';` or `const OS = PHP_OS;` now has the type the same expression has in code, where it had none.
- **`__CLASS__` in a class constant.** A constant such as `const NAME = __CLASS__;` now holds the name of the class that declares it, where it read as an empty string.
- **Closures in a `match (true)` arm.** A variable a closure captures in an arm listing several conditions, such as `is_int($x), is_string($x) =>`, now has the type any of them allows (`int|string`) where it read as `never`. A closure in a later arm, or in `default`, also sees that the conditions of the arms above it failed.
- **`global $argc, $argv` have a type.** A function that imports the command-line arguments with `global` now sees `$argc` as a positive `int` and `$argv` as a list of strings, where they had no type.
- **A by-reference argument of a method on any receiver.** `$loader->load($token, $signature)`, where `load()` takes `$signature` by reference, no longer reports `$signature` as undefined, whatever the receiver is.
- **A `static` local returned by reference.** A `function &name()` returning its `static` variable can be handed anything by its callers, so the value it starts with no longer decides what the function returns.
- **A `throw` expression is `never`.** `throw new Exception()` used as a value has the type `never`, so `fn () => throw new Exception()` returns `never`, and `$x ??= throw …` leaves `$x` without the `never`.
- **`foreach` over a class that overrides `getIterator()`.** A subclass of an `IteratorAggregate` that returns its own iterator is iterated as that iterator, not as the parent's.
- **Constants initialized with a ternary or `??` have a type.** `const MODE = DEBUG ? 1 : 4;`, `define('LIMIT', LOCAL_LIMIT ?? 10)` and `?:` fold to the value they produce, and an array constant holding one keeps its shape.
- **A `static` variable holds what earlier calls left in it.** A counter declared `static $calls = 0;` and stepped with `$calls++` can hold any count, a `static $cache = [];` the body fills by key holds the keys and values it is given rather than an empty array, and a `static` declared without a value includes `null`. This includes a `static` declared inside a loop, one a closure changes through `use (&$calls)`, and one that is never written, while one bound to another name by reference can hold anything.
- **Reading a protected property from outside the class goes through `__get`.** Outside the class, `$model->changes` is what `__get` returns, or what a `@property` tag or an Eloquent relation of that name says, rather than the class's own protected property, and hover and go-to-definition show that tag or relation. Inside the class it is still the property.
- **Calling a private or protected method from outside the class goes through `__call()`.** On a class that declares `__call()` or `__callStatic()`, a call to a method the calling code cannot see, including `$obj->hidden(...)` and `[$obj, 'hidden']`, now has the type a `@method` tag of that name or the magic method declares, and is checked against the tag's parameters. Hover and go-to-definition show the tag there too. Inside the class it is still the method's own, and so it is in a closure bound to that class through `@param-closure-this` or `Closure::call()`.
- **`__call()` types that depend on the method called.** A conditional return type or `@template` on `__call()` or `__callStatic()` is now decided by the name of the method called and its arguments as one array, as PHP passes them. With `@return ($name is 'count' ? int : string)`, `$obj->count('x')` is an `int`.
- **Classes declared inside a bound closure keep their own `$this`.** In a method of an anonymous class written in a closure that `@param-closure-this` or `Closure::call()` binds, `$this` and `self` are the anonymous class again, not the object the closure is bound to.
- **A bound closure sees the private and protected members of the class it is bound to.** In a closure that `@param-closure-this` or `Closure::call()` binds, or that `Closure::bind()` or `bindTo()` gives a scope, reaching a non-public member of the bound class through any object, such as a parameter, is no longer reported as inaccessible, and reaching one of the class the closure is written in now is, as PHP rejects it. Hover, completion, go-to-definition, find references and the types of calls and properties follow the same class.
- **A class constant argument decides the type of a chained call.** In `$factory->create(Factory::TYPE_JSON)->setData([])`, a return type that depends on the argument's value is now resolved from the constant, as it already was when the result was assigned to a variable first.
- **Untyped methods that return a nullable value keep the `null`.** A method with no return type whose body returns `$this->first()`, declared `?Book`, reads as `?Book` at its call sites instead of `Book`.
- **A caught class that does not exist is still a `Throwable`.** In `catch (Missing $e)`, `$e` offers `getMessage()` and the rest of `Throwable`, and a call to another method reports that `Missing` could not be found.
- **Incrementing a numeric string gives the number.** `$s = '123'; $s++;` reads as `124` instead of `int|float`.
- **Dividing an integer range keeps its bounds.** `int<min, 30> / 5` is `float|int<min, 6>` rather than `int|float`, and the bounds carry through later arithmetic on the result.
- **The string a number converts to is more precise.** `(string)` on an integer, a float or a `BcMath\Number`, and writing one to a `string` property, keeps the letter-case and non-empty facts the digits carry, and a small integer range lists each string it can give. A string key found in an `int`-keyed array is typed the same way.
- **Variables inside an anonymous class written in a function or method resolve.** Hover, completion and go-to-definition now find the type of a variable used inside a method of an anonymous class that is itself written in a function or another class's method.
- **`self` returned from a trait.** In a trait used by a single class, a method declared to return `self`, `static` or `$this` that returns `$this` is no longer reported as returning the wrong type.
- **A typed property holds what PHP stores in it.** An `int` written to a `float` property reads back as a float and a `mixed` value as the declared type, and without `strict_types` a numeric string written to an `int` property reads back as the integer. Writing to a property with hooks, or to one hidden from where the write happens so that `__set()` receives it, no longer narrows later reads.
- **Incrementing any string literal gives the string PHP produces.** `++` on a string with a character other than a letter or digit, such as `'ab c1'`, steps the letters and digits at its end (`'ab c2'`) instead of becoming a general `string`.
- **`cases()` gives the enum's cases.** `Suit::cases()` is exactly its cases in order (`list{Suit::Hearts, Suit::Spades}`), and through a `class-string<T>` or a value typed `T` it is `list<T>`. A `@return static` method called on a value typed by a template returns that template rather than its bound.
- **`$this` stays bound to the instance at hand.** Inside a method `$this` reads as `$this(Foo)`, as PHPStan shows it, and keeps that when copied, so after `$self = $this` a `@return static` method called on `$self` gives `static(Foo)`. A closure that a call on `$this` binds through `@param-closure-this static` holds `static(Foo)`.
- **Static code has no `$this`.** In a static method, a `static function` or a `static fn`, `$this` and the calls and properties read through it are no longer typed as the enclosing class, since PHP gives that code no `$this`. A static closure passed to a `@param-closure-this` parameter is not bound to the object it names either.
- **Looping over a union of iterables gives every element type.** `foreach` over `FileIterator|ArrayIterator<int, string>` gives the iterator's `SplFileInfo` as well as the `string`, instead of only one of them.
- **A loop variable no longer keeps its type from before the loop.** When nothing says what a `foreach` yields, such as a collection with no template, the variable is `mixed` inside the loop, so `$item = null;` written ahead of it no longer makes every element `null`.
- **Incrementing an array entry or a property updates it.** `$a['count']++`, `$this->total++` and `$this->name .= '…'` change the stored type, including inside loops and branches, and a property assigned before a `while` or `for` loop keeps what the loop wrote to it.
- **`static::class` and `get_called_class()` keep the called class.** They name whichever subclass the call was made on, so `new $class()` builds that subclass and an `is_a($class, I::class, true)` check adds `I` to it instead of replacing it.
- **A trait used by one class reads as that class.** Inside such a trait, `self`, `static`, `parent` and `$this` mean the class using it, so `parent::` and `static::` calls are typed, `self` parameters and `new self()` are that class, and `$this->helper()` finds the class's own private method rather than an ancestor's. The trait's `@template` types are what the class's `@use` passes, and `@inheritdoc` reaches the interface the class implements.
- **An override returning a value is not `void`.** A method declaring `: self` that overrides one documented `@return void` returns the class rather than `null`.
- **A `$this` or `static` union return names the class once.** `parent::make()` documented `@return $this|Other|null` is typed `$this(Child)|Other|null` rather than also listing the parent class, and `self::` and `$this->` calls keep the `$this` instead of a plain class name.
- **A static property read through an object is typed.** `$foo::$prop` has the type the property declares, as `Foo::$prop` already did.
- **`::class` on a string literal is that string.** `'Foo'::class` is typed `'Foo'` rather than having no type.
- **A reference to a property shares its value.** After `$r = &$obj->prop`, a write to the property changes what `$r` holds, and a write to `$r` changes the property.
- **A by-reference destructuring shares its element's value.** After `[&$x] = $list`, a write to `$x` changes the element of `$list` it was taken from, and a write to that element changes `$x`. Taking an element the array lacks adds it, holding `null`.
- **A variable variable with a computed name keeps the other locals.** After `$$name = 'x'`, the variables assigned before it keep their types instead of all becoming `mixed`. A literal name such as `${'total'} = 0` still replaces only that variable.
- **Arithmetic on numeric-string literals keeps the number.** `$digit + $offset` with `$digit` typed `'1'|'2'|'3'` and `$offset` an `int<1, 14>` is `int<2, 17>`, and `'1e3' + $offset` is a `float`, instead of `int|float`.
- **Shifts and division on known values give the result.** `true << 1` is `2`, `15.9 >> 1` is `7`, and `$x / $y` with `$x` typed `20|40` and `$y` typed `2|4` is `5|10|20`, instead of `int` or `int|float`.
- **Concatenation keeps the letter case.** `'0' . $int` is typed `lowercase-string&uppercase-string` too, and joining two lowercase (or two uppercase) strings stays lowercase (or uppercase).
- **Concatenating a `bool` or a `float` can stay a number.** `$int . $bool` and `$float . $positiveInt` are typed `numeric-string`, since a `bool` converts to `''` or `'1'` and a float followed by more digits is still a number.
- **Merged branches drop strings a wider type covers.** After an `if` where one branch holds a few known strings and the other a general string type such as `literal-string&non-falsy-string`, the result is just the general type, not both side by side.
- **An override's own return type wins over a parent's that names none of its classes.** A method declaring `: SmallPart|LargePart` no longer takes a parent's `@return Part`, conditional or not, when neither class is a `Part`.
- **Destructuring a nullable array no longer repeats `null`.** `[$a, $b] = $pair` where `$pair` may be `null` and holds a nullable entry gives `int|null` instead of `int|null|null`.
- **Concatenating a few known strings gives each result.** `.`, `.=` and interpolated strings over a value such as `'a'|'b'` give every string they can build, such as `'ax'|'bx'`, instead of `literal-string`. Past 128 results, or in a loop that keeps adding to a string, the type falls back to `literal-string`. An interpolated string that cannot be worked out is now typed like the matching concatenation instead of a plain `string`.
- **`static` through a narrowed `$this` keeps the other types.** After `if ($this instanceof Bar)`, a call such as `$this->returnStatic()` is typed `static(Ipsum)&Bar` instead of dropping `Bar`.
- **`**` no longer claims a number when it always throws.** Raising an array, an object or a non-numeric string such as `'abc'` (or raising to one) throws a `TypeError`, so `$i ** []` and `pow($x, $array)` are no longer typed `int|float`.
- **`++` and `--` keep a number exact.** After `$i = 1; $i++;` the variable is `2` instead of `int`, a range such as `int<0, 5>` shifts to `int<1, 6>`, and a counter incremented in a loop or a by-reference closure grows to `int<1, max>`.
- **Converting a comparison, an array literal, a closure or a new object is exact.** `(int) ($a === $b)` is `0|1`, `intval([])` is `0`, and `boolval(new Foo())` is `true`.
- **`new $class` always builds an object.** When the variable holds a plain string, a `class-string`, `mixed` or an object, the result is `object`, or the variable's own class when it holds an instance, instead of having no type.
- **`Foo::class` is the class's name.** It is typed as the exact string, as PHPStan types it, so comparisons, concatenation, string functions, array keys and constants built from it keep the name, while `new`, static calls and class-string parameters still see the class.
- **A property hook's `set` value has the property's type.** In `set { … }`, `set => …` and `set (array $val)`, the value is typed by the property's `@var` (or a promoted parameter's `@param`), so `array<string>` instead of plain `array`. Short `set =>` hooks now type their value at all.
- **`**` and `pow()` work out integer ranges.** `rand(1, 3) ** 2` is `int<1, 9>`, an exponent of `0` gives `1`, an exponent of `1` keeps the base, and `null ** $n` is `0|1`. `rand()`, `mt_rand()` and `random_int()` return the range between their bounds.
- **Bitwise operators on strings no longer give `int`.** `$string & $mixed` and `$mixed | $string` are `int|string`, since the untyped side may be a number, and when both operands may be strings, such as `int|string ^ string`, the result is `int|string` instead of `int`.
- **Members and variables named by known strings resolve.** `$obj->{$name}()`, `$obj->$name`, `Foo::$name()` and `$$name` with a name typed `'foo'|'bar'` give what any of the named members or variables can, instead of `mixed`.
- **Parentheses around an assigned value no longer change its type.** `$last = (array_pop($items));` is typed like `$last = array_pop($items);`, instead of reading the array as if it had already been popped.
- **`foreach` over an `IteratorAggregate` uses what `getIterator()` returns.** An aggregate that does not spell out its generics iterates as the iterator its `getIterator()` declares, followed through nested aggregates. The keys of an object with no declared key type are `mixed` rather than `int|string`, and `static` in an aggregate's element type names the class being iterated.
- **Bitwise compound assignments keep a known value.** `$flags |= PREG_SPLIT_NO_EMPTY` on a known integer leaves the combined value, as `$flags | PREG_SPLIT_NO_EMPTY` does, instead of `int`.
- **Casts are more precise.** `(int)` and `(float)` of a non-numeric string fold to the value PHP gives (`(int) 'abc'` is `0`, `(int) '12abc'` is `12`), `(bool)` of an object or a non-empty array is `true`, and `(float)` of a `bool` or an array is `0.0|1.0`.
- **Looping over an intersection type.** `foreach` over a value typed `Collection&iterable<User>` gives each element as `User`, and its key as the iterable says, instead of `mixed`.
- **Arithmetic with a float is a float.** `$string * 1e-6`, or any other arithmetic between a float and a string, bool, or null, is typed `float` instead of `int|float`.
- **Calls on a union of classes return one flat union.** `$fooOrBar->getParam()`, where the two classes return `?string` and `?int`, is `string|int|null` instead of `?string|?int`.
- **`static` in a final class is that class.** A method returning `static`, called through `$this` in a `final` class or an enum, returns the class itself instead of `static(Foo)`.
- **`~` on a value that may be a string or an int.** The result is `int|string` instead of `int`.
- **`?parent` return types keep `null`.** A method declared `: ?parent` or `: parent|null` returns the parent class or `null`, instead of always the parent class.
- **`clone` never gives `null`.** `clone $x` on a `?Foo` is a `Foo`, cloning a value of unknown type gives an `object`, and `clone new $this` keeps the class.
- **Members of `GMP` and `BcMath\Number` results.** What an operator or `pow()` gives for one of these objects now completes, hovers and has its members checked, as in `$total = $price * $qty; $total->round(2)`, also when it is stored in a property or array first, or used directly, as in `($price * $qty)->round(2)`. The same goes for an object cast with `(object)`.

#### Narrowing and control flow

- **Variables bound in a partial application.** `$search` in `str_replace($search, ?, 'abc')` is no longer reported as unused, and `$matches` in `preg_match('/a/', ?, $matches)` counts as defined from there on. Binding a variable that does not exist is now reported.
- **Values that are replaced before anything reads them.** In `$a = 1; $a = 2; echo $a;` the first value is now dimmed as unused, as is a caught exception whose variable is overwritten before it is read. A value is only reported when no path reads it, counting branches, loops, and anything in a `try` that may throw. Assigning `null` to let go of a value is not reported.
- **Variables used as a destructuring key.** The `$key` in `[$key => $value] = $row` counts as read, so it is no longer reported as unused.
- **A caught exception read after its `catch` block.** `catch (Exception $e) {}` followed by a read of `$e`, whether after the `try`, in its `finally`, or before it on the next pass of a retry loop, no longer reports `$e` as unused. The same goes for `compact('e')`, and for an exception caught into a `global` or a variable a closure captured by reference. Contributed by @saeedhosseiinii.
- **A narrowed property inside nested calls.** After `if (in_array(null, $this->parts, true)) { return; }`, `array_map($callback, array_values($this->parts))` now sees the array without `null`. A property passed to a call inside another call was read as it is declared. Contributed by @saeedhosseiinii.
- **`instanceof \Closure` on a documented closure signature.** For `@param string|\Closure(): string $value`, the branch where `$value instanceof \Closure` is false now leaves `string`, as it does for `string|\Closure`. Contributed by @saeedhosseiinii.
- **`filled()` and `blank()` on a value with a `null` fallback.** After `if (filled($row['name'] ?? null))`, `$row['name']` is no longer seen as `null`, as after `filled($row['name'])`. The same goes for any function whose `@phpstan-assert` tag rules out `null` together with something else, such as `!=null|''`. Contributed by @saeedhosseiinii.
- **A truthy `mixed` asserted to be a string.** `if ($row['id'] && Str::isUlid($row['id']))` no longer counts as a branch that never runs, which lost everything assigned inside it. Contributed by @saeedhosseiinii.
- **A truthy `mixed` checked for a class.** After `if ($value && $value instanceof Order)`, `$value` is an `Order` alone, so passing it where something else is expected is reported.
- **`GMP`, `BcMath\Number` and `SimpleXMLElement` objects can be falsy.** A zero number or an empty XML element is `false` in a condition or a `(bool)` cast, so `if (!$xml)` keeps the `SimpleXMLElement`, or the class of your own that extends it. `array_filter()` treats such an entry as one it may drop.
- **A check on an array entry allows for a missing key.** Inside `if (empty($users[$id]))` on an `array<string, User>`, `$users` keeps its type instead of turning into `never`, the entry is `null`, and what the branch assigns is known after it. The same goes for `!$users[$id]`, `is_null()`, the `else` of a type check, and objects read like arrays, such as `ArrayObject`.
- **`is_countable()` narrows.** An `iterable` or a `Traversable` that passes is accepted by `count()`, and one that fails is no array.
- **A failed `static` assertion keeps the receiver's class.** When `$user->same($other)` carries `@phpstan-assert-if-true static $other` and returns false, `$other` may still be a `User`, since `$user` can be of a subclass. Only a final class is ruled out.
- **Classes that share a short name are told apart when narrowing.** On an `App\Pen|Lib\Pen`, a failed `instanceof App\Pen` now leaves `Lib\Pen` instead of `never`.
- **`gettype()` compared with the `gettype()` of a literal.** `gettype($x) === gettype(3)` narrows `$x` whichever side the variable is on.
- **`array_filter()` drops classes its callable rejects.** Filtering an `array<Pen|Ink>` with a named callable that asserts `Pen` no longer keeps `Ink`.
- **Results that can change between calls are no longer remembered.** A check on `file_get_contents()`, `fopen()`, `shell_exec()`, `realpath()`, `IntlCalendar::getNow()` or another call that reads outside the program no longer carries to the same call written again, and neither does a check on a call that is handed the result of an `@phpstan-impure` method, such as `count(Record::find())`. A remembered `ob_get_level()` follows the buffers `ob_start()` opens and `ob_get_clean()` and the other calls close, and a `while` or `for` loop whose body changes what a remembered call reports, such as one that calls `session_start()`, now forgets it after the loop.
- **A check no longer rules out a value it lets through.** The false branch of `$x::class === Foo::class` keeps a `Foo` that is not final, `instanceof` a class PHPantom cannot load makes the value both classes, and a comparison that overwrites its own operand, as in `$y < ($y = 10)`, no longer narrows it to `never`. A `list{…}` shape or an `array_is_list()` check that rules out one key drops that key instead of becoming `never`, and a readonly property in a class with `__sleep()` no longer keeps its constructor's value, since `unserialize()` skips the constructor.
- **Ruling out `''` from an `array-key`.** After `$key === ''` fails, an `array-key` is now `int|non-empty-string`, so a key from `array_keys()` that is checked this way is accepted where a non-empty string is expected.
- **A function that checks for a class rules out integers.** After `if (is_wp_error($id))`, or any function tagged `@phpstan-assert-if-true`, an `$id` known to be a nonzero integer or a `WP_Error` is only the `WP_Error`.
- **Checking a key of an object or array keeps the array.** Inside `if (isset($row['id']))` on a `Row|array<string, int>`, `$row` may still be the array, with `id` present, instead of only a `Row`.
- **Checking an entry of a union of arrays keeps the array.** Testing `$items[$i] instanceof Foo` on a `string[]|Foo[]` in a loop no longer leaves `$items` as `never` after the loop. A variable key that holds one literal now reads that entry from every array of the union.
- **A method call keeps what it cannot change.** After `$this->reset()`, a property neither `reset()` nor the methods it calls on `$this` write keeps the type a check or an assignment gave it, where every narrowed property went back to its declared type. One it only appends to with `.=` becomes a string, and what a subclass's override or code outside the class could write is still forgotten.
- **A method that returns a value forgets what it writes.** After `$this->load()`, where `load()` returns a value and assigns `$this->foo`, `$this->foo` goes back to its declared type instead of keeping the type a check gave it before the call, including when the call is in a condition such as `if (!$this->load())`. The same goes for a property of an object `$this` holds, such as `$this->ctx->count`. A getter that assigns nothing still keeps what was narrowed.
- **Code after a loop that never ends is dimmed.** A `while (true)` or `for (;;)` with no `break` out of it, a `break 2` that skips the rest of the outer loop, and a `try` or `switch` that leaves on every path now grey out the code after them.
- **A strict `in_array()` or `instanceof` keeps what the value already was.** Where `in_array($stream, $writers, true)` holds for a `Readable&Seekable` stream and a list of `Writable`s, the stream is now `Readable&Seekable&Writable` rather than just `Writable`, and the same goes for `$stream instanceof Writable`. A `Readable` found in a list of `Readable&Writable`s is now both.
- **A default assigned with `||` or `&&` is no longer nullable.** After `$name !== null || ($name = '')` or `$name === null and $name = 'default'`, `$name` is a `string`: where the assignment was skipped, the check before it had already ruled `null` out.
- **Checking one variable destructured from a union of arrays narrows the others.** After `['kind' => $kind, 'payload' => $payload] = $message` or `foreach ($pairs as [$tag, $value])`, testing `$kind` or `$tag` in an `if` or `match` narrows `$payload` or `$value` to what the matching arrays hold there, and the other way round.
- **A loop variable written through destructuring or a reference keeps widening.** `[$n] = [$n + 1]` in a loop, or `$ref = $n + 1` with `$ref` bound to `$n`, now gives `int<1, max>` instead of the few values the first passes saw.
- **`goto` carries types to its label.** Code after a label that a later `goto` jumps back to is typed as a loop, so a counter stepped before the jump holds every value it can reach there. A forward `goto` brings the types it jumps with to its label, and the code it skips is no longer typed as if the jump could fall through.
- **A value a loop nests in itself has a type of any depth.** After `$node = ['value' => $v, 'next' => $node]` in a loop, `$node` is `array{value: int, next: __recursive<array{value: int, next: __recursion|null}>|null}|null`, PHPStan's spelling of a list of any length, instead of a few levels whose innermost `next` claimed to be `null`. Reading `$node['next']` again and again keeps the type, and `__recursive<…>` in a docblock is understood too. An array that only collects others, such as a list filled in each of several nested loops, keeps its exact type however deep it gets.
- **A loop sees what a loop inside it changes.** A counter that only an inner loop steps, such as `do { $n++; } while ($n < 5);` inside a `foreach`, now holds `int<5, max>` after the inner loop and `0|int<5, max>` after the outer one, instead of the values the outer loop's first pass saw.
- **Methods called inside an anonymous class change its properties.** After `$this->reset()`, a property the method writes no longer keeps the type it had before the call, and one it leaves alone does, as in a named class.
- **A method call with a dynamic name forgets narrowed properties.** `$this->{$method}()` and `$this->{'name'}()` may write any property of the object, so what a check proved about them no longer carries past the call. The same goes for the objects passed to `Foo::$method($h)` or to a callable held in a variable, such as `$fn($h)`.
- **An assertion about an array key narrows that key.** A function tagged `@psalm-assert-if-true string $config['status']`, or with a path such as `$config['a']['b']`, now makes the entry required and a `string` in the argument when it returns true, where the whole argument read as `never`. A tag whose key is not written out, such as `$config[self::KEY]`, is ignored.
- **`method_exists()` and `property_exists()` narrow their subject.** Either call only accepts an object or a class name, so whichever way it went, `mixed` is `object|string` after it and an `int|Foo` is a `Foo`.
- **A key check on a property's array narrows the property.** `!empty($this->data['name'])` now makes the key required in the property's shape, as it already did for a local array, and the shape keeps the non-falsy value the check proved. The code past `if (empty($data['name'])) { return; }`, or in its `else`, knows the same. `array_key_exists('name', $nested['sub'])` makes `sub` required too.
- **A check on a key of a nested array narrows the whole array.** After `isset($data['a']['b'])`, `!empty()`, `is_string()` or a comparison such as `$data['a']['b'] === 'x'`, `$data` itself shows `b` as present with the type the check proved, at any depth.
- **A check on an offset of `str_replace()`'s result.** After `isset($text[0])` or `$text[0] !== '('`, passing `$text` to a parameter typed `string` is no longer reported as passing an array.
- **`count()` compared with a union of sizes narrows the array.** With `$n` typed `2|3`, `count($list) === $n` makes a `list<int>` a `list{0: int, 1: int, 2?: int}`, and an ordering such as `$n < count($arr)` keeps only the shapes long enough. Shapes whose keys are written out as `0`, `1`, ... are sized like lists.
- **Several assertions about one parameter.** A function tagged `@phpstan-assert-if-true !null $value` and `@phpstan-assert-if-true !false $value` now leaves an `int|string|false|null` argument as `int|string` when it returns true, and as `false|null` when it returns false. `!false` and `!true` now rule out that value, and an asserted union such as `positive-int|string` narrows an `int` to a `positive-int` instead of ruling it out.
- **`??` on an offset or a property narrows it.** In `$values['first'] ?? $fallback`, the fallback sees the entry as unset or `null`, and after a fallback that assigns it, the entry is set. A read of an entry the array is known to hold no longer adds the fallback's type.
- **Assignments inside expressions update what is known.** A write such as `while ($row = next($rows))`, `$this->cache = $value` inside a condition, or `$items[$key] = …` inside a call's argument now replaces what earlier checks proved about the variable, the property or the array.
- **`instanceof static` narrows to the late-bound class.** Inside a method, a value that passes `$x instanceof static` is `static(Foo)`, not `Foo`.
- **`isset()` with a loop's literal keys reads only those entries.** In `foreach (['path', 'query'] as $part)`, `isset($parts[$part])` on a shape gives `$parts[$part]` the types of those entries, not of every entry the shape holds.
- **A check on `$x ?? null` or `$x ?? ''` narrows `$x`.** A function asserting the value is not `null`, and `str_contains()`, `str_starts_with()` and `str_ends_with()` with a literal needle, now narrow the variable the fallback was added to. Those three functions also narrow their haystack to a non-empty string.
- **Checking an intersection against one of its own types keeps it.** `$r instanceof Tagged` on a `Base&Tagged`, or the same check made twice on a `Base`, leaves `$r` a `Base&Tagged` instead of a union that repeats `Tagged`.
- **Checking an intersection against a subclass keeps the rest of it.** After `$x instanceof Quacks`, a further `$x instanceof SubBox` on a `Box<int>` gives `Quacks&SubBox` instead of just `SubBox`. An `instanceof A || instanceof B` chain on a generic subject also keeps its type arguments in the intersection (`SubBox|Box<int>&Other`), and a type declared as `(A&B)|A` now reads as `A`.
- **The fallback of `??` sees its left side as `null`.** In `$count ?? $fallback`, the fallback reads `$count` as `null`, not as any falsy value its type allows, such as `0`.
- **A `for` loop's step sees what its body assigns.** In `for ($done = 0; $done < $len; $done += $written)`, a `$written` assigned in the loop body is no longer reported as an undefined variable, since the step runs after the body.
- **Checks on a nullsafe chain keep the receiver nullable.** After `if ($order?->items()) { … }`, or an `instanceof` check or a comparison on such a chain, `$order` and later reads of the chain could lose their `null`, so a null receiver went unreported. Past a guard that returns when the chain is truthy, the receiver is now known to be `null`, and where `empty($order?->lines)` is false it is known to be set.
- **A nullsafe call with arguments keeps a property receiver nullable.** After `$this->logger?->info('x')`, `$this->logger` no longer reads as certainly not null.
- **A `?->` after a property read from a nullable object can be `null`.** `$holder->item?->get()` on a `?Holder` now includes the `null` it gives when `$holder` is `null`.
- **Narrowing by an interface that requires a base class.** `$model instanceof Tagged`, where `Tagged` uses `@phpstan-require-extends` to require the class `$model` already has, now gives both types, so the interface's methods no longer show up as unknown.
- **A `mixed` value stays `mixed` after an `is_object()` check with an `else`.** When both branches of `if (is_object($value))` fall through, `$value` reads as `mixed` again after the `if` instead of `object`.
- **A branch that cannot be skipped is not treated as optional.** After `$a = 0; if ($a !== null) { $a = 1; }`, or `if (isset($items))` on an array, or `if (true)`, the variable holds what the branch assigned instead of also keeping its old value.
- **A `match` on a known value takes only the arm it matches.** `match (1) { 1 => 'one', 2 => 'two' }` is `'one'`, and a `match` none of whose arms can match is `never`.
- **Loops whose condition calls a function keep what they assigned.** After `while (next() === null) { $found = 1; }`, and the same in a `for` or `do`-`while`, `$found` includes what the body assigned instead of only its value before the loop.
- **An assignment inside a condition replaces the old type.** In `if (($row = $source->fetch()) === null)`, `$row` no longer keeps the type it held before the condition when PHPantom cannot tell what `fetch()` returns.
- **A checked call sees its arguments narrowed since.** Once `is_array($c)` holds, an `array_filter($c, …)` an earlier check tested reads as `array<string, mixed>` and keeps what that check proved, so `is_array($c) && $c === array_filter($c, 'is_string', ARRAY_FILTER_USE_KEY) || null === $c` narrows `$c` to `array<string, mixed>|null`. A method call checked on a union receiver reads the method of the class a later `instanceof` picked.
- **A type check on a union holding `array-key` can pass.** `is_string(array_key_first($arr))` is a `bool` rather than `false`, so `(is_array($c) && is_string(array_key_first($c))) || is_int($c)` no longer drops the array.
- **Repeating a check past a branch that rewrote its subject.** After `if (array_key_exists(1, $arr)) { array_splice($arr, 0, 1, 'hello'); }`, a second `array_key_exists(1, $arr)` can only hold where the splice ran, so `$arr` has the type the splice left.
- **Type checks narrow a `callable`.** `is_object($callable)` leaves a `callable-object`, so `new \ReflectionObject($callable)` is no longer reported, and `is_string()` and `is_array()` leave a `callable-string` and a `callable-array`. `is_callable()` on an `object` gives a `callable-object`, and `$callable instanceof \Closure` reads as a `Closure`.
- **`===` narrows each side by the other.** `$c === array_filter($c, 'is_string', ARRAY_FILTER_USE_KEY)` narrows `$c` to `array<string, mixed>`, `assert(array_filter($args) === $args)` leaves the entries of both non-falsy, and `$callable === $object` makes both a `callable-object`. An `array_filter()` callback narrows a plain `array` the way it narrows a typed one.
- **A call that changes global state forgets what it changes.** After `chmod()`, `touch()`, `file_put_contents()` or another filesystem write, a remembered `filesize($file)` or `is_file($file)` no longer holds. `ini_set()`, `setlocale()`, `date_default_timezone_set()` and the other settings writers forget every remembered call result, the `session_*()` lifecycle calls forget what the session reported, and calling a project function or method that may write a superglobal forgets what was known about `$_GET` and the rest. A method documented `@return $this` on a native `: object` return now changes its receiver the way any fluent setter does.
- **Rewriting an array forgets the checks it invalidates.** After `sort()`, `array_splice()`, `array_pop()` or a write to an element, a remembered result such as `array_key_exists(1, $arr)` or `count($arr)` no longer holds where the rewrite can change it, while a sort still keeps the count. A variable a call writes through a reference, such as the `$matches` of a second `preg_match()`, forgets what was checked about its old value, and a `break` out of a loop after such a write no longer carries the old check past the loop.
- **Built-in calls keep or forget remembered results more accurately.** A check on `end($items)` or `reset($items)` now carries to the same call written again, while a repeated `array_push()` or `array_unshift()` is read as a new result. Built-in methods that change their object while returning a value, such as `SplFixedArray::setSize()` or `PDOStatement::fetch()`, forget what was remembered about it, and `ReflectionProperty::setRawValue()` no longer forgets what the reflection itself returned.
- **Loose comparisons narrow the way PHP 8 compares.** `$x == null`, `$x != false`, `$x == 0` and `$x != ''` narrow to exactly the values PHP 8 holds equal: `$x != null` rules out `0`, `''`, `[]` and `false` along with `null`, and a `bool` compared with a value becomes `true` or `false`. A truthy `int` is `int<min, -1>|int<1, max>`.
- **`in_array()` narrows with enum cases and narrows its haystack.** `in_array($v, Suit::cases())` narrows `$v` to the enum, or `true`, which loosely equals any object. Where one value was not found, the haystack no longer holds it: `!in_array(null, $row, true)` leaves an `array{string, ?string}` as `array{string, string}`.
- **`count()` comparisons narrow arrays by size.** `count($a) > 1` makes a shape's optional entry required and drops the alternatives of a union that are too short or too long, a comparison with a variable reads its range, and `count($mixed) === 0` leaves `array{}|Countable`. `count()` of a non-empty array is at least 1, and taking an element out of one leaves an array that may be empty.
- **Assertions apply in more places.** `@phpstan-assert` tags apply when the function is called through a variable holding a first-class callable or its name, an `-if-true` tag about a property of an argument narrows that property, and a check through `?->` or written as `if ($ok = check($x))` narrows. Each class of a union receiver applies only its own promises, and an intersection receiver applies every member's.
- **An assertion naming an interface keeps the class.** Where `@phpstan-assert-if-true ManyToMany $this` holds on a `Mapping`, or the same tag about a parameter, the value is now `Mapping&ManyToMany` instead of `Mapping|ManyToMany`. A `@phpstan-assert … $this` tag now narrows the variable the method was called on, and on a union receiver a class whose tag names a class it can never be drops out.
- **A check on a copy narrows the original.** After `$case = $parent;`, `if (!$case) { return; }` leaves `$parent` non-null too, until either is assigned again. After a failed `isset($a, $b)`, proving one of the two set makes the other `null`.
- **Constants and computed bounds narrow.** A check on a constant (`if (!empty(SOME_LIST))`) narrows later reads of it, and an ordering against a computed value (`$i < count([])`) narrows by that value's range. Arithmetic on a value no path holds is no value either, and `$a <=> $b` is `int<-1, 1>`.
- **Smaller narrowing fixes.** `array_key_exists()` narrows a key to what PHP can find with it, proving a list holds index `n` makes the indexes below it required, and a property written by destructuring or as a `foreach` target narrows. A variable holding `preg_match()`'s result compared with `1` narrows `$matches`, a `switch` on an object narrows by the checks its cases test, `openssl_error_string()` and the other last-error readers forget a remembered result once their extension may have recorded a new error, and a subclass check on the `class-string` of a template keeps the template.
- **Assertions about an array's element type narrow by it.** `@phpstan-assert string[] $arr` narrows the argument to `array<string>` instead of a bare `array`. Where an `-if-true string[]` check failed, the array is known not to be empty, since an empty array would have passed, and two tags on the same outcome narrow by both.
- **A type check types a variable that has no type yet.** `if (!is_int($count)) { throw … }` makes a never-assigned `$count` an `int` after the `if`, the same as `assert(is_int($count))` does. `is_a($x, 'App\Foo')` with the class named in a string narrows like `is_a($x, \App\Foo::class)`.
- **A failed key check on a nested array rules out the whole array.** When `!array_key_exists('inner', $arr['key'])` contradicts the shape, `$arr` holds nothing in that branch, not only `$arr['key']`.
- **Comparing a float with zero narrows it.** `$n === 0.0` narrows a `float` to `0.0` instead of the int `0`, and a loose comparison between an int and a float, such as `$n == 0`, narrows to the value they share. Converting a float zero to a string gives `'-0'|'0'`, since `-0.0 === 0.0`, whether by a cast, concatenation, interpolation or a string function.
- **`switch` narrows the way the equivalent `if` chain does.** Each case knows that the labels above it did not match, the code after the `switch` drops the values of the cases that always exit, and an arm the one above falls into keeps what that arm assigned. An assignment in the subject (`switch ($x = next())`) is kept, and an empty `default` no longer makes the code after the `switch` unreachable.
- **More conditions narrow.** A ternary of checks used as a condition, such as `assert($b ? $x instanceof Foo : $x instanceof Bar)` or `$x instanceof Foo ?: $x instanceof Bar`, narrows to what the arm that ran proved. A check on an assignment, such as `($foo = $val) === null` in an `if` or `match ($foo = $val)`, narrows `$val` as well as `$foo`, and `gettype($x)` compared with a variable holding type names narrows `$x` to those types.
- **`match` arm conditions run in order.** Each condition sees what the conditions above it ruled out, and an assignment written in one is seen by the code after it.
- **A value keeps its `int` after an `if` that checked it.** When its type also allowed `float` and an object, such as `int|float|string|object`, the `int` went missing after the `if`, so repeating the same check could never pass.
- **`??` only adds its fallback when the left side can be missing.** A left side that is always set and cannot be `null`, such as an assigned variable, a required shape key or a declared property, is the result on its own. A left side that cannot exist, such as a key the array does not have or a read through an undefined variable, gives just the fallback instead of `mixed`.
- **Tagged unions of array shapes narrow on more checks.** Comparing an entry with `true` or `false`, a type check such as `is_int($x['k'])` or `$x['k'] instanceof Foo`, and `isset($x['k'])` keep only the shapes in the union that could have passed. A check on `$x[$k]` drops the shapes that have no entry it could pass on.
- **More array and string checks narrow.** `array_is_list()` narrows its argument to a list, `array_search()` finding the needle narrows its haystack to a non-empty array, a `null` check on `array_key_first()` or `array_key_last()` tells whether the array is empty, and a length check that rules out every non-empty string narrows a `literal-string` or `lowercase-string` to `''`.
- **An `instanceof` nothing can pass rules out the branch.** Checking a value against a class it can never be an instance of, such as an unrelated class when neither side is an interface a subclass could add, now leaves the branch unreachable instead of treating the value as that class.
- **Subclass and class-name checks narrow.** `is_subclass_of()`, `get_parent_class($x) === Foo::class`, `get_debug_type($x) === Foo::class` and `get_class($x) === $class` narrow the value they test, whether it holds an object or a class name. A failed `is_a($x, Foo::class, true)`, or a failed comparison with a final class's name, removes that class from a `class-string` union.
- **A variable assigned before a `throw` keeps its type in `catch`.** A variable set inside a `try` on a path that then throws, such as in an `if` that ends in `throw`, has its type in the `catch` and `finally` blocks instead of none.
- **A type check its argument already decides is `true` or `false`.** `is_int()` on an `int` is `true` and `is_string()` on an `int` is `false`, instead of `bool`. A check on an unbounded template parameter or a `callable` no longer rules out values it can pass.
- **Deeply nested loops are typed.** Code inside more than six nested loops resolves like any other code, instead of having no types at all.
- **More `@phpstan-assert` tags narrow.** A tag such as `@phpstan-assert int $param`, inherited or not, gives a variable with no declared type that type after the call, as `if (is_int($x))` already did. A tag naming the class's template (`@phpstan-assert T $arg`) takes the receiver's type argument, so a call on a `Bar<stdClass>` asserts `stdClass`, and asserting a class on an `object` value gives just that class.
- **A check no value can pass leaves `never`.** When a check rules out every value a variable can hold, such as a `match` arm nothing meets, the variable is `never` in the branch that cannot run instead of keeping the type it came in with.
- **An asserted `iterable<…>` narrows what the subject holds.** After a call tagged `@phpstan-assert iterable<T|class-string<T>> $value`, an `array<object>` argument reads as `array<stdClass>`, and an untyped one as the iterable the tag promises. A template written inside the asserted type, such as `array<T>`, takes what the call binds it to.
- **A length stored in a variable narrows what it measured.** After `$count = count($list)`, checking `$count > 0` makes `$list` non-empty and `$count === 0` makes it empty, the way checking `count($list)` itself does. `strlen()` and a string work the same way.
- **A `count()` check against a large size makes the array non-empty.** `count($list) === 1000` proves `$list` has entries, even though a list that long is not spelled out as a shape.
- **Destructuring into a variable forgets what was checked about its old value.** After `[, $events] = $machine->receive($raw)`, an `assertInstanceOf()` on `$events[0]` made before it no longer applies, so checking the new `$events[0]` gives the class just checked rather than `never` and unknown-member errors.
- **Destructuring into an array element updates the array.** After `[$a['k'], $a[]] = $pair`, `$a` holds the values written, as it does after `$a['k'] = …` and `$a[] = …`. The same goes for `foreach ($rows as [$ids[], $names[]])`.
- **Nested patterns in a `foreach` type their variables.** `foreach ($rows as [[$id, $name], $flag])` now gives `$id` and `$name` the types their row holds.
- **A `foreach` key no longer inherits checks made through its old value.** After `if (is_int($map[$key]))`, a `foreach ($keys as $key)` inside it reads `$map[$key]` as the array holds it rather than as the `int` the check proved for the old key, so passing it to an `int` parameter is reported.
- **Ruling out `PHP_INT_MIN` or `PHP_INT_MAX`.** `$i !== PHP_INT_MIN` narrows an `int` to the range above it rather than to every integer.
- **A failed `isset()` with several arguments no longer makes them all `null`.** After `if (isset($a, $b)) { throw …; }`, `$a` and `$b` keep their nullable types, since only one of them needs to be unset.
- **A `throw` inside an expression narrows what follows.** After `$x ?? throw …`, `$x === null ? throw … : $x`, `$x || throw …` or `!$x && exit()`, `$x` is narrowed as it would be after `if (…) { throw …; }`. A call to a `never`-returning function works the same way.
- **A type check after `!empty()` keeps what its branch assigns.** Inside `if (!empty($rows) && is_array($rows))` on a value of unknown type, a variable assigned in a nested `if` or loop no longer loses that value, and `$rows` is a `non-empty-array`. The same goes for `is_string()` and the other type checks, and for `if ($rows)`.
- **`key_exists()` narrows like `array_key_exists()`.** The key and the array are narrowed by the alias too.
- **A `for` loop whose only change is in its update clause.** After `for ($i = 0; $i < 7; $i += 1) {}` the counter is `7` instead of an impossible type.
- **`method_exists()` and `property_exists()` narrow a plain object.** Inside the guard, an `object` reads as `object&hasMethod(name)` or `object&hasProperty(name)`, and goes back to `object` once the branches join.
- **`class_exists()` keeps a known class name.** A variable holding a string literal keeps that exact name inside a `class_exists()`, `interface_exists()` or `trait_exists()` check instead of becoming a bare `class-string`.
- **Ruling out an integer narrows the range around it.** After `if ($i !== 0)`, an `int` is `int<min, -1>|int<1, max>` rather than still `int`, the same way ruling out the edge of `int<0, max>` already left `int<1, max>`.
- **`is_callable()` keeps a string a string.** Inside `if (is_callable($name))` a string variable is a `callable-string`, and after the `if` it is a plain `string` again instead of `callable|string`.
- **A `??` fallback compared away narrows its left side.** After `($x ?? '') !== ''`, `$x` is a non-empty string rather than still possibly `null`, and inside `if (($i ?? 0) > 0)` `$i` is a positive `int`. The same holds for any comparison or type check the fallback cannot pass, and for a check on a variable the coalesce was stored in.
- **A null check on an array entry keeps the array's other keys.** After `$run['status'] !== null` (or `isset()`), a nullable array shape is no longer widened into an array of any keys, and the array itself is known not to be `null`.
- **`!== false` on a nullable `bool` leaves `true`.** After `$flag !== false`, a `?bool` is `true|null` rather than still `?bool`, as a plain `bool` already became `true`.
- **An array shape whose keys are all optional may be truthy.** A check like `if ($options)` on an `array{a?: int}` no longer treats the array as always empty.
- **`array_key_exists()` rules out non-arrays.** After the check, a variable that could have been `false` or `null` (such as the result of `parse_url()`) is known to be an array on either branch.
- **Conditional `@phpstan-assert` types narrow.** `@phpstan-assert ($allow_null is true ? string|null : string) $input` is decided by the call's arguments, named or omitted, instead of leaving the variable without a type. `@phpstan-assert empty $x` narrows to the falsy values, `static` in an assertion is the class the method was called on, and an assertion also applies when the call's result is assigned (`$r = Assert::check($x)`).
- **Values assigned before `continue` reach the next iteration.** Hovering or completing inside a loop body now sees what a variable was assigned on a path that ended in `continue`.
- **A write inside an assigned value counts once.** Hovering or completing on the right of an assignment, such as the second `$j` in `$a = [$j++, $j]`, no longer sees the earlier `$j++` applied twice.
- **`$i++` forgets what was known about `$items[$i]`.** Incrementing a variable, or updating it with `+=` and the like, drops a narrowing recorded for an expression that reads it, as a plain assignment already did.
- **An enum's `$this->value` follows narrowing.** After `if ($this === self::None) { return; }`, `$this->value` and `$this->name` only hold the remaining cases' values and names.
- **`in_array()` narrows an untyped needle.** A parameter without a type, checked with `in_array($value, $strings, true)`, is a `string` inside the check.
- **`trigger_error()` with `E_USER_ERROR` ends the script.** Code after `if ($s === null) { trigger_error('…', E_USER_ERROR); }` sees `$s` as non-null, and the call itself is `never`.
- **`??=` with a literal fallback keeps the base type.** `$settings['name'] ??= 'unknown'` on an optional `string` entry leaves a `string`, not `string|'unknown'`.
- **`if ($x ?? false)` narrows `$x`.** Inside the branch `$x` is set and truthy, as in `if ($x)`.
- **A type check on an array entry proves the key exists.** After `is_int($a['key'])` or `is_int($a['key'] ?? null)`, an optional `key` in `$a`'s shape is required and typed `int`.
- **A loop body that always returns no longer feeds the next iteration.** Inside `while`, `for` and `foreach`, a value assigned just before a `return` or `throw` at the end of the body no longer shows up at the top of the loop, and after a loop over a non-empty array whose body always breaks out, a variable holds what the body assigned before breaking.
- **Comparing with `null` by order narrows.** `$x <= null` narrows the way `$x == null` does, and `$x > null` rules out `null`.
- **A failed check on a `mixed` value remembers what it ruled out.** Where `$x !== null`, `is_int($x)`, `array_is_list($x)` or a negated `@phpstan-assert` on an untyped or `mixed` value rules something out, the value reads as `mixed~null`, `mixed~int` and so on, and writing it to a `?array` property leaves an `array`. Once the paths join again, a branch that brings the ruled-out values back makes it plain `mixed`.
- **Writes made out of view no longer leave a checked value in place.** What a closure writes through a by-reference capture, including before it throws, and what `$a['foo'] = null` does to `$a[$k]`, now reaches the code that reads it afterwards. A closure that runs later reads a captured object's properties as declared, and a variable bound to something else by reference no longer takes the writes of a closure that captured it earlier.
- **A parent class reaches its private members on a subclass.** After `if ($this instanceof RedirectResponse)` in the parent class, the parent's private `$this->redirectUrl` is no longer reported as an unknown member and keeps its type, also where the subclass has a member of the same name. Private methods and static properties work the same way, and hover, completion and navigation agree. Contributed by @1RB. Reported by @devnix.
- **A reassigned property is checked against its new type.** After `$this->v = new A();`, an unknown member on `$this->v` is now reported also when the same access was made earlier in the method. The same goes for a call such as `pick($x)` or `pick($this->v)` once what it is passed is reassigned, and such a call is no longer checked against a type the property had elsewhere in the class. A property or call read further along the chain, as in `$this->v->make()->owner`, follows the reassignment too.
- **Static properties keep their narrowed type.** After `self::$repo = new Repo();` or inside `if (self::$repo instanceof Repo)`, completion, hover, navigation and diagnostics on `self::$repo->` now use `Repo` rather than the declared type.
- **Elements of a reassigned property use its new type.** After `$this->rows = [new A()];`, completion, hover, navigation and diagnostics on `$this->rows[0]->` now use `A` rather than the declared element type. Static properties work the same way.
- **Class names and closures held in static properties are followed.** With a `class-string<Post>` in `self::$cls`, `self::$cls::` now reads as `Post`, and `(self::$make)()->` as what the closure in the property returns, so completion, hover, navigation and diagnostics work on both. `$this->cls::make()->` now resolves too.

#### Generics and templates

- **An inline `@var` naming a template of the class.** In a class with `@template T of Contract&Named`, `/** @var T $row */` inside a method now gives `$row` the whole bound, as `@param T $row` does. It was read as `Contract|Named`. Contributed by @saeedhosseiinii.
- **A call returning an array, passed straight to another call.** In `collect(array_values($rows))`, the argument is now typed as the array `array_values()` returns rather than as one of its elements. A template or a conditional return type such as `($items is array ? … : …)` now resolves as it does when the array is first stored in a variable. Contributed by @saeedhosseiinii.
- **Templates a subclass leaves unbound.** After `if ($orders->isEmpty()) { return; }` on a `class Orders extends Collection` with no `@extends`, `$orders->first()` is no longer read as a class named `TValue`, and neither are the keys and values of a bare `Generator` read as `TKey` and `TYield`. Contributed by @saeedhosseiinii.
- **Assertions a generic trait declares.** A `@phpstan-assert` tag naming the trait's template now promises the type the class's `@use` tag gives it, instead of a class named `T`.
- **Generic objects used without a variable.** `(new Box(new Post()))->get()->title` and `unbox(new Box(new Post()))->title` now hover, navigate and are checked with the types the constructor arguments give the object, as they already were once it was assigned to a variable first.
- **The same problems on every run.** A class with a bounded template, such as `@template TModel of Model`, could be read as if `TModel` were unbounded, or the other way around, depending on which file was checked first. Problems on calls like `$this->each->makeHidden($attributes)` in an Eloquent collection could then come and go between runs.
- **An empty array is a `list{}`.** A conditional return type asking whether an argument is `list{}` now takes its branch for `[]`, so a Mockery mock's `allows()` returns the message proxy when called without arguments.
- **A template beside a literal keeps the literal.** `$c ? $value : 5` with `$value` typed by `@template T of int` is now `T|5` instead of `T`, since the caller may bind `T` to something that leaves out `5`.
- **A template bound through a conditional `@param`.** With `@param ($wrap is true ? list<T> : T) $value`, the argument binds `T` through the branch the condition picks, whether the condition tests another argument, a parameter's default, or a template bound from another parameter.
- **A throw-on-failure wrapper removes `false`.** A function or method declared `@return ($result is false ? never : T)` now returns `stdClass` when handed a `stdClass|false`, where it kept the `false`. The same holds for `null` and any other type a template's conditional return tests.
- **Global constants in a conditional return type inside a namespace.** `@return ($component is PHP_URL_PORT ? int : string)` written in a namespace now recognises the global constant without a leading `\` or a `use const`. Reported by @giuscris.
- **A namespace's constant beside the global one of the same name.** After `$url->get(\PHP_URL_PORT)`, a call passing the namespace's own `PHP_URL_PORT` is no longer given the first call's type.
- **A conditional return asking for a `class-string`.** A function declared `@return ($c is class-string ? int : string)` now returns `int` for `pick(Foo::class)`, where it returned `Foo`.
- **Array functions on a template narrowed to an array.** A parameter typed `T&list<int>` or `T&array<string, int>` is now sorted, reversed, sliced and read by `array_values()` as the array it is, keeping the template where the keys keep their meaning. A list sorted with its keys kept, such as by `uasort()`, is no longer taken to be a list.
- **A callback's return type decides a conditional return.** A method like Laravel's `when()`, whose return is `(TReturn is void|null ? $this : TReturn)`, now returns the receiver for a callback that returns nothing and the callback's result otherwise, instead of both. A closure with no `return` binds its template as `void`, one that only throws as `never`, and one that can run off its end adds `null`. A callback typed `callable($this)` receives the receiver with its generic arguments.
- **`self`, `static` and `parent` in a closure's signature name the closure's own class.** Passing `function (): self { … }` to a generic method, such as Laravel's `DB::transaction()`, now returns the class the closure is written in, or the one the call binds it to, instead of the class whose method was called. Reported by @CicerBro.
- **A callback returning an array binds its key and value templates.** A closure passed to a parameter typed `callable(): array<K, V>`, such as one returning an array literal, now decides `K` and `V`.
- **A class that only implements a generic interface takes its type arguments.** A class with no templates of its own that implements one generic interface, such as a factory implementing `FactoryInterface`, now applies the arguments of `Factory<Book>` to what it inherits from the interface, as a subclass of a generic class already did.
- **A subclass's `static` return no longer depends on what was resolved first.** A method returning `static<…>` on a subclass that fixes its parent's templates through `@extends` could pick up the parent's type arguments when the parent with the same arguments appeared nearby.
- **Re-keying a collection subclass changes its key type.** On a subclass that fixes its parent's templates through `@extends`, such as `PriceCollection` with `@extends Collection<int, Price>`, or that extends a generic class without naming any, a method returning `static<…>` like `keyBy()` or `groupBy()` now gives the subclass with the new key and value types. `get('dk')` on the result is no longer reported as expecting an `int`.
- **A `T|null` parameter binds `T` without the `null`.** Passing a `?Book` to `@param T|null $value` with `@return T` returns a `Book`.
- **Members read on a `static<…>` return use its type arguments.** After a method declared `@return static<U, T>`, a property or method read on the result is typed with the arguments written there, in `$this->flip()->second` as much as on a generic subclass or a class using a generic trait. A type such as `Box<list<T>>` used inside another class that also names its template `T` no longer comes out as `list<list<T>>`.
- **`static<…>` returns keep late static binding.** A method declared `@return static<…>` and called on `$this` now shows as `static(Foo<…>)` instead of the plain class `Foo<…>`.
- **Callbacks that name a generic function bind its templates.** Passing `array_values(...)`, `'array_values'` or `[$this, 'map']` as a callback types its result from the values the callback is handed, so `$option->map(array_values(...))` keeps the element type instead of a raw template name.
- **Template names with a hyphen.** A template declared as `@template T-all` is recognised, so the types that name it no longer fall back to `mixed`.
- **More templates are bound from the call.** A `self<T>` parameter binds `T` the way the class's own name does. A template written at several parameters of a callback takes the most specific of the closure's parameter types. A variadic parameter passed nothing drops out of a union return type, so `collect('a')` declared `@return TE|TR` is `'a'` rather than `'a'|mixed`.
- **Literal arguments to generic calls are typed as PHPStan types them.** A literal passed to a function or method that returns a generic object, such as `@return Box<T>`, gives `Box<int>` rather than `Box<1>`, as `new Box(1)` already did. A `@template-covariant` class keeps the literal (`new Box(1)` is `Box<1>`). A literal passed through a union parameter such as `T|Closure(): T` keeps its value, as does a closure returning one, and `T|string` given `string[]|string` binds `T` to the array alone.
- **An inherited method's own template is not the class's.** When a method declares a `@template T` and its class has a `T` too, a call on a subclass, an implementation, or a class using the trait now binds the method's `T` from the arguments. `$child->make(Order::class)` is an `Order` and is no longer reported as expecting the class's type. The same holds when a subclass's own template shares its name with the inherited method's.
- **A template whose bound names another template no longer leaks the name.** When `@template U of Foo<T>` cannot be inferred and falls back to its bound, the `T` inside takes what the call bound it to, else its own fallback, giving `Foo<mixed>` rather than `Foo<T>`.
- **An unpacked argument binds the templates of the parameters it fills.** With `@template T @param T $t @return T`, `generic(...$strings)` is a `string`, called directly or through `call_user_func()`, and a shape unpacked into several parameters binds each one from the entry it lands on.
- **An unpacked argument decides a conditional return type.** With `@return ($b is null ? null : string)`, `second(...['x', 'y'])` is now a `string`, each entry of the array reaching the parameter it fills. An array of unknown length gives both branches where it may stop short of the parameter.
- **An operator expression as an argument decides a conditional return type.** With `@return ($b is null ? A : B)`, `pick('a', 'x' . $y)->b()` no longer reports `b()` as missing from `A`. Concatenation, interpolated strings, casts, arithmetic, and comparisons are read as the type they produce, and an argument whose type is unknown is no longer taken for one left out.
- **A non-empty array argument decides an `array{}` condition.** With `@return ($args is array{} ? int : string)`, `find(['b', 2])` is now a `string` instead of `int|string`. A condition such as `array{string, int}` is decided by the values at each position too.
- **A ternary, `??` or `match` used directly as a receiver has the members of every operand.** `($a ?? $b)->save()` and `(match ($kind) { 'a' => new A(), default => $b })->save()` now complete, hover and check members on every operand, where at most the first one was read. A check in the condition narrows the branches, as in `($x instanceof A ? $x : new A())->onA()`. Members of an anonymous class used this way, as in `(new class { … })->run()`, resolve too.
- **A variable in parentheses completes its members.** `($user)->` now offers the members of `$user`.
- **A ternary or `??` as an argument counts with every operand.** With `@return ($b is null ? A : B)`, `pick('a', $flag ? $name : null)->a()` no longer reports `a()` as missing from `B`, and `pick('a', $maybe ?? 'x')` is a `B`. Templates bind from every operand too, where only the first one was read. A check in the condition narrows the branches, so `same($x instanceof A ? $x : new A())->onA()` reads an `A`.
- **`static<…>` follows `@extends` and `@implements`.** An inherited method returning `static<T, U>` gives the calling class with its own type arguments: with `@implements Foo<float, T>`, `$i2->fluent()` on an `I2<int>` is an `I2<int>` rather than `I2<float, int>`, and a class with no templates of its own reads as itself.
- **A `@return $this` method returns the object as its `@phpstan-self-out` leaves it.** `$bar->add(B::class)` on a `Bar<A>` is a `Bar<A&B>`, the same as `$bar` after the call. An inherited self-out type takes the class's `@extends` arguments.
- **A conditional `@phpstan-self-out` type is decided by the call.** A self-out type that depends on the call's arguments, such as a Laravel collection's `prepend()`, is now decided by them, or by the default of one left out, as a conditional return type is. The variable no longer shows an unresolved conditional.
- **Class templates stay templates inside the class.** A method or property typed by the class's `@template T of A|B|C` reads as `T` through `$this` rather than as its bound, and narrowing it keeps `T`. A bound that mixes classes with strings, arrays or `null` keeps all of them, so `is_array($this->value)` no longer comes out empty.
- **Narrowing a template-typed value keeps the template.** A `T of int|null` found `=== null` is a `T of null`, `is_string()` on a `T of int|string` leaves a `T of string`, and `instanceof Foo` on a `T of EntityInterface` gives `Foo&T` rather than `Foo`, so the value reads as `T` again once the branches join. A parameter typed by the class's own template narrows the same way.
- **A factory handed a template's `class-string` returns the template.** Inside a function with `@template T of AbstractA`, passing its `class-string<T>` on to a factory declared `@param class-string<U> $class` and `@return U` gives `T`, narrowed the way the argument was, instead of `AbstractA`.
- **Arithmetic arguments keep their range inside generic calls.** `count($ids) + 1` handed to a call nested in a `@template` function is still at least 1, so `id(array_fill(0, count($ids) + 1, $v))` is a non-empty list, as the same `array_fill()` assigned directly already was. A callback whose result feeds the template its own parameter takes (`callable(T): T` with `fn ($x) => $x * 2`) binds the base type, such as `int`, rather than a partial list of values.
- **Template conditions see a class's parents and interfaces.** A return type such as `(T is Countable ? int : null)` takes the first branch when `T` is bound to a class that implements `Countable`, not only when it is `Countable` itself.
- **A plain `class-string` argument makes a `class-string<T>` template an `object`.** Passing a value typed `class-string` to a function declared `@param class-string<T>` / `@return T` now gives `object` instead of `mixed`.
- **More conditional return types are decided.** A condition comparing a template with a class constant (`T is self::TYPE_STRING`), counting the call's arguments with `func_num_args()`, or testing `PHP_VERSION_ID` now picks the branch the call takes instead of the last branch or both. `PHP_VERSION_ID` is typed as the configured PHP version's range, such as `int<80500, 80599>`.
- **More conditional types are decided.** `static` in a static method's conditional return type is the class it was called on, a `($this is self::A ? …)` return or `@param-out` type follows an enum narrowed to some of its cases, and a template bound from a callback's return type picks its branch.
- **Conditional types narrow the parameter they test.** A call to a function declared `@return ($value is list<string> ? true : false)` narrows `$value` in each branch of an `if`, as `@phpstan-assert-if-true` would, and one returning `($value is int ? void : never)` narrows it after the call. A `@param ($key is 'a' ? int : string) $value` follows checks on `$key`.
- **Omitted arguments bind templates to their defaults.** Calling `@param T $test = 0` without the argument types `T` as `0`, the value PHP passes in its place.
- **`(string)` on a generic object.** Casting an object whose `__toString()` returns a template type, such as `class-string<T>`, gives the type for that object's generic arguments.
- **Writing under a template key keeps the template.** `$array[$key] = $value` with `$key` typed `TKey of array-key` builds an `array<TKey, …>` instead of `array<int|string, …>`.
- **Templates that share a name are kept apart.** A subclass whose `@template T` is named like its parent's no longer takes over the parent's: a `foreach` over `Wrapper<string>` declared `@extends Box<int>` gives `int`. A native type hint naming a class that is spelled like a template is now that class.
- **Static factories bind their class's templates.** `Box::make('x')`, with `@param T $value` naming the class's `@template T`, now returns a `Box<string>`, whether the method returns `static`, `static<T>` or `self<T>`.
- **`@param-out` with templates and `static`.** A variable passed by reference now gets its type when the `@param-out` names a template of the function, method or class, or `static`.
- **A template nothing binds falls back to the native return type.** A method declared `@return T` and `: Config`, called on a receiver that names no type arguments, now returns `Config` rather than `mixed` or whatever its body happens to return.
- **Templates no longer leak their names.** A template bounded by another (`@template U of T`) takes what `T` is bound to, and a subclass that extends a generic class without `@extends` reads its parent's templates as their bounds. A callback whose own template the call does not decide, or a bare `callable`, binds `mixed` rather than a name or the template's default.
- **Conditional return types on templates take the branch the call takes.** A condition on a template is decided by what the call or the receiver bound it to, and each branch keeps only the part of the argument that reaches it, so `($val is array ? T : null)` handed `mixed` returns `array|null`. A template inside an array-shape parameter, such as `array{wrapperClass?: class-string<T>}`, binds from the class the argument names rather than from the whole array.
- **`$this` passed to a generic function or constructor keeps its checked type.** After `if ($this instanceof Child)`, a function returning the `T` it is given now returns `Child` for `pick($this)`, not the enclosing class. A variable holding `$this` also binds the type arguments its class passes to a generic parent, as `$this` itself does.
- **Generic calls read arguments through longer property chains.** With `@param T $a` and `@param T $b`, `larger(0, $state->view->selected)` no longer reports that the second argument expects `0`, and neither do arguments such as `$state->view()->selected`, `$state?->view->selected` or `$n++`.
- **An array literal binds key and value templates from all its elements.** Passing `[...$headers]` or `['a' => 1, 5 => 2]` to a parameter typed `array<TKey, TValue>` no longer reports a mismatch, and a spread keeps its string keys and value type in the result. Reported by @giuscris.
- **Static calls on generic classes.** `Bag::compile()` declared to return `Bag<T>`, by a real method or a `@method` tag, now resolves to `Bag<User>` when the class declares `@template T of User`, instead of showing the bare `T`. Reported by @markkimsal.

#### Closures and callables

- **A method name read in a first-class callable.** A variable that names the method in `$this->$method(...)` or `static::$method(...)` is no longer reported as unused. Contributed by @ducnt3. Reported by @giuscris.
- **Calling the closure a call returned.** In `$this->limiter()('key')->maxAttempts`, with `limiter(): \Closure`, the member is no longer looked up on `Closure` and reported as unknown. When the closure's return type is documented, as in `@return \Closure(string): Limit`, the result has that type. Contributed by @saeedhosseiinii.
- **A closure handed to a union of callable types.** For `@param callable(int): void|callable(int, string): void`, the closure's second parameter is now a `string`, and a parameter that several signatures share takes all of their types. An invokable class in the union counts as its `__invoke()`.
- **A closure passed to `parent::method()` knows its parameter types.** In a class declared `@extends Base<Dog>`, the parameters of a closure handed to a `parent::` call are now typed `Dog`, as they are through `$this->`, instead of the parent's bare template name. A `callable(static)` there is handed the calling class.
- **A partial application on the right of `|>`.** `$items |> array_map(fn ($s) => strlen($s), ?)` and `$s |> Foo::twice(?, 3)` now give what the call with the piped value in the placeholder returns, with templates bound and callback parameters typed. A closure written among a partial application's arguments now has hover and go-to-definition inside it, piped or not.
- **A `static` callback beside an argument read through `$this`.** In `array_map(static fn ($item) => $item->name(), $this->items)`, `$item` now has the type of the array's values on hover, completion and go-to-definition, as it does without `static`.
- **Closures written in a ternary, `match` arm or `&&` / `||` operand.** Variables, `$this` and constants inside such a closure now have types on hover, completion and go-to-definition, with what the branch's condition proved applied to the variables it captures.
- **Closures passed to a constructor.** Inside a closure written in the arguments of `new`, such as `new CallbackTransformer(fn (?Uuid $value) => $value?->toString())`, variables now have types on hover, completion and go-to-definition. The same goes for a closure in an `echo` or `<?= … ?>`, a `foreach` head, a `yield`, `throw` or `clone`, behind a cast or `!`, or in an array key.
- **Closures see what ran before them in the same statement.** A closure now knows the variables assigned earlier in the expression, condition or loop head it is written in, as in `check($node = new Node(), fn() => $node->id())` or `do { $node = next(); } while (check(fn() => $node->id()));`, and those typed by a `@var` block above the statement. This holds for diagnostics, Find References, hover, completion and go-to-definition.
- **Closures inside `empty()`, `print`, `exit()` and interpolated strings.** Their parameters and captured variables now have types, as in `empty(array_filter($users, fn($user) => $user->isActive()))`.
- **An assignment chained behind a compound one.** `$total .= $line = next();` now gives `$line` its type.
- **Hovering in a loop head sees what the loop body writes.** In `$node = null; while (check($node)) { $node = new Node(); }`, hover, completion and go-to-definition on the `$node` in the condition now know it can be a `Node`. The same goes for the condition and step of a `for` loop.
- **A closure that writes a property forgets what was known about it.** After `$this->runner->wrap(function () { $this->items[] = 1; })`, `$this->items` is read as its declared type again, since the callee may have run the closure. This holds for arrow functions, closures stored in a variable and closures called on the spot too. A parameter tagged `@param-later-invoked-callable` keeps what was known.
- **A closure that may run later forgets what was proved about a property.** After `if ($holder->value === null) { return; }`, a closure or arrow function stored for later reads `$holder->value` as `?string` again, since the property may be written before it runs. A closure called on the spot or passed to a function that calls it right away, such as `array_map()`, keeps the narrowing, and so does a readonly property.
- **`$closure->__invoke(...)` keeps the closure's parameters.** The first-class callable of a closure's `__invoke()` now has the closure's own signature, where it took any arguments.
- **A callable variable is read in its own function.** After `$fn = makeUser(...)` at the top of a file, calling a parameter or closure variable also named `$fn` inside a function, method or closure returns what that variable's own type says, not what `makeUser()` returns. Signature help on such a call shows the right parameters too.
- **A variable a closure writes by reference.** After a closure captured with `use (&$x)` stores a value whose type is unknown, `$x` is no longer read as the type it had before the closure ran.
- **Arguments next to a rebound closure read the enclosing `$this`.** In `(fn () => $this->value)->call($this->runner)`, `$this->runner` is read on the class the code is written in, not on the object the closure is bound to, and so are the arguments after a closure that `@param-closure-this` rebinds. Their members are no longer reported as unknown.
- **Rebinding a closure can return `null`.** `bindTo()` and `Closure::bind()` return `null` when the binding is known to fail, such as an object bound to a static closure or `null` bound to a method's closure, even once the closure is held in a variable. They add `null` to the closure when the binding may fail, since the closure may not accept the new `$this` or scope.
- **Callables with their own templates.** A type such as `Closure<T>(T): T` or `callable<T of Foo>(T): T` keeps its signature, and each call binds its templates from the arguments, so `$identity($count)` is an `int` and `$identity($name)` a `string`.
- **A callback that may never run keeps what its captures held.** After `array_walk($items, function ($item) use (&$last) { $last = $item; })`, `$last` still includes the value it held before the call, since the array may be empty.
- **Callbacks held in constants.** `array_map(self::Cents, $items)` returns what the closure the constant holds declares (PHP 8.5 allows closures in constant expressions), where it used to keep the array's own element type. This holds for global constants too, and when the constant is read from another file. Contributed by @lleviathe.
- **Variables a closure captures by reference.** Inside a closure that runs repeatedly, such as a `chunk()` callback, a `use (&$var)` capture includes what an earlier run stored in it, even when that value has no known type, and diagnostics see the same type there as hover does.
- **A first-class callable on the right of `|>` is called with the piped value.** `'foo' |> $this->parse(...)` binds the method's templates and decides its conditional return type from `'foo'`, as `$this->parse('foo')` would.
- **Callables written as strings and arrays keep their signature.** `'strlen'(...)` takes the function's parameters, calling such a value, held in a variable or not, binds the templates of the function or method it names from the arguments, and `call_user_func()` and `call_user_func_array()` return what the call they make returns, named arguments included.
- **Closures invoked on the spot get their arguments' types.** In `(function ($x) { … })($id)`, `($cb = fn ($x) => …)($id)` and `$value |> function ($x) { … }`, the closure's parameters are typed from what the call passes, both inside the body and in what the call returns.
- **The callbacks of `array_udiff()`, `array_diff_ukey()` and their siblings are typed.** The comparison callback's parameters get the values or keys of the arrays it compares, as `usort()` and `uksort()` already did.
- **`@param-closure-this` is inherited.** An override with no docblock, or only a plain `@param callable`, still binds `$this` in the closure it is handed, with `self` naming the class that declared the tag. A template in the tag takes the class the call passes, and a conditional one is decided by the call's arguments.
- **Closures bound to another object.** Inside a closure that `@param-closure-this` binds to another object, calls and property writes on `$this` are read against that object's class, and no longer make the caller forget what it checked about its own `$this`. A closure passed by name, or to a variadic parameter, is bound the way that parameter's `@param-closure-this` says.
- **`array_map()` follows its callback and every array.** A callback over several arrays has each parameter typed from its own array, and the result is a list. A callback that names a function or method (`'strval'`, `strtoupper(...)`, `[$formatter, 'format']`) gives what calling it with each entry returns, literals included. So does one held in a variable, and an object with `__invoke()`. An arrow function's result follows the variables it captures, and the `$this` a closure around it is bound to. A union of callables gives every member's return type, a `null` callback zips the arrays into tuples, and a non-empty input gives a non-empty result.
- **A closure's `yield`s give what they held when they ran.** Iterating a closure generator gives the key and value each `yield` handed out, so a loop counter yielded inside a `for` is its range rather than the value it ends on.
- **Callbacks over an array shape see its keys.** A callback handed a shape's key, as in `array_find_key(['foo' => 1, 'bar' => 2], fn ($value, $key) => …)`, types the key as `'foo'|'bar'` rather than `string`.
- **A closure's return type comes from its whole body.** Every `return` counts, including those inside `if`/`else`, locals assigned in the body, and a bare `return;`. A closure that returns nothing is `void`, and one that always throws or calls a `never` function is `never`. Generator closures keep their yielded literals, follow `yield from`, and refine a declared `Generator` or `iterable` return.
- **`$invokable(...)` keeps the object's parameters.** First-class callable syntax on an object with `__invoke()` makes a closure that takes the parameters `__invoke()` declares, not just one that returns what it does.
- **Calls through a callable string or array are checked.** In `$fn = 'App\\format'; $fn($row);`, or a call of `[$formatter, 'format']`, signature help shows the parameters of the function or method named, and the arguments are checked against them.
- **Members of what a callable string or array returns.** `[$shelf, 'first']()->title()` and `$make = 'Shelf::make'; $make()->title();` now resolve, as they did once the result was assigned to a variable, including for callables held in a property or an array element.
- **Calls through a property or an array element are checked.** The arguments of `($this->format)(1)` and `$handlers[0](1)` are checked against the signature the property or the array declares, and signature help shows it.
- **Named arguments to a callable type.** When a callable type names its parameters, such as `Closure(string $name): string`, a call like `$handlers[0](name: 'Alice')` fills the parameter it names and is checked against it, instead of being reported as missing an argument.
- **Calling what a call returned.** In `make('a')()`, the second pair of parentheses is no longer checked against the parameters of `make()` when what it returns has no known signature.
- **By-reference arguments of a callable value.** After `$fill = $loader->fill(...); $fill($row);`, or a call of an object with `__invoke()`, a callable string or a callable array, `$row` has the type the call leaves in it, `@param-out` included, and is no longer reported as undefined.
- **Closure parameters with a `null` default are nullable.** In `function (string $x = null)`, `$x` is `?string` in the closure's signature and in what calling it returns.
- **First-class callables of generic functions and methods stay generic.** `identity(...)` is a `Closure<V>(V): V`, so each call binds `V` from its own arguments, including when the callable is handed to another generic function. A ternary between two closures with different signatures keeps both.

#### Arrays

- **Adding an array to one with known keys.** For `@param array<'a'|'b', string> $x`, `$x + ['c' => '…']` is now `array<'a'|'b'|'c', string>` instead of `array<string, string>`, so returning it as an array of those keys is no longer reported. `$x + []` keeps the type of `$x`. Contributed by @saeedhosseiinii.
- **A loop that replaces every entry it does not skip.** After `foreach ($items as $i => $item) { if (!is_string($item)) { continue; } $items[$i] = new Foo(); }` over a `list<string|Foo>`, `$items` is `list<Foo>`, since the entries the loop skips are already `Foo`. A loop that replaces every entry of a plain `array` now gives it the type written, such as `array<Foo>`.
- **A union of array shapes keeps which values go together.** `array{Foo, true}|array{Foo|null, false}` is no longer read as `array{Foo|null, bool}`, so after `[$foo, $ok] = $r`, checking `$ok` narrows `$foo` to `Foo`. The same holds for the shapes a closure returns when they bind a template, and each `return` of such a closure now keeps what the checks before it proved.
- **Spreading an array whose size varies.** With `$l` either `[1, 2]` or `[1, 2, 3]`, `[...$l, $x]` is now `list{0: 1, 1: 2, 2: int, 3?: int}` rather than a list of all the values, and a spread of a shape with an optional entry keeps the shape the same way.
- **Spreading an array shape with optional keys.** With `@param array{scheme?: string, query?: array<string>} $parts`, `[...$defaults, ...$parts]` keeps each key's own type, so `scheme` is no longer reported as `string|array<string>`. This holds for any number of optional keys, and for shapes that allow other keys. Reported by @giuscris.
- **A write through a key whose value is unknown reaches the entries it may name.** After `$a['x'] = 1; $a[$key] = 'c';` with a string `$key`, `$a['x']` is `1|'c'`, and the other way round a write to `$a['x']` changes what `$a[$key]` reads. A key that cannot name the entry, such as an integer or a `numeric-string` against `'x'`, leaves it alone.
- **A PHPDoc array shape does not fix the order of its keys.** `array{a: int, b: string}` holds `['b' => '', 'a' => 1]` as well, so functions that depend on the order, such as `array_key_first()`, `array_pop()`, `array_values()`, `array_slice()` and `implode()`, now allow any key or value at either end or position. The same holds after an `if` whose branches build the same keys in different orders, and after `asort()` or `ksort()`. A shape spelled with keys `0, 1, 2, …` in order is read as the list-like shape it spells.
- **`array_column()` over an unsealed shape of rows.** The rows such a shape lists become the entries of the result and the rows its `...<K, V>` tail may hold become its tail, so `array_column()` of `array{a: array{v: 1}, ...<string, array{v: 2}>}` is `list{1|2, ...<2>}` rather than a list of all the values.
- **Appending to an array held in a property.** `$this->items[] = $item` now adds the entry to what a later read of `$this->items` gives.
- **A variable put into several arrays by reference.** `$a = [&$x]; $b = ['k' => &$x];` ties both entries to `$x`, as does `[&$y]` after `$y = &$x`, so a write to any of them reaches the rest. A by-reference entry after a spread of known size, as in `[...$list, &$x]`, is tied to its variable too.
- **Spreading a union of arrays with the same keys.** After `$l = $b ? [1, 2] : [3, 4]`, `[...$l, 5]` is now `array{1|3, 2|4, 5}` rather than a list of all the values.
- **`array_filter()` narrows by a callback's comparison with a literal.** `array_filter($items, fn ($s) => $s !== '')` over a `list<string>` now keeps `non-empty-string` elements, and a callback comparing with any other literal narrows its value or key the way the same check does in an `if`. The PHP 8.6 `ARRAY_FILTER_USE_VALUE` mode is understood too.
- **Array keys written as a heredoc or with interpolation.** `$m[<<<'KEY' … KEY]` reads the same entry as `$m['test']` when the heredoc spells `test`, and a check on `$m["x$k"]` carries to every spelling of that key while `$k` is unchanged.
- **An array literal reads a variable key after the value.** `[$j => $j++]` with `$j` at `0` now builds `array{1: 0}`, the key PHP actually uses.
- **Ruling out a literal key narrows the key type.** After `unset($a[0])` or a failed `array_key_exists(0, $a)`, an `array<0|string, mixed>` is an `array<string, mixed>`, and an array left with no possible keys is empty.
- **Array `+` and `array_unshift()` keep each shape of a union.** Adding a shape to, or prepending values to, a variable that holds one of several shapes keeps every alternative instead of becoming `array`.
- **Appending to `null` starts an array.** `$list = null; $list[] = 'a';` reads as `array{'a'}`, as it does after `$list = [];`.
- **Array shapes join through the shapes nested in them.** After `if ($c) { $form['x']['a'] = 1; $form['y']['b'] = 's'; }`, `$form` is one shape whose nested `a` and `b` are optional, rather than one alternative of the whole array per path. An array filled by a run of such `if`s keeps its keys instead of becoming `non-empty-array<string, …>`.
- **References into arrays are followed.** After `$b = [&$a]`, writing `$b[0]` changes `$a` and the other way round, and a write to the value of a by-reference `foreach` shows in the array it iterates. An array element passed by reference, such as `sort($data['rows'])` or a call to a function taking `array &$list`, holds what the call leaves in it, and a closure or `callable` with a by-reference parameter leaves its argument the type that parameter declares.
- **Values written into an array in a loop keep their literals.** `$integers[] = $value` in a `foreach` builds a `list<1|2|3>` when `$value` is `1|2|3`, instead of a `list<int>`, and a counter kept in an array entry, such as `$counts[$key]++`, reads as `int<1, max>`. Both hold in a nested loop and in a callback such as `array_walk()`'s, and a counter such as `$n++` in a loop nested three deep reads as `int<0, max>` instead of `0|1`.
- **A null check on an offset of an array records the key.** After `isset($arr['key'])` or `$arr['key'] !== null` on an `array`, `$arr` is `array{key: mixed~null, ...}`, and on an `array<string>` it is `array{key: string, ...<array-key, string>}`. Writing a key into an `array<K, V>` lists the written entry beside the other keys the same way, so a branch that fills in a missing key leaves one array holding it on every path instead of a growing union. Writing a key into a union that holds such an array no longer drops the other entries.
- **The key of an array write runs.** `$arr[$i++] = $value` steps `$i`, and an assignment or a call in the key happens too, so a loop that fills an array this way builds a `non-empty-array<int<0, max>, …>` instead of rewriting the same entries.
- **A write counts wherever PHP runs it.** `$i++`, an assignment or a call now takes effect inside a computed member name or class (`$o->{$names[$i++]}`, `$classes[$i++]::$total`), on the way to what a write changes (`$list[$i++]->total = 5`), and inside interpolated strings and constructs such as `isset()` and `print`.
- **A key `array_key_exists()` proves stays on the array.** On a generic array the key is recorded: `array_key_exists(17, $arr)` leaves an `array<int, string>` as `array{17: string, ...<int, string>}`, which `array_intersect_key()` and an `array_splice()` that only inserts at the front carry on, and a list lists every entry up to the index. `array_pop()` and `array_shift()` forget the keys they may have removed. An array such as `['en' => $text, ...$texts]` over an `array<'en'|'de', string>` keeps those keys instead of widening them to `string`, so returning it as that type is no longer reported.
- **Arrays that may be empty after a branch read as one type.** Where one path leaves a `non-empty-array<int, int>` and the other only adds the empty array, such as a `list<int>` a loop may not have touched, the type after them is `array<int, int>` instead of both side by side.
- **`array_filter()` with a callback keeps a shape and narrows by the callback.** Filtering an array shape keeps its keys, each one optional unless the callback always accepts it, and drops the entries it never accepts, so `array_filter(['file1', 'file2'], 'file_exists')` is `array{0?: 'file1', 1?: 'file2'}`. The kept values are narrowed by what the callback checks, however it is passed, and a callback that accepts nothing gives `array{}`. A closure's parameters get the key under `ARRAY_FILTER_USE_KEY` and `ARRAY_FILTER_USE_BOTH`, and an `object` element type reaches them too.
- **A shuffled or sorted array remembers how many entries it had.** After `shuffle()` or `sort()` on an array literal, `array_keys()`, a `foreach` key and a key-preserving `array_slice()` give its positions (`0|1|2`) rather than any non-negative int. `array_chunk()` with `$preserve_keys` cuts an array literal into pieces when the length is a short range such as `int<2, 3>`.
- **Array functions keep more of their arguments' shapes.** `array_replace()` of a shape and a generic array keeps the shape's keys. `array_fill_keys()` and `array_combine()` key an object by what its `__toString()` returns. `str_replace()` and the `preg_` replacers keep an array's keys when the subject may be either an array or a string, and `preg_replace()` keeps the case and non-emptiness of a string it replaces in.
- **Array keys are read the way PHP stores them.** In an array literal, an entry with no key after a string key takes the next free index, float keys are truncated, and a key that may be one of a few strings adds each as an optional entry. Writing under `true`, `false` or a float key lands on the integer key PHP uses. `array_filter()` on a `list` keeps its non-negative keys, and a `list{…}` type that skips a key is `never`.
- **More array operations keep their shapes.** `$a + $b` over unions of shapes gives each combination, a shape added in front of a generic array keeps its entries, and adding an array of unknown contents no longer borrows the other side's types. `array_values()` and `array_chunk()` renumber a shape with optional keys into a shape rather than a generic list.
- **Overwriting every entry in a `foreach` replaces the element type.** After `foreach ($a as $k => $v) { $a[$k] = …; }` the array holds only what the loop wrote, not the old values as well. The same goes for a property iterated and written the same way.
- **Writes under an integer range or into one entry are typed more closely.** Writing an array literal under a key such as `int<0, 2>` updates just the entries the key may land on, and a key that may fall outside it gives a `non-empty-array` of every key and value it may hold. A write below one entry of an array (`$data[$k]['a'] = true`) leaves the other entries as they were, so an `array<mixed>` stays `array<mixed>`.
- **More array reads and removals keep their shapes.** `array_pop()` and `array_shift()` on a shape with optional entries keep a shape. Reading a shape under a key that may be one of a few literals, such as an enum's `->name`, gives just those entries' values. An array literal with a key only known at runtime keeps its written keys' literal types, and a `non-empty-list{…}` shape always has its first entry.
- **Casting an object to an array gives its properties.** `(array)` of an object of a final class, or of one just built with `new`, is a shape of its properties keyed the way PHP stores them, including when the object is the replacement passed to `array_splice()`.
- **Array functions that change an array in place also change a property.** Sorting, splicing, pushing onto or shifting a property such as `$this->items` updates its type, as it already did for a variable.
- **An entry written in a `foreach` that may not run keeps its old value as an option.** After `foreach ($rows as $row) { $totals['a'] = $row['a']; }`, reading `$totals['a']` gives what it held before the loop or what the loop wrote, rather than only the latter.
- **Writes below an array entry inside a loop are kept.** After `$meta[$key] = []`, appending to `$meta[$key]` in a loop makes it a list both inside the loop and after it, rather than leaving it `array{}`. A property the loop body assigns further down reads at the top of the body as what it held before the loop or what the body assigned, not only the latter.
- **Arrays from different branches join into one array.** A value that is `array<int, string>` on one path and `non-empty-array<int, int>` on another reads as `array<int, int|string>` after the join, as in PHPStan, rather than a union that grew with every condition or loop pass.
- **`array_splice()` keeps a shape when the replacement has optional entries.** Splicing in `array{x: 'x', y?: 'y'}|array{z: 'z'}` gives one shape of what each replacement may leave, rather than a generic array.
- **A tagged union of shapes is still one after a branch.** Checking `$p['type']` on an `array{type: 'a', x: int}|array{type: 'b', y: string}` no longer leaves `$p` one shape with optional keys afterwards, so passing it on to a function that takes the same union is not reported. Shapes from different paths, and the shapes a docblock union lists, stay apart or join the way PHPStan joins them, so conditional appends also remember which value sits at each index.
- **A `foreach` over a short list of names keeps each write with its name.** `foreach (['flags', 'extends'] as $name) { $sub[$name] = $node->$name; }` gives each key the type of its own property, so passing `$sub` to a function that expects that shape is no longer reported. After such a loop, variables hold what the last entry left them.
- **Writing the next index of a list keeps it a list.** After `isset($list[$i])`, writing `$list[$i + 1]` leaves a `list`, and so do writes at `count($list)`, `count($list) - 1` or `array_search(…, $list)`. An `isset()` or `!== null` check on an offset also makes the array non-empty.
- **`array_chunk()` of a shape with optional entries counts each piece correctly.** Each piece holds the values that can land at each of its positions, and a piece is optional only when the array may end before it.
- **Appending a value of unknown type no longer drops the write.** `$rows[$id]['add'][] = untyped()` records the keys it adds, with `mixed` where nothing was held before, rather than leaving the array empty.
- **`array_shift()` and `array_pop()` on a union of shapes remove an entry from each.** The array no longer reads as unchanged after the call.
- **Writing an index a check proved keeps a list a list.** After `$i < count($list)` or `array_key_exists($k, $list)`, writing `$list[$i]` or `$list[$k]` replaces an entry, so a `for` loop counting up to `count($list)` leaves a list behind. `isset($nested[$i][$j])` also makes `$nested[$i]` non-empty, and a write below both keys keeps both levels lists.
- **A list a write turns into an array keeps the range of its keys.** Writing `$list[$i + 2]` past an index the list holds leaves `non-empty-array<int<0, max>, int>` rather than plain `int` keys, and `isset($list[$i])` narrows an `int` index to `int<0, max>`.
- **`non-empty-array{…}` keeps its promise when every entry is optional.** A shape declared `non-empty-array{a?: int, b?: string}`, or one a check such as `if ($shape)` or `count($shape) > 0` proved to hold an entry, now reads that way rather than as a shape that may be empty, so a `foreach` over it knows its body runs.
- **A write below a key that may be new leaves the other entries as they were.** `$changes[$id]['del'][] = 'x'` on an `array<int, array{add: list<string>}>` no longer makes every entry hold `del`, and an entry the write creates holds only `del`. Reading `$changes[$id]` back gives the entry the write went through, and writing through the same key again completes that entry.
- **An append after `unset()` lands past the removed entry.** PHP keeps an array's next free index when an entry is removed, so after `$a = [1, 2, 3]; unset($a[2]);`, `$a[] = 4` writes key `3` rather than reusing `2`. An `unset()` through a key of unknown value keeps that index known as well.
- **Reversing a list with optional entries keeps its shape.** `array_reverse()` over a shape such as `array{0: 'A', 1?: 'B', 2?: 'C'}` gives a `list{…}` of the values each position can hold, instead of a generic list. `array_slice()` renumbers such shapes the same way.
- **Array shapes keep their key order after a branch.** A key that one branch of an `if` removed, such as one ruled out by `array_key_exists()`, stays where it was declared when the branches join instead of moving to the end of the shape.
- **Reading an offset of a `non-empty-array` is `mixed`.** It used to have no type at all, so a check on the offset narrowed nothing.
- **`unset()` of an integer key.** `unset($a[1])` removes that entry from an array shape, so `[1, 2, 3]` becomes `array{0: 1, 2: 3}`, and a list loses its list promise.
- **`unset()` through an `ArrayAccess` object keeps the object.** After `unset($this->config[$a][$b])` on an `ArrayObject` property, the property is still an `ArrayObject` rather than an `array`, so calling its methods is no longer reported.
- **`count()` of a fixed-size array.** `count()` and `sizeof()` of an array shape give its size, or the range its optional entries allow, also with a `COUNT_NORMAL` or `COUNT_RECURSIVE` mode when no entry can hold an array.
- **`array_flip()` of an array shape keeps each key with its value.** Flipping `array{X: 'x', Y: 'y'}` gives `array{x: 'X', y: 'Y'}`, and a union of shapes flips each of them, so the result still fits an `array<string, string>` parameter.
- **A comment inside a constant's array keeps its type.** Looping over `const NAMES = ['a' => 'b' /* old name */]` gives the keys and values written there instead of `mixed`, and `key-of<self::NAMES>` includes every key. An array with a comment in a call argument is read the same way. Contributed by @dharanish-v. Reported by @giuscris.
- **A member read from an entry of an inline array.** Passing `[$a, $b][0]->name()` to a generic function gives the type `name()` returns, rather than the type of the entry itself.

#### Built-in functions and constants

- **`array_filter()` testing one column of its rows.** `array_filter($rows, fn ($row) => $row['id'] !== null)` on `list<array{id: ?int}>` now gives rows whose `id` is an `int`. Type checks such as `is_int($row['id'])`, a plain `$row['ok']`, and nested keys work too, and a row shape the test can never hold for is dropped. Contributed by @saeedhosseiinii.
- **`array_filter()` with `is_int(...)`.** `array_filter($ids, is_int(...))` now keeps only the integers in the type of its result, as `array_filter($ids, 'is_int')` does. The same goes for the other type checks. Contributed by @saeedhosseiinii.
- **`ReflectionClass::getStaticPropertyValue()` takes one argument.** Its `$default` is optional, so a call that leaves it out is no longer reported as missing an argument.
- **Built-ins and operators are typed as wide as what PHP returns.** A backtick command is `string|false|null`, an integer sum that overflows is a float, `$string ** 0` may be `1.0`, and `(object)` leaves an object as it is. `settype()` on an array element, `array_flip()` of numeric strings, destructuring an `ArrayAccess` object, `preg_match_all()` in set order, keys with side effects such as `$a[array_shift($q)]++`, and a by-reference argument with no `@param-out` now give what PHP does.
- **Members of an object held by a global constant.** With `const DEFAULTS = new Settings();` or `const LEVEL = Level::Low;`, `DEFAULTS->timeout` and `LEVEL->name` now complete, hover, navigate and are checked, also through `define()`, an alias of the constant or a variable assigned from it.
- **`Phar::setStub()` with one argument.** The stub's length is optional, as in PHP, so the usual call is no longer reported as missing an argument.
- **`ReflectionEnum::isBacked()` narrows to a backed enum.** Inside `if ($r->isBacked())`, `getCases()` and `getCase()` give backed cases and `getName()` a `class-string<BackedEnum>`.
- **`max()` and `min()` unpack a spread after other arguments.** `max(1, 2, ...[3, 4])` now gives `4`, where the spread array was taken as one more value.
- **`array_map()` over arrays of different lengths.** When one array is shorter than another, the callback's parameter for it and the result now include the `null` PHP passes once it runs out.
- **`get_parent_class()` and `get_called_class()` know more classes exactly.** `get_parent_class(static::class)` now answers like `get_parent_class($this)`, and `get_called_class()` in a final class names that class. A class marked `@final` counts as final for type inference.
- **SPL's recursive iterator wrappers keep their types.** `RecursiveCachingIterator`, `ParentIterator`, `RecursiveRegexIterator` and `RegexIterator` carry the key and value types of the iterator they wrap, and `getChildren()` returns the same wrapper.
- **`RecursiveIteratorIterator` over an array yields its leaves.** Wrapping a `RecursiveArrayIterator`, it iterates the entries that are not arrays, with their own keys, instead of the top level's entries. In `SELF_FIRST` and `CHILD_FIRST` modes the arrays are included too, and an array holding objects iterates as `mixed`.
- **`$http_response_header` after an HTTP request.** After `file_get_contents()` or `fopen()`, the variable is a list of header lines.
- **More precise built-in returns.** `preg_match()` returns `0|1|false`, `fgetcsv()` a non-empty list of `string|null` or `false`, `password_algos()` a list of strings, and `pathinfo()` of a non-empty path always has a `dirname`. `json_encode()` drops `false` when its flags variable sets `JSON_THROW_ON_ERROR` on every path, even after a conditional `$flags |= …`.
- **More built-in functions say what they return.** A `mysqli` row read with `fetch_assoc()` maps column names to values and `fetch_all()` lists the rows, `getallheaders()` is always an array, and `getParameters()` on a reflected function or method is a list.
- **More precise built-in results.** `array_search()` on a list of literals finds the key even when `$strict` is a variable, `strtok('', …)` is `false`, `array_filter()` drops `0` from an integer range such as `int<0, 1>`, and a `date()` format that ends in a backslash is not empty. `range(PHP_INT_MIN, PHP_INT_MAX)` is a list of every `int`, an `array_fill()` PHP throws on, past `PHP_INT_MAX` or with a negative count, is `never`, and `array_chunk()` with `$preserve_keys` keeps a list's positions as keys.
- **`DateTime::modify()` on a subclass returns the subclass.** On PHP 8.4 and later, `modify()` and the other built-in methods documented to return `static` give the class they are called on, including a template bounded by `DateTime` or `DateTimeImmutable`, instead of the parent class.
- **Builtins after the pipe operator.** `$ints |> array_sum(...)` is an `int` when every element is one, as `array_sum($ints)` is, so handing the result to an `int` parameter is no longer reported. The same goes for every builtin whose arguments decide its result. Contributed by @lleviathe.
- **`array_search()` finds a value the code already checked.** After `$arr[17] === 'foo'`, `array_search('foo', $arr)` is the array's key type instead of also allowing `false`.
- **More built-in functions are typed by their arguments.** Calls such as `parse_url()` of a literal URL, `sscanf()` with a literal format, `array_search()` over an array shape and `$date->format('Y')` give the values they can produce instead of their declared union, and the date-parsing functions drop their `false` for a date string PHP accepts.
- **Date strings PHP rejects are typed `false`.** `strtotime()`, `date_create()` and `date_create_immutable()` of a literal string PHP cannot parse, such as `'4 qm'`, are typed `false` rather than the declared union, and one PHP accepts in any spelling keeps the result without `false`.
- **`ArrayObject` keeps the array's key type.** `new ArrayObject(['a' => 1])` is typed `ArrayObject<string, int>` rather than leaving the key type unknown.
- **Still more built-ins are typed by their arguments.** `get_defined_vars()` lists the variables in scope, `PDO::connect()` gives the driver class its DSN names, `new DatePeriod(…)` knows whether it has an end date or a recurrence count, `ReflectionEnum` knows whether its cases are backed, and `Closure::bind()`, `bindTo()` and `Closure::getCurrent()` keep the closure's signature. Variables filled in by `proc_open()`, `socket_select()`, `getopt()` and `openssl_encrypt()` are typed from the arguments too.
- **An object built with `new` is that class.** `get_debug_type(new Foo())` is typed `'Foo'` rather than `string`, and `array_column()` over `[new Foo()]` knows a property hidden from the caller is not there.
- **`get_class()` and `get_parent_class()` without an argument name the enclosing class.** Outside any class they are `false`.
- **`pow()` and `**` with no real result are `NAN`.** A power such as `pow(-1, 5.5)` is typed `NAN` instead of a plain `float`.
- **SimpleXML child and attribute reads can be `null`.** `$xml->item` and `$xml['name']` are typed `SimpleXMLElement|null`, since the document may lack them, and a subclass of `SimpleXMLElement` keeps its child reads and iteration typed as itself.
- **More standard-library calls are typed from their arguments.** `version_compare()` over literal versions gives the exact ordering or answer, `gettimeofday(true)` is a `float`, `stat()` results have their numeric keys, and an `mb_*` call naming an encoding mbstring does not know is recognised as throwing.
- **`range()` with a `float` step between integer bounds may hold integers.** `range(1, 3, $step)` is typed `list<int|float>`, since a whole-number step such as `1.0` gives `[1, 2, 3]`.
- **`substr()` and `mb_strlen()` fold over more literals.** `substr()` of a literal string with a literal offset gives the exact substring, and `mb_strlen()` measures a literal in whichever encoding the call names, or in every encoding mbstring knows when the encoding is not a literal: `mb_strlen('école', $encoding)` is `1|3|5|6`.
- **`array_key_exists()` is decided by an array shape.** A literal key that every shape requires gives `true`, and one no shape can hold gives `false`.
- **`ltrim($class, '\\')` keeps a `class-string`.** Stripping the leading separator from a class name still names the same class.
- **Casting a call, a property or an arithmetic expression keeps what it says.** `(int) max(0, $seconds)`, `intval(rand())` and `(int) $job->delay` keep the range of the value they convert instead of becoming a plain `int`, so passing one to `sleep()` is no longer reported. Reported by @CicerBro.
- **`array_splice()` updates its array.** The array passed in loses the removed entries, gains the replacement's values and has its int keys renumbered, so an int-keyed array becomes a list. The call returns the removed entries rather than the whole array.
- **`implode()` and `array_sum()` of known values return the result.** `implode(',', ['12', '345'])` is `'12,345'` and `array_sum([1, 2, 3])` is `6`, worked out for every combination an array shape's values allow, and `array_product()` folds the same way. A sum of integers keeps their sign (a list of positive integers sums to `int<0, max>`), a list of floats that may be empty sums to `0|float`, and `implode()` of integers is a lowercase and uppercase string.
- **`array_column()` reads object rows.** A column of objects reads the named property, `list<Foo>` with a public `int $id` gives `list<int>`, and a property the caller cannot see is left out or kept open the way PHP decides.
- **`range()` and string offsets over known values return the result.** `range(1, 3)` is `array{1, 2, 3}` and `range('a', 'e', 2)` is `array{'a', 'c', 'e'}`, following PHP's rules for float steps, digit strings and mixed bounds, and a long range is a list of the integer range it spans. `'foo'[0]` is `'f'`, an offset past the end reads `''`, and an offset into any other string is a `non-empty-string`.
- **`date()` with a literal format returns the strings it can produce.** `date('N')` is `'1'|…|'7'`, `date('Ymd')` is a `numeric-string`, and a format with no format characters is copied as written.
- **More precise types from built-in functions.** `parse_url()` returns the component it was asked for, `gettype()` and `get_debug_type()` return the names their argument's type decides, and `array_key_first()` and `array_key_last()` of a non-empty array are never `null`. `getCode()`, `getAttributes()`, `hrtime()` and `json_encode()` are typed more closely too.
- **More built-in calls are typed from their arguments.** `constant()`, `compact()`, `json_decode()`, `filter_var()`, `preg_split()`, `Enum::from()` and most array functions, such as `array_combine()`, `array_slice()` and `array_map()`, return what their arguments decide, building the exact shape from constant arrays. `filter_var(12, FILTER_VALIDATE_INT)` is `12`, and `array_keys()` of a non-empty array stays non-empty.
- **More string calls on literals return the literal result.** `mb_strtolower()`, `mb_strtoupper()`, `mb_convert_case()` and `mb_substr()` fold multibyte text, `trim()` with a literal character list and `ucwords()` with delimiters fold too, `sprintf('%s%s', 'ba', 'r')` is `'bar'`, `str_repeat($s, 0)` is `''`, and `$a = 'a'; $a++;` leaves `'b'`. A double-quoted literal whose escapes spell bytes that are not valid UTF-8 is no longer folded into a value PHP never produces.
- **Conversions and numeric builtins follow their operators.** `intval()`, `floatval()`, `boolval()` and `strval()` are typed like the matching cast, so `strval(42)` is `'42'`, and `pow()` like `**`, so `pow(2, 3)` is `8`. `abs()` returns the absolute range of an integer (`abs($negativeInt)` is `int<1, max>`) or the absolute value of a known number. `str_increment()` and `str_decrement()` of a literal return the next or previous string, `strlen()` and `mb_strlen()` measure any known value, and the length of an unknown string is never negative.
- **Comparing arrays can leave them empty.** `array_diff()`, `array_intersect()` and their variants given a second array no longer return a non-empty array, and neither they nor `array_unique()` keep a list's keys in sequence. `array_key_exists()` on a generic array makes it non-empty.
- **Sorting renumbers every kind of array.** `sort()`, `shuffle()` and the other renumbering sorts turn a union of shapes, a bare `array` or an untyped variable into a list.
- **`is_callable()` on a string literal.** `is_callable('strlen')` is no longer `false`, and `'Foo::bar'` naming an instance method is still rejected. Ruling `''` out of a string with `!in_array($s, ['', 'none'], true)` leaves a non-empty string, as `$s !== ''` does.
- **Platform-dependent constants are no longer typed as one machine's value.** `PHP_OS`, `DIRECTORY_SEPARATOR`, `PHP_EOL`, the install paths and the library versions have the type every build agrees on (`DIRECTORY_SEPARATOR` is `'/'|'\\'`) instead of the value they had where the stubs were generated, and `E_ALL` matches the configured PHP version.
- **`settype()` changes its variable's type.** After `settype($x, 'int')`, `$x` has the type `(int) $x` would give.
- **`clamp()` returns its arguments' types.** The result of `clamp($value, $min, $max)` is typed from its arguments instead of `mixed`.
- **`fetchObject()` returns the class it is given.** `PDOStatement::fetchObject(Foo::class)`, `mysqli_result::fetch_object()` and `mysqli_fetch_object()` no longer add `stdClass` to the class named in the call.
- **`min()` and `max()` on a union of literal arrays.** The result is the smallest or largest value of each array, rather than every value any of them holds.
- **`ReflectionClass::getName()` returns a class string.** For a `ReflectionClass<Foo>` it is `class-string<Foo>`, so it can be passed where a class name is expected.
- **`preg_replace_callback()` callbacks know their matches.** The callback's `$matches` parameter holds the groups the pattern captures, typed the way `preg_match()` types them.
- **`preg_match()` reads patterns that are not one literal.** A pattern built by concatenation (including `preg_quote()` and constants), held in a variable or constant, or written as a heredoc gives `$matches` its keys, and so does an `x`-flag pattern with comments.
- **`preg_match()` capture groups keep fixed text.** A group that can only match a few fixed strings, such as `(£|€)` or `ba[rz]`, is typed as those literals instead of `string`.
- **`preg_match()` types each match by what the pattern matches.** A capture group, and the whole match, is a `non-empty-string` when it can never be empty, a `non-falsy-string` when it can never be `0` either, and a `numeric-string` when it only holds digits: `(\d+)` gives a `numeric-string` and `(.)` a `non-empty-string`.
- **`preg_match()` reads more regex syntax.** Inline flags such as `(?i)`, `(?x-i)` and `(?n)`, duplicate group names with `(?J)`, branch reset groups, `\Q...\E` quoting and `(*MARK)` verbs no longer reduce `$matches` to a generic array.
- **`base64_decode()` returns `false` only in strict mode.** Without `$strict` it is typed `string`.
- **`pathinfo()` may leave out `dirname`.** The empty path has no directory part, so the array's `dirname` key is optional.
- **`count_chars()` takes its return type from the mode.** `count_chars($s, 3)` and mode 4 are a `string`, and the other modes, including the default, are `array<int, int>`.
- **`get_declared_classes()` lists class names.** It and `get_declared_interfaces()` and `get_declared_traits()` give lists of class, interface and trait names, so passing one to `new ReflectionClass()` is no longer reported.
- **`Redis::pipeline()` and `multi()` never return `true`.** They return the client or `false`, so checking the result for `false` leaves a `Redis`.
- **More built-ins say which PHP version they need.** A method or function the project's PHP version does not have yet, such as `ReflectionClass::isEnum()` or `mysqli_fetch_column()` on PHP 8.0, is reported with the version it requires instead of as not found.
- **Output arguments of built-ins can start as anything.** `$signature = null; openssl_sign($data, $signature, $key);` is no longer reported, and neither are other built-in functions and methods that only write to an argument, such as `socket_recv()` and `curl_multi_exec()`. After the call the variable has the type the function writes.
- **Built-ins accept every argument PHP does.** A negative offset for `strpos()` and `mb_strpos()`, an open stream for `exif_read_data()`, `bzopen()` and image functions such as `imagepng()`, and a zero for `time_nanosleep()` and `gmp_pow()` are no longer reported. Reported by @giuscris.
- **`IntlGregorianCalendar` takes a timezone and a locale.** `new IntlGregorianCalendar($timezone, 'en')` is no longer reported, and all of the constructor's arguments are optional.

#### PHPDoc and attributes

- **More PHPDoc type spellings.** `static-closure` and `static-pure-closure` now read as a `Closure`, with their signature when one is written, and `class-string-map<T of Foo, T>` reads as an array, with the class in its bound navigable. These keywords are recognised in any casing, so `pure-Closure` is no longer reported as an unknown class.
- **`{@see}` and `{@link}` after an apostrophe.** In `It's a {@see Gadget}`, the class now navigates, is renamed, and counts as a use of its import, like a tag on a line without an apostrophe. Contributed by @saeedhosseiinii.
- **`@param` tags that name what a variadic collects.** On `function event(...$args)` documented with `@param string|object $event` and `@param mixed $payload`, as Laravel's `event()` is, the tags now describe the first and second argument. The first tag was checked against the second argument, so `event('orders.created', ['id' => 1])` was reported. Arguments are no longer checked against a tag that names no parameter of the signature, only against the variadic's own type. An override declared as `foo(...$args)` also no longer takes the type of the parent's first parameter for every argument. Contributed by @saeedhosseiinii.
- **Methods reached through `@mixin` keep their own return type.** A mixin method whose return type names no class, such as `int` or a template the class leaves open, no longer takes the return type of the class's `__call()` instead.
- **`@return static::CONST` gives the constant's value.** A method tagged `@return static::FOO` now returns the value of `FOO` on the class it is called on, such as `'bar'` on a subclass that redeclares it, where it gave the constant's general type. A constant with a native or `@var` type still gives that type unless it, or the class, is `final`.
- **An `@method` return type after the parameters with spaced operators.** `@method find(): User | null` and `@method both(): A & B` now return the whole union or intersection, where they returned only the first type.
- **An `@method` tag with an empty return type.** `@method foo(): ;` no longer gives `foo()` the return type `;`; the method returns `mixed` as if no type were written.
- **A property's `@var` stays within its native type.** A `@var mixed` or a `@var` naming an unrelated class no longer replaces the declared type of a typed property, `@var iterable<int>` on an `array` property is an `array<int>`, and a class template in `@var` is used when its bound fits the declared type.
- **`array|Item[]` is an array of `Item`.** The pre-generics docblock spelling is read as `array<Item>`, and `iterator_to_array()` reads the item type from `\Generator|Item[]`. An iterator that names only its values now converts to an `array` of them, not a `list`.
- **Docblock unions are flattened.** A parenthesized group or a `?T` inside a union becomes members of it, so functions that read each member see them, and `never` is dropped from a union.
- **Diagnostics below a `@var` above a loop or an `if` use its type.** A variable read once above such a tag was checked with its earlier type at every read below it too.
- **A subclass's `@property` narrows a property its parent declares.** On a class tagged `@property ProductRecord $record` whose parent declares `public ?Model $record`, as Filament resource pages are, `$this->record` is a `ProductRecord`, so its methods are no longer reported as unknown.
- **`@var $block Type` types the variable.** A `@var` tag that names the variable before its type, as Magento's templates and much older code write it, now types the variable instead of reporting `$block` as a class that could not be found.
- **`@phpstan-self-out` applies to `$this`.** A self-out method called on `$this` inside a class, including through `parent::`, `self::` or `static::`, now changes what `$this` is for the rest of the method. A self-out naming another class replaces `$this`, while one naming `static` keeps the members typed by the class's own templates.
- **`@phpstan-self-out` applies to properties.** A self-out method called on a property, such as `$this->box->replace('x')` or `Holder::$box->replace('x')`, now changes the type the property reads as afterwards, as it does for a variable. A `?->` call leaves a receiver that may be null nullable.
- **`self` in an interface's docblock names the interface.** A method that implements an interface without a docblock of its own now returns the interface where the interface documents `@return self`, rather than the class the method is called on. An override that declares `: static` keeps returning the class it is called on.
- **`T[]` docblocks on iterables read as collections.** `@param Bar[]` on an `iterable` parameter is an `iterable<Bar>`, so a `Generator` argument is accepted, `string[]|iterable` is an `iterable<string>`, and `Bar[]|Collection` on a `Traversable` class is a `Collection` of `Bar`. A docblock alternative the native type cannot hold, such as a `Collection` on an `array` parameter, is dropped, and inside a `foreach` the array being iterated is known not to be empty.
- **`@no-named-arguments` makes a variadic parameter a list.** Inside a function or method tagged `@no-named-arguments`, or an override of one, `...$args` is a `list` rather than an array keyed by `int|string`.
- **`key-of<>` and `value-of<>` read more constants.** A constant array keyed by class constants (`self::JFK => …`) gives its keys and values, and `key-of<>` over something that is not an array leaves the parameter its native type.
- **`Foo[]|Collection` on a `Collection` return is a collection of `Foo`.** When the class is `Traversable`, the older way of spelling a typed collection now reads as one, so iterating it gives `Foo` even when the native return type is the class.
- **`Collection|Foo[]` in `@property`, `@method` and inline `@var` tags is a collection of `Foo`.** Magic properties, magic methods and annotated variables read the older typed-collection spelling the way `@param` and `@return` do, so the relations laravel-ide-helper documents as `@property-read Collection|Comment[] $comments` keep their item type.
- **`int-mask<…>` and `int-mask-of<…>` resolve to their values.** A bitmask type over constants or literal flags is read as the values it allows, such as `int<0, 3>` or `0|1|4|5`, and bitwise operators on a value with a few known values work out the possible results.
- **Reading a `@property-write` property is `never`.** A property the class documents only with `@property-write` can be assigned but not read, so a read of it is typed `never` instead of the declared type.
- **`static::CONST` in a docblock type is resolved.** A `@return static::KEY` reads the constant on the class the call is made on, so `(new Child())->get()` is `Child`'s value. When the receiver may be a subclass that redeclares the constant, the result is the constant's declared type instead of one class's value.
- **`self::CONST` in an inherited method's docblock reads the declaring class's constant.** A `@return self::KEY` or a shape key written `self::KEY` keeps naming the class that declares the method when it is called on a subclass that redeclares the constant.
- **More PHPDoc pseudo-types are shown as what they stand for.** `enum-string` reads as `class-string<UnitEnum>`, `empty-scalar` and `non-empty-scalar` as the scalars they cover, and `non-empty-lowercase-string` and its relatives as `lowercase-string&non-empty-string`, matching how PHPStan writes them.
- **A recursive `@phpstan-type` alias is `mixed`.** An alias that names itself, directly or through other aliases of the class (`@phpstan-type Tree Tree[]`), is invalid in PHPStan, so its uses are typed `mixed` instead of a partly expanded type or a class named after the alias.
- **An inline `@var` naming a type alias is expanded.** `/** @var Ids $x */` types `$x` by what the class's `@phpstan-type Ids` stands for, so hover and type checks no longer see a class named after the alias.
- **A type alias in a class's `@template` bound is expanded.** `@template U of BarInt` with `@phpstan-type BarInt Bar<int>` lets a parameter typed `U` call `Bar`'s methods with their types, in a namespaced file too.
- **Constants in docblock types.** `@param MY_CONST $x` types `$x` as the constant's value, for constants declared in the project, imported with `use const`, or built into PHP. A class of the same name still wins. A shape key written as a class constant, as in `array{self::KEY: string}`, is the key the constant holds. Reported by @giuscris.
- **`Boolean`, `Double` and the like in docblocks.** A capitalised spelling of a PHPDoc pseudo-type, such as `@var Boolean`, means the pseudo-type when no class of that name exists, instead of an unknown class.
- **Wildcard class constants open at both ends.** `@param self::*OTHER* $x` covers every constant whose name contains `OTHER`.
- **Overriding a method a parent gets from a trait inherits its docblock.** When a parent class takes a method from a trait, an override without its own `@param` or `@return` types uses the trait method's.
- **`@phpstan-require-extends` on an interface.** A value typed by an interface that requires a base class, or by an interface extending it, has that class's members.
- **Type aliases stay in the class that declares them.** A `@phpstan-type` alias no longer applies inside the other classes and traits of the same file, and an alias named after a built-in type such as `int` no longer replaces that type.
- **Type aliases naming a class inside a namespace.** A `@var` or `@param` naming an alias such as `@phpstan-type Item Product` resolves to the class in the alias, and an imported alias is taken from the class the import names even when another class in the file has the same short name.
- **`@phpstan-property` wins over `@property`.** When both describe the same property, the vendor-prefixed tag's type is used, as it already was for `@method`.
- **`|null` after a callable that returns `?Foo` belongs to the callable.** `@param Closure(int): ?Foo|null $callback` is a closure that may be `null`, as PHPStan reads it, so it no longer gets the hint that the tag leaves out the `null` of a `?Closure` parameter.
- **HTML after a docblock type is part of the description.** `@return array <b>rows</b>` returns an `array`, instead of reporting an unknown class `b`.

#### Name resolution

- **Code read from a file that is not open uses that file's imports.** The variables an included file assigns, what a file assigns a global, and what a function leaves in a by-reference argument now resolve the class names in that file's code against its own namespace and `use` statements, also before indexing has finished and for library files outside the workspace.
- **A constant named in `defined()` or `constant()` inside a namespace.** `defined('DEBUG')` in namespaced code now hovers and navigates to the global `DEBUG` it checks, not the namespace's own `DEBUG`.
- **A namespace's own constant wins over a global one of the same name.** An unqualified constant in a namespace that declares it is now always the namespace's own, where a constant PHP predefines (such as `PHP_EOL`) or one already loaded from another file could be picked instead.
- **A namespace's own function wins over a global one of the same name.** An unqualified call in a namespace that declares the function now always reaches the namespace's own, where a built-in function or one already loaded from another file, such as Laravel's `now()`, could be picked instead.
- **Return types read from a function's body see its namespace's constants.** A function with no return type that returns an unqualified constant of its own namespace returns that constant's type.
- **A guarded copy of a class no longer hides the real one.** A fallback declared behind `if (! class_exists(Foo::class))` or `if (false)` gives way to the class Composer would autoload, so members only the real class has are no longer reported unknown.
- **A function declared in more than one file resolves to the one PHP calls.** A function that Composer's autoload files declare wins over a copy another package ships, such as Rector's shim of `trigger_deprecation()`, and an unguarded declaration wins over one behind `if (! function_exists(…))`. Which one hover and go-to-definition show no longer depends on which file was read first.
- **A class declared in more than one file reads its own members.** Inside each declaration of a class that several files declare, such as a polyfill's variants, `$this`, `self` and `static` see the members declared there, not another file's.
- **Declarations are found however they are written.** A class, function or constant is no longer unknown, or listed under a cut-off name, because its name or namespace has accented letters, its keyword is in upper case, a comment follows the keyword, the function returns by reference (`function &getRef()`), or it is a later name in `const A = 1, B = 2;`. A namespaced `define('App\\DEBUG', true)` no longer hides the code below it, and text outside the PHP tags is no longer read as code.
- **A class that cannot be loaded is named like any other.** `new \Missing\Foo()` for a class no loader finds, such as one a C extension provides, is now shown as `Missing\Foo` in diagnostics and hover, the same as a class that loads, rather than keeping its leading backslash.
- **`PhpStormStubsMap` resolves.** In a project that installs `jetbrains/phpstorm-stubs`, `JetBrains\PHPStormStub\PhpStormStubsMap` and its constants are no longer reported as not found.

#### Type checking

- **Member access on refined scalars and arrays is reported.** Calling a method or reading a property with `->` on a `non-empty-string`, a `positive-int` or a `list<int>` is now reported, as it already was on a `string` or an `int`. `$value::method()` is left alone wherever the value may be a string, such as an `int|string`, since the string may name a class.
- **`->` on a `class-string<Foo>` parameter is reported.** The parameter holds the name of a class, not an instance of it, so calling a method or reading a property on it with `->` always fails. Completion no longer offers the members of `Foo` there. `$class::` and `new $class` still use `Foo`.
- **An untyped property accepts any value.** A property with no declared type was held to the first class assigned to it, so assigning another one was reported, and so was calling that one's methods. It now reads as every class its class assigns to it, and nothing written to it is reported.
- **Arguments are held to the native type as well as the docblock.** With `@param T $animal` on `add(Animal $animal)`, passing anything but an `Animal` is now reported even on a `Pen<object>`, since PHP throws a `TypeError` for it. With `docblock-type-mismatches = false`, passing `null` to a `Type $x = null` parameter is no longer reported, and neither is a sibling class passed to an inherited method's `self` parameter.
- **An `enum-string<Suit>` is a string.** Passing one, or a `trait-string<…>` or `model-property<…>`, to a `string` parameter is no longer reported.
- **`class-string<BackedEnum>` is an `enum-string<BackedEnum>`.** Only an enum can implement `BackedEnum`, so passing one where the other is expected is no longer reported. The same goes for an interface that extends `UnitEnum` or `BackedEnum`.
- **A closure passed where a string is expected is reported.** A closure handed to a `string` parameter, native or documented, or to a union holding `string`, is now reported, since PHP cannot convert it.
- **An unknown property on an object shape names the shape.** The diagnostic now reads `object{id: string}::$emial` instead of naming an internal class.
- **Classes declared inside an `if`.** The methods of a class declared under a guard such as `if (!class_exists('Foo'))` are now checked like any other class's, and no longer see the variables of the file's top level.
- **Writes to `private(set)` and `protected(set)` properties are checked.** Writing a property from a scope its set-visibility excludes is reported, hover shows the modifier, completion leaves the property out where it is being assigned, and the code actions that promote a property to a constructor parameter keep it.
- **Each magic property method answers only for what it handles.** A `private` or `protected` property read from outside is now reported on a class that declares `__set()` but not `__get()`, and likewise for writes and `unset()`.
- **Changing an object held in a `readonly` array is reported.** `$order->lines[0]->quantity = 2`, and a `foreach` over the property by reference, fail at runtime when `$lines` is a `readonly` array, as any other write to it does.
- **A class can reach the protected members its subclasses add.** PHP allows `$child->helper()` inside the parent class when `helper()` is a protected method the child declares. Such an access is no longer reported as inaccessible, and completion offers those members.
- **Unknown attribute classes are reported.** An attribute whose class does not exist, such as one missing its `use` import or with a misspelled name, now gets an unknown-class warning and the import quick fix, so it is not silently ignored at runtime. PhpStorm's `JetBrains\PhpStorm` attributes are recognised without installing their package. Reported by @IchHabRecht.
- **A check that contradicts a docblock type no longer reports its branch as `never`.** PHP does not enforce `@param`, `@return`, `@var` or a documented element type, so `if ($id instanceof Expr)` on a `@param string $id` now types `$id` as `Expr` inside the branch, and `if (!$item instanceof Block) { throw … }` leaves `$item` as declared. The same goes for `is_*()` checks, PHPUnit's assertions, and a truthiness or `!== null` check on a value documented as only `null` or `false`, and for call results, properties and array entries. A branch that a native type rules out is still `never`.
- **A `@var` for another variable no longer hides a property write.** With `/** @var Entity $loaded */` above `$this->entity = $loaded;`, the property now takes the value written to it.
- **Guarded reads inside closures are not undefined variables.** A read inside a closure or arrow function guarded by `isset()`, `empty()` or `@`, or after an `extract()` or named by a `compact()` in that closure, is no longer reported as undefined. An `extract()` in a function no longer hides a typo in a closure written inside it, which has its own variables.
- **A class may implement a global interface of its own short name.** `class Iterator implements \Iterator` in a namespace is no longer reported as implementing a class.
- **A variadic parameter documented as `array` accepts any argument.** Calls such as Magento's `__('Up to %1 items.', $limit)`, whose `...$argc` carries a plain `@param array $argc`, are no longer reported, since the tag describes the array the arguments are collected into.
- **`bool`, `scalar` and `numeric` fit the union they stand for.** A `bool` is accepted where `true|false` is expected, a `scalar` where `int|string|float|bool` is, and a `numeric` where `int|float|string` is.
- **`int<min, max>` is any `int`.** An `int` returned or passed where a docblock says `int<min, max>` is no longer reported.
- **An `iterable` is not accepted as an array.** Passing an `iterable` to an `array` parameter is reported, since it may be a `Traversable`.
- **Callables are compared by the arguments they need.** A closure that takes fewer parameters than the callable type describes is accepted, one that requires more is not, and a variadic one takes them all.
- **`$this` is checked in classes and bound closures inside a static method.** Members read through `$this` in a method of an anonymous class, or in a closure a `@param-closure-this` call binds, are now checked when that code is written inside a static method, the same as anywhere else. Hover and go to type definition on `compact('this')` there name the same class as `$this` does.
- **Variables a check proves to exist.** In a loop that assigns `$last` at its end, `$last ?? null` and a read behind `!empty($last)`, `$last ?? false`, the `else` of `empty($last)` or a ternary such as `isset($last) ? $last : null` are no longer reported as undefined, as was already the case inside `if (isset($last))`. The `else` of `if (isset($last)):` in the colon syntax is now checked. Contributed by @saeedhosseiinii.
- **Missing properties on the left of `??` are no longer reported.** `$this->label ?? ''` and `$this->cache ??= []` read the property the way `isset()` does, so a property the class does not declare is not an error there. A missing method on that side is still reported.
- **Variables created by taking a reference.** A variable first mentioned as a reference, as in `call_user_func_array($fill, [&$result]);` or `$alias = &$source;`, is no longer reported as undefined.
- **Variables passed to a by-reference parameter by name.** After `fill(out: $result, n: 1);`, `$result` is no longer reported as undefined, and a named argument that is not taken by reference no longer counts as defining its variable.
- **Undefined variables in a dynamic class constant fetch.** An undefined `$name` in `Foo::{$name}` is reported like any other read of it.
- **No unknown members on a class whose parent cannot be found.** When a parent class, interface, or trait is missing, such as a test extending PHPUnit's `TestCase` before `composer install`, the missing class is reported once instead of every member it would have supplied.
- **Object shapes check property types.** An object passed where `object{id: string}` is expected is reported when its `id` property, declared or from `@property`, is an `int`, or when the property is static.
- **Brace offsets in PHP 7 code.** `$s{0}` and `$a{'key'}` are read as `$s[0]` and `$a['key']` instead of being reported as a syntax error that also hid the rest of the function.
- **Trait property conflicts compare the classes, not their spelling.** Two traits declaring a property with different classes of the same short name are now reported, and two naming one class through different imports are not.

#### Laravel

- **Container keys spelled like a global class.** `app('redis')` is now the class Laravel binds to `redis` rather than the `Redis` class of the PHP extension, so its methods are no longer reported as unknown. `$app->make('redis')`, `makeWith()`, `get()` and `App::make()` return the bound class as well, and the key may be held in a variable or a constant. Contributed by @saeedhosseiinii.
- **Commands that extend a base class of the project.** A command whose parent is the project's own class, such as `class Prune extends NightlyTask`, is now known by what that class extends in the end, whatever it is named. Before, only a parent named `…Command` counted, and `Artisan::call('tasks:prune')` was reported as unknown. Contributed by @saeedhosseiinii.
- **`$this->option(key: 'name')` in an Artisan command.** `argument()` and `option()` now take their type from the command's `$signature` when the name is passed as a named argument too. Contributed by @saeedhosseiinii.
- **A config value read with `env('KEY', null)`.** For `'url' => env('APP_URL', null)`, `config('app.url')` is no longer typed as always `null`, which reported every use of it as a mismatch. It reads as `mixed`, as it does for `env('APP_URL')`. Contributed by @saeedhosseiinii.
- **Class names in a macro's signature.** `Collection::macro('firstWidget', function (): Widget { … })` returns the `Widget` its own file imports, so a call from any other file resolves, for a mixin's methods too. Contributed by @saeedhosseiinii.
- **Custom storage drivers in a provider that is not open.** A disk whose `Storage::extend()` closure declares no return type is typed as what the closure builds, without opening the service provider first.
- **`lock()` on a cache store.** `Cache::store('redis')->lock('import', 10)`, and the same call on an injected `Illuminate\Contracts\Cache\Repository`, is no longer reported as an unknown method. It returns a `Lock`, so the calls chained on it complete and are checked. Contributed by @saeedhosseiinii.
- **Your own implementation of a Laravel contract.** A class implementing the `View`, `Auth\Factory` or cache `Repository` contract no longer takes on the methods of Laravel's own class, so a misspelled method on it is reported.
- **Find references through a Laravel contract.** Find references on a method or macro of Laravel's own class, such as `lock()` or `supportsTags()` on the cache repository, now lists the calls on a value typed as the `View`, `Auth\Factory` or cache `Repository` contract, and a search started from such a call finds the same places.
- **`$this` in a closure command.** Inside the closure passed to `Artisan::command()`, `$this` is the command it runs as, so `$this->info()` and `$this->option()` complete and are no longer reported as calls on an unknown type.
- **Eloquent primary keys declared with `#[Table]`.** On a model with `#[Table(key: 'uuid', keyType: 'string')]`, PHPantom now types `$model->uuid` as `string` and offers `whereUuid()` in completion. A `$primaryKey`, `$keyType` or `getKeyName()` that a model gets from a trait is honoured too. Contributed by @lleviathe.
- **Higher-order collection proxies keep the collection's key.** With collection stubs that declare the proxy as `HigherOrderCollectionProxy<'each', TValue, static>`, as Larastan's do, `$users->each->delete()` is `Collection<int, User>` instead of taking the method name as its key. A custom collection keeps its own type arguments, and a relation method mapped through `$users->map->posts()` names the model, not the proxy.
- **Relation properties keep their key type.** `$user->posts` is `Collection<int, Post>`, and a model's custom collection gets the arguments it declares, as the relation's `get()` returns them.
- **Static calls on a class-string union.** `$class::find(1)` with `$class` typed `class-string<User>|class-string<Post>` is `User|Post|null`, and `$class::all()` gives each model's collection. `Model::find(1)` on the base model is `Model|null`.
- **Calls on a union or intersection of models.** A relation method called on `User|Account` returns a relation for each model, and `newQuery()`, `query()` and the other query factories called on `User&HasRoles` return `Builder<User&HasRoles>`.
- **Callbacks passed to a relation's `chunk()` and `each()` know their models.** `$user->posts()->chunk(100, fn ($posts) => …)` hands the callback `Collection<int, Post>` instead of an unresolved template.
- **Many-to-many models carry their pivot.** The models a `BelongsToMany` or `MorphToMany` relation returns have the pivot under its accessor, `pivot` or the name `as()` gives it, everywhere the relation hands them out: `first()`, `find()`, `paginate()`, the relation's property, and the callbacks of its `chunk()` and `each()`.
- **A string that names no class is not read as one.** A string passed to a parameter that takes either a class name or some other string, such as the table name in `belongsToMany(Podcast::class, 'podcast_member')`, no longer becomes a class of that name. The relation keeps the base `Pivot` model.
- **Reading an item off a paginator can be `null`.** `User::paginate()[0]` is `User|null`, as the paginator's `offsetGet()` declares.
- **`#[UseEloquentBuilder]` naming a class that is not a builder is ignored.** Laravel only uses the attribute's class when it is an Eloquent builder, so `query()` on such a model now returns Eloquent's own builder.
- **Eloquent aggregates are not the query builder.** `Invoice::where('paid', true)->sum('amount')`, `max()`, `avg()` and other calls that Laravel declares as `mixed` are now `mixed` instead of `Builder`, so passing the result to a function that takes a number is no longer reported. Reported by @CicerBro.
- **`selectResultSets()` returns its result sets.** `DB::selectResultSets()` is typed as a list of row arrays, one per result set, instead of a single list of rows.
- **Model columns in a project without `config/database.php`.** The columns a model's migrations create now type its attributes when the project keeps the framework's default database configuration, instead of leaving them `mixed`.
- **The framework's default config keys with a custom vendor directory.** A project whose `composer.json` moves the vendor directory now finds Laravel's own config defaults, so keys such as `config('app.name')` resolve there too.
- **Hovering a date variable shows `Carbon`.** A variable holding a model's date attribute showed an internal placeholder name on hover.
- **`#[CollectedBy]` with a class name in a string.** `#[CollectedBy('App\PostCollection')]` now gives the model its collection, and a named argument is ignored, as Laravel ignores it. `#[UseEloquentBuilder]`, `#[UseFactory]` and the other model attributes read a named argument too.
- **Artisan's own options are not reported unknown.** `$this->option('help')`, `'verbose'` and the other options every command has are accepted, and `hasArgument()` and `hasOption()` are no longer reported for a name the signature lacks, since asking is their purpose.
- **`with()` on a variable holding a view passes data to it.** After `$view = view('profile')`, a later `$view->with('title', …)` now counts as data passed to `profile`, so the variables it passes are no longer reported missing.
- **`get_defined_vars()` passed to `view()` hands the template its scope.** The variables in scope at the call now satisfy the template's signature, a variable there with the wrong type is reported as a type mismatch, and data passed as `view()`'s third argument counts too.
- **A view, route, config or translation name chosen by a condition.** In `view($compact ? 'orders.compact' : 'orders.full')`, and with `??`, `?:` or `match` in place of the ternary, each name is now checked, navigable and found by find references, as a name written on its own is.
- **A package's view directory wrapped in `realpath()`.** A service provider that calls `$this->loadViewsFrom(realpath(__DIR__ . '/../resources/views'), 'pkg')` now registers the namespace, so `view('pkg::card')` resolves instead of being reported as unknown.
- **A custom builder set through a trait is recognised.** A model that gets `newEloquentBuilder()` from a trait now uses the builder it returns, so `Order::query()` is an `OrderBuilder<Order>` and the builder's own methods are no longer reported as unknown.
- **An annotated `MorphTo` relation types its property.** With `@return MorphTo<Post|Video, $this>`, `$comment->commentable` is now `Post|Video|null` rather than `Model`, so passing it to `associate()` is no longer flagged. Reported by @florenceboettger.
- **A `decimal` cast is a numeric string.** A model attribute cast to `decimal` or `decimal:2` is now typed `numeric-string`, which is what Eloquent returns, rather than `float`.
- **`#[Table]` and `#[Connection]` with a named argument.** A model declared with `#[Table(name: 'event_records')]` or `#[Connection(name: 'analytics')]` now uses that table or connection instead of the default.
- **More migration column helpers.** `rememberToken()` adds a nullable `remember_token` column, and `numericMorphs()`, `ulidMorphs()` and their nullable forms add the `_type` and `_id` columns.
- **An `@method` tag that widens `query()` keeps the model on the builder.** A model docblock such as `@method static Builder<static>|User query()`, which IDE helpers write, no longer replaces the builder `User::query()` returns, so `User::query()->get()` is a `Collection<int, User>` and `User::query()->each(fn (User $user) => …)` is not reported. A custom builder set with `protected static string $builder` is now recognised as well. Contributed by @Dio77799. Reported by @Grldk.
- **A model subclass builds with its own factory.** `Dog::factory()` on a model that inherits `HasFactory` from `Animal` is now `DogFactory` when it exists, instead of the factory `Animal`'s `@use HasFactory<AnimalFactory>` names, so `DogFactory`'s methods resolve.
- **Model attributes from migrations, casts and accessors are not renamed from a read.** Renaming `$post->published` changed that one read and left the column, the `$casts` key and the other reads behind. Rename is no longer offered there. An accessor still renames from its method, and a relationship from either side.
- **Go to definition on a model method call goes to the method.** When a model's `$casts`, `$fillable` or `casts()` lists an attribute with the same name as a method or scope, `Flight::active()` and `$flight->archived()` now jump to `scopeActive()` and `archived()` instead of the array entry. Reported by @carlos-andres.
- **Query builder closures know their query.** In `$query->where(function ($q) { … })`, `->whereExists()`, `->orderBy()` and the other subquery methods of Laravel's query builder, `$q` is the builder, and in `->join('posts', function ($join) { … })` `$join` is the `JoinClause`.
- **Commands run with `callSilent()` are checked.** An unknown command name in a console command's `$this->callSilent('…')` is reported, as it is for `call()` and `callSilently()`.
- **Closure commands are known.** A command registered with `Artisan::command()`, in `routes/console.php` or a service provider, is no longer reported as unknown. Its name completes, jumps to the registration and shows its arguments and options on hover, and its parameter array completes.
- **A policy registered for a model applies to its subclasses.** Ability checks on a subclass of a model with a registered policy are judged by that policy, as Laravel does when the subclass has no policy of its own.
- **A gate defined by a class method leads to that method.** For `Gate::define('delete-post', [PostPolicy::class, 'delete'])`, the `'PostPolicy@delete'` form and `Gate::resource()`, go to definition on the ability offers the policy method alongside the `define()` call, and hover names it. A plain list passed to `Gate::resource()` now registers abilities named by position, as Laravel does.
- **A config `default:` argument is not read as a key.** In `config(default: 'x', key: 'app.name')` and the `Config` facade's methods, only the `key:` argument is checked and navigates, wherever it is written.
- **Existence checks are not reported as unknown names.** `Config::has()`, `config()->has()`, `Lang::has()`, `Lang::hasForLocale()` and `View::exists()` no longer report the name they ask about as unknown. It still completes and navigates.
- **Find references on a config key includes Blade templates.** Reads such as `{{ config('app.name') }}` are listed alongside the PHP ones.
- **Migrations that change tables in raw SQL or in a loop.** A table altered through `DB::statement()` or changed inside a loop, a `try` block or a callback no longer reports its added columns as unknown attributes. When a migration changes a table whose name PHPantom cannot work out, the check stays silent for every model.
- **Livewire 4's view locations are view roots.** Templates in the directories Livewire 4's `component_locations` and `component_namespaces` settings name (by default `resources/views/livewire` and `pages::`) are views by those names, so `view()` and `@include` calls naming them are no longer reported as unknown. A `<livewire:…>` tag is checked against the components in every location the config names.
- **A Laravel application in a subdirectory of the workspace is read from its own directory.** When the workspace is a monorepo opened at its top, with the application in a folder such as `backend/`, its views, config, routes, translations, `.env`, assets and auth model are found there, so `view()` names and `Auth::user()` resolve instead of being reported. Reported by @hertz1.
- **Creating a missing Inertia page stays inside the page directory.** A page name with `..` segments, such as `Inertia::render('../../x')`, is reported as unknown but no longer offers to create a file outside the project. Reported by @bhavyamalhotra2210.
- **Migrations and `config/database.php` changed outside the editor.** After a `git pull` for example, Find References includes the migrations it added or changed, and a key added to `config/database.php` is no longer reported as unknown. Contributed by @whallysson.
- **String keys with a declared facade alias.** A project that declares a global class extending a facade, such as `class Cache extends \Illuminate\Support\Facades\Cache {}`, keeps completion, go-to-definition and diagnostics for the names passed to it, as in `Cache::store('redis')`.
- **Routes come back after their file changes on disk.** When a route file changed on disk, after a branch switch for example, its routes could stay missing until the next change to a route file. Rate limiters declared in a route file created on disk are now found too. Contributed by @whallysson.
- **Laravel names no longer miss an edit made while they are collected.** A config key, view, translation, gate ability, validation rule or rate limiter added while PHPantom was still reading the project's files could stay unknown until a later edit. The same goes for event listeners and Blade components, for files that change on disk, and for abilities a policy inherits.
- **Service providers changed outside the editor.** Macros, gates, event listeners, middleware, the morph map and other registrations a provider adds now update when the provider changes on disk, after a `git pull` for example, instead of only after a restart. Reported by @niksteklo34.
- **Artisan commands changed outside the editor.** A command added, renamed or removed on disk, by `git pull` or `make:command` for example, is now picked up right away instead of only after a restart.
- **Routes of packages installed outside `vendor/`.** In a package that Composer installs outside `vendor/`, a named route or a rate limiter declared in a file that is not open was reported as unknown, and was missing from completion and go-to-definition. Contributed by @whallysson.

#### Blade templates

- **Optional variables of a template.** A variable a Blade or Tempest template checks for, as in `{{ $title ?? 'Home' }}`, `@isset($note) … @endisset` or `@if (! empty($note)) … @endif`, is no longer reported as undefined where the check covers it, the content of a Tempest component tag included. A read outside of the check is still reported. Contributed by @saeedhosseiinii.
- **A Blade child widening its layout's type is reported once.** The declaration is still reported, but the `@extends` line no longer repeats it.
- **A `@props` default gives its prop a general type.** `@props(['type' => 'info', 'open' => false])` types `$type` as `string` and `$open` as `bool`, since a caller may pass any other value, rather than as the default's own value. A default whose type cannot be worked out, such as a call to an unknown function, leaves its prop `mixed` instead of untyped.
- **A one-line `@php // comment @endphp` ends at `@endphp`.** The rest of the template is no longer read as part of the comment and reported as syntax errors. The same goes for `<?php // comment ?>`.
- **The variable `@error` binds is not reported unused.** An `@error` block that never reads `$message`, or a `@session` or `@context` block that never reads `$value`, no longer gets an unused-variable hint. A variable of that name the template assigns itself and never reads is still reported.
- **`@includeIf` no longer reports a missing view.** It renders nothing when the view does not exist, so a name with no template behind it is not a mistake. `@include` and the other render directives still report one.
- **`@break(2)` and `@continue(2)` in Blade leave that many loops.** An integer argument is now read as a level, as Blade compiles it, rather than as a condition, so code the jump skips is no longer treated as reachable. A level below one counts as one, so `@break(0)` always leaves the loop.
- **A Blade layout's imports type the variables it hands its children.** A layout that writes `@var User $user` after `@use('App\Models\User')` now gives every template that extends it an `App\Models\User`, not a global `User`.
- **`$message` in `@error` is a `string`.** It no longer hovers as the literal `''`, and `$value` in `@session` and `@context` reads as `mixed`, the type of the stored value.
- **Variable completion after a `$` on a `@foreach` line.** In a Blade echo on the same line as `@foreach`, and in PHP after a docblock on the same line, typing `$` lists the variables in scope again.
- **References to a component class land on the tag name.** Find references on a Blade or Livewire component class lists each `<x-card … />` use at `x-card` instead of the tag's closing `/>`, and renaming the class no longer writes the new name into the tag.
- **Blade closes blocks whatever their case.** `@endpushonce`, `@endPush` and other built-in directives written in a different case than usual pair with their opener instead of being reported as unclosed.
- **Code lenses in Blade templates sit on the right lines.** A template no longer gets reference lenses over unrelated lines near its top, a function declared in an `@php` block gets its lens on its own line, and a reference list that includes a template shows each use where the template wrote it.
- **Inlay hints in Blade templates only describe calls the template wrote.** An echo such as `{{ $user->name }}` no longer shows a `value:` hint, and a directive's arguments no longer show `args:`. A call written in the template keeps its hints.
- **Signature help and named arguments in Blade templates only describe calls the template wrote.** Inside an echo or a directive's parentheses, signature help no longer shows a signature the template never wrote, and completion no longer offers its parameters, such as `doubleEncode:` or `locale:`, as named arguments.
- **Blade and Tempest templates no longer show hints in the wrong place while typing.** Inlay hints, code lenses, semantic tokens and highlights wait for the template to be reprocessed after an edit instead of answering for its previous text.
- **Component method return types in Blade views.** After a call such as `$featuredPost()->`, completion offers the returned object's members and diagnostics flag misspelled names. Contributed by @shuvroroy.
- **Generic component properties in Blade views.** A property typed by one of the component's `@template`s gives its view variable the template's bound, or `mixed` when it has none, instead of a class that does not exist.
- **Self-typed component properties in Blade views.** A component property typed `self`, `static` or `parent` gives its view variable the class it names, so `$next->` offers the component's members.
- **`$app` is defined in every Blade template.** Laravel shares the application with all views, so `{{ $app->getLocale() }}` is no longer reported as an undefined variable and its members complete.
- **No unknown-component report for a bare tag a package path answers.** `<x-badge>` reaches a template a package registered with `Blade::anonymousComponentPath()` under a prefix, as Laravel resolves it, so it is no longer reported as unknown.
- **Formatting a Blade template whose tags do not pair up on every path.** A closing tag inside an `@if`, such as the `</div><div class="row">` that starts a new row, no longer shifts the lines after it, and neither does a `<li>` or `<option>` whose end tag is left out, or a `<span>` inside another.

#### Testing

- **Mockery mocks keep the mocked class on every Mockery version.** `Mockery::mock()`, `spy()`, `namedMock()` and the `mock()` helpers now give the classes their arguments name, also on Mockery 1.6.13 and later, so the mock is accepted where the class is expected and its methods are checked. A string naming several classes, an `alias:` or `overload:` mock and a partial mock's `[method]` list are read too.
- **A `setUp()` that always ends the test no longer needs the parent's.** A hook whose every path skips, fails or throws, through `markTestSkipped()`, `markTestIncomplete()`, `fail()` or a `throw`, is no longer told to call `parent::setUp()`.
- **`@covers` and `@see` can name a namespaced function.** `@covers \App\formatPrice` now navigates to the function and is no longer reported as an unknown class.
- **Codeception's generated actor actions.** The actions `codecept build` writes for a suite's actor, such as `$I->amOnPage()`, now complete and navigate when `composer.json` leaves the support folder to Codeception's own autoloader, as a new Codeception project does, and are read again after a rebuild. Reported by @Hamid-Alizadeh.
- **Data providers of Codeception unit tests.** A `Codeception\Test\Unit` test's data provider that is protected or not static is no longer reported, since Codeception calls it itself. Reported by @Hamid-Alizadeh.
- **A private member a bound closure uses is not reported unused.** A private method, property or constant used only in a closure that `@param-closure-this`, `Closure::call()`, `Closure::bind()` or `bindTo()` binds to its class counts as used, wherever in the project the closure is written.
- **A private method a test annotation names is used.** A private data provider or Cest hook named only in a docblock, such as `@dataProvider rows` or `@before login`, is no longer reported as unused. Reported by @Hamid-Alizadeh.
- **A missing coverage target is reported as a method.** `@covers \App\Calculator::add` naming a method that does not exist was reported as a missing constant.
- **A parent hook called only from a closure is not called.** A `setUp()` or `tearDown()` whose only `parent::setUp()` sits in a closure or arrow function is now reported as skipping the parent's, since the closure may never run.

#### Other frameworks

- **Magento GraphQL schemas changed on disk are picked up.** A `schema.graphqls` changed outside the editor, such as by `git pull`, is now read again instead of keeping its old names until a restart.
- **Variables in TwigStan's type assertions.** A variable read in `{% assert_type %}`, `{% print_assert_type %}` or `{% dump_type %}` now hovers with its type, navigates, and counts as a read of the variable, as it does anywhere else in the template.
- **DBAL query builder strings are not treated as entity classes or fields.** With Doctrine ORM installed, the table and column names written in DBAL's query builder calls are no longer flagged by `unknown_class`, coloured as classes or fields, completed as entity fields, or reached by hover, go-to-definition, find references and rename of a class or property with the same name. Reported by @devnix.
- **A Doctrine repository whose template is not the entity.** `getRepository()` binds the entity to a custom repository's template only when that template is the entity type it passes to `EntityRepository<T>`. A repository with an unrelated template, or with two, is returned as its plain class.
- **No PHP class names in YAML and XML where no class is taken.** Completion in a configuration file, such as on a Magento `system.xml` section's `id`, no longer lists PHP class names matching the typed word. These files complete only where they name something.
- **Drupal hooks navigate right after startup.** A hook implementation opened while the project was still being indexed could go to its own function instead of the hook's documentation and the core call that fires it, until a file documenting hooks changed.
- **Find references on a documented Drupal hook works across its whole name.** With the cursor on the `hook_` of a `hook_*()` function in an `*.api.php` file, the hook's implementations and invocations are now listed, as they already were on the rest of the name.
- **XML configuration is read as XML.** An XLIFF message holding `&amp;` or a CDATA section is declared, an attribute after a `>` in another attribute's value (such as a route's `condition`) is read, and elements written with a namespace prefix are recognised, in Symfony, Doctrine and Magento files alike.
- **A Symfony service fetched by its class is typed.** `$container->get(Mailer::class)` is a `Mailer`, as `$container->get('App\Mailer')` already was.
- **A Twig `for` variable ends with its loop.** The loop's variable is no longer offered, or shown on hover as set by the loop, in its `{% else %}` branch or after `{% endfor %}`, and a template included after the loop no longer receives it.
- **Symfony, Yii and Tempest applications in a monorepo subdirectory.** When the workspace opens at a monorepo's top with the application in a folder such as `backend/`, its templates, bundle resources, aliases, params, migrations, view paths and discovery are read from that folder rather than the workspace root, as Laravel applications already were.
- **Symfony, Twig and Doctrine through a distribution.** A project that requires a distribution such as Sylius, which installs Symfony, Twig and Doctrine for it, now gets their support, as one that requires them directly does.
- **The contents of `{% verbatim %}` are text.** Template names, blocks and translation keys in Twig code that a template only shows are no longer completed, navigated or reported as if the template used them.
- **Twig tags with a mapping inside another are read to their end.** In `{{ include('card.html.twig', {options: {wide: true}}) ~ footer }}`, `footer` now completes, hovers and navigates like any other variable.

#### Completion, hover, and editor features

- **Strings passed as named arguments complete.** `usort($rows, callback: 'by_')`, `$container->get(id: 'app.')` and `User::with(relations: 'po')` now offer what the positional argument does. The names are those of the parameter you wrote, not of the one at that position. Strings passed to a constructor, as in `new Listing('by_')`, now complete by the parameter's type too.
- **Parameters of a route or view passed by name complete.** `route(name: 'users.show', parameters: ['` now offers the keys the positional call does, whichever order the arguments are written in. The same goes for the parameters of Drupal and Yii routes and of Yii views, the parameters of an Artisan command, and the property path of a Drupal `ConfigTarget`.
- **Go to type definition through a generic receiver.** On a property or method of a value such as `Box<Payload>`, go to type definition now jumps to `Payload`, the type hover shows, instead of finding nothing.
- **Hover on a by-reference argument shows the value passed in.** Hovering `$arr` in `array_pop($arr)` now shows the array before the call, not after it, so the call's own type is right too. A variable the call creates, such as `$matches` in `preg_match()`, still shows what the call leaves in it.
- **Go to definition follows the right copy of a class.** When several files declare the same class, jumping to one of its methods now opens the same file as jumping to the class, instead of sometimes landing in another copy. A declaration in the current file still takes precedence. Contributed by @whallysson.
- **Hover on a call names the class `static` stands for.** Hovering a method called on a class or on a value of one, such as `query` in `Invoice::query()`, now shows `Builder<Invoice>` instead of `Builder<static>`. Contributed by @whallysson.
- **A chain keeps track of `static`.** The result of `$this->fluent()` or `static::make()` used in a chain is now still `static`, as it already was when assigned to a variable first, while a chain that reaches another object, such as `$this->parent->fluent()`, gets that object's class.
- **Class constants are no longer offered through `@mixin`.** A mixin forwards only methods and properties, so `Foo::` no longer completes the constants of a `@mixin` class, and hover and go-to-definition no longer follow them.
- **Go to definition prefers a real property over a `@property` tag.** When one trait of a class declares a property and another documents it with a `@property` or `@method` tag, go to definition now opens the declaration, which is what PHP uses, rather than the tag.
- **Docblock tags complete in Emacs.** Typing `@par` in a docblock now offers `@param` in editors that don't treat `@` as part of the word, where tag completions used to be filtered out. Reported by @gjm.
- **Completing a namespace-qualified function name adds no import.** With `use Psl\Vec;`, completing `Vec\m` now inserts `Vec\map()` and no longer adds an unused `use function Psl\Vec\map;`. Only functions in the namespace the typed name reaches are offered, and a name reachable only from the global namespace gets a leading `\`. Reported by @TunaMaestro.
- **Files with old Mac line endings.** In a file whose lines end with a bare carriage return, diagnostics, edits, highlights and other positions now land on the right line instead of all piling up on the first.
- **Go to definition, rename and hover right after typing answer for the new text.** A request sent before PHPantom had caught up with the last edit could jump a line off, rename nothing, or describe the code as it was before the edit. Completion also sees the edit it was triggered by, and an edit just made in another open file counts too, such as a method added to the base class.
- **Completion inside PHP tags in an HTML attribute.** In a template such as `<a href="<?= $block-> ?>">`, member completion now lists the members, as it does anywhere else in the file.
- **Workspace symbol search ranks a namespaced exact match first.** Searching for `Handler` lists `Zeta\Report\Handler` ahead of the classes, functions and constants that only contain the name, so it no longer drops out of the results when many symbols match. Reported by @carlos-andres.
- **No signature help inside comments and strings.** Typing `foo(` in a comment or a string no longer shows `foo`'s signature.
- **A cancelled search no longer leaves its progress bar up.** Cancelling Find References or Go to Implementation while it scans the project now ends the progress it started. Reported by @fenndooscar.
- **Shape keys starting with `-` are quoted.** A key such as `'-'` shows as `array{'-': string}`, which other PHPDoc tools read back as the same key.
- **Closure hints in a call nested in another call to the same function.** In `array_map(fn ($row) => array_map(fn ($cell) => …, $row), $rows)`, the hints on the inner closure now come from the inner call instead of the outer one.
- **Generated docblocks see the class around the method.** Typing `/**` above a method fills in `@return` and `@throws` from what `$this` and the class's other methods return and throw, instead of falling back to `mixed`. A method that returns `new static()` is documented `@return static`.
- **Closure types with a compound return type are written unambiguously.** Hover and generated docblocks write `Closure(int): (int|string)` with parentheses, so other PHPDoc tools no longer read the `|string` as outside the closure.
- **Navigating to an anonymous class.** Go to definition on `$this` or `self` inside an anonymous class, and go to type definition on `$this` or a variable holding one, jump to its `new class` expression instead of going nowhere.
- **Hover names the workspace folder or path a library symbol comes from.** A class or function from another folder of a multi-root workspace, an `[indexing] include` path outside the project, or a `[stubs]` path is labelled with that folder or path instead of a transitive `vendor` package, and its functions and constants rank with your direct dependencies in completion. A namespaced function called by its imported name shows its package as well. PHP's own functions and classes keep their PHP label when a stub path, such as a phpstorm-stubs checkout, declares them again. Reported by @sully-vian.
- **A file pulled twice as it opens gets its diagnostics both times.** A client that asks for a file's diagnostics twice without an edit in between no longer gets an empty set for the first request, so a tool that opens a file, checks it and closes it reports the file's problems. Contributed by @lleviathe.
- **Variable completion offers `$this` where there is one.** It is no longer offered inside a static closure, and is offered inside a closure a call binds to an object, such as a Pest test written outside any class.
- **`self::` and `static::` in a trait with `@phpstan-require-extends`.** Completion offers the required class's constants and static methods, as `$this->` already did.
- **Claude Code no longer sees outdated diagnostics after an edit.** Results from before an edit, at line numbers that no longer match the file, are not reported to the agent as new findings.
- **Claude Code follows files changed by shell commands.** A file rewritten or deleted by a command the agent runs, such as a formatter or `git checkout`, is picked up within a second instead of keeping its old contents until the agent next edits it.
- **Hover shows `readonly` properties.** A property declared `readonly`, promoted as one, or belonging to a `readonly` class shows the keyword in its hover.
- **DNF types are spelled as PHP writes them.** A union holding an intersection shows as `(A&B)|null` in hover and anywhere else a type is written out, instead of `A&B|null`, which is not valid PHP.
- **Tables in docblocks show as tables.** An HTML table in a docblock, such as the list of flags `file_put_contents()` accepts, now shows in hover as a Markdown table instead of a single line of raw HTML. Reported by @sully-vian.
- **Paths concatenated from several strings resolve.** `require 'lib/' . 'file.php'` and `require __DIR__ . '/lib/' . 'file.php'` now link to the file and work with go-to-definition. Laravel, Symfony and Yii paths written this way resolve too, as do Symfony route imports that start with `dirname(__DIR__)`.
- **Deleted files drop out of workspace diagnostics.** With workspace diagnostics on, every file that once had a problem was sent to the editor again on each update for the rest of the session, even after it was fixed or deleted. It is now cleared once and then left out.
- **Closing a file without saving clears its unsaved problems.** With workspace diagnostics on, an editor that requests diagnostics could keep listing a problem that only existed in the discarded edit.
- **Array keys of a function declared further down the file.** Typing `$x['` or `later()['` without the closing quote now offers the keys when the function that returns the array is declared below the cursor.
- **Unsaved edits are not replaced by the file on disk.** Looking up a class, function or constant could read an open file from disk and put that version over the one being edited, so a class renamed in the editor was unknown under its new name until the next keystroke. Such a lookup now reads the open file from the editor, also when it was opened through a symbolic link. A name that another file declares too is found there once the open file gives it up, and one whose own file is only half typed, below an unclosed comment for example, stays known. Closing a package's file without saving brings back the classes it has on disk. Contributed by @whallysson.
- **Override completion leaves out `final` members.** A `final` constant is no longer offered in a class body, and a `final` method or constant no longer offers the version it overrides from further up the hierarchy.
- **Completing a method name after `abstract function` writes an abstract method.** The declaration now ends in `;` instead of getting a body, and inherited methods that already have a body, which PHP does not allow to be made abstract, are no longer offered there.
- **A function declared inside a method body is not completed as a class member.** Naming a nested function, or a `static` variable, no longer offers the methods and properties the class could override.

#### Code actions

- **Removing the first member of a class leaves no blank line behind.** Removing an unused member that opens the class body also removes the blank line that separated it from the next member.
- **The inline `@var` suggestion for a closure keeps its signature.** Above `$fn = fn (): int => 1;` the suggested `@var` is the closure's own type instead of `callable(): mixed`.
- **The inline `@var` suggestion for a value containing `;`.** Above an assignment of a closure with a body, or of a string such as `'a;b'`, the suggested `@var` is the value's type instead of the placeholder `Type` or a wrong guess.
- **Generated methods take only the parameters the parent declares.** Implement methods, override completion and Extract interface added a parameter for a `@param` tag that names none in the signature, which PHP refuses as incompatible with the parent.
- **Generated methods return the class the parent declares.** Implement methods and override completion wrote a return type that names a class through the parent file's import or namespace, such as `find(): Item`, as the same short name, which named a different class in the new file. It is now written so it names the parent's class.
- **A docblock that mentions `@return` in its text still gets the tag.** Quick fixes that add a missing `@return`, such as the one for Magento's web API, no longer take a description that mentions the tag for the tag itself.
- **Extract variable keeps the code's behaviour.** It is no longer offered where moving the expression in front of its statement would change what runs, such as a loop condition, an `elseif`, an unbraced `if` body, an arrow function or a default value, or on a place that is assigned to, incremented, passed to `isset()` or `unset()`, taken by reference, or walked by a `foreach` by reference. The declaration goes before the start of a statement that spans several lines, and the action now works in top-level code.
- **Extract function keeps the code's behaviour.** The new function's parameters accept what the selection could be entered with, so extracting an early-return `if` no longer types them with what the `if` narrows its variables to afterwards, and returned values carry the types the selection leaves them with. It is no longer offered for code that depends on the function it runs in, such as a `yield`, a `$$name`, a reference assignment or a `global` or `static` declaration.
- **Extract function works on statements inside a block.** Statements in a loop body, an `if` branch, a `switch` case, a `try`, `catch` or `finally` block, or a closure can now be extracted, not only whole statements of the function body. It is not offered for a selection with a `break` or `continue` that leaves a loop outside it, or one that shares a line with code it leaves out.
- **Inline variable keeps the code's behaviour.** It is no longer offered when a read has to stay a variable (in `isset()`, `empty()`, a closure's `use`, a by-reference argument or `new $class`), when a variable, property, static property or array element the value reads may change before a read (including through a call), when `extract()`, `compact()` or `$$name` can reach the variable, or when a read is not always reached by the assignment, such as after an `if` that assigns it. A value that becomes an operand gets parentheses where precedence needs them, and one a string cannot hold is not inlined into it.
- **Generated return types for `new static()` are valid.** Adding a missing return type to a method that returns `new static()` writes the class, and a docblock generated on `/**` documents `@return static`, instead of the `static(Foo)` or `static()` no docblock can spell.
- **Return type fixes in a namespace name the right class.** Adding or updating a return type from a PHPStan diagnostic writes a class through the file's imports and namespace, or fully qualified. It used to write `App\Foo` inside `namespace App`, which names `App\App\Foo`.
- **Docblock and return type fixes tell classes that share a short name apart.** Updating a docblock now corrects a tag naming `\Pen` where the signature names `App\Pen`, and leaves alone one that spells the same class another way. Removing a return type PHPStan reports unused removes only the class it names, also when the file imports that class under an alias.

#### Imports

- **An import used in another letter case is used.** `use Lib\Widget;` is no longer reported as unused, or removed by the quick fix, when the file writes the class as `new widget()`. The same goes for `use function`. Constants keep their case, as in PHP. Contributed by @saeedhosseiinii.
- **Imports of a file with a syntax error are left alone.** "Remove all unused imports" and `fix --rule unused_import` deleted an import that only the broken part of a file uses, such as the type of a parameter that has no name yet, and "Sort use statements" moved imports into the class when the last one had no `;` yet. `fix` lists the files it skipped for this. Contributed by @whallysson.
- **Organizing imports on save reads the last edit.** Changing the type of a parameter and saving at once could remove the import of the new type and keep the import of the old one. Contributed by @whallysson.
- **Importing a class after a multi-line group import.** Adding an import to a file that has a `use App\Enums\{ … };` written over several lines now places it after the closing `};` instead of inside the braces. Contributed by @eric-hansen.
- **Importing a class below an import that has no `;` yet.** The new `use` statement goes right after the unfinished import instead of inside the class that follows. Renaming a namespace and aliasing an import no longer read the code below such an import as part of it either.
- **Page text starting with "use" is not an import.** In a file that mixes HTML and PHP, a line of text such as `use this form` no longer counts as an import, so a new `use` statement is not written into the page.
- **`@var $item Item` with the variable first keeps its import.** The class such a tag names now counts as a use of its import, and go to definition and Find References reach it.
- **Class completion imports classes from namespaces below the file's.** Completing a class from `App\Deep` in a file in `namespace App` adds its `use` statement instead of inserting a short name that points at `App\` instead.
- **`namespace` completion in path repositories and monorepo subprojects.** The namespace a file's folder implies is now offered first there too, as it already was for the project's own directories.
- **Imports used in `static` initializers and `@method` defaults are not reported unused.** A class named only in `static $x = new Foo();` or in a `@method` parameter default such as `$format = DateTimeInterface::ATOM` now counts as a use of its import. Reported by @earthiverse.

#### Rename, references, and move

- **A package listed under `[indexing] include` is searched and edited like project code.** A path below `vendor/` that `include` names, such as a package developed from a source checkout, now counts as your own code, as the documentation says. Find references, call hierarchy, rename, workspace diagnostics and the reference counts cover it, and the other installed packages stay library code. Contributed by @magicsunday.
- **The variable of an inline `@var` follows a rename wherever the tag is.** Find References and rename now include the variable a `@var` names above an `if`, a loop or a template's `?>`, in each of several tags stacked above one statement, and when it is written before the type.
- **Rename refuses a name that is already taken.** Renaming a method, property or constant to a name the class already has, inherits, gets from a trait or that a subclass declares is refused, and so is a function, constant or class renamed to one its namespace already declares, or a variable renamed to one already in scope. A function or constant is also not renamed to a name a calling file imports, or to one that would make a call reach a different function or constant than before. The message names what holds the name.
- **Callables that name a method by string are references to it.** Find references, rename, go to definition and hover now cover `[$this->mailer, 'deliver']`, `['App\Mail\Mailer', 'deliver']` and `'App\Mail\Mailer::deliver'`, whatever expression the array names the receiver with. Reported by @carlos-andres.
- **Private members of a parent and a child class stay apart.** Where both classes declare a private property, method or constant of the same name, Find References, rename and the reference counts now cover only the one you asked about, as PHP treats them as separate members. A parent's private member is also kept apart from a public or protected one a subclass declares.
- **Magic methods cannot be renamed.** Rename is no longer offered on `__construct`, `__toString` and PHP's other magic methods, and a rename sent anyway for something that cannot be renamed changes nothing.
- **Renaming a class leaves its global namesake alone.** Renaming `App\Support\DateTime` also rewrote the uses of PHP's own `DateTime` all over the project, and Find References listed them. The global alias of a class, such as Laravel's `\Cache`, is still listed with its references and keeps its name in a rename. A rename started on an alias is refused, and says which class to rename instead. Contributed by @whallysson.
- **Calls on a property the method has just assigned.** Find References and rename missed `$this->data->getData()` after `$this->data = new DataObject()`, and a PHPUnit expectation such as `$this->repository->method('find')`, when the property's declared type is less exact than what was assigned and every call in the file starts at `$this`.
- **Methods called on a template's `$this` are references.** In a template outside any class, such as a Magento `.phtml` file, a call on the `$this` that a `/** @var Block $this */` tag types now shows up in Find References and in the method's reference count. Contributed by @tim-bezhashvyly.
- **`@see Foo::bar()` and `@see Foo::$bar` name different members.** Where a class has a method and a property of the same name, a comment that names one no longer counts as a reference to the other. It kept the method from being renamed, and renaming the property changed the name of the method in the comment. `@covers` and `@uses` work the same way, and a rename started on `@see Foo::$bar` now renames the property's declaration too. Contributed by @whallysson.
- **A rename started in a comment respects interfaces.** Renaming a method from `@see Order::total()` is now refused where renaming its declaration is, when an interface or abstract class requires the method, instead of renaming the interface's method too.
- **A bare `@see Foo::bar` names one member.** Where a class has a property, a constant or a method of the same name, a comment that does not say which one it means is now a reference only to the member that go-to-definition opens, and is renamed only with it. `@covers Foo::bar` and `#[CoversMethod(Foo::class, 'bar')]` always name the method.
- **A `@see` target may end a sentence.** `@see Order::total().` in a docblock now navigates, links in hover, and is renamed with the method, whether a full stop, comma, semicolon or colon follows the name. The same goes for a `@link` tag that names code.
- **An unqualified `@see total()` is a reference to the method.** Where the documented class has or inherits the method, Find References now lists the comment and renaming the method, from its declaration or from the comment, updates it. A function of the same name no longer counts the comment as its own.
- **Members of an anonymous class are renamed together with their uses.** Find References and rename now include `$this->total()`, `self::total()` and `@see self::total()` inside the anonymous class that has the method, and calls there of a method it inherits. They no longer count as uses of a class written around it or earlier in the file.
- **Created views and moved classes stay inside the project.** On Windows, a view name with a drive letter no longer offers to create a file outside the view directory, and `phpantom_lsp move` refuses a destination that a `..` in the autoload paths would take outside the project.
- **Calling an object is a reference to its `__invoke()`.** Find References and the call hierarchy of an `__invoke()` method now include the places that call the object, such as `$action(1)`, `($this->action)(1)` and `$action(...)`, not only `$action->__invoke(1)`. Contributed by @whallysson.
- **A variable that names a member is renamed with its other uses.** Hover, go to definition, Find References and rename now include `$method` in `$this->$method()`, `$this->{$method}()` and `static::$method(...)`, and `$name` in `Foo::{$name}` and `Foo::$$name`. Renaming the variable left those behind, which broke the code.

#### Indexing and configuration

- **A stub class also holds in the file that declares the class it corrects.** A call made in that file, through a parameter or `$this`, now returns the type the stub gives the method instead of a mix of the stub's and the file's own.
- **`[indexing] exclude` applies to stub packages installed with Composer.** Excluding a package such as `jetbrains/phpstorm-stubs`, or part of it, now stops its declarations from replacing PHPantom's own, and editing the exclude list takes effect without a restart. Reported by @emilmolner.
- **A class declared twice survives deleting one file.** With `strategy = "composer"`, deleting the PSR-4 file of a class that a directory in `autoload.classmap` also declares now leaves the class resolving to the other file, where it was reported as unknown until a restart.
- **Composer's classmap with a class name in another encoding.** With `strategy = "composer"` or `"none"`, a classmap listing a name that is not UTF-8, such as the one `symfony/cache` declares, was ignored as a whole. Only that one entry is skipped now.
- **Functions a package's autoload file loads with `require` or `include`.** A vendor package whose `autoload.files` entry pulls in the file that declares its functions (as react/async 3.x does) no longer reports those functions as unknown. Before, only `require_once` was followed. Reported by @devnix.
- **Open files update when files change on disk.** A class created, changed or deleted outside the editor, by a code generator or a branch switch for example, is reflected in the diagnostics of the open files that use it right away, instead of after they are next edited or saved. The same goes for edits to `.phpantom.toml` and for adding or removing a workspace folder.
- **A class changed on disk no longer sticks to its old version.** When a file changed outside the editor while the project was being indexed, or while diagnostics or another request were reading it, its classes could keep their old members, so go-to-definition and completion missed the new ones.
- **Another workspace folder no longer shadows your installed packages.** When a checkout of a package your project requires is open in the same window, classes resolve to the version in `vendor/` instead of the checkout. The other folder still supplies what neither the project nor its dependencies declare.
- **Files added while the server runs rank by where they live.** A class, function or constant in a file created after startup, such as one added under `vendor/` or in another workspace folder, ranks in completion like a dependency instead of like the project's own code.
- **The first requests after opening a project are answered.** Go-to-definition, hover or completion asked for while the project was still being indexed, as an editor does the moment it restores open files, could come back empty because the class they named was not indexed yet. They now wait for the class index, which takes well under a second on most projects, and answer in full. In a Laravel project the same goes for package views and components, and for `$this` in the view of a Livewire component or a Filament page or widget.
- **Quick edits to YAML, XML and Twig files are kept.** Editing, saving or closing such a file while an earlier version of it was still being read, including while the project is first indexed, no longer leaves navigation and references on the older text.
- **Subclasses added by a settings change.** When a change to the indexing settings brings more libraries in, a member only one of their classes adds to a type is recognised right away instead of after a restart.
- **Packages whose autoload path starts with a slash.** A dependency that maps its namespace to `"/"` no longer makes indexing walk the whole filesystem, whether it is installed or opened as the project itself, and one that uses a path such as `"/src"` has its classes found. Contributed by @saeedhosseiinii.

#### Command line and external tools

- **Stopping a project tool stops everything it started.** When PHPStan, PHP_CodeSniffer, PHPMD, Mago or an external formatter times out or is cancelled, the processes it started, such as the PHP process behind a wrapper script or PHPStan's parallel workers, now stop with it instead of running on in the background.
- **An `analyze` path that holds a PSR-4 directory is checked in full.** `phpantom_lsp analyze public` checks every file under `public/`, not only the PSR-4 directory inside it, and a path inside `vendor/` is checked too. `fix` and `format` take paths the same way.
- **Semantic export covers Blade and Tempest templates.** A template's declarations, symbol occurrences and calls are now exported, with ranges in the template's own text, and its parse errors point at the template instead of past its end.
- **Semantic export resolves members on several possible classes.** A member access whose receiver can be one of several classes resolves when they share the member's declaration, and otherwise lists each declaration it reaches in `candidate_symbols`. Template parameters are no longer reported as unresolved classes, PHPUnit's `@covers ::method` is a method occurrence, and an array of two strings that names no method is not a callable.
- **Semantic export names global constants read in a namespace correctly.** An unqualified constant such as `PHP_EOL` in namespaced code is exported under the global constant's name when the namespace declares no constant of that name.
- **Project tools run on files opened during startup.** PHPStan, PHP_CodeSniffer, PHPMD and Mago now check every file that was open while the project was still being indexed, instead of waiting for it to be saved or opened again. After the workspace is trusted, they check every open file, not just one.
- **`fix` and `format` only rewrite the project's own files.** Files reached through a symlink out of the project, or through a configured path outside it, are still read but no longer rewritten, unless you name the path on the command line. An `[indexing] include` entry such as `../shared` is treated as library code, as documented, rather than as part of the project.
- **`phpantom_lsp init` asks again for an invalid PHP version.** Answering with quotes, such as `"8.3"`, wrote a config file that could not be loaded.
- **Semantic export treats calling a returned value like calling any other value.** A call such as `$factory->make()()` is exported as a function call with no symbol, instead of as a call of a method named `make()`.
- **Formatter rules limited to a file extension apply.** php-cs-fixer and phpcbf now see the extension of the file being formatted, so a PHP_CodeSniffer rule with `<include-pattern>*.phtml</include-pattern>` is followed when a `.phtml` file is formatted. Reported by @earthiverse.
- **Files a `mago.toml` excludes are not formatted.** The built-in formatter leaves the files listed under `excludes` in `[source]` and `[formatter]` alone, in the editor and in `phpantom_lsp format`, as `mago fmt` does. See [Code Formatting](configuration.md#code-formatting).
- **Mago configs are read in full.** Settings that a `mago.toml` takes from other files through `extends` now apply to the built-in formatter and decide which Mago diagnostics run, and a config written as YAML, JSON or `mago.dist.*` is found.
- **The built-in formatter keeps parentheses the code needs.** `-(-$x)` is no longer rewritten to `--$x`, and `(throw $e) ?? $b` keeps its parentheses.

#### Performance and stability

- **Laravel projects no longer risk a freeze while classes load.** Two requests loading Laravel classes at the same moment could wait on each other for good, most likely right after startup or an edit to a many-to-many relation.
- **A deleted class no longer slows every search down.** Until `composer dump-autoload` ran again after a class file was deleted, every Find References, rename and go-to-implementation re-checked every Blade view. Contributed by @whallysson.
- **Many conditional changes to a Doctrine query builder no longer stall analysis.** A builder changed in a long run of `if` blocks, such as fifteen optional `addSelect()` calls, could take over a minute to analyse, even from another file. It is now quick, and the builder is still typed as the builder, though its results are no longer typed by the DQL once the branches build too many different queries. Contributed by @Beehtrix. Reported by @francma.
- **Arrays built under varying keys no longer exhaust memory.** A function that writes to one array under a key that is one of a few strings, such as `$totals[$paid ? 'paid' : 'due'] = …`, or that fills a nested array inside loops, could take many gigabytes of memory and never finish, as some files of WordPress and Drupal core did. Such an array now reads as `non-empty-array<string, …>` once it holds more shapes than are worth telling apart, and the file is analysed in a fraction of a second. Reported by @itsmewes and @fapdash.
- **Very long expressions no longer crash the server.** A generated file holding an expression of tens of thousands of `.`, `+`, `&&` or `||` operators, or a fluent chain of thousands of calls and property reads, is indexed and analysed instead of overflowing the stack, in the editor and in `analyze`. A chain of 4,000 calls is checked in under a second instead of 49.
- **Closures nested in generic call arguments no longer slow analysis down sharply.** A file that passes closures to a templated function, each inside the body of the one before, is analysed in a fraction of the time it used to take as the nesting deepens.
- **A corrupt `.phar` no longer crashes the server.** An archive whose header claims more files than it holds is skipped during indexing instead of aborting the process. Reported by @bhavyamalhotra2210.
- **A project file that leads to a device no longer hangs or crashes the server.** A symlink, or an entry in Composer's generated autoload files, that points at something like `/dev/zero` or a pipe is skipped instead of read.

### Internal

- **A Magento playground.** `examples/magento/` is a Magento 2.4 store with one module and one theme, for trying PHPantom on Magento code, with runtime checks of what the module declares and of the classes Magento generates for it. Benchmarks measure memory on a Magento store and completion on a store with many modules.
- **Laravel name and Blade completion benchmarks.** CI measures completion of route, config, view, and translation names, and of variables and members in a Blade template typed by its signature. Contributed by @shuvroroy.
- **The semantic export tests pass again.** A method called on a `new` expression, such as `(new Child())->shared()`, is exported with the method it reaches again. Contributed by @whallysson.

## [1.1.0] - 2026-11-24

### Added

#### Editing and navigation

- **Named arguments follow the parameter they name.** A label such as `name:` in `new SelectField(name: 'x')` or `$field->render(name: 'x')` jumps to the parameter it fills, hovers as it, highlights with it, shows up in its references, and renames with it. When that parameter promotes a property, the label moves with the property as well. Contributed by @AbyssWaIker.
- **Signature help for invokable objects.** Calling an object, as in `$action('x')`, `app(TestAction::class)('x')` or `(new TestAction())('x')`, shows the parameters of its `__invoke()` method, and the arguments are checked against them. Reported by @beholdr.
- **`use` imports fold.** A file's block of `use` statements folds as one region, the same way a method body does. It is reported as an imports region, so `"editor.foldingImportsByDefault": true` in VS Code opens files with it already folded. Contributed by @tim-bezhashvyly.

#### Diagnostics

- **Built-ins newer than the project's PHP version.** A function, class, method, or constant the target PHP version does not have yet, such as `str_contains()` on a project requiring PHP 7.4, is reported with the version it needs and left out of completion. A polyfill's declaration takes precedence, and code behind `function_exists()`, `class_exists()`, `method_exists()`, `defined()`, or a `PHP_VERSION_ID` check is not reported.
- **Named arguments to a class without a constructor.** `new Point(x: 1)`, or an attribute written the same way, on a class that neither declares nor inherits a constructor is reported, the same error PHP throws. A class whose parent or trait cannot be found is left alone.

#### Laravel

- **Middleware names in Laravel controllers.** In a controller's `$this->middleware('auth:admin')` call, you can complete the guard, jump to its configuration, and see a diagnostic for a misspelling. This follows the controller's parent classes, including application-specific base controllers. Contributed by @shuvroroy.

- **Authorization abilities on typed user models.** In calls such as `$customer->can('update', $post)`, complete the ability, jump to its policy, or see why it does not apply to the model. Contributed by @shuvroroy.

- **Laravel connection names follow the receiver's type.** Connection names in instance calls and model or job properties now complete, navigate, show hover details and references, and report unknown names against the appropriate config file. Contributed by @shuvroroy.

### Fixed

- **Go to a global class's member from a file with a same-named class.** `\Tag::make()` written in a file that declares `App\Tag` now jumps to the global `Tag`, not the class in the current file.
- **Linux binary crashing on older x86_64 CPUs.** The 1.0.0 Linux x86_64 binary stopped at startup with "Illegal instruction" on processors without AVX2. Release binaries for x86_64 run on any 64-bit x86 CPU again. Reported by @zobo.
- **Completion after a heredoc or nowdoc closed mid-line.** A heredoc or nowdoc whose closing label is followed by more code on the same line, as in `User::raw(<<<'SQL' … SQL);`, no longer stops completion for the rest of the file. Reported by @zweimach.
- **Trailing comments no longer fold the code beside them.** Comments at the end of consecutive lines of code, as in `$a = 1; // first`, used to fold as a comment block that hid the code on the following lines.
- **Framework names passed to a nullable or union receiver.** A template, service, route or other name passed to a call on a `?Factory` or `Factory|Mailer` receiver now navigates, completes and is checked the same as one on a plain `Factory`.

### Internal

- **Faster CI builds and benchmarks.** Test runners share a compiled suite and matching benchmark builds are reused. Performance checks keep the same thresholds and wait for background diagnostics before measuring memory. Contributed by @shuvroroy.

## [1.0.0] - 2026-11-23

### Added

#### Command line

- **Filter `analyze` by diagnostic code.** `--code unused_import` reports only that code and `--exclude-code unused_import` leaves it out. Both are repeatable and work with `--severity` and every output format. Contributed by @stubbedev. Reported by @nguyentranchung.
- **`fix` replaces deprecated calls.** The new `deprecated_usage` rule rewrites every call to a function or method whose `#[Deprecated(replacement: "...")]` names a replacement, across the whole project. An import the rewrite leaves unused is removed in the same run.

#### Editing and navigation

- **Expected argument values.** Inside an argument whose parameter declares `#[ExpectedValues]`, as `pathinfo()`, `phpinfo()`, `extract()` and many other built-in functions do, the values it expects are offered first. A flag argument keeps offering the flags it does not combine yet after each `|`, and a string argument offers its expected strings inside the quotes.
- **Make a parameter explicitly nullable.** A typed parameter with a `null` default, which PHP 8.4 deprecates, gets a quick fix that writes the `null` into its type: `?string` for a single type, `int|string|null` for a union. It also fixes PHPStan's `parameter.implicitlyNullable` report from anywhere on the line.
- **Go to declaration.** On a method call or a method's own declaration, go-to-declaration jumps to the interface or abstract method it implements. Where there is none, it lands where go-to-definition does.
- **Go to an included file.** Go-to-definition on the path of a `require` or `include`, such as `require __DIR__ . '/db.php'`, opens the file, as do the other paths that are document links, for editors that do not follow document links. Paths required inside an array or a call's arguments are links too.
- **Format selection.** Formatting a selection reformats only the lines it covers, with whichever formatter the project uses, in PHP files and Blade templates alike.
- **Alias an import, or remove its alias.** On a `use` statement, a code action imports the class under an alias, such as `use Illuminate\Database\Eloquent\Collection as EloquentCollection;`, and switches every name in the file that reaches it through the import. On an aliased import, another removes the alias and switches them back. Renaming an alias, in the `use` statement or anywhere the file writes it, renames it in that file only and leaves the class alone. None of these go ahead when the new name would clash with one the file already uses. Reported by @DarkGhostHunter.

#### Diagnostics

- **Objects used as strings.** Echoing, concatenating, interpolating, or casting to `string` an object whose class has no `__toString()` is reported, since PHP throws an `Error` there. It is an error when the class is final or an enum, and a warning when a subclass could still add the method.
- **Private members nothing uses.** A private method, constant, or property its class never uses is dimmed, with a quick fix that removes it. A private property the class writes but never reads is dimmed too, and one it reads but never writes, and that has no default, is reported since it always holds `null`. Members a framework reads or writes by reflection, such as Doctrine's mapped fields, are left alone.
- **Unused parameters.** With `unused-parameters = true` under `[diagnostics]`, a parameter a function, closure, or method never reads is dimmed, as long as it comes after the last one the body does read. Methods whose signature an interface, a parent class, or a possible override dictates are left alone, and so is any parameter whose name starts with `$_`.
- **Functions that can end without returning.** A function, method, or closure whose return type does not accept `null` is reported as an error when it can reach its closing brace without returning a value, since PHP throws a `TypeError` there. A body that always ends in a `throw`, an `exit`, or a call to a `never`-returning function is left alone, and so is a `switch` whose cases cover every value its subject can hold, or an `if` whose condition always holds there.
- **Using the result of a `void` call.** Reading the result of a function or method declared `void`, whether assigning it, passing it on, testing it in a condition, or returning it, is reported as a warning, since the value is always `null`. A call that is a statement of its own is left alone.
- **Unhandled exceptions.** With `unhandled-exceptions = true` under `[diagnostics]`, a `throw`, or a call to something that declares `@throws`, is reported when no `try` catches the exception and the function or method does not list it in `@throws`. An "Add @throws" quick fix adds the tag. Exceptions extending `RuntimeException`, `LogicException` or `Error` are left alone, and `unchecked-exceptions` changes that list.
- **Catches nothing can reach.** A `catch` for an exception that nothing in its `try` can throw is reported as a warning. Each class of a multi-catch is judged on its own. A `try` that calls anything not declaring what it throws with `@throws` is left alone, since that call could throw anything.
- **Values no enum case is backed by.** A `from()` call with a value no case of the enum is backed by, such as `Status::from('Active')` when the case is backed by `'active'`, is reported as an error, since it throws a `ValueError`. The same value passed to `tryFrom()` is a warning, since the call always returns `null`.
- **Unknown named arguments.** A named argument no parameter of the function, method or constructor takes, as in `$mailer->send(subjct: 'Hi')`, `new Length(mni: 3)` or an attribute such as `#[Assert\Length(mni: 3)]`, is reported, the same error PHP throws. A call that reaches `__call` or `__callStatic`, which accepts any name, is left alone.
- **Docblock tags that drop a nullable hint's `null`.** A `@param string $name` on a `?string $name` parameter, or a `@return string` on a `?string` return type, gets a hint, and the "Update docblock" action adds the `|null`. A tag that refines the type, such as `@param non-empty-string`, is left alone.
- **Switch diagnostics off.** `enabled = false` under `[diagnostics]` turns off every diagnostic in the editor, external tools included, for projects where you only want completion and navigation. `analyze` still reports everything. `phpantom_lsp init` asks about it first, along with every other diagnostic setting.
- **Leave out mismatches some members of a union fit.** With `partial-union-mismatches = false` under `[diagnostics]`, an argument, return value or property assignment such as an `array|string` passed to a `string` parameter is no longer reported. Only a value no member of which fits is. On by default. Reported by @kereszturi-kevin.
- **Check type mismatches against native types only.** With `docblock-type-mismatches = false` under `[diagnostics]`, an argument, return value or property assignment is only reported when it breaks the native type and would throw a `TypeError`. Mismatches against outdated docblocks in legacy code no longer bury the real errors. On by default. Reported by @kereszturi-kevin.
- **Members only some classes of a union declare.** With `partial-union-members = true` under `[diagnostics]`, a method or property that some classes of a union declare and others do not is reported, the way PHPStan reports it at level 7. Off by default.
- **`#[\Override]` with nothing to override.** A method or property marked `#[\Override]` that no parent class or interface declares is reported, the same fatal error PHP raises when it loads the class.
- **Conflicting trait properties.** A class that gets the same property from two traits, or from a trait and its own body, with a different type, visibility, modifier or default is reported, the same fatal error PHP raises when it loads the class.
- **Destructuring offsets an array cannot have.** `[$a, $b] = $map` on a string-keyed array, or `['email' => $email] = $row` on a shape without that key, is now reported, since the target ends up `null` with a warning at runtime.
- **Refinement types are enforced against their base type.** A plain `string` passed where a `non-empty-string` is declared, an `int` where a `positive-int` or `int<1, 100>` is, or a `bool` where `false` is, is now reported, the way PHPStan reports it.
- **Writes to `@readonly` properties.** A property marked `@readonly` in its docblock (or with the Psalm or PHPStan spelling) is now held to the same rules as a native `readonly` one: a write from outside its class, or after the constructor has initialized it, is reported. Psalm's allow-private-mutation tags are respected.
- **Typo fixes for unknown views and templates.** A Laravel view or Twig template name that nothing declares now offers to change it to the closest declared names, ahead of the quick fix that creates the missing file.
- **Discarded `#[\NoDiscard]` results.** Calling a function or method marked `#[\NoDiscard]` as a statement of its own, without using its result or casting it to `(void)`, is now reported, the same warning PHP 8.5 raises.
- **`match` expressions that miss a value.** A `match` without a `default` arm whose arms leave an enum case, `true`, `false`, `null`, or one of a set of literal values unhandled is now reported, since that value throws `UnhandledMatchError`. Cases an earlier check has already ruled out need no arm.
- **Dynamic member names that cannot name a member.** A property name written as an expression that holds an array or an object without `__toString()`, and a method name that is not a string, are now reported, since PHP throws an `Error` for them. A `Stringable` object still names a property, but never a method.
- **Properties `clone()` writes are checked.** The properties PHP 8.5's `clone($object, [...])` sets on the copy are checked like an assignment: a property the class does not have, one the calling code cannot write, or a value of the wrong type is reported. The keys also jump to their property and follow it through find-references and rename.
- **Typed properties nothing initializes.** A typed property with no default that only its own class can assign, and that the class never does, is now reported, since reading it throws. Properties a framework fills through an attribute count as initialized, and so do the generated identifiers and version fields of Doctrine entities. A public one is reported where it is read: on an object fresh from `new`, before anything writes it. A readonly property the constructor assigns twice is reported too.
- **Arrays in variables that miss a required key.** An array held in a variable that lacks a key the parameter's shape requires, such as one left by `$config = []` or by `unset($config['port'])`, is now reported, as an array written in the call already was.

#### Type inference

- **Class constants as docblock types.** A docblock type that names class constants, such as `@param Status::ACTIVE $status`, `@return self::STATUS_*`, or `@param Foo::class|Bar::class $name`, now stands for the values those constants hold. A `switch` with a case for each of them counts as covering every value, and passing anything else is reported.
- **Each enum case is a type of its own.** Comparing an enum with one of its cases, or a backed enum's `value` with a case's backing value, narrows it to that case, or to the cases left, in `if`/`elseif` chains, guard clauses, `match` arms and strict `in_array()` checks, and a value known to be one case reads that case's own `name` and `value`. A case passed to a `value-of<T>` template no longer reports every other case's value as a mismatch.
- **Array shapes are sealed.** An array with a key that a shape like `array{foo: int}` does not declare no longer satisfies it, whether the key is written at the call site or comes from the value's own declared shape. Write `array{foo: int, ...}` to accept other keys.
- **Static file paths.** Paths built from `__DIR__`, `__FILE__`, and `dirname()` keep their known values across files and inherited constants. Contributed by @shuvroroy.
- **Properties a trait leaves to its users.** Inside a trait, a property the trait reads but does not declare is typed from what the classes using the trait declare it as, when all of them do, so completion and type checks work on it as on the trait's own properties.

#### Testing

- **Mocked method names.** The method a mock is told to expect, in PHPUnit's `$mock->method('…')`, Mockery's `shouldReceive('…')` and its siblings, and a Laravel facade's `shouldReceive('…')`, completes from the mocked class, navigates, shows up in find references, renames with the method, and is reported when the mocked class has no such method.
- **Prophecy doubles.** A prophecy from `prophesize()` completes the methods of the class it doubles, and a call to one jumps to that method and takes an argument token such as `Argument::any()` in place of any argument.
- **`setUp()` and `tearDown()` that skip the parent.** A test's `setUp()`, `tearDown()`, `setUpBeforeClass()` or `tearDownAfterClass()` that never calls the base test case's is reported, with a quick fix that adds the call.
- **Data providers PHPUnit cannot call.** A PHPUnit test's data provider that is not public, or from PHPUnit 10 on not static, is reported, with a quick fix that adds the modifier. A provider a test names but nobody declared can be created with a quick fix.
- **Create a test for a class.** A code action on a class, or on one of its public methods, writes its test where the class's test CodeLens looks for it, in the test directory's namespace, extending the project's base test case, covering the class, with a test method for each public method or just the one under the cursor. A project with a `Pest.php` gets a Pest file instead.
- **Go to a class's tests, and back.** The CodeLens on a class now also lists the tests named after it, mirrored under an `autoload-dev` root (`App\Billing\Invoice` and `tests/Unit/Billing/InvoiceTest.php`), Pest files included, not only the tests whose coverage metadata names it. A test gets a CodeLens that opens the class it tests.

#### Blade templates

- **Code actions in Blade templates.** Quick fixes and refactorings now work in Blade templates. An import is added as a `@use` directive, and an unused one is removed. An action that would have to change markup the template did not write as PHP, such as extracting a variable out of an `{{ }}` echo, is not offered.
- **Blade templates use the project's blade-formatter.** A project that installs [blade-formatter](https://github.com/shufo/blade-formatter) and configures it with a `.bladeformatterrc.json` now gets its Blade templates formatted by it, with the project's settings and `.bladeignore`, instead of by the built-in reindenter. Set `blade-formatter` under `[formatting]` to choose the command or turn it off.
- **Unknown Blade and Livewire components.** A `<x-…>` or `<livewire:…>` tag that names no component class or template is reported. A quick fix changes it to the closest component name, or creates the component: an anonymous component's template, a component class with its template, or a Livewire component. Tags under a prefix PHPantom cannot list, or that a package registers under names only known at runtime, are not reported.

#### Laravel

- **Go to a relation from its name.** Go-to-definition on a relation name in `with()`, `load()`, `whereHas()` and the other relation methods jumps to the relationship method. Each segment of a dotted path such as `'posts.author'` goes to the relation on the model the path has reached, including inside an eager-loading constraint closure.
- **Container call parameters.** The parameter keys passed to `app()->call()` complete from the callable's parameters and go to them. Contributed by @shuvroroy.
- **Laravel asset paths and Inertia pages.** The paths `asset()`, `mix()`, `@vite` and `Vite::asset()` name, and the pages `Inertia::render()`, `inertia()` and `Route::inertia()` render, complete from the files on disk, jump to the file, and are reported when nothing is there. An unknown Inertia page gets a quick fix that creates it. Page directories and extensions are read from `config/inertia.php`.
- **Laravel related classes.** Code lenses on an Eloquent model go to its factory, policy, observers, migrations, API resources, and custom collection, and a factory, policy, or observer gets one back to its model. An event lists the listeners that handle it, whether registered or discovered from their `handle()` type hint, and a listener links to the events it handles.
- **Eloquent column attributes.** Columns a model lists in class attributes such as `#[Fillable(['name'])]` or `#[Hidden([...])]` now complete on the model and in queries like those in `$fillable` and `$hidden`, and `#[Fillable]` columns are offered first in `create([...])` and `fill([...])`. Attributes and properties combine and inherit the way Laravel applies them. Contributed by @shuvroroy.
- **Eloquent attribute-array completion.** Complete model columns in calls such as `User::create(['name' => …])`, with fillable attributes first and existing keys omitted. Column suggestions also cover more query methods and Laravel's column-name PHP attributes when available. Contributed by @shuvroroy.
- **Laravel validation strings.** Validation rules and their referenced fields, database columns, and enum values now complete and navigate, with hover documentation and diagnostics for unknown rules and message keys. Suggestions follow the project's installed framework and custom rules. Contributed by @shuvroroy.
- **Morph aliases and config keys complete as array keys.** Registered aliases are suggested for the keys of `Relation::morphMap([...])`, and config keys for the keys of `Config::set([...])` and `config([...])`. Contributed by @shuvroroy.
- **Plural and singleton resource routes in Laravel.** Routes registered with `Route::resources()`, `Route::singleton()` and their API and plural variants now complete, navigate, and are no longer reported as unknown. Resource names with stray slashes or empty segments get the same route names Laravel gives them. Contributed by @shuvroroy.
- **Morph aliases resolve in column comparisons.** Comparing a model's polymorphic type column with a registered alias now offers completion, hover, go-to-definition, and find-references, and reports unknown aliases when the morph map is enforced. Query filters and property comparisons recognize the columns declared by the model's relationships, including custom names and inherited relations. Contributed by @shuvroroy.
- **Routes on Laravel controller methods.** A CodeLens above each controller action lists the routes that reach it, with their HTTP verb, URI and name, and jumps to where each is registered. Resource routes and routes inside a `Route::controller()` group count too.
- **Laravel rate limiter names.** Names registered with `RateLimiter::for()` complete, navigate to their registrations, and report misspellings in `throttle:name` and `new RateLimited('name')`. Contributed by @shuvroroy.
- **Laravel middleware names.** The middleware aliases and groups a route names in `->middleware()`, `->withoutMiddleware()`, or a controller's `#[Middleware]` attribute complete, navigate to where they are registered and to the middleware class, show up in find references, and are reported when nothing registers them. Hover shows the class an alias runs with the parameters it takes, or the middleware a group runs. The framework's own, those `bootstrap/app.php` or an HTTP kernel registers, and those a package adds are all known.
- **Create missing Laravel routes.** An unknown route name now offers a quick fix that adds a named route stub to the project's routes file, ready for you to finish. A routes file loaded under a group's name prefix gets the name without it. Contributed by @shuvroroy.
- **Config key hover shows the value.** Hovering a key in `config('app.name')` now shows what it holds: the value as written in the config file, or for an `env()` read, the environment variable, its default, and what `.env` sets it to. Values of variables whose names look like credentials stay hidden.
- **Unknown methods on Eloquent models and builders.** A method call that a model or its query builder does not answer, like `$order->getTotl()` or `Order::query()->paidd()`, is now reported, since Eloquent throws for it at runtime. Dynamic `where{Column}()` calls, scopes, and macros are still accepted. In an app that turns on `Model::preventAccessingMissingAttributes()` or `Model::shouldBeStrict()`, an unknown attribute on a model whose table the migrations declare is reported too.

#### Symfony

- **Symfony form options.** The keys of the options array a form builder's `add()`, a form factory's `create()`, or a controller's `createForm()` passes complete from the options the form type accepts, its parent types and the installed type extensions included, and jump to where each is declared. An option the type does not accept, such as `'requird'`, is reported.
- **Symfony constraint options in validation mappings.** The options a YAML or XML validation mapping gives a constraint, such as `min` in `- Length: { min: 2 }` or an XML `<option name="min">`, complete from the options the constraint takes. An option it does not take, such as `mni`, is reported.
- **Symfony serializer groups.** A group named in the `groups` of a serialization context, from `serialize()`, `normalize()`, and a controller's `json()` to `#[Context]` and `#[MapRequestPayload]`, completes, jumps to every `#[Groups]` and serializer mapping that puts a member in it, and lists its references.
- **Rename reaches YAML and XML configuration.** Renaming a class, a controller action, or a namespace rewrites its occurrences in Symfony and Doctrine configuration in the spelling each file uses, escaped backslashes included, and the rename can be started from the configuration file itself. When a namespace's directory moves with it, the `resource:` and `exclude:` paths that point into it follow. Contributed by @sidux.
- **Symfony service IDs and container parameters.** In a Symfony project, a service ID or parameter declared in YAML, XML, or a PHP configurator completes, jumps to its declaration, and lists its references wherever configuration or code names it, from `@app.mailer` and `%app.sender%` to `$container->get()` and `#[Autowire]`. An application's own `app.` name that nothing declares is reported. Contributed by @sidux. Reported by @Bleksak.
- **Symfony services that bundles and the container builder declare.** The service IDs and parameters an installed bundle declares in its own configuration complete, jump to their declaration, and type `$container->get()`, and so do the ones a kernel, an extension, or a compiler pass declares with `register()`, `setAlias()`, `setDefinition()`, `setParameter()`, or `getKernelParameters()`. A parameter set under a name built at runtime, like `'app.' . $key`, leaves the names it can produce unreported. A configurator's `parent()` and the `%name%` placeholders in its arguments are read as the service and parameter they name.
- **Symfony route names.** In a Symfony project, a route name declared by a `#[Route]` attribute, the routing YAML or XML, or a PHP routing configurator completes, jumps to its declaration, and lists its references wherever a controller or a Twig template builds a URL to it, from `generateUrl()` and `redirectToRoute()` to `path()` and `url()`. Names are followed through the imports that load them, bundles' own routing files included, along with the ones Symfony derives from a route, such as `contact.en` for a localized one. A route name nothing declares is reported, unless the router is configured to load its routes some other way. Contributed by @sidux. Reported by @Bleksak.
- **Symfony translations.** In a Symfony project, a translation key declared in a YAML or XLIFF catalogue completes, jumps to its entry in every locale, and lists its references wherever PHP or a Twig template translates it, from `trans()`, `TranslatableMessage`, and `t()` to the `trans` filter. A key is looked up in the domain the call names, and a domain jumps to its catalogues. A key spelled like one (`demo.title`) that nothing declares is reported, in a domain the project's own catalogues hold and no installed bundle ships. Contributed by @sidux. Reported by @Bleksak.
- **Symfony Twig templates.** In a Symfony project, a template name completes, jumps to its file, and lists its references wherever a controller, an email, or another template names it, from `render()` and `#[Template]` to `extends` and `include`. A template the application's `templates/` directory does not hold is reported, with a quick fix that creates it, unless the project has a Twig loader of its own that could serve it. Contributed by @sidux. Reported by @Bleksak.
- **Names a lookup is written to miss.** A route, template, or container parameter looked up inside a `try` that catches the exception a missing name throws, or on a router or Twig environment the file builds itself as tests do, is not reported as unknown.
- **Symfony forms, validation, and bundle configuration.** In a Symfony project, a form field and a property in a YAML or XML validation mapping jump to the data-class property they name and show up in its references and renames, and a form field completes from that class. A validation constraint jumps to its class. A bundle configuration key in `config/packages/` completes, jumps to the key the bundle's own configuration schema declares, and lists its references. Contributed by @sidux.
- **Symfony events and Messenger.** In a Symfony project, an event name dispatched by `dispatch()` completes, jumps to every listener that subscribes to it, whether through `#[AsEventListener]`, `getSubscribedEvents()`, or a `kernel.event_listener` tag, and lists its references. The method a subscription names jumps to the method, and one that does not exist is reported. A Messenger bus name jumps to its declaration in the Messenger configuration and completes, and one the configuration does not declare is reported. A CodeLens on a message class opens the handlers that receive it, and one on a handler opens its message. Contributed by @sidux.
- **A kernel that moves the configuration directory.** When the application's kernel overrides `getConfigDir()` with a path under the project directory, services, parameters, routes, and bundle configuration are read from there instead of `config/`. When it returns a path that cannot be worked out, the names that configuration would declare are no longer reported as unknown.
- **Symfony services and parameters are typed.** In a Symfony project, `$container->get('app.mailer')` is the class the service is declared with, through any aliases, and `getParameter('app.sender')` has the type of the value the parameter is declared with. A query bus's `HandleTrait::handle()` returns what the message's handler returns.
- **Decorated services.** A service that decorates another, in a Symfony services file, a Drupal `*.services.yml`, or a PHP configurator, takes over its ID, so a lookup of that ID is typed as the decorator's class as well as its own. The ID a YAML `decorates:` names jumps to its declaration and counts among its references.
- **Methods a service definition calls.** A method named under a service's `calls:` in a Symfony services file or a Drupal `*.services.yml`, or in XML's `<call method="…">`, jumps to its declaration, completes from the public methods of the service's class, and counts among the method's references.
- **Event subscriber maps built in code or keyed by constants.** A subscriber's `getSubscribedEvents()` is read when it builds its map by assignment (`$events[KernelEvents::REQUEST][] = ['onRequest', 10];`) as well as when it returns one, and a key written as a class constant declares the event name the constant holds, which makes the constant that event's definition for navigation and Find References. Contributed by @giuseppe-esposito-87.

#### Doctrine

- **DQL variables.** A variable a DQL join declares through an association, like `t` in `JOIN u.team t` or `->join('u.team', 't')`, stands for the entity the association targets, so its fields complete, jump to their property, and are reported when the entity does not map them. A variable the query uses but nothing declares is reported, following the query builder through the methods that create, return, or receive it, and through branches that declare the variable on only some paths.
- **DQL in expression objects and builders from other methods.** The DQL an expression object is built from, like `new Expr\OrderBy('u.name')` or `new Expr\Andx([...])`, is read like any other query builder fragment: its fields complete, jump to their property, and are reported when unmapped, and text Doctrine cannot parse is reported. A fragment added to a query builder that another method returns knows the variables that method declared on it.
- **DQL expressions typed by the database driver.** `SUM()`, `AVG()`, arithmetic, number and boolean literals, and the other `SELECT` expressions whose value differs between MySQL, PostgreSQL, and SQLite are typed the way the project's driver returns them, its PDO options and the PHP version included. The driver is read from the `DriverManager::getConnection()` parameters or a Symfony project's Doctrine configuration.
- **DQL syntax errors.** A `createQuery()` string, or a fragment a Doctrine query builder takes in `where()`, `select()` and the rest, that Doctrine cannot parse is reported where it goes wrong: a missing identification variable, a stray parenthesis, a condition without its comparison.
- **Doctrine entities and repositories link to each other.** In a Doctrine project, a CodeLens on an entity opens its repository, and one on a repository opens its entity, found through the YAML or XML mapping or the usual naming convention. Contributed by @sidux.
- **Doctrine `getRepository()` returns the entity's own repository.** `$entityManager->getRepository(User::class)` is typed as the repository the entity's `#[ORM\Entity(repositoryClass: ...)]` attribute or its YAML or XML mapping names, so the repository's own methods complete, navigate, and are checked.
- **Doctrine entity fields in repository calls.** A repository answers `findBy<Field>()`, `findOneBy<Field>()`, and `countBy<Field>()` for each field its entity maps with attributes or an XML or YAML mapping, typed by the entity. The keys of `findBy()`, `findOneBy()`, and `count()` complete the mapped fields, jump to their properties, and show up in find references, and a field or finder the entity does not map is reported.
- **Doctrine DQL.** Entity classes and fields in a `createQuery()` string or a query builder's `from()`, `join()`, `where()` and the rest complete, jump to their classes and properties, and show up in find references and renames. An entity class that does not exist, or a field its entity does not map, is reported. Reported by @Bleksak.
- **Doctrine query results typed by their DQL.** A query from `createQuery()` or a query builder is typed by what its DQL selects, so `getResult()` and the other result methods return the selected entities or a shape of the selected fields, keyed by the `INDEX BY` field when there is one. An `UPDATE` or `DELETE` returns the number of rows it affects. A query builder keeps its DQL when it is held in a variable, changed in a branch, or returned by a method that sets it up.
- **DQL aggregates, functions, and `NEW` typed.** A `COUNT()` in a query's `SELECT` is an `int<0, max>`, a string function or a `CASE` of strings is a `string`, and a `NEW Dto(...)` row is a `Dto`. An expression whose value depends on the database driver, like `SUM()`, is typed for the driver the project connects with, and stays `mixed` when that is not known. When a query aggregates without a `GROUP BY`, its other columns may be `null`.

#### Twig templates

- **Twig templates outside Symfony.** In any project that uses Twig, from Drupal and Craft to an application that builds its own `Twig\Environment`, a template name completes, jumps to its file, and lists its references wherever PHP renders it or another template extends or includes it, and a name no template holds is reported. The template directories are found from the names the templates reference, with no configuration, and `.html` templates work as well as `.twig` ones. A name that several themes hold jumps to each of them. Reported by @Bleksak.
- **Unknown names in Twig templates.** A template, route name, or translation key that nothing declares is now reported in the Twig template that names it, as it is in PHP, with the quick fixes that change a template name or create the missing template. Creating or deleting a template updates the warnings in the open files that name it.
- **Twig blocks.** In any project that uses Twig, a block jumps to the block it overrides, however many templates up, and a block that overrides nothing jumps to the templates that override it. `block()` and `parent()` jump to the block they render, find references lists a block across the templates that extend, use, or embed each other, and the blocks a template can override complete after `{% block`.
- **Twig filters and functions.** In any project that uses Twig, a filter or function jumps to the PHP method or function behind it, whether the project's own extension declares it or Twig and the packages it installs do, and its hover shows that signature. Filters complete after `|` and functions where an expression starts, and a name no extension declares is reported.
- **Twig template variables.** In any project that uses Twig, a variable a template reads completes where an expression starts, jumps to where it comes from, and says so on hover: the key a `render()` passes it under, what a `#[Template]` action returns, the template that includes or extends this one, a global, or the template's own `set`, `for`, or `types` tag. The hover also shows what the variable holds, and an attribute read off it (`post.title`) completes, jumps to the property or getter Twig reads, and shows that member on hover.

#### Drupal

- **Drupal services.** In a Drupal project, the service IDs and container parameters that core, contributed, and custom modules declare in their `*.services.yml` complete, jump to their declaration, and list their references wherever a services file, `$container->get()`, or `\Drupal::service()` names them, and a lookup is typed by the class the service is built from, or by the class or interface a lookup names by `::class`. A service a module's service provider builds from a class of its own, as the language module does with `language_manager`, is typed as either class. Rename leaves core and contributed extensions alone, as it does vendor code. Contributed by @giuseppe-esposito-87. Reported by @syntlyx.
- **Drupal entity types.** In a Drupal project, an entity type ID declared by an entity class's attribute or annotation completes, jumps to its declaration, and lists its references wherever the entity type manager is asked for it, and `getStorage()` is typed as that entity type's storage, so `load()`, `loadMultiple()`, `create()`, and the other loads return the entity class. An entity query started by `\Drupal::entityQuery()` or a storage's `getQuery()` gives the IDs of that entity type, or their number after `count()`. Test code also sees the entity types its test modules declare. Contributed by @giuseppe-esposito-87. Reported by @syntlyx.
- **Drupal hooks.** In a Drupal project, a hook implementation, procedural or by `#[Hook]`, jumps to the hook's `*.api.php` documentation and to the calls that fire it, core's computed hook names included, and an invocation jumps to the implementations it reaches. A hook that `#[ReorderHook]` or `#[RemoveHook]` names is among its references and leads to its implementations. Hook names and implementations complete with their documented signature, and an implementation's untyped parameters take the documented types, narrowed to the entity class for a hook of one entity type. Hover on an implementation's name or `#[Hook]` shows the hook's documented signature and docblock. Contributed by @giuseppe-esposito-87. Reported by @syntlyx.
- **Drupal sites in any layout.** Modules and themes grouped in folders of their own, kept directly under `modules/` or `themes/`, or shipped inside an install profile are now indexed even when `.gitignore` leaves them out, so they work like those in `contrib/` and `custom/`. A site that keeps `core/` beside its `composer.json`, or a Drupal tree opened without any `composer.json`, is now recognized as a Drupal site. Contributed by @giuseppe-esposito-87. Reported by @syntlyx.
- **Drupal route names.** In a Drupal project, a route declared by a routing file, a `#[Route]` attribute, or a route builder completes, jumps to its declaration, and lists its references wherever code, a links file, or a template names it, from `Url::fromRoute()`, `$this->redirect()`, and `$form_state->setRedirect()` to `route_name:` and `path()`. A route name nothing declares is reported. The parameter keys those calls, links files, and templates pass jump to the placeholder of the route's path and complete from it, and a controller's parameter is typed as the entity Drupal upcasts it to, with a warning when a controller's type hint unrelated to the entity keeps Drupal from upcasting it. Contributed by @giuseppe-esposito-87. Reported by @syntlyx.
- **Drupal permissions and configuration.** In a Drupal project, a permission name completes from every permissions file, jumps to its declaration, and shows its title and description on hover, wherever an access check, a route's `_permission` requirement, or an entity type's `admin_permission` names it. A configuration name in `\Drupal::config()`, the config factory, a config form, or a `#config_target` completes and jumps to the default configuration and the schema entry that declare it, and the keys a configuration object's `get()`, `set()`, and `clear()` read complete from its schema one level at a time and jump to their schema line. Contributed by @giuseppe-esposito-87. Reported by @syntlyx.
- **Drupal render arrays, theme hooks, and libraries.** In a Drupal project, theme hook, render element, and library names complete, jump to their declaration, and show it on hover wherever render arrays, templates, and libraries or theme info files write them, and a theme hook also leads to its templates and each theme's override. A theme hook's templates receive its variables, typed by what the render arrays pass. A render element or library nothing declares is reported. Contributed by @giuseppe-esposito-87. Reported by @syntlyx.
- **Drupal plugin IDs.** In a Drupal project, the plugin types plugin managers declare are read from the managers themselves, so blocks, field types, widgets, formatters, constraints, and every other plugin type, core's and contributed modules' included, work alike. A plugin ID completes, jumps to the plugin class, and shows its manager on hover wherever a plugin manager's `createInstance()`, `getDefinition()`, or `hasDefinition()`, `BaseFieldDefinition::create()`, a field's display options, or `addConstraint()` names it, and a derivative ID leads to its base plugin. `createInstance()` is typed as the plugin's class, and go to implementation and the implementation code lens on a plugin manager, or on an interface only one manager implements, list its plugins. Reported by @syntlyx.
- **Unknown Drupal plugins.** In a Drupal project, a plugin ID that `createInstance()`, `getDefinition()`, `BaseFieldDefinition::create()`, a field's display options, or `addConstraint()` names is reported when no plugin of its type declares it. A derivative of a declared plugin, a lookup the code checks with `hasDefinition()` first, a lookup in a file that may catch the exception a missing plugin throws, a plugin manager that finds plugins its own way, and test code are left alone.
- **Unknown Drupal services.** In a Drupal project, a service ID that `\Drupal::service()` or a container's `get()` looks up is reported when no services file declares it and no service provider, compiler pass, or other PHP code could define it. A lookup the code checks with `has()` first, one that runs only when `moduleExists()` finds a module the site lacks, or one in a file that may catch the exception a missing service throws, is left alone, and so is test code.
- **Drupal annotations without imports.** In a Drupal project, an annotation on a plugin class that no `use` imports, such as `@Block` or `@Translation`, jumps to its class, shows it on hover, and is found by Find References, wherever Drupal's plugin discovery would find it. Reported by @syntlyx.
- **Controller methods of a Drupal service.** In a routing file, the method of a `_controller` or `_title_callback` written as `service:method` jumps to the method of the service's class, completes from its public methods, and is listed among the method's references.
- **Drupal form and render callbacks.** In a Drupal project, a callback named in a form or render array, such as a `#submit`, `#validate`, `#pre_render`, or `#ajax` callback, jumps to its method or function, completes, shows it on hover, is renamed with it, and lists its references. A callback that names nothing, or that cannot be called, is reported. Contributed by @giuseppe-esposito-87.
- **Drupal event subscribers.** In a Drupal project, event subscribers are read as they are in Symfony: the methods a subscriber's map names navigate and are checked, and an event name passed to the event dispatcher completes and leads to the constant that names it, if any, and to every subscription that listens to it. Contributed by @giuseppe-esposito-87.
- **Drupal entity fields.** In a Drupal project, a content entity's fields are typed properties of the entity and of its interfaces, down to the entity a reference field points to. Field names written in code complete, show their type on hover, and jump to where the field is declared. Contributed by @giuseppe-esposito-87.
- **Precise return types for Drupal's URLs and query extenders.** A URL built without asking for its bubbleable metadata is a plain string, and a query extended with an extender is typed as that extender, so its methods resolve. Contributed by @giuseppe-esposito-87.

#### WordPress

- **WordPress hook names.** A hook name in `add_action()`, `add_filter()` and the rest of the listener API completes, jumps to every `do_action()` or `apply_filters()` that fires it, lists its references, highlights, and renames. A hook fired under a name built at runtime, like `"save_post_{$post->post_type}"`, matches the names it can produce, and completes as a snippet. Core's hooks, and those of plugins and themes installed with Composer, complete and navigate as well, and a project with only the stubs still completes core's.
- **`@global` tags type the globals a function imports.** A `@global wpdb $wpdb` tag on a function or method docblock types `$wpdb` after `global $wpdb;`, so WordPress code gets completion and diagnostics on `$wpdb`, `$wp_query` and the rest. A function without a tag gets the type the `@global` tags elsewhere give the global, in the stubs, in libraries, or in the project's own code, so `global $wpdb;` is typed wherever WordPress core or `php-stubs/wordpress-stubs` is indexed.
- **WordPress return types that depend on the arguments.** With the WordPress stubs installed, `get_post_meta($id, $key, true)` returns the single value and `get_post_meta($id, $key)` a list of them, `get_post_time('c')` a string where `'U'` and `'G'` give an `int`, and `wp_list_comments()` a string only when `'echo'` is `false`. `wp_parse_url()` keeps `false` for a URL it cannot parse, and `esc_sql()` returns an array for an array and a string for a scalar.
- **WordPress return types read from the arguments.** `wp_parse_args()` and `shortcode_atts()` return an array with the keys of their defaults, each holding the type of the value given or its default, and `esc_sql()` and `wp_slash()` keep the shape of the array they are handed. String helpers such as `trailingslashit()`, `wp_slash()` and `wp_parse_url()` called on a literal return the literal WordPress gives back.

#### Yii

- **Yii Active Record.** A query a record's `query()` builds, or a relation's `hasOne()` or `hasMany()`, returns that record, so `Post::query()->one()` is a `Post`. An attribute named by a record's `get()`, `set()` and the rest of its attribute API jumps to the property, completes, renames with it, and is reported when the record has no such property. On a record that declares no properties, the attributes are the columns the project's migrations give its table: a column name jumps to the migration that creates it, completes, shows its type on hover, and is reported when no migration creates it. A relation named by `relation()`, `with()` or `joinWith()`, a path like `'author.profile'` included, jumps to the arm of `relationQuery()` or the getter that declares it, completes, and is reported when the record does not declare it.
- **Yii query tables and columns.** In a `yiisoft/db` query, a table named by `from()` or a join, and a column named by a condition, an order, a grouping or a selection, jumps to the migration that creates it, completes, shows its type on hover, and is reported when no migration creates it. A column qualified by an alias the query gives a table, like `'p.status'`, is read against that table, and a table may be named by a class constant that holds its name, in the query and in the migration alike. A query built up over several statements on a variable reads each statement's names against the tables the earlier ones named.
- **Yii asset bundle files.** In a Yii asset bundle, a file listed in `$css` or `$js` jumps to the file under the bundle's `$sourcePath` (or `$basePath`), completes from the files there, and is reported when no file is there. An entry that is a URL is left alone.
- **Yii aliases.** In a Yii project, an alias such as `@runtime` at the start of any string jumps to the configuration that declares it, lists the strings that name it, and completes from the declared aliases. Hovering it shows the path it stands for, and the rest of the string links to the file or directory it names. Each declared alias is listed in workspace symbols, and in editors that show folded text, an aliased path folds to the path it resolves to.
- **Yii translation message IDs.** In a Yii project, a message ID passed to the translator's `translate()` jumps to its entry in each locale's message file, completes from the IDs of the category it is looked up in, and is reported when no message file declares it. Hovering it shows the message in the translator's locale. The category is the one the call names, or else the one `withDefaultCategory()` or the configuration gives the translator.
- **Yii params.** In a Yii configuration file, a key read from `$params`, like `'name'` in `$params['application']['name']`, jumps to the params file that declares it, completes from the keys declared beside it, and is reported when no params file declares it. Hovering it shows the type of its value, and the read is typed as that value. The params are merged the way `yiisoft/config` merges them, the installed packages' included, and so are the files a key's `array_merge()` requires.
- **Yii config groups.** In a Yii project, the `config-plugin` of the project's or a package's `composer.json`, or of the PHP file its `config-plugin-file` names (`config/configuration.php` in `yiisoft/app`), completes group names from the ones the project and its installed packages use, and file paths from its source directory. A path jumps to its file and a `$group` entry to the group it names, and a path with no file is reported.
- **Yii DI definitions.** In a Yii project, the `'setLogger()'` and `'$pageSize'` keys of a DI definition jump to the method or property they name, complete, rename with it, and are reported when the class has no such member. `'__construct()'` jumps to the constructor the class declares or inherits. The arguments a definition passes by name, like `'transport'` in `'__construct()' => [...]`, jump to the parameter, show its type and description on hover, complete, and are reported when the method takes no parameter of that name. Definitions are recognised wherever they are written, in the `di` and `widgets` configuration or inline in PHP. Go-to-implementation on a class, and a CodeLens above it, lead to the definitions that bind it, the installed packages' included.
- **Yii DI definitions are checked against their class.** A definition key that is neither a method call like `'setLogger()'` nor a property like `'$pageSize'` is reported, with a quick fix that adds the `()` or `$` the member it names needs. A method or property that is not public is reported, and so is a value or argument the member does not accept, with a `Reference::to()` typed as the class it names.
- **Yii form fields and hydration maps.** In a Yii project, the property a form field names, like `'title'` in `Field::text($form, 'title')`, jumps to the form model's property, completes from its properties, renames with it, and is reported when the model has no such property. The keys of the map a form hydrator or an `ArrayData` is given are treated the same way, as properties of the object being filled.
- **Yii key paths.** In a project using `yiisoft/arrays`, each key of a path `ArrayHelper` reads, like `'city'` in `getValueByPath($user, 'profile.address.city')`, completes from the keys and properties of the value the keys before it reach, and a key that reads a property or calls a method jumps to it. `getValue()`, `getValueByPath()` and `remove()` return the type of the value the path reaches instead of `mixed`.
- **Yii event listeners.** In a Yii project's events configuration, the method of an `[Handler::class, 'method']` listener is reported when the handler has no public method of that name, and a listener is reported when a parameter can be filled with neither the event nor a service. Go-to-implementation on an event class, and a CodeLens above it, lead to the listeners attached to it, the installed packages' included.
- **Yii views.** In a Yii project, a view rendered by name, by a path built from `__DIR__`, or from inside another template jumps to its template, completes from the template's directory, and lists its references, and a view no template matches is reported. A layout passed to `withLayout()` is treated the same way, and a `withViewPath()` directory that does not exist is reported. A name is resolved against the view path the class gives its renderer, through the aliases the configuration declares. A CodeLens at the top of a template lists the calls that render it.
- **Yii view parameters.** In a Yii project, the keys of the parameters a render call passes its view complete from the `@var` block the template opens with, jump to the `@var` that declares them, and show its type on hover. A value the declaration does not accept, a key the template has no use for, and a declared parameter the call does not pass are reported. A parameter every view is given, by the view's configured parameters, a `setParameter()` call, or the renderer's injections, is not one the call has to pass.
- **CSS class names in Yii HTML tags.** In a Yii project, each class name given to a tag's `class()` or `addClass()` jumps to the selectors of the project's stylesheets that declare it, lists its references, and shows on hover where it is declared. Class names complete from the project's `.css`, `.scss` and `.less` files, one name at a time.
- **Yii route names.** In a Yii project, a route name declared by a `Route` definition, under the name and path prefixes of the groups around it, completes, jumps to its declaration, and lists its references wherever a URL generator builds a URL to it, including through a class of the project's own that passes the name on. A key of the arguments array of `generate()` completes from the placeholders of the route's path, jumps to the placeholder it fills, lists its references, and shows the route's path on hover. A handler's `#[RouteArgument]` jumps to the placeholder it reads and completes from it. A route name, or a `#[RouteArgument]` name, that nothing declares is reported.

#### Tempest

- **Tempest View templates.** In a Tempest project, PHP expressions in `.view.php` templates use imports and `@var` annotations for completion, hover, navigation, and diagnostics, and infer the data that callers, components, custom View objects, and slots pass in. Component tags, their attributes, dynamic components, and view paths complete and navigate, following the project's discovery configuration, named data passed to `view()` completes from the template's inputs, and hover explains the built-in components and directives. Contributed by @shuvroroy. Reported by @kv-codec.
- **Tempest routes.** Route actions and URI placeholders complete and navigate, including custom route attributes, decorators that add a URI prefix, and paths without a leading slash. Renaming an action parameter updates its placeholders and the named arguments of `uri()`. Contributed by @shuvroroy.
- **Tempest models and queries.** `query(Book::class)` keeps its results typed as `Book` through fluent calls, and model properties complete and navigate in typed query builders and model helpers, forwarded named arguments and array keys included. Contributed by @shuvroroy.
- **Container invocation arguments.** The named arguments `Container::invoke()` and the `invoke()` helper forward complete from the callable's parameters and go to them. Contributed by @shuvroroy.

#### Configuration and indexing

- **Unknown configuration keys are reported.** A key in `.phpantom.toml` or the global config that PHPantom does not know, such as a typo, is reported with its file instead of silently doing nothing. The editor shows a warning when the config loads, and `analyze`, `fix`, `format`, and `move` print one per key. The rest of the config still applies.
- **Switch inlay hints off by kind.** `parameter-names = false` or `closure-types = false` under `[inlay-hints]` hides parameter name hints at call sites or inferred types on closures, without touching other extensions' hints. Editor extensions can pass the same toggles, and changes apply to open files right away.
- **Index files the workspace scan skips.** List files and directories under `[indexing] include` in `.phpantom.toml` to index them even though they are hidden or gitignored, such as Castor's `.castor/` tasks and its generated `.castor.stub.php`. Their symbols then complete, resolve, and stop being reported as unknown. A path inside the workspace is treated as project code, and one outside it as a library, like `vendor/`. See [configuration.md](configuration.md#extra-include-paths). Contributed by @joelwurtz. Reported by @syntlyx.
- **Stubs that override.** List stub files and directories under `[stubs] paths` in `.phpantom.toml`, and what they declare wins over every other declaration of the same name, PHP's own built-in stubs included. Use it for hand-written stubs of a PHP extension or to correct a signature you disagree with. Stub files are never analysed or edited, and an editor extension can pass a bundled stubs directory the same way. See [configuration.md](configuration.md#stubs).
- **The other folders of a multi-root workspace resolve.** Classes, functions, and constants declared in another folder of the editor's workspace now complete, resolve, and jump to their declaration from this one. That folder is treated as a library, like `vendor/`, so its own diagnostics and renames stay with the folder itself. Adding or removing a folder takes effect without a restart.
- **Stub packages installed with Composer.** A stub package such as `php-stubs/wordpress-stubs` or `php-stubs/woocommerce-stubs` works like a `[stubs]` path with nothing to configure, so WordPress and WooCommerce functions and classes resolve in a theme or plugin that requires them. An installed `jetbrains/phpstorm-stubs` takes over PHP's own functions and classes, and go-to-definition on a built-in opens it there. Installing, updating, or removing a package takes effect without a restart. Reported by @0smr.
- **Turn formatting off.** `enabled = false` under `[formatting]` in `.phpantom.toml` stops PHPantom from formatting, built-in formatter included. Contributed by @enwi.

### Changed

#### Behaviour

- **The outline shows each declaration's modifiers.** Every class, method, property and constant in the outline is described with its modifiers first, such as `private readonly Gateway` or `final`, so an editor can tell public members from private ones. Editors that label outline entries from the source, like Zed, show `private function charge` instead of a bare `charge`. Reported by @aszenz.
- **Completing a class whose name is already imported adds an aliased import.** With `use Illuminate\Support\Collection;` in place, completing Eloquent's `Collection` now imports it as `EloquentCollection` and inserts that, instead of writing out its fully qualified name. Classes under a `Contracts` namespace take a `Contract` suffix instead, like `JsonableContract`. Renaming or moving a class into a name the file already imports picks its alias the same way. Reported by @DarkGhostHunter.
- **A type mismatch that only a possible `null` or `false` causes is no longer reported by default.** Passing a `string|false` to a `string` parameter, returning it from a `string` function or assigning it to a `string` property only fails if the value turns out empty. Set `possibly-empty-mismatches = true` under `[diagnostics]` to report these as errors. It replaces `downgrade-nullable-argument-mismatch`, which is gone. A mismatch where some other member fails is still reported. Contributed by @stubbedev. Reported by @DarkGhostHunter.
- **Pull diagnostics are advertised to every client.** Editors and tools that check the server's capabilities now see pull diagnostic support even when they don't declare it themselves, and a pull returns the diagnostics last published. Editors without pull support still receive pushed diagnostics as before.
- **laravel-ide-helper files come back through `include`.** To index `_ide_helper.php` or `_ide_helper_models.php`, list them under `[indexing] include`. A leading `!` in `[indexing] exclude` no longer does it, since `!` now only undoes your own exclude patterns.
- **Diagnostic messages read the same way across every check.** Names are written the way PHP spells them, without quotes (`Class App\Models\User not found`, `Unused variable $total`), members carry their class (`Method App\Models\User::save() not found`), string values stay quoted, and type mismatches read `expects X, got Y`. An `[[diagnostics.ignore]]` rule that matches on `message` may need updating; one that matches on `identifier` keeps working.
- **Diagnostic identifiers follow one naming scheme.** Ahead of 1.0, these were renamed: `invalid_member_access` is now `inaccessible_member`, `invalid_laravel_trans` is `invalid_laravel_translation`, `invalid_command_parameter` is `invalid_laravel_command_parameter`, `missing_view_variable`, `unused_view_variable` and `type_mismatch_view_variable` are `missing_blade_variable`, `unused_blade_variable` and `type_mismatch_blade_variable`, and `blade_signature_widens_layout` is `incompatible_blade_signature`. The old names keep working in `[[diagnostics.ignore]]`, `@phpantom-ignore` and `analyze --code`, and the config and command line warn when they meet one. The [Diagnostics Reference](diagnostics.md) lists every identifier.
- **Configuration names follow one spelling.** Ahead of 1.0, every section and key in `.phpantom.toml` is kebab-case: `[semantic_tokens]` is now `[semantic-tokens]`, and `report-magic-properties` under `[diagnostics]` is `magic-properties`, to match the other diagnostic toggles. The old names keep working, with a warning that names the new one.
- **A member used on a class that cannot be found is reported as `unknown_class`.** "Cannot check method save(), because type App\Models\User could not be resolved" used to carry `unknown_member`. It now carries `unknown_class`, so ignoring missing classes covers it too, and `unknown_member` is left for members a class really lacks.
- **Disabling every external formatter keeps the built-in one.** Setting `pint`, `php-cs-fixer`, and `phpcbf` all to `""` under `[formatting]` now formats with the built-in formatter instead of turning formatting off. Use `enabled = false` to turn it off. Contributed by @enwi.
- **Updated embedded phpstorm-stubs.** Adds the `ps`, `proctitle`, and `yaz` extensions, updates Judy and Relay, and corrects many parameter and return types to match the PHP documentation, including `oci_fetch_object()`, `pg_loopen()`, and nullable RdKafka message payloads.

#### Performance and memory

- **Faster analysis of Laravel projects.** Classes the project's Laravel setup adds to, such as the auth guard, the `Storage` facade, and classes with macros or pivot accessors, are no longer rebuilt every time they are looked up. Analysing a large Laravel application takes about an eighth less CPU time.
- **Faster diagnostics and completion after each edit.** Diagnostics, completion, hover and every other request on an edited file reuse the parse the edit already made, instead of parsing the file again. Completing at the end of a file whose last statement is still unfinished takes about half as long.
- **Faster diagnostics in Blade templates.** A template is parsed once per diagnostic pass instead of once per check.
- **Faster diagnostics while editing.** After an edit inside a function or method, only that function is type-checked again, and the rest of the file keeps its diagnostics, moved along with the text. In a 1,500-line class the type checking after such an edit is around 70 times cheaper. Saving still checks the whole file.
- **Faster analysis of methods that check many properties.** Narrowing a property or a call's result no longer walks the method again from its first line.
- **Memory is returned right after large files are read.** Memory used while reading a large file, such as the single-file `php-stubs/wordpress-stubs`, is returned as soon as the work is done instead of staying held for about ten seconds, or for as long as the server runs. Opening a file in a WordPress plugin settles around 80 MiB instead of 120 to 160 MiB. Contributed by @stubbedev.
- **Faster analysis of by-reference parameters.** Working out what a function leaves in a variable passed by reference reads the function once, instead of once per `return` in it. Analysing WordPress takes about 6% less CPU time.
- **Faster analysis of loops.** A loop body is no longer walked again once its types have settled.
- **Faster analysis of `switch` lookup tables.** A `switch` that assigns a different literal in each case, such as a table of country or currency names, no longer slows down out of proportion to its length. One with 8,000 cases is checked in about a tenth of a second.
- **Faster analysis of `if`/`elseif` lookup tables.** The same kind of table written as an `if`/`elseif` chain no longer slows down out of proportion to its length either. One with 1,000 arms is checked in a twentieth of a second instead of 20 seconds.
- **Faster analysis of long files.** Checking a file of tens of thousands of lines, such as a legacy top-level script, no longer slows down out of proportion to its length. A 22,000-line script is checked in about a second instead of nearly five.
- **Faster analysis of closures in long files.** A long script full of closures with typed parameters, called through the variables that hold them, no longer slows down out of proportion to its length. A 22,000-line script of them is checked in under half a second instead of nearly six.
- **Faster loading of vendor and stub files.** Classes from a file loaded on demand are read with one parse of the file instead of three.
- **Faster analysis of arrays filled under many `if`s.** A function that adds one key at a time to an array, each under its own `if`, no longer slows down out of proportion to its length. With 1,000 such writes it is checked in under two seconds instead of over two minutes.
- **Faster analysis of arrays given a different shape under each of many `if`s.** Once the shapes an array can hold spell out more than 256 values between them, they are shown as one general array type such as `non-empty-array<string, int>`, the way PHPStan does. A function with 2,000 such writes is checked in about a tenth of a second instead of over a second.
- **Faster analysis of long method chains.** A fluent chain hundreds of calls long, as generated query builders and API clients produce, no longer slows down out of proportion to its length. A 600-call chain is checked in a fifth of a second instead of nearly seven, using a twentieth of the memory. Indexing a file of them no longer slows down either: one of Drupal core's database fixtures, with chains over a thousand calls long, is indexed in a third of the time.
- **Faster indexing in projects that install PHPStan.** The classes packed inside its `.phar` are no longer parsed as if they were the project's own files.
- **Faster startup.** Hiding the standard library functions, classes, and constants that the project's PHP version no longer has takes a few milliseconds instead of about 50.
- **Lower memory use on large projects.** Classes that inherit the same method or property now share one copy of it, and each method takes far less memory. On a large Laravel project this cuts peak memory by about 17%. What PHPantom keeps about each call in the project's files also takes much less memory, cutting a further 4%. Memory left behind by edited files is now reclaimed during a long editing session instead of accumulating.
- **Less memory for indexed classes.** The methods, properties and constants of every indexed class now take only the memory they need. On a large Laravel project this cuts memory after startup by about 5%. Contributed by @vishnub1626.
- **Faster go-to-implementation on library classes.** Finding the implementations of a class or interface from a Composer package now reads only the files that could hold one, instead of loading every class the project depends on.

### Fixed

#### Type inference

- **`array_reduce()` with a named callback.** A callback written as `[static::class, 'method']`, `[$this, 'method']`, `'Foo::method'` or `'function'` reduces to what that method or function returns, instead of `null`. Reducing an array that cannot be empty is never `null` either.
- **Constraint closures passed to `load()`.** In `$post->load(['comments' => fn ($query) => ...])` and `loadMissing()`, on a model or a collection of models, `$query` is the relation, as it already was for `with()`, so its methods complete and are checked.
- **Reading an element of a union of arrays.** `$trees[$key]`, where `$trees` may be one of several array types, is whatever any of them holds there rather than what one of them does, so passing it to a function like `array_reduce()` is no longer reported against the other.
- **Keys written into an untyped variable.** After `$args['foo'] = $foo` on an untyped parameter, the array still counts as holding whatever other keys it came with, so passing it to a function that takes an array shape no longer reports an undeclared key.
- **Variable variables replace what a local held.** After `$$name = 1` inside a function, the locals `$name` could name no longer keep the types they held before, so passing one on is no longer reported against its old type.
- **Writes through a reference.** After `$r = &$a;`, a write to either `$r` or `$a` changes the other too, and after `$e = &$items['key'];` writes through `$e` land in `$items`, including the `null` element the reference creates. `unset()` and binding the reference somewhere else end the link.
- **Writes through a variable key keep an array's other keys.** After `$element[$key]['#printed'] = true`, reading `$element['#attached']` gives what that key held or what the write put there, no longer the values of every other key in the array, so passing it on is no longer reported against them.
- **Values whose type is a guess stay lenient when combined.** The sum of two untyped values may be an `array`, `int` or `float`, and is not checked against a parameter's type. That now still holds after it is merged with a value it already covers, such as an array written on another branch, the way PHPStan treats it.
- **`global` replaces what a local held.** After `$a = 'text'; global $a;` inside a function, `$a` no longer keeps the string it held before, so passing it on is no longer reported against that string.
- **`?->` chains compared greater than a value.** Inside `if ($line->product?->stock > 0)`, `$line->product` is known to be non-null, since a `null` chain is never greater than anything.
- **Plain calls after a `?->` check.** After `if ($m?->make(1) !== '')`, a later `$m->make(1)` is what the method returns, without the `null` only the `?->` spelling can produce, so passing it on is no longer reported.
- **`self` parameters in traits.** A parameter typed `self` inside a trait now sees the members of the class its `@phpstan-require-extends` or `@phpstan-require-implements` names, as `$this` already did, so a closure such as `static function (self $model)` in a model trait no longer reports the model's methods as unknown. Contributed by @pataar.
- **`self` everywhere in traits.** Return types, property types and `@var` tags written `self`, `static` or `$this` inside a trait with `@phpstan-require-extends` or `@phpstan-require-implements` now see the required class's members too, so `$this->fluent()->getTable()` completes and is no longer reported as unknown.
- **Constants passed to calls.** Namespaced and imported constants keep their values and types when used as arguments. Contributed by @shuvroroy.
- **Constants defined from namespaced or imported constants.** A class constant or namespaced constant such as `const MAX = LIMIT;` now holds the value of the constant its own file means, whether imported with `use const`, declared in its namespace, or global, when it is read from another file. A parameter default that names a constant is read the same way when the argument is left out.
- **Constants holding a class name or an enum case.** A global or namespaced constant such as `const DEFAULT = Widget::class;` or `const SUIT = Suit::Hearts;` now has that type, including when it is passed to a templated function or used as a parameter default.
- **Property types on an annotated `$this`.** Reading a property through an explicitly typed `$this` now preserves its type in assignments and loops, including Tempest views. Contributed by @shuvroroy.
- **`(int)` casts keep what the value says.** Casting an integer range with `(int)` now keeps the range, and casting `null`, a `bool`, or an array gives `0` or `1`, instead of a plain `int`.
- **Untyped methods that return `new static()`.** Calling such a method through a subclass, or on a class that uses the trait declaring it, now gives that class instead of the one the method is declared in.
- **Variables passed to typed by-reference parameters.** After a call to your own function or method that takes `array &$message`, the variable now has the parameter's type instead of the shape it had before the call, so reads of keys the callee added are no longer reported.
- **`parent::` calls that return `static`.** The result of `parent::create()` called from a subclass is now the subclass, so its own methods and properties are no longer reported as unknown on the parent.
- **Members named by a variable in a chain.** `$row->{$column}->equals($x)` and `$obj->$getter()->format()` now resolve when the variable holds known strings. A variable that can hold several names reads every member they name.
- **Members read through a dynamic property name.** A call like `$model->{$column}->equals($other)` is no longer checked against the object the property is read from, which reported a method that the property's own value has.
- **Object casts keep the array's shape.** `(object) ['key' => 'value']` is typed `object{key: 'value'}&stdClass` when written straight into a call's arguments too, so a template or conditional return type sees its properties, and the shape keeps the values the array was written with.
- **`void` returns read as `null`.** A call whose conditional return type picks `void`, or whose return type is a union with `void` in it, now gives `null` to the variable it is assigned to, so WordPress functions such as `the_title()` and `wp_list_pages()` return `null` when they echo and `string|null` when it depends on the arguments.
- **Identity checks that can never hold are `false`.** `$protocol === 'HTTP/1'` is `false`, and `!==` is `true`, when `$protocol` can only be values other than `'HTTP/1'`, such as `'HTTP/1.0'|'HTTP/1.1'`, so a typo in the compared string no longer hides behind a `bool`.
- **Variables an included file defines.** After an `include` or `require`, the variables the included file assigns are no longer reported as undefined, and they have the types the included file gives them in hover, completion, and the type checks. The included file sees the variables of the scope that includes it, so a value it assigns from one of them keeps its type. The path is followed through `__DIR__`, `dirname()`, and constants such as WordPress's `ABSPATH`. When the path cannot be worked out, nothing after the include is reported as undefined, and a plain `include $template;` leaves every variable untyped, since the file may reassign any of them. A file whose value is used, such as `$data = require $path;`, or one loaded with `require_once`, keeps the variables' types.
- **A type beside its own refinement reads as one type.** After an `if` that narrowed a `string` to a `non-falsy-string`, the variable is a `string` again rather than `string|non-falsy-string`, and an intersection such as `string&'foo'` reads as `'foo'`.
- **Members of `new $class` resolve.** `(new $class())->name()` and `new $class()->name()` now resolve against the class `$class` names, whether it holds `$obj::class`, `get_class()`, a class name string or a `class-string<T>`. Previously the method could be reported as unverifiable, or as a call on a string.
- **Untyped functions return what their body returns.** A function with no return type now has it read from its `return` statements, as a method already did, so members accessed on its result complete, show in hover, and are no longer reported as unresolved.
- **`new` on a parenthesised expression resolves.** `new (User::class)()`, `new ('App\\User')()` and `new ($factory->class)()` now produce the class the expression names, so members accessed on the new instance complete and are no longer reported as unknown.
- **Same-named variables in different functions.** A call through a variable no longer takes its type from a variable of the same name in another function of the file. `$box->get(0)` on a `Box<Post>` was read as the `Box<User>` of an earlier function, and `$f()` lost its return type when another function's `$f` held a plain `Closure`.
- **Integer ranges survive arithmetic and loops.** `int<0, max> + 1` is `int<1, max>`, and a loop counter that starts at `0` and grows on every pass is `int<0, max>` instead of `int`, so handing either to an `int<0, max>` parameter is no longer reported.
- **String casts keep what they cast.** `(string)` on an `int` or a `float` gives a `numeric-string`, on a `bool` or `null` the strings PHP spells them as, and on an object whatever its `__toString()` declares, instead of a plain `string`.
- **Concatenations keep a non-empty operand's guarantee.** `'x' . $name` is a `non-falsy-string` and `$id . $name` a `non-empty-string`, instead of a plain `string`. The same goes for `.=`.
- **Literal and numeric strings survive concatenation.** Joining written-out strings, with `.`, `.=` or `implode()`, gives a `literal-string`, and `$id . '.95'` is a `numeric-string`. `array_fill(0, $n, 'x')` is a `list<'x'>` instead of a bare `array`.
- **Inherited constants that read `parent::` after an edit.** A constant whose initializer reads `parent::X`, used through a subclass, no longer takes the subclass's parent's value once the file has been edited.
- **Variables imported with `global`.** A function that reads a top-level variable through `global` now sees the type the top-level code gave it in diagnostics too, as hover already did.
- **Variables shared between `namespace { }` blocks.** A variable assigned at the top of one braced `namespace` block keeps its type in the blocks after it in diagnostics too, as it already did in hover, so its members and arguments are checked there.
- **Arrow functions that yield.** `fn () => yield $x` is now typed as a `Generator`.
- **Method calls typed in more places.** Some calls were only typed when assigned straight to a variable, and are now typed wherever they appear, such as in an argument, an array or a `return`: calls on a `$this` narrowed by `assert($this instanceof TestCase)` in a test closure, static calls on a variable holding a class name such as `$class = 'App\Stamp'`, and calls to an override without a docblock whose parent declares a conditional `@return`.
- **Variables holding a class name follow the code's branches.** After `if (…) { $class = Apple::class; } else { $class = Pear::class; }`, a call such as `$class::make()`, `new $class`, and completion after `$class::` now cover both classes, not only the one assigned last in the file.
- **Generators that use what `yield` returns.** A generator whose `yield` sits inside an expression, as in `$sent = yield $value;`, no longer has its `return` statements reported as incompatible with its declared `Generator` return type.
- **Generators.** In a method documented as returning `Generator<int, string, Task, void>`, the result of `$task = yield …` is now a `Task` for diagnostics as well as for completion and hover, and the docblock is found even when an attribute sits between it and the method. A variable only takes the yielded type when the generator itself yields it, not when it yields a similarly named one such as `$users`.
- **Variables reassigned further down a `do`-`while` body.** Completion and hover inside a `do { … } while (…)` loop now see the type a variable is given further down the body, which is what it holds on every iteration after the first, the same as in the other loops.
- **Static calls through a variable holding one of several class names.** In `$cls::make()`, where `$cls` may be `Apple::class` or `Pear::class`, the result now includes what `Pear` returns when it only answers the call through `__callStatic`.
- **Integer literals too large for `int`.** A constant set to an integer past `PHP_INT_MAX`, such as `const BIG = 99999999999999999999;`, is now a `float`, the way PHP reads it, instead of an `int`.
- **Untyped methods reached through long call chains.** A method without a declared return type that was first reached at the end of a long chain of such methods no longer stays untyped everywhere else it is called, so members used on its result are checked again. Reported by @petrovo-as.
- **Static properties holding non-class values.** `Foo::$files` declared as `string[]` is now read as that array everywhere, instead of as an instance of `Foo`.
- **Inherited constants defined with `self::` or `parent::`.** A constant such as `const B = self::A;` read through a subclass now holds the value from the class that declares it, as PHP does, instead of the subclass's override of `A`.
- **Class constants set to `Foo::class`.** A constant such as `const SOURCE = Defaults::class;` now holds the class's name, so `$class = Settings::SOURCE;` followed by `new $class()` or `$class::MODE` resolves. A constant set to an enum's `::class` no longer reads as one of the enum's cases.
- **An override that narrows its return type keeps it.** When an interface method documents `@return Factory<Meta>` and an extending interface redeclares it as `: OrmFactory`, the override's result reads as `OrmFactory`, so returning it from a method declared `: OrmFactory` is no longer reported. This fixes Doctrine's `EntityManagerInterface::getMetadataFactory()`.
- **Iterating a constant that lists enum cases.** `foreach (self::MARKETS as $market)` over a constant such as `[Country::DK, Country::SE]` now gives `$market` the enum's type instead of `mixed`, whether or not the constant declares a type.
- **A call nested in an expression writes through its reference parameters.** `$found = [preg_match('/(\d+)/', $s, $m), …]` now leaves `$m` typed the same as a `preg_match()` call on its own line.
- **`->value` and `->name` on an enum read as its cases' values and names.** A `value-of<Enum>` parameter or return, or a declared literal union, no longer reports a false type mismatch when fed an enum's `->value`.
- **A ternary whose arms are a class and that class or `null`.** `$c ? new Foo() : $maybeFoo` now keeps the `null` instead of reading as a plain `Foo`.
- **Variables passed by reference to any method or constructor.** After `$service->fill($result)`, `$this->repo->load($row)`, `$class::fill($result)` or `new $class($source, $errors)`, a variable the call writes through a by-reference parameter now has the type the parameter gives it, instead of keeping the value it held before the call. This includes calls on `$this` inside a closure bound to another object, and an array unpacked into a by-reference variadic of a class type stays an array.
- **`::CLASS` in any letter case.** `Foo::CLASS` now means the class name, as `Foo::class` does, instead of being reported as a missing constant, and `new $name()` on it resolves.
- **Superglobals inside functions and methods.** Hover and completion now type `$_SERVER`, `$_GET` and the other superglobals as arrays inside a function or method body, as they already did in top-level code.
- **Traits used by enums.** An enum's `use Greets { hello as greet; }` now gives the enum a `greet()` method, `insteadof` picks the right trait, and `/** @use Holds<Stamp> */` binds the trait's templates, as they already did in classes.
- **Methods called through a variable name.** When `$name` holds one known method name, `$factory->$name()` and `Factory::$name()` return what that method returns instead of `mixed`.
- **Compound bitwise assignments on strings stay strings.** `$payload ^= $mask` (and `|=`, `&=`) on two strings, or on operands with no declared type, no longer makes `$payload` an `int`, matching `$payload ^ $mask`. Contributed by @phcorp.
- **Repeated calls with a conditional return type.** A call without arguments written a second time in the same method, or checked in a condition, now gets the branch its conditional return type picks instead of the method's wider declared type, so passing it on is no longer reported. Contributed by @giuseppe-esposito-87.

#### Narrowing and control flow

- **Truthiness checks on untyped and `mixed` values.** Inside `if ($x)` or `if (!empty($x['key']))`, a value of unknown type is known to be truthy, so passing it to a function like `array_reduce()`, whose result is only `null` for an empty array, no longer reports that `null`.
- **Arrays filled by key in a loop with an inner loop.** An array written at every value of a literal list, as in `foreach ([1, 2, 3] as $node) { $labels[$node] = 0; … }`, now keeps every key required when the body also holds a nested loop or `switch`, so reading `$labels[1]` afterwards no longer adds `null`. A `continue` that only skips the inner loop no longer counts as skipping the write.
- **Breaking out of two loops from a loop over a plain `array`.** A `break 2` inside a `foreach` over an untyped `array` now carries the values it set past the outer loop. On the outer loop's later passes the inner loop no longer judged that branch impossible from a stale value of its loop variable.
- **A ternary inside the object of a property access narrows its branches.** In `($a ?? $reg->get(($r = realpath($p)) ? $r : $p))?->text`, `$r` in the truthy branch is a `string` rather than `string|false`, so passing it on is no longer reported. Reported by @phcorp.
- **Integers cast from a `ctype_digit()`-checked value.** After `ctype_digit($delay)` passes, `(int) $delay` and `intval($delay)` are known not to be negative, so passing them to a parameter such as `sleep()`'s `int<0, max>` is no longer reported.
- **`ctype_digit()` narrows what it checks.** A string that passes `ctype_digit()` is now a `numeric-string`, and an integer is narrowed to the values the check accepts in either branch.
- **Variables after a `try` whose body always returns.** When a `try` body always returns or throws, the code after the statement now sees only what the `catch` blocks left behind, so a variable set in a `catch` has that value afterwards instead of also keeping the one it had before the `try`.
- **Ruling out a range's edge value.** After a guard like `if (0 === $id) { throw ...; }`, an `int<0, max>` variable or property is now `int<1, max>`, so passing it where a positive integer is expected is no longer reported.
- **A `finally` block sees the paths an uncaught exception takes.** A variable the `try` assigned before a call that may throw, and cleared after it, is no longer treated as never set inside the `finally` block. The same goes for an exception a `catch` throws partway through.
- **`isset()` that fails on an array element.** Where `isset($values[$key])` was false, `$values[$key]` now reads as `null`, the value a missing key gives. A guard like `if (isset($values[$key]) && !is_array($values[$key])) { return; }` now leaves the element an array or `null` past it, the same as it does for a plain variable.
- **Type assertions on refined strings.** A `@phpstan-assert` that refines a string the value already refines another way, such as `non-falsy-string` on a `lowercase-string`, now narrows to both instead of `never`. A template the assertion names takes the type of the argument it was bound to, so `wp_is_uuid('foo')` keeps `'foo'`, and the refinement is dropped again after the `if`.
- **Type guards on an impure call don't narrow the next call.** After `if (is_wp_error(get_password_reset_key($user)))`, a second call to a function marked `@phpstan-impure` keeps its full return type.
- **`!empty()` on a property proves the property exists.** `!empty($x->prop)`, or returning early on `empty($x->prop)`, now allows `$x->prop` on every member of a union, the same way `isset($x->prop)` does.
- **Calls whose conditional return type is `never` end the code path.** A guard clause that calls a function like `wp_die()`, declared `($args is array{exit: false, ...} ? void : never)`, now narrows the code after it when the arguments pick `never`.
- **Truthiness checks on `void` results.** A truthiness check such as `maybe() ?: null` or `if (!$r)` on a value typed `void|string` now drops the `void`, since it is `null` at runtime, so returning the result where `?string` is declared is no longer reported.
- **`array_key_exists()` narrows the key.** A key that passes `array_key_exists($k, $array)` is now one of the array's keys, as it already was after `isset($array[$k])`, so it can be returned as a `key-of<...>`. Both checks also narrow a key written as a cast, such as `(string) $this->sort`.
- **Integer comparisons narrow to a range.** Inside `if ($n > 0)` an `int $n` is `int<1, max>`, and after `assert($port >= 0)` and `assert($port <= 65535)` it is `int<0, 65535>`. `max()`, `min()` and `abs()` keep the bounds of integer arguments too, so `max(1, $n)` is `int<1, max>`.
- **Checks on a string refine it.** A string that passes `if ($s)`, `!empty($s)` or PHPUnit's `assertNotEmpty()` is a `non-falsy-string`, a `?string` compared against `''` loses the empty string, and `@phpstan-assert class-string` makes a `string` a `class-string`.
- **`instanceof` on an `object` no longer sticks after the `if`.** Once an `if ($o instanceof Foo)` with no `else` ends, `$o` is plain `object` again, and calls on it are no longer reported as missing from `Foo`.
- **Identity checks on values of unknown type.** `assert($array[1] === null)` or `if ($x === 'a')` now narrows the checked value even when its type could not be resolved, such as an offset on an object of a missing class.
- **`!== null` on a value that is one of several literals.** After an `if`/`elseif` chain that assigns a different literal in each arm and `null` in the `else`, testing the variable against `null` now narrows the types the arms tested, so passing `$node` to a parameter typed `A|B` no longer reports a mismatch.
- **A `catch` block sees what the `try` body assigned before anything could throw.** A variable set by an immediately invoked closure, or by any statement that cannot throw, now keeps that value in the `catch` instead of reverting to what it held before the `try`. Reported by @anasgets111.
- **A no-op emptiness check no longer breaks a `non-empty-string` argument.** After `if ($h !== '') { ... }`, passing `$h` to a `non-empty-string` parameter is no longer reported, since the variable is still a plain `string`.
- **A value both branches could hold no longer says which branch ran.** When one branch leaves `$x` as `1|2` and the other as `2|3`, a later `if ($x === 2)` no longer narrows variables to what only one of the branches assigned. The same goes for arrays whose elements could hold such a value.
- **A failed call with several `@phpstan-assert-if-true` tags narrows none of its arguments.** When `bothDefined($start, $end)` returns false, `$start` and `$end` are no longer both taken to be `null`, since only one of the promises has to have failed.
- **A passing strict `in_array()` against `object` elements keeps the needle's classes.** A `Foo|Bar|string` needle checked against a `list<object>` still reads as `Foo` or `Bar` inside the branch.
- **An assignment is seen by the rest of the expression it sits in.** In `if (($user = find($id)) && $user->isActive())`, the right-hand side now knows what `$user` holds, and `[$i++, $i]` holds the old `$i` in its first item and the incremented one in its second.
- **Narrowing follows the order a condition is evaluated in.** In `if ($x instanceof Foo && ($x = make()))` the body sees what `make()` returned, and a call that changes an object between two checks drops what the first one proved. A check inside one argument no longer narrows the arguments after it.
- **Ternary and `match` arms see what was assigned earlier in the statement.** In `[$x = 1, $x > 0 ? needInt($x) : 0]`, the arm reads the `1` rather than what `$x` held before the statement.
- **Completion after `&&` knows what the left side proved about a property.** In `if ($this->pet instanceof Cat && $this->pet->`, completion offers `Cat`'s methods alone.
- **`is_subclass_of()` narrows a class name.** A string that passes `is_subclass_of($class, Foo::class)` is now `class-string<Foo>`, as with `is_a($class, Foo::class, true)`.
- **A strict `in_array()` on an unknown or nullable value.** `in_array($in, ['path', 'query'], true)` now narrows a `mixed` needle to `'path'|'query'` and rules out its `null`, instead of leaving only the `null`.
- **Comparing an object with a value that may be `null`.** An object is always greater than `null`, so the branch where `$obj > $maybeNull` fails no longer sees a `null` there, inside loops as well.
- **A value set by a ternary on an `instanceof` check.** After `$problems = $x instanceof Sheet ? $x->problems() : [];`, testing `$problems !== []` now narrows `$x` to `Sheet`, as the `if`/`else` form already did.
- **Checking a union of classes, scalars and arrays against a subclass.** An `instanceof` or an asserted class on a value such as `DateTimeInterface|array|int|null` now leaves only the class, instead of keeping `array` and `int`.
- **The fallback of `??` knows the left side was `null`.** Inside `if ($a || $b)`, the `$b` of `$a ?? $b` is no longer nullable.
- **A null check written through `?? null` narrows the value.** `if (null !== ($row['name'] ?? null))` makes `$row['name']` non-null the way `isset()` does, and so does getting past `if (($row['name'] ?? null) === null)`. Contributed by @phcorp.
- **A `false` check written through `?? false` narrows the value.** `if (false !== ($row['flag'] ?? false))` makes `$row['flag']` set and neither `null` nor `false`, and so does getting past `if (($row['flag'] ?? false) === false)`.
- **Assertions of a nullable or union type.** After a `@phpstan-assert ?Dog $x`, `$x` is `Dog|null` instead of `Dog`, and an assertion like `Dog|int` keeps both halves. The same goes for a template bound to such a type, so `assertSame($expected, $actual)` with an `int|string` `$expected` leaves `$actual` an `int|string`.
- **Assertions whose type is a template.** A `@phpstan-assert` naming a `@template` now narrows to the type of the argument it is bound from, so after `$this->assertSame(4, $width)`, `$width` is `4` instead of `object`, and passing it on to an `int` parameter is no longer reported. Contributed by @phcorp.
- **A `finally` block sees the paths that returned early.** After `if (null !== $tool) { return; }` in the `try`, a `null !== $tool` check in the `finally` block is no longer treated as dead code. A `return` or rethrow inside a `catch` counts too. Contributed by @phcorp.
- **`switch` and `match` narrow like the same comparison in an `if`.** A `case` or arm narrows its subject the way `subject == label` (or `===` for `match`) does in an `if`, so `switch (get_class($x))` and `match (gettype($x))` narrow `$x`, and an arm further down knows the conditions above it failed.
- **`gettype()` comparisons narrow the value.** `gettype($x) === 'integer'` narrows `$x` like `is_int($x)`, and the same holds for the other type names `gettype()` returns.
- **Loose `==` against a non-numeric string rules out numbers.** Inside `if ($key == 'foo')`, an `int` or `float` alternative of `$key` is dropped, since PHP 8 never considers a number equal to a non-numeric string.

#### Generics and templates

- **`foreach` over a `RecursiveIteratorIterator`.** Looping over a `RecursiveIteratorIterator` now gives the keys and values of the iterator it wraps, rather than the wrapped iterator itself, so `new RecursiveIteratorIterator(new RecursiveArrayIterator($data))` yields `$data`'s elements.
- **Templates in the value type of an array parameter.** A function taking `iterable<Tk, (Closure(): Tv)>` or `array<Tk, TypeInterface<Tv>>` now infers `Tv` from each element of the array passed to it, closures and first-class callables included, instead of from the whole array.
- **Chained calls on conditional return types.** A method whose return type depends on an argument's type, like `find(int|list<int> $id)` returning a collection for a list, now picks the same branch when you call a method straight on its result as when you assign it to a variable first.
- **A template named twice in one parameter checks its bound.** A parameter typed `T|class-string<T>`, as `new ReflectionClass()` takes, now reports a plain `string` argument instead of accepting anything.
- **Conditional return types over templates.** A condition on a template is judged by what the call bound it to, held to the template's bound, and the branch it picks narrows the template, so `absint(5)` returns `5` and `sanitize_sql_orderby($string)` returns `non-falsy-string|false`. A condition on `key-of<T>` or `value-of<T>` is judged on the keys or values of the array passed, so slashing an array of strings with `wp_slash()` gives strings.
- **Intersected conditional return types.** A return type that intersects two conditionals now gives only the types both of them allow, so `get_category($term)` returns `WP_Term` and `get_category($term, ARRAY_A)` an `array<string, mixed>` instead of the intersection as written.
- **Conditions over refined types.** A conditional return type whose condition is a refined type, such as `int<min, 0>`, `non-falsy-string`, `array<int, mixed>` or `empty`, now picks the branch the argument really takes. WordPress functions such as `get_user()`, `absint()`, `has_shortcode()`, `size_format()` and `wp_unique_id()` now return what their arguments ask for.
- **Conditional return types inside a union, an intersection or a generic.** A return type such as `false|($output is 'ARRAY_A' ? array : WP_Term)` or `($display is true ? void : string)|null` is now decided by the call's arguments like one that is a conditional throughout, instead of showing its source text. WordPress functions such as `get_term_by()`, `get_terms()`, `wp_get_post_terms()` and `edit_term_link()` now return what their arguments ask for.
- **Defaults written `\true`, `\false` or `\null` decide conditional return types.** An omitted argument whose parameter defaults to a fully qualified keyword, the way generated stubs write them, now picks its branch of a conditional return type, so WordPress functions such as `wp_insert_post()` and `has_filter()` return what their defaults ask for.
- **Array-shape conditions compare the keys they name.** A conditional return type like `($args is array{fields: 'ids', ...} ? int[] : WP_Post[])` now checks the array the call passes: a missing required key, or a key holding another value, takes the other branch, and an array whose keys are unknown gets both. WordPress functions such as `get_posts()`, `wp_list_pages()` and `wp_die()` now return what their arguments ask for.
- **Variadic template parameters take every argument.** A function declaring `@param T ...$values` with `@return T` now returns the union of everything passed to it, not just the first argument's type. An array spread into it with `...$items` passes its elements.
- **Static calls with a conditional return type, passed as an argument.** `wrap(Factory::make($x))` now sees the branch of `make()`'s conditional `@return` that `$x` selects, instead of its native return type.
- **A typed closure decides a callback's template.** A closure such as `fn(User $user) => …` passed where a `callable(T): string` is expected now binds `T` to `User`, so it is no longer reported for accepting less than the template's bound. A closure whose parameter falls outside the bound is still reported.
- **Method templates through an override.** A call through a class whose override declares only a native return type now resolves to the type the interface's `@template` picks for the call, so members of the returned class are no longer reported as missing.
- **`static` as a type argument keeps the receiver's generics.** A method returning something like `NodeBuilder<static>` now carries the receiver's own type arguments into the rest of the chain, so a Symfony config tree's `->children()->…->end()` returns the parent node with its full type.
- **Class templates in `@return` beat scalar and nullable return types.** A method whose `@return` names a template of its class now returns what the class is instantiated with even when its native return type is a scalar union or nullable, so `$request->query->get('page')` is `string|null` and a Symfony tree builder's `->end()` returns the parent node without adding `null`.
- **Nested conditional return types follow the argument through each branch.** In `($key is Model ? TModel|null : ($key is Arrayable ? static : TModel|null))`, an argument typed `?User` now reaches the inner condition as just `null`, so the call returns `User|null` instead of also picking up `static`.
- **Callbacks that compare or combine values bind their generics.** A closure returning a comparison or a logical expression, such as `fn ($carry, $item) => $carry && $item > 0`, now counts toward the generic type it is passed for. `array_reduce($items, …, true)` with such a callback is a `bool` instead of `true`.
- **Short template argument lists on interfaces, traits and mixins.** `@implements Coll<User>` on an interface with `@template TKey` and `@template TValue` now binds `User` to `TValue` for the `@method` and `@property` tags read through it, the same as `@extends` already did, and an omitted parameter takes its declared default. The same applies to `@use` and `@mixin`, and a parent is now matched by its full name, so two parents with the same short name no longer swap arguments.
- **Chained calls on container lookups keep their class.** `$container->get(Foo::class)->bar()` now resolves to `Foo` when the method's return type also depends on an optional argument left out of the call, as Symfony's `ContainerInterface::get()` does.
- **Class names held in properties, constants, and return values.** A function such as `app()` or one taking `@param class-string<T>` and returning `T` now resolves to the class when given a property, class constant, or method result that holds a `class-string`, not only when given `Foo::class`.
- **A class named like a template parameter.** A class such as `trait T {}` anywhere in the project no longer takes the place of every `@template T`, including the one on `RecursiveIteratorIterator`, in member access as well as argument and return type checks.
- **Literal constructor arguments bind literal templates.** `new TreeBuilder('name', 'array')` on a class declaring `@template T of 'array'|'string'` now keeps `'array'`, so Symfony 8 config tree builders get the array node from `getRootNode()`.
- **`Closure(): T` conditional return types.** A callback that never returns `null` now takes the true branch of `($callback is Closure(): T ? T : null|T)`, whether it is a closure, an arrow function, or a first-class callable such as `$this->build(...)`.
- **Generic objects passed through a function keep their template defaults.** Passing a plain `PendingRequest` through a function that re-binds its `TAsync` template keeps the default `false`, so `get()` still returns a `Response`. A template known only to be a `bool` now gives both branches of a conditional return type instead of the second one.
- **Callbacks with a declared return type bind templates from their body.** In a chain such as `$banners->flatMap(fn ($b): Collection => $b->items)->filter(...)`, the callback now sees the items' type instead of a bare `Collection`. A closure body counts every `return`, including ones that return a local variable.
- **Templates bound from arrays with known keys.** A parameter documented as `array<K, V>` or `array{k: T}` now binds its templates from an array whose keys are known, so `array_values($shape)` keeps the element types instead of giving `list<mixed>`.
- **A template next to other types in a parameter union binds only what they leave over.** Passing `string|float|bool|null` values to a `@param array<K, T|string|null>` now binds `T` to `float|bool`, so the call's return type no longer brings back the `null` the function filtered out. Reported by @landure.
- **Generic classes named without their type arguments.** A variable assigned from a method of a bare `\Iterator` (or any generic class named without arguments) is now `mixed` instead of the template parameter's name, as the same call already was when used directly.
- **Inner iterators keep their element type.** `getInnerIterator()` on an `IteratorIterator` or `FilterIterator` subclass now returns `Iterator<TKey, TValue>`, so `$this->getInnerIterator()->current()` has the element type the class's `@extends` tag gives.
- **Quotes and brackets inside call arguments.** An argument such as `'a' === 'b'`, a string holding a `|`, `]` or `->`, or a nested index like `$a[$b['x']]['y']` is read as written when a call's generic or conditional return type is worked out. A call chained off `new Box(…)` no longer takes `Box`'s template types from its constructor.
- **Conditional return types decided by a default constant.** A method whose conditional return type depends on an argument left out of the call is now decided when the parameter's default is a class constant imported in the declaring file, as Symfony's `ContainerBuilder::get()` does. `$this->container->get(EntityTypeManagerInterface::class)->getStorage('node')` in a Drupal kernel test now resolves.
- **Methods returning `self` keep the instance's type arguments.** A method declared `: self` in a trait that a generic class uses, or in a generic parent a class extends with `@extends`, now returns the class with the instance's type arguments, so `Book::select()->where('title', $title)->all()` in Tempest is still a list of `Book`s.
- **Subclasses of generic classes that leave the templates unbound.** A class extending `\ArrayObject` with no `@extends` tag now keeps the return types its own overrides declare, so `$list['key']` and `$list->offsetGet('key')` give what its `offsetGet()` returns instead of an unresolvable `TValue`.

#### Closures and callables

- **Generic array callable results.** Calling a method through an array callable preserves the receiver's generic return type, so completion and type checks see the concrete result. Contributed by @shuvroroy.
- **Closures declared to return `float`.** A closure or arrow function declared `: float` is now shown returning `float` even when its body computes an integer, since PHP converts the value on return.
- **Closures that capture by reference the variable they are assigned to.** In `$lock = new Lock(function () use (&$lock) { ... })`, `$lock` inside the closure is now what the assignment stores, `@var` included, instead of `null`.
- **Union types in `@param-closure-this`.** A closure whose tag names several classes, such as `@param-closure-this WebContext|ApiContext`, now binds `$this`, `self::`, and `static::` to every one of them instead of falling back to the class around the closure, and an `instanceof` check narrows `$this` to the one it proves. Contributed by @ace-of-aces.
- **Closures that return a method call on their own parameter.** `fn (User $u) => $u->label()` now gets the method's return type, so calling the closure, or passing it where a `callable(User): string` is expected, sees what it returns.
- **Closures and variables inside `<?= ?>` echo tags.** In a plain PHP template, a closure written inside an echo tag now knows the types of its parameters, so their members resolve instead of being reported as unverifiable. A variable assigned or read inside an echo tag counts as defined or used.
- **Callbacks passed by name.** `call_user_func(callback: [$repo, 'find'])` and `\Closure::fromCallable(callback: …)()` now return what the callback returns, instead of an unknown type or a false "method not found on `Closure`" error.
- **`Closure::fromCallable()` keeps the callee's return type.** Calling the closure it makes, such as `Closure::fromCallable([$repo, 'find'])`, now returns what the callable does, whether it is an array callable, a callable string, an invokable object, or a closure.
- **Invoking an array callable.** Calling `[$object, 'method']` or `[Foo::class, 'method']` through a variable, or passing one to `call_user_func()`, now returns what the method returns instead of an unknown type.
- **Calling a closure on the spot.** Accessing a member on the result of a closure invoked where it is made, such as `$repo->find(...)()`, `$repo->find(?, 1)(5)`, `(fn(): User => new User())()` or `Closure::fromCallable([$repo, 'find'])()`, now resolves to what the closure returns.
- **Calling a partial application held in a variable.** After `$make = $repo->make(1, ?)`, a call such as `$make(User::class)` is checked against the parameters the placeholders leave open, and returns what the wrapped call returns with the bound and passed arguments together. Signature help shows the same parameters.
- **First-class callables and partial applications carry their parameters.** The closure made by `$repo->find(...)` or `$repo->make(1, ?)` now has the parameters it takes, shown on hover and checked when it is passed where a `Closure(…)` signature is declared. A partial application's return type is decided by the arguments it binds.
- **Member access on a closure literal.** Calling a method such as `call()` or `bindTo()` directly on a parenthesised closure or arrow function, like `(fn() => [])->call($obj)`, is now checked against `Closure` instead of being reported as an unresolved member access.
- **Callback parameters take what the call hands them.** A closure passed to `array_map()` or any other callable parameter sees the narrower type the call passes it, so `fn (string $c)` over a `list<non-empty-string>` gives `$c` the type `non-empty-string`.
- **The pipe operator with methods and closures.** `$input |> $formatter->format(...)`, `$input |> Stamp::fromString(...)`, and a closure or a variable holding one on the right of `|>` now give the callable's return type, as a function such as `trim(...)` already did.
- **Closure parameters keep refinement types.** A closure parameter inferred as `positive-int`, `non-empty-lowercase-string` or another hyphenated type is no longer shown as `mixed`.
- **Generators written as closure arguments.** A `yield` or `return` inside a string or a comment no longer counts toward the generator type of a closure passed as an argument, and `yield fn ($x) => $x` is read as yielding an arrow function rather than a key and a value. Closure parameters with a default value containing a comma, such as `string $sep = ','`, are no longer split in two.
- **`($fn)()` returns what `$fn()` does.** Calling a closure through a parenthesized variable now gives the closure's return type, so passing the result straight to a function is checked like `$fn()` is.
- **Closure parameter hints keep their own class.** A closure parameter hinted with a class that only shares its short name with the type the callback is declared to receive, such as `App\Collection` against `Illuminate\Support\Collection<int, User>`, keeps the class it names. Completion and diagnostics inside the closure no longer use the other class.
- **`array_map()` over a call on a parenthesised `new`.** `array_map(fn (Item $i) => …, (new Repo())->all())` now checks the callback against the elements `all()` returns instead of against `Repo`.
- **A closure only reads `@param` from its own docblock.** A closure whose docblock does not mention a parameter no longer picks up the type from a `@param` written above an earlier closure.
- **Variables inside a closure keep their types when another method is chained onto the call.** In `$obj->with(function (string $s) { … })->run()`, hover and completion inside the closure again know the types of its parameters and locals. Reported by @florenceboettger.
- **Closures passed to a static call through a variable.** A closure passed to `$class::each(…)`, where `$class` holds a class name or an object, now gets its parameter types and its `@param-closure-this` binding from the method, as it already did when the class name was written out.
- **Closure parameters follow the rules of function parameters.** A closure's or arrow function's `@param` no longer replaces a native type it does not fit, so `/** @param Foo $x */ function (int $x)` reads `$x` as an `int`, the way a function's parameter is read.
- **By-reference captures follow the callee's invocation tags across files.** After a closure with `use (&$x)` is passed to a function or method declared anywhere, whatever the method is called on, `$x` reflects whether the callee's `@param-immediately-invoked-callable` or `@param-later-invoked-callable` tag, or one it inherits, says the closure has already run, and what a closure that has run changed on `$this` is no longer taken as known. Without a tag, only a function parameter typed as a callable is taken to run the closure before returning, as in PHPStan.
- **Calling a closure stored in a variable applies its by-reference writes.** After `$write = function () use (&$out) { $out = 'written'; };` and `$write();`, `$out` holds `'written'` instead of possibly still its old value, so passing it on no longer raises a false argument type error. A closure that is only called on some paths, handed to another function, or replaced before the call, and a write the closure only makes on some paths, still leave both values possible. Contributed by @phcorp.
- **A closure with a signature keeps the `Closure` methods.** Calling `__invoke()`, `bindTo()`, `call()`, or another `Closure` method on a value documented as `Closure(): void` or `\Closure(int): string` is no longer reported as member access on a scalar, and `__invoke()` and `call()` return what the signature says. Contributed by @phcorp.

#### Arrays

- **Constants written into an array in a loop.** An array built in a loop from a constant, such as `$labels[$node] = self::WHITE`, now keeps the constant's value as its element type instead of widening it to `int`, so passing it to a parameter that accepts only those values is no longer reported.
- **Keys written into a plain `array`.** After `$args['foo'] = $foo` on an untyped `array`, `$args['foo']` is now known to be the value written, so it completes and is checked like any other entry. The array still counts as holding whatever other keys it came with, so passing it to a function that takes an array shape no longer reports an undeclared key.
- **Class-name keys written into an array.** A key that is a class name, such as one checked with `class_exists()`, added to an array whose keys are `Foo::class` constants no longer turns every key into a plain `string`, so passing them to `new ReflectionClass()` is no longer reported. A constant array keyed by `Foo::class` keeps its keys as class names.
- **`array_intersect_key()` keeps the array's type.** The result of `array_intersect_key()` now has the element type of the array it filters, like `array_diff_key()` and the other intersect functions, instead of a bare `array`.
- **Conditional appends keep every path.** After `if ($a) { $c[] = 1; } if ($b) { $c[] = 2; }`, `$c` can now be `[2]` as well as `[]`, `[1]` and `[1, 2]`, so a `count()` check no longer narrows it to the wrong array. `array_key_exists()` on a union of array shapes now keeps only the shapes that can pass the check.
- **Writing a key into a `string[]` keeps its keys open.** `$args['--admin'] = 1` on an array declared as `string[]` or `array<string>` no longer pins its keys to `int|string`, so passing it on to an `array<string, …>` parameter is no longer reported.
- **Reading a key from an intersection of array types.** For a value typed `array<string, mixed>&array{at: Carbon}`, `$entry['at']` now resolves to `Carbon` instead of an unknown type.
- **Arrays filled by key in a loop keep their keys.** Building an array with `$out[$key] = …` while looping over a shape keeps the keys the shape requires, so reading one no longer adds `null`. Looping over a non-empty array leaves a non-empty array.
- **Writing a literal key keeps a literal key type.** Writing under a known key into an array typed `array<'a'|'b', V>` or `array<value-of<Country>, V>` keeps those keys, adding the written one if it is new, instead of widening them to `string` or `int` and reporting the array where the original type is expected.
- **An array filled under repeated checks keeps every key.** After `if ($flag) { $data['a'] = 1; }` followed by more `if ($flag)` blocks that each add a key, `$data` keeps all of the keys instead of losing the ones added in between. The same holds for writes under a key only known at runtime (`$data[$id]`) and for `array_push()`.
- **Array literals passed to a call inside another call.** In `takesList(array_values(wrap(['k' => 'str'])))`, or an array passed as the starting value of `reduce()`, the literal now keeps its keys and values, as it does when the inner call is assigned to a variable first.
- **A typed array no longer proves it holds the keys an open array shape requires.** A parameter declared `array<string, int>` or `list<int>` is no longer taken to match an `array{foo: int, ...}` or `list{int, ...}` it says nothing about.
- **Shape keys spelled as class constants are read as the keys they hold.** A docblock shape like `array{Slots::NAME: string, Slots::AGE: int}` whose constants are `0` and `1` is now accepted where a `list` is expected.
- **Array literals with keyed arguments inside them.** `collect([User::make(['name' => 'x'])])` is now a collection of `User`, instead of reading the `=>` inside the call as the element's key.

#### Built-in functions and constants

- **`JSON_THROW_ON_ERROR` throws `JsonException`.** A `json_decode()` or `json_encode()` call whose flags include `JSON_THROW_ON_ERROR` now counts as throwing `JsonException`, so `@throws` completion and "Update docblock" suggest it, and what a `catch (JsonException $e)` block assigns is no longer lost after the `try`.
- **`array_udiff()` and its siblings accept their callback.** Passing the comparison callback to `array_udiff()`, `array_diff_ukey()`, `array_uintersect()` and the rest of the family is no longer reported as an argument that should be an array, and hover and signature help no longer list parameters PHP 8 removed from built-in functions.
- **Constants PHP has removed stay unknown.** A built-in constant removed before the project's PHP version, such as `ASSERT_QUIET_EVAL` on PHP 8, no longer resolves once another constant from the same extension has been used.
- **Arithmetic on `GMP` and `BcMath\Number`.** An operation on a `GMP` or a `BcMath\Number`, such as `$price * $qty`, now produces the same class instead of `int|float`, so passing the result on is no longer reported.
- **Refined results from string builtins.** `strtolower()`, `sprintf()`, `number_format()` and similar calls now return what their arguments decide, such as a `lowercase-string`, a `non-empty-string` or a `numeric-string`, instead of a plain `string`. An array keyed by `strtolower()` now matches an `array<lowercase-string, …>` declaration.
- **Number strings from the standard library.** `bcadd()` and the other bcmath functions, `(string)` on a `BcMath\Number`, and `sprintf()` with a lone float conversion such as `'%.2F'` are a `numeric-string` instead of a plain `string`.
- **`filter_var()` and `filter_input()` return types.** The filter now decides the result, so `filter_var($v, FILTER_VALIDATE_INT, ['options' => ['min_range' => 1]])` is `int<1, max>|false` instead of `mixed`, and `FILTER_NULL_ON_FAILURE` turns the `false` into `null`.
- **`class_implements()`, `class_parents()` and `class_uses()` on a class known to exist.** Passing an object no longer gives a possible `false`, and a class name checked with `class_exists()` or written as `Foo::class` no longer reports the `false` as an argument mismatch.
- **Constants next to a removed one are no longer hidden.** `ASSERT_EXCEPTION`, `MB_CASE_UPPER`, `MB_CASE_LOWER`, `MB_CASE_TITLE`, and `MCRYPT_BLOWFISH_COMPAT` resolve again on the PHP versions that have them, instead of being treated as removed along with the constant declared just before them.
- **APCu functions return only the form the call selects.** `apcu_store()`, `apcu_add()`, `apcu_delete()`, and `apcu_exists()` called with a single key return a `bool`, so returning one from a function declared `: bool` is no longer reported. Reported by @ADmad.

#### PHPDoc and attributes

- **Docblock types a native type rules out.** A docblock member the native type cannot hold, such as the `resource` in `@return resource|Socket|false` on a function declared `: Socket|false`, is now dropped, so `socket_import_stream()` returns `Socket|false` instead of being rejected where a `Socket` is expected.
- **The last of repeated `@phpstan-return` and `@phpstan-param` tags wins.** A docblock that repeats one of these tags now uses the one written last, as PHPStan does, so stubs that refine an older declaration below it, like the WordPress stubs for `get_posts()`, resolve through the newer one.
- **A `@var` above a reassignment replaces what calls on the old value returned.** After `/** @var Box<string> $box */ $box = make();`, a call on `$box` resolves with the new type even when the same call was passed as an argument before the reassignment.
- **`@uses` naming a global or a variable.** A `@uses` tag that names a global or a variable, as WordPress writes it, is no longer reported as an unknown function.
- **Escaped backslashes in attribute strings.** A `#[Deprecated]` replacement or reason, or another stub attribute's string, written with doubled backslashes (`'\\Foo\\bar()'`) now reads as the single-backslash name PHP sees.
- **An override's own return type wins over its parent's docblock.** A method declaring `: View` without a docblock of its own no longer picks up the other classes and scalars a parent's `@return` lists, so members of `View` are no longer reported as missing on them.
- **`@param-out` decides what a by-reference argument holds.** After a call, the variable now has the type the callee's `@param-out` declares instead of keeping its old shape when the declared type is wider. The tag also carries over to a method that overrides or implements the one that declares it, with the class's template types filled in.
- **`@param true` and `@param false` on a `bool` parameter.** The docblock type is now used instead of the native `bool`.
- **A docblock wider than the parameter's type.** `@param object $money` on a `Money $money` parameter no longer turns `$money` into a plain `object`; the native type stands, as in PHPStan.
- **`@var` above code that sits behind other comments.** A `/** @var */` block is still applied when a plain comment, an empty docblock or a Blade component tag stands between it and the code, or when a string above it contains `/*`.
- **Closure types in `@var`.** `@var Closure(int $x): void $cb` no longer counts `$x` as defined.
- **A plain comment above a method is not its docblock.** A method with a `/* … */` comment above it no longer reads the `@param`, `@template` or `@return` tags of an earlier method's docblock, which could give its parameters the wrong type and report members as missing. Exception completion inside `catch (…)` likewise no longer offers that docblock's `@throws`, and no longer mistakes a comment or a string that names a method for the method itself.
- **Inline `@var` stays in its own function.** An inline `@var` above a one-line function no longer types a variable of the same name in the next function, and one written above a multi-line closure still applies below it.
- **`@not-deprecated` on an inherited method.** Subclasses that inherit a method tagged `@not-deprecated` no longer get the interface's deprecation back.
- **`@method` parameters defaulting to `null`.** A `@method` tag such as `tag(string $disk = null)` now accepts `null`, as the equivalent native signature does.
- **A method's `@param` no longer describes the method below it.** When a documented method fits on one line, a parameter of the same name in the next method kept the type documented for the first one, which produced false type errors. It now keeps its own declared type.
- **Imported type aliases resolve in the file that imports them.** A method typed with an alias from `@phpstan-import-type` now returns the full shape when it is called from the same file, not only from other files.
- **`@phpstan-self-out` applies wherever the call sits.** A call whose result is assigned or tested, such as `$ok = $box->replace('x')`, now updates the type of `$box` too, not only a call made on its own line.
- **A named `@var` above a destructuring.** `/** @var array<string, string> $hashes */` above `[$ids, $hashes] = $cached` now types `$hashes` alone, and `$ids` still gets its element of `$cached`.
- **Docblock classes that do not fit the declared type.** A `@return`, `@param` or `@var` naming a class that is neither the declared class nor one of its subclasses no longer replaces the declared type, which is what PHP enforces. A `@return DateTimeImmutable` inside `namespace App` on a `: \DateTimeImmutable` method no longer reports its own `return new \DateTimeImmutable()` as a mismatch.

#### Name resolution

- **Method bodies in files not yet opened.** A method with no return type, or one that returns a Doctrine query builder, declared in a file the editor has not opened now reads the class names in its body through that file's imports, so `return new User();` gives the imported `User` rather than a class of that name in the method's own namespace.
- **Property types inferred from `new` with an imported class.** A property assigned `new Logger()` in a class loaded from disk, where `Logger` is imported into a namespaced file, now gets the imported class as its type instead of one under the file's namespace. Contributed by @shuvroroy.
- **Imported functions that share a name with a global one.** After `use function Lib\greet;`, signature help and the other features that look the function up show `Lib\greet`, not a global `greet()`.
- **Classes with the same short name in different namespaces.** Protected members and constructors are offered only for the class itself and its real ancestors, not for a same-named class in another namespace, and semantic highlighting colours each class by its own kind and deprecation.
- **Imports match `new` in any case.** A property typed from `new user()` in a constructor, or from a promoted parameter's default, now names the imported `App\Models\User` instead of a class in the current namespace.
- **Function and constant imports no longer stand in for a class.** A `use function` or `use const` import spelled like a class, such as `use function Laravel\Prompts\table;` next to a class `Table`, no longer makes that class name resolve to the function or constant. A type hint that spells an imported class in a different case, such as `money` for `Money`, now names the imported class.
- **A template no longer reaches other classes in its file.** A docblock name such as `@var Node $n` inside `namespace App` now means `App\Node` even when another class in the same file declares `@template Node`, instead of the global `Node` class.
- **`key-of` and `value-of` read in the function's own file.** A `key-of<Foo::BAR>` or `value-of<Suit>` in a function's docblock now names the class the function's file imports or declares, rather than one the caller happens to have under the same short name.
- **Functions in a global `namespace { }` block.** A function declared in an unnamed `namespace { }` block after a named one is now global, instead of being placed in the earlier block's namespace.
- **Global classes next to an import of the same short name.** With `use App\Facades\Redis;`, both `\Redis` and an alias such as `use Redis as PhpRedis;` now mean the global `Redis` class instead of the facade, while a bare `Redis` still means the facade. A class that extends or implements a global class is no longer checked against the imported one either, so diagnostics, hover, and go-to-implementation see its real parents.
- **Narrowing to a global class next to an import of the same short name.** An `@phpstan-assert`, an `in_array()` check, or `$x instanceof $y` that narrows to the global `\Node` now keeps it as the global class in a file that imports another `Node`, instead of switching to the imported one. Type checks inside `array_filter()` callbacks and `match ($x::class)` arms also follow the file's imports.
- **Unqualified class constants inside a namespace.** In `namespace App`, `Foo::BAR` passed to a generic function, and a `return Foo::BAR;` read when generating or updating a function's `@return`, now mean `App\Foo` without an import, instead of a global `Foo`.
- **Class constants defined in terms of another class.** A constant such as `const MODE = Defaults::MODE;` now holds the value of the `Defaults` its own file imports or declares, instead of whichever class the file reading it, or a subclass in another namespace, calls `Defaults`. Hovering such a constant shows that class fully qualified.
- **Imported class names in a different letter case.** With `use Lib\Money;`, writing `new money()` now means `Lib\Money`, as PHP's case-insensitive class names do, instead of a class of the current namespace.
- **Unqualified parent classes and traits inside a namespace.** In `namespace App`, `extends Base` and `use T;` now mean `App\Base` and `App\T`, as in PHP, instead of a global class or trait of the same name.
- **`@throws` with a fully qualified exception.** A `@throws \LogicException` tag inside a namespace now names the global exception, so a `catch` block the call can never reach no longer affects the types of variables after it.
- **An override that names a different class than its ancestor keeps its own.** A `take(Box $b)` that names its own `Box` no longer inherits the ancestor's `@param Box&Countable` for a `Box` in another namespace.
- **Class names in code no longer fall back to a global class.** Inside a namespace, a class named without an import, anywhere in code, now means the namespace's own `Foo`, as PHP does, instead of silently reaching a global `Foo`. Hover and docblock types such as `@var` follow the same rule, even when the namespace has no `Foo`.
- **Class names in docblock tags follow the declaring file's imports.** A class a function's or method's docblock names, such as an `@phpstan-assert` type or a `@template` bound, now means the class its own file imports, wherever it is called from. A declared global class the project does not have is no longer read as an imported class of the same short name.
- **Class-name parameter defaults called from another namespace.** A method such as `make(string $class = Svc::class)` that returns the class it is given now resolves to the `Svc` its own file names when the argument is left out, wherever the call is written. A `self::class` or `parent::class` default means the declaring class or its parent, not the class the call is written in.
- **A `@return` naming a subclass that shares the native type's short name.** A method declared `: \ReflectionProperty` with `@return ReflectionProperty` naming an imported subclass now returns the subclass, so passing its result where the subclass is expected is no longer reported.
- **Global classes named inside a namespace with a class of the same name.** In a namespace that declares its own `Node`, a type hint, `instanceof`, `catch` or docblock naming `\Node` now means the global class rather than the namespace's. Completion also stops offering the private members of a same-named class from another namespace.
- **By-reference parameters of namespaced functions.** A variable passed to a by-reference parameter of `App\fill()` from inside `namespace App` is no longer reported as undefined when a global `fill()` also exists.
- **Functions called through an imported namespace.** With `use Lib\Helpers;`, a call such as `Helpers\greet()` now reaches `Lib\Helpers\greet()` in signature help and the other features that look the function up, instead of being looked for in the current namespace.
- **`use function` and `use const` stay in their own `namespace` block.** In a file with several `namespace { }` blocks, an import in one block no longer changes which function or constant the same name means in another.
- **The same call in two classes or `namespace` blocks of one file.** Each `self::make()` now returns its own class, and each `make()` or `Foo::make()` follows its own block's imports, instead of every copy taking the result of the first. Members called on the result are checked against the right class.

#### Type checking

- **Generic iterator parameters check their class.** Passing an iterator to a parameter typed with a generic iterator interface, such as `RecursiveIterator<int, string>`, is now reported when the iterator does not implement that interface.
- **Methods `__call` takes because the caller cannot see them.** A call to a private or protected method from where it is out of reach, on a class with `__call` or `__callStatic`, is no longer checked against that method's parameters, since the magic handler takes it. A call that can see the method now has its named arguments checked.
- **Trait methods imported under another name.** A class whose `use` block renames a trait method (`isLocal as isSafe`) is no longer told it must implement the abstract method that name already implements.
- **`#[\AllowDynamicProperties]` classes.** Reading or writing a property such a class, or a subclass of one, does not declare is no longer reported as unknown.
- **Arguments to a variadic parameter are type-checked.** Each argument collected by a `...$rest` parameter is now checked against the type the parameter declares, the same as any other argument. Mockery's `Mockery::mock(Foo::class, [...])` and `spy()` accept the mocked class's constructor arguments.
- **`preg_replace()` on a value of unknown type.** Passing the result of `preg_replace()`, `str_replace()` or a related function on an untyped value straight to `trim()` or another function that takes a string is no longer reported, since the result has whatever shape the value had. A `string` subject still reports the `null` that `preg_replace()` returns on a regex error. Contributed by @stubbedev. Reported by @CicerBro.
- **Bare `return;` with a `@return void|…` docblock.** A function whose docblock return type includes `void`, such as `@return void|string`, may now return without a value.
- **Scalar coercion outside `strict_types`.** In a file without `declare(strict_types=1)`, a `bool` passed to a `string`, `int` or `float` parameter, an integer range passed to `string`, and any scalar passed to `bool` are no longer reported, since PHP converts them. The same holds for return values and property assignments. A callback's return value is still checked strictly, because nothing converts it.
- **Subclasses may initialize a parent's readonly property on PHP 8.4.** Assigning an inherited readonly property in a subclass is no longer reported as a write from outside the declaring class when the project targets PHP 8.4 or later, which allows it.
- **`enum-string` and `trait-string` accept enum and trait names.** `SomeEnum::class` passed or returned where an `enum-string` is declared, and `SomeTrait::class` where a `trait-string` is, is no longer reported, while the name of a different kind of class still is. `enum-string<SomeEnum>` and `trait-string<SomeTrait>` check the bound too.
- **`new` on a class name held in a string is checked.** `$class = 'Countable'; new $class()` now reports the interface, abstract class, trait or enum it would fail to instantiate, and a constructor given the wrong number of arguments, the same as when the class is written out. A leading backslash in the string names the same class.
- **Property type checks on every write.** Assigning a value of the wrong type to a typed property is now reported wherever the write happens, such as `$user->age = 'ten'` from outside the class, `Config::$timeout = '30'`, or a static write through a class-string, not only through `$this` inside the class.
- **`trait-string` and `enum-string` parameters are checked.** Passing an `int` or a plain `string` to one is now reported.
- **Existence checks and attributes written in strings.** A `function_exists()`, `class_exists()` or `method_exists()` check, or a `#[`, that appears inside a string or comment no longer silences unknown-function, unknown-class or unknown-member diagnostics. A check in an `elseif` condition now covers its branch.
- **A namespace declared on the `<?php` line.** `<?php namespace App\Models;` is no longer reported as a namespace mismatch, and the fix no longer offers to add a second declaration.
- **Enum backing types after a comment.** `enum Ratio /* exact */ : float` now reports the invalid backing type.
- **Functions declared in `else` branches are checked.** A function declared in the `elseif` or `else` branch of an `if`, or in an `if` nested inside another, now gets the same diagnostics as any other function. Before, only the first branch was checked.
- **`?->` method calls on a `null` value.** `$x?->save()` where `$x` is known to be `null` is no longer reported as a call on `null`, the same as `$x?->name` already was. Laravel strings passed through `?->`, such as the ability in `auth()->user()?->can('edit-post')`, are now checked and navigable like those passed through `->`.
- **Functions that read `func_get_args()`.** Calls such as `$query->select('id', 'name')` or `$request->only('a', 'b')` no longer report extra arguments when the method collects its arguments with `func_get_args()`.
- **`object|null` return types.** A call documented as returning `object|null` no longer gets a "could not be resolved" hint on member access, matching a native `?object`.
- **A broken chain in one method no longer hides problems in another.** When `$x->foo()` cannot be checked in one method, the same `$x->foo()->bar()` in a different method, where `$x` is a known class, is still checked for a missing `bar()`.
- **Writing to a `global` variable is no longer reported as unused.** The same goes for a write through a reference, such as `$first = &$items[0]; $first = 5;`. Reported by @curiousyetlost.
- **A class with `__toString()` is accepted as `Stringable`.** Passing one where `Stringable` or `string|Stringable` is expected no longer reports a false type mismatch, whether the method is declared on the class, a parent, or a trait. Reported by @redbeardcreator.
- **Abstract methods a parent gets from a trait.** A class extending an abstract class whose trait declares an abstract method is now reported when it does not implement it, and "Implement missing methods" adds a stub for it. The diagnostic also names the interface a method comes from when that interface extends another with the same short name.
- **Objects of a missing class are no longer reported as type mismatches.** Passing, returning or assigning an object whose class cannot be found, such as one from a package that is not installed, no longer reports a mismatch beside the missing class itself, since whether it extends or implements the expected type cannot be known. A final class or a scalar type is still reported.
- **Member chains from `$this` inside traits are checked.** `$this->manager->missing()` in a trait is now reported when the classes using the trait type `$manager`, the same as it is through a variable. A member read directly on `$this`, `self` or `static` is still left to the classes using the trait.

#### Laravel

- **Singular relationships can be `null`.** Reading a `hasOne`, `belongsTo`, `morphOne`, or `hasOneThrough` relationship as a property, such as `$post->author`, now gives `?Author`, since the related row may not exist. A relationship declared with `withDefault()` keeps the plain `Author`. Contributed by @pataar.
- **Scopes keep custom Eloquent builders.** Chaining a local scope preserves the custom builder and its model type, including with ide-helper docblocks, so its methods remain available and valid returns are no longer reported as type mismatches. Contributed by @shuvroroy. Reported by @pataar.
- **Route groups in `bootstrap/app.php`.** Routes registered from the `then:` or `using:` callback of `withRouting()`, including route files grouped there under a name prefix, are now known by their full names and are no longer reported as unknown routes. Reported by @miclf.
- **Unsaved edits to included route files.** Routes in a file another route file or `bootstrap/app.php` loads, or that a service provider registers, are now read from the editor, so a route added there, by hand or with the "Create missing route" quick fix, is known before the file is saved.
- **Imported `#[Table]` and `#[Connection]` attributes.** A model's table and connection attributes are now read when the attribute is imported with `use`, not only when written fully qualified, in files open in the editor and in `analyze`. Contributed by @shuvroroy.
- **Nullable columns stay nullable through a cast.** A model attribute cast to `boolean`, `integer`, a date, an enum or another cast that hands `null` back untouched is now nullable when its column is, and so is a nullable `updated_at` or other timestamp column. A null check on a nullable date column, the soft-delete column included, leaves the date class with all its members.
- **Relations whose model comes from config.** A relation that reads its related class from `config()`, like the `roles` and `permissions` relations of spatie/laravel-permission, now loads the model the config file names instead of the base `Model`.
- **`analyze` reads the database schema.** Model columns are typed from the schema dumps and migrations on the command line too, so `analyze` and `fix` agree with the editor about a column's type.
- **`$pivot` right after startup.** A model reached through a many-to-many relationship no longer misses its `$pivot` property in completion or diagnostics when the editor asks for both at once while the relationship index is still being built.
- **Comments inside a call no longer stop Laravel name completion.** A comment among a call's arguments, such as `whereHasMorph('commentable', ['video', /* note */ '|'])`, no longer stops route, config, morph alias and other Laravel names from completing, even when it holds a quote or a bracket.
- **`self` in a scope called on a query.** A scope parameter typed `self` now accepts the model when the scope is called through a query, such as `Post::query()->relatedTo($post)`, instead of reporting that it expects a `Builder`. Reported by @nguyentranchung.
- **Config keys with no config file are reported.** In a Laravel application, `config('gate.missing')` is now reported as an unknown config key when no config file declares `gate`, not only when the key is a typo inside a file that exists. Keys under a config file a package registers in a way that can't be read are still left alone.
- **`response()` with content is a response.** `response($content)` now resolves to a `Response` even when `$content` may be `null`, so returning it from a method declared to return `Response` is no longer reported. Only `response()` with no arguments is the response factory.
- **Hover on `model-property` arguments passed by name.** `where(column: 'email')` now hovers as the model property, like the positional form.
- **Laravel name completion in facade calls.** Completion now offers view names, morph aliases, and the other Laravel names in every static call that go-to-definition and diagnostics already recognise, such as `View::first()` and `Response::view()`. A class that only shares a facade's short name, such as `Acme\View`, no longer gets them.
- **Relation callbacks follow their argument types.** Closures passed to `whereHas()` and similar methods are now typed when the relation is a variable, one of several names, or a relation object. Callbacks for `orWhereRelation()`, `whereDoesntHaveRelation()`, and `with('relation', fn)` are typed too. Contributed by @shuvroroy.
- **Relation callbacks keep their full context.** Completion, navigation, and diagnostics retain generic model alternatives through custom relationships and eager-loading arrays. Application-defined callback signatures take precedence, and relation query methods work regardless of letter case. Contributed by @shuvroroy.
- **Relation callbacks on a relation.** `$team->stocks()->whereHas('warehouse', fn ($q) => ...)` and `->with('warehouse', fn ($r) => ...)` now type the closure from the relation's related model instead of a generic builder or relation.
- **Custom builder methods on relations.** Methods of a model's custom Eloquent builder can be called through a relation to that model, and keep the relation as their result when they return the builder, as `Relation::__call` does at runtime.
- **Eager relation constraints keep both callback types.** `withWhereHas()` and `withWhereRelation()` now retain the related builder and relation through fluent calls, including dotted paths and explicit union hints. Contributed by @shuvroroy.
- **Polymorphic relation callbacks know their candidate models.** Closures passed to `whereHasMorph()` and related methods are now typed from the listed model classes, including their custom builders. Unknown candidates and `'*'` use the relation's declared model. Contributed by @shuvroroy.
- **Named relation callbacks keep their model types.** Completion and diagnostics now resolve relationship constraints when named arguments are reordered or optional arguments are omitted. Contributed by @shuvroroy.
- **Relation callbacks keep custom builders.** Constraints on related models now offer their custom builder methods, including through custom-builder query chains and bare `Builder` parameter hints. Contributed by @shuvroroy.
- **Model instance queries keep custom builders.** Starting a query with `newQuery()`, `newModelQuery()`, or `newQueryWithoutScopes()` now keeps the model's custom builder and its model type through later calls. Contributed by @shuvroroy.
- **`groupBy()` followed by a callback.** `$items->groupBy('id')->map(fn ($group) => ...)` now gives `$group` the grouped collection's type instead of unevaluated conditional types.
- **View namespaces registered with `View::addNamespace()`.** A namespace a service provider adds through the `View` facade or the container's view factory, including `prependNamespace()`, now resolves in `view('webshop::…')` and `@include('webshop::…')` instead of being reported as an unknown view.
- **Facade calls keep the concrete method's generics.** When a facade's `@method` tag drops the type arguments of the method it forwards to, such as `Http::recorded()` returning a bare `Collection`, the call now takes the concrete method's `Collection<int, array{…}>`.
- **`when()` and `unless()` callbacks see the value they are called with.** `$query->when($nullableString, fn (Builder $q, string $value) => …)` is no longer reported as a type mismatch, since `when()` only calls its callback with a truthy value. The `$default` callback gets the other half and is checked against it, and `unless()` works the other way round.
- **`keyBy()` and `groupBy()` on an Eloquent collection keep the model type.** `Member::all()->keyBy('id')` now reads as a collection of `Member` instead of `mixed`. This also holds for any generic class that names its parent or interface by a fully qualified name in `@extends`, `@implements`, or `@use`.
- **Path helpers in service providers.** A config file, or a view, translation or route directory, that a service provider names with any of Laravel's path helpers, such as `config_path()`, is now found. One named with `lang_path()` is looked for in `resources/lang` when the project still keeps its translations there, as Laravel does.
- **Config key completion in `Config::string()`, `integer()` and `float()`.** The typed getters on the `Config` facade now offer config keys, as `Config::get()` and `Config::boolean()` already did.
- **Escaped quotes in `#[Config]` and `#[RedirectToRoute]` keys.** A key such as `#[Config('app.it\'s')]` now names `app.it's`, the way PHP reads it, as a `config()` call already did.
- **`#[Scope]` applies to its own method only.** A method written near a `#[Scope]` method, or in a model with `#[ScopedBy]`, no longer has its `Builder` parameter read as a builder of that model, so diagnostics agree with hover.
- **Laravel name completion beyond the first argument.** Completion now offers a name wherever the finished call names one: the view in `View::renderWhen($ok, '…')` or `Route::view('/about', '…')`, the ability in `$this->authorizeForUser($user, '…')`, the morph types in `whereHasMorph('commentable', ['…'])`, and every entry of a list such as `Gate::any([…])`. View names are also offered in `view()->make('…')` and a mailable's `$this->view('…')`, and route names are no longer offered in `$request->route('…')`, which reads a route parameter.
- **Service providers in a `config/app.php` written with `array()`.** Only the classes listed under `providers` are now read as service providers, as they already were for the `[…]` spelling.
- **Route files nothing visibly loads.** A route file in a subdirectory of `routes/` that no route file or service provider loads, as when `web.php` requires a whole directory through `glob()`, now has its routes completed and checked under their own names instead of reported as unknown.
- **Routes of `laravel-package-tools` packages.** Route files a package registers with `$package->hasRoutes()`, as Filament does, are now read, so their routes complete and are no longer reported as unknown. Reported by @nguyentranchung.
- **Edits to route files outside `routes/`.** Editing a route file loaded from elsewhere, such as a module's route file that a service provider loads, now updates route completion, diagnostics and go-to-definition right away.
- **Collection keys and values follow literal property paths.** `keyBy()`, `groupBy()`, and `pluck()` infer their result from the selected properties, including dotted paths and higher-order calls. Nested grouping respects `preserveKeys`. Contributed by @shuvroroy.
- **Computed Eloquent attributes stay out of column suggestions.** Read-only accessors and appended values no longer appear as query columns or assignment keys unless another source declares a backing column. Attributes with setters still complete in `create()` and `fill()`, and computed properties remain available on models and in serialization settings. Contributed by @shuvroroy.

#### Blade templates

- **Component tags spelled differently from their class.** `<livewire:last-24-hours-orders>` and `<x-forms.datePicker>` now navigate and complete and type their attributes like the spelling derived from the class name, since Laravel and Livewire reach the same class from either.
- **Nested `@include`s inherit their includer's data.** A partial included without data no longer reports a variable as not passed when the template including it receives that variable from everywhere it is rendered or included, even if that template never declares it. Contributed by @zerone0x. Reported by @nguyentranchung.
- **Blade component props that default to `null`.** A prop declared as `'type' => null` in `@props` now accepts whatever the caller passes, instead of being treated as always `null`, which reported every `match` arm on it as unreachable.
- **Dead branches in Blade templates.** A mistake inside a branch the template can never take, such as `@if (false)`, is no longer reported, and diagnostics in live code are no longer dropped by mistake.
- **Template variables passed from constants and config values.** A namespaced constant, a `config()` value or a translation that a controller passes to a Blade view now types the template's variable the same way it is typed in the controller, and so does a `config()` value or a translation that a service provider shares with its templates.
- **Values passed to Blade templates are checked the way they are where they come from.** A value the controller or service provider passing it could echo without being reported, such as a translation whose key is only known at runtime, is no longer reported when the template echoes it.
- **`@component` no longer shares the surrounding template's variables.** A variable the including template holds no longer counts as passed to a `@component` view, and a name only that view reads is no longer accepted from the template's callers.
- **Blade `{{!!$flag}}`.** A double negation written without a space is an escaped echo again, instead of a raw echo that broke the rest of the template.
- **A Blade component's template sees its class wherever the class lives.** The template a class component or Livewire component returns from `render()` now has the class's public properties and methods in scope, even when the class sits outside `App\View\Components` or the view name doesn't follow Laravel's naming convention.
- **A component's `render()` view is no longer short of `$attributes`.** A template that declares `$attributes` or `$componentName` is no longer reported as missing them when a class component renders it, since Laravel passes them itself.
- **A variable set for a Blade `@include` is no longer reported as unused.** The `@include` family and `@extends` hand the child template every variable in scope, so a variable only the child reads now counts as used.

#### Testing

- **`$this` in a Pest test is the configured test case.** Inside `it()`, `test()`, `beforeEach()`, and `afterEach()` closures, `$this` is now the test case and traits bound to the file with `pest()->extends()` or `uses()`, whether in the test directory's `Pest.php` or in the test file itself, falling back to PHPUnit's `TestCase`. Helpers defined on them now resolve, and so do their return types.
- **PHPUnit's `assertSame()`, `assertCount()` and `assertArrayHasKey()` narrow.** These and their negated forms now narrow the way the check they stand for does, so `self::assertArrayHasKey('id', $row)` makes `$row['id']` no longer possibly `null`, and `self::assertNotSame(null, $x)` removes `null` from `$x`.
- **Guards that end in `$this->fail()` inside a Pest test.** A guard ending in a `never` call on the object a closure is bound to, or on a class named by a variable (`$class::fail()`), now narrows the code after it, so `$x` is no longer reported as possibly `null` below `if ($x === null) { $this->fail(); }`.

#### Other frameworks

- **WordPress core's translation and hook functions.** Calls to `__()`, `add_filter()`, `home_url()` and the other functions WordPress core also declares as no-ops for its script loader now use their real declarations, so they are no longer reported as passing too many arguments, and hover and signature help describe the right function.
- **Find References in Drupal hook files.** Calls in a Drupal site's `.module`, `.install`, `.theme`, `.profile`, `.inc` and `.engine` files are now found by Find References and rename, and `analyze` checks those files, without listing the extensions under `[indexing] extensions`.
- **WordPress's `__()` returns a string.** Outside a Laravel project, `__()` and `trans()` keep the return type their own declaration gives, instead of Laravel's `string|array`, so passing a translated string to WordPress functions is no longer reported.
- **WordPress output constants.** In a project with the WordPress stubs installed, `OBJECT`, `OBJECT_K`, `ARRAY_A` and `ARRAY_N` are known constants, so `get_post($id)` is a `WP_Post|null` and `get_post($id, ARRAY_A)` an array, instead of every possible result at once.

#### Completion, hover, and editor features

- **Global class member navigation.** Following a member of a global class goes to its declaration even when another namespace contains a class with the same short name. Contributed by @shuvroroy.
- **Classes that share a short name in one type.** Hover, completion, and signature help now show each class by its full name when a type names two classes with the same short name, such as `class-string<\App\C>|class-string<\Other\C>`, instead of printing them as one.
- **Code examples in hover.** A multi-line `<code>` or `<pre>` example in a docblock, as in Doctrine's query builder, now shows as a code block instead of running together on one line.
- **Hover on a `global` statement's variable.** Hovering the variable in `global $x;` now shows the type it imports, instead of nothing.
- **Escaped dollar signs stay literal during completion.** A `\$` inside a double-quoted string no longer offers variable names, so string-value suggestions remain available. Contributed by @shuvroroy.
- **No highlighting flicker while typing.** Semantic highlighting, CodeLens, and document highlights no longer blank out or land a few characters away from their symbol when a request arrives before an edit has been parsed. The editor keeps what it shows until the update is ready.
- **Class constants beside a same-named property.** Go-to-definition and hover on `Config::path` or `self::path` now land on the constant, not on a `$path` property the class also declares.
- **Go-to-definition on a class name written in a different case.** `new myclass()` now jumps to `class MyClass`, as PHP treats the two as the same name.
- **Type hierarchy in editors without dynamic registration.** Type hierarchy is now announced at startup to editors that cannot register it later, so they offer it too.
- **Deprecated classes are marked in type hierarchy.** The deprecation tag on a type hierarchy item is now sent as the list the protocol specifies, so editors that strike through deprecated entries do so.
- **Parameter-name hints no longer double up while typing.** Editing a call could leave a hint in the wrong place, such as `myFunc(var1: var1: $something)`, until the file was reopened.
- **Parameter-name hints no longer blink off while typing.** The editor keeps the hints it is showing until the file has been re-read, then refreshes them. Contributed by @SuperFes.
- **Same answers in the browser build.** Go-to-definition, rename, hover, signature help, and highlights in the WebAssembly build now resolve types as thoroughly as the language server does.
- **`@see` links in hover.** A `@see` reference now links to the class it names, through the declaring file's `use` imports, rather than to another class with the same short name. Go-to-definition and type hierarchy no longer land in the wrong file in the same situation.
- **Stale diagnostics after a quick edit.** An editor that pulls diagnostics no longer occasionally keeps showing the previous set when it asks for them just as a new set finishes.
- **Diagnostics catch up after an edit in Neovim and Emacs.** Fixing an error, such as closing a class's brace, now clears its diagnostic once the edit has been checked, where these editors used to keep the diagnostics from the edit before. A file opened while the project is still being indexed now shows its diagnostics once indexing finishes, without needing an edit first. Contributed by @stubbedev. Reported by @sully-vian.
- **Completion after an emoji.** Member, variable, array-key, class-name and PHPDoc tag completion now work on a line that has an emoji or other character outside the Basic Multilingual Plane before the cursor.
- **A call still missing its `)`.** While you type a call or array whose closing bracket is not there yet, the rest of the class or function it is in keeps working: its imports are no longer reported as unused, and its members still complete, hover and resolve. The same goes for a statement being typed at the end of a file, such as the newest route in a routes file, from the moment its `(` is typed.
- **Constants in `switch` cases.** Hover, go-to-definition, find references and rename now work on a constant or class constant written in a `case` label, and an import used only there is no longer reported as unused.
- **Go-to-definition on `@property` and `@method` members.** Jumps to the tag in the docblock of the class that declares the member, not to the first tag of that name in the file, and to the key of an Eloquent `$casts` entry rather than a cast type spelled the same.
- **Deleted files in workspace diagnostics.** A file deleted while workspace diagnostics are on no longer keeps reporting its problems.
- **Method names in array callables held in a variable.** Completion inside `[$handler, '…']` now offers the handler's methods when the variable was assigned the result of a function call.
- **Hover on inherited members shows the class that declares them.** A parent's own method now wins over the same method in a trait it uses, and members from a trait used by a trait or declared only on an interface show where they come from.
- **`parent` in namespaced classes.** The type hierarchy now opens on `parent`, and semantic highlighting colours `parent` and the members called through it by the parent class.
- **Completion documentation for classes the file does not import.** Selecting a completion for a member of a class the file neither imports nor shares a namespace with now shows the member's documentation.
- **Saving a method body refreshes the files whose types depend on it.** When another open file's types are worked out from a method's body, such as the element type of a collection the method returns, editing only that body and saving now re-checks that file too.
- **Diagnostics appear in editors that do not answer a file-watcher registration.** An editor that never replied to the server's request to watch files, such as CodeLite, showed no diagnostics at all. The request is now only sent to editors that support it, and a missing reply no longer holds anything up.
- **Named arguments after an array, closure or `match` argument.** Named-argument completion now works after an earlier argument such as `[1, 2]`, a closure, or a `match` expression, and commas inside such an argument or a comment no longer move signature help to the next parameter.
- **Signature help for callables in enum methods.** After `$fn = makePen(...);` inside an enum method, `$fn(` now shows `makePen`'s signature, as it does in classes and traits.
- **Completion below a `#` comment with an apostrophe.** A comment such as `# Don't call this twice` no longer stops completion in the code that follows it.
- **Typing in a `namespace { }` block.** While a call in a braced `namespace` block is still missing its `)`, or the block its closing `}`, signature help and completion use the block's own namespace and imports instead of an earlier block's, and the classes and functions it declares stay available to other files.
- **Completion shows member types next to the name.** Method and property suggestions show their return or property type right after the name (e.g. `findOneByEmail($email): ?User`) in editors such as PhpStorm and VS Code, where previously only the class name was visible. Contributed by @EranNL.
- **Progress no longer gets stuck when searches overlap.** When the editor sends several Go to Implementation, Find References, or Type Hierarchy requests at once, as an implementation gutter does for the declarations in view, each one's progress now finishes in the editor's task list. Contributed by @lleviathe.

#### Code actions

- **"Replace with" no longer leaves a stray parenthesis.** Replacing a call to a deprecated function or method now replaces its closing parenthesis too, instead of leaving an extra `)` behind.
- **Filtered code action menus.** When the editor asks for one kind of code action, such as only quick fixes or only the organize-imports action run on save, only actions of that kind are returned instead of every action mixed together. Every kind of action PHPantom offers is now listed among the kinds it advertises.
- **Generated property hooks follow the file's indentation.** "Generate get hook" and "Generate set hook" indent the new hooks by two spaces in a file indented with two spaces, instead of always using four.
- **`@phpstan-ignore` reasons with commas.** Adding an identifier to an ignore comment, or removing one from it, keeps each reason with its own identifier, even when the reason contains commas or parentheses.
- **Edits and jumps after non-ASCII text.** "Remove assert" and go-to-definition on an object shape key no longer land too far right on a line with non-ASCII characters before them, and go-to-definition on a shape whose keys contain them no longer fails.
- **Removing a `return` from a braceless `if` or loop.** The quick fix for a value returned from a `void` function now puts braces around the kept statement and its `return;` when the `return` was the whole body of an `if`, `else` or loop, so the function no longer returns there unconditionally. Inside a loop, the `return;` is also kept when nothing follows the loop.
- **Inferred `@return` in docblocks that mention "function".** "Update docblock" now adds the `@return` type inferred from the body when the docblock's summary contains the word "function", and docblock generation infers it for a function whose parameter list runs over several lines, or one documented by a `/**` the editor has not closed yet.
- **Line endings of generated code.** Imports, generated methods and docblocks, extracted code and other edits now end their lines with `\r\n` in a file saved that way, instead of leaving it with mixed line endings.
- **"Generate promoted constructor" removes property docblocks.** The `@var` docblock above each promoted property is now removed with it, instead of being left to document the next member, and properties declared together (`private int $a, $b;`) no longer make editors reject the action.
- **"Remove assert" with a parenthesis in a comment.** The quick fix is now offered for an `assert()` call with a `)` inside a comment.
- **A `;` in a comment inside a statement.** The quick fix that removes a returned value now edits the whole `return` statement, and the outline covers the whole property or constant declaration, when a comment inside it holds a `;`.
- **`new static` quick fixes edit the right class.** The fixes for PHPStan's `new static` errors no longer act on the wrong class when the word "class" appears in a comment or string inside the method, or when the call sits in a trait.
- **Files with Windows line endings.** In a file saved with `\r\n` line endings, PHPStan quick fixes now edit the line they were offered for, and the lines they write into a docblock or method end in `\r\n` like the rest of the file. An inline `@var` annotation applies where it is written instead of in an earlier function.
- **Removing an unneeded `@phpstan-ignore` on a line with non-ASCII text.** When an accented letter or other non-ASCII character comes before the comment, the quick fix now removes exactly the identifier or comment it was offered for instead of garbling the line.
- **"Add @throws" finds the method it was offered for.** The quick fix is now offered when a string earlier in the method holds a `}`, adds the tag to the method rather than to a closure inside it, and no longer doubles the indentation when it spreads a one-line docblock over several lines.
- **`#` comments no longer suggest `@throws` tags.** A `throw` inside a `# …` comment is now ignored by `@throws` completion and docblock generation, the same as one inside a `//` or `/* */` comment.
- **Quick fixes that add a docblock to a method with attributes.** The `@throws` and `@return` quick fixes now put a new docblock above the method's attributes, where PHPantom reads it, instead of between the attributes and the method.
- **Removing an unused type from a generic `@return`.** The quick fix for PHPStan's `return.unusedType` now rewrites a tag such as `@return array<int, string>|null` as a whole instead of cutting it at the first space.
- **Element types for a returned array literal.** The quick fix for PHPStan's missing iterable value type now writes `@return array<1|2>` for a method that returns `[1, 2]`, instead of nesting the whole literal as `array<array{1, 2}>`.
- **Generated docblocks name the right class.** "Update docblock" and docblock generation now write a class the file neither imports nor shares a namespace with fully qualified in `@throws` and inferred `@return` tags, instead of a short name that reads as a different class.
- **Convert to instance variable no longer redeclares an inherited property.** The action is not offered when a parent class or trait already declares the property.
- **Convert to instance variable handles closures and arrow functions.** A closure's `use ($x)` capture is dropped and its body converted, and arrow-function bodies are converted too. The action is no longer offered when the variable appears in a `catch`, `static`, or `global` declaration, or is reached by name through `compact()`, `extract()`, or `$$name`, where the rewrite would have broken the code.
- **Code actions work in editors that cannot resolve them lazily.** Quick fixes and refactorings such as extract function now apply in clients that do not support `codeAction/resolve`.
- **Refactoring actions wherever the code is written.** "Convert to arrow function", "Convert to closure", "Convert to match expression", "Inline variable" and the `??` and `?->` simplifications now also work in `elseif` and `else` branches, `match` arms, and closure bodies. "Convert to closure" captures what a nested closure's `use` clause or a spread such as `...$items` reads, and leaves `$_GET` and the other auto-globals out of `use`, which PHP rejects.
- **Extracting code with early returns leaves other `return`s alone.** "Extract method" and "Extract function" rewrite only the selection's own guard returns. A `return` inside a closure in the selection, or a string or comment that reads like one, is no longer changed to `return false;`.
- **Docblock generation after an attribute on the same line.** Typing `/**` above `#[\Override] public function save(array $rows): void` now generates the method's docblock instead of skipping the line.
- **PHPStan quick fixes read the code they edit.** Removing unreachable code stops at the end of the `switch` case it is in instead of deleting the cases after it, and works in top-level code. Adding or removing `#[\Override]` and `#[\ReturnTypeWillChange]` finds the method however its attributes and modifiers are laid out, and an attribute mentioned in a comment no longer counts as written.
- **`@throws` suggestions follow the code's types.** `@throws` completion, docblock generation and "Update docblock" now pick up the exceptions declared by methods called on a property, on a variable assigned from a factory, or on anything else hover can type. A `catch` now takes exactly what PHP would hand it, subclasses of the class it names included, and a `throw` inside a closure that is never called no longer counts.
- **`@return void` for functions whose closures return.** `@return void` is now suggested for an untyped function whose only `return` with a value is inside a closure or a string.
- **"Replace deprecated call" on names in other scripts.** On a call such as `$ユーザー[0]->legacy()` the quick fix is now offered, and it replaces the whole call instead of leaving part of the subject's name in front of the replacement.
- **Return-type quick fixes edit the closure they were offered for.** On a PHPStan error inside a closure or arrow function, "Update return type" and the other return-type fixes now change that function's own return type, instead of writing the enclosing method's type onto it and adding a docblock above it. "Remove return statement" also no longer adds a `return;` at the end of a method that another method follows.

#### Imports

- **Class constants in docblock types name their class.** The class in a docblock type such as `@param E::class $s` or `@return Status::ACTIVE` now counts as a use of its import, so that import is no longer reported as unused or removed, and go-to-definition, hover, and references reach the class.
- **Docblock annotations name their class.** A Doctrine-style annotation such as `@ORM\Entity` or `@Route("/users")`, including one nested in another's arguments, now counts as a use of the import it goes through, so that import is no longer reported as unused or removed by the quick fix and `phpantom_lsp fix`. Go-to-definition, hover, references, and rename reach the annotation's class. Reported by @devnix.
- **Imports only fully qualified names refer to.** `use DateTime;` is now reported as unused when the file only ever writes `\DateTime`, and the same goes for function and constant imports.
- **`@see` in a plain comment.** A `// @see Foo::bar()` inside a method body now counts as a use of the `Foo` import, so it is no longer reported unused or deleted by "Remove unused imports", and go-to-definition, find-references and rename follow it like a docblock `@see`.
- **Imports used by an unfinished `::` access.** An import named only by a `Mailer::` still waiting for its member at the end of the file is no longer reported unused.
- **Unused imports named only in text.** An import whose name appears only in a string, a comment or as a property name is now reported as unused.
- **Organize imports on save.** "Remove all unused imports" and "Sort use statements" now run through `editor.codeActionsOnSave`, and applying both in one go leaves a correctly sorted import block. "Import all missing classes" no longer runs as part of organizing imports, since it may have to pick between candidates.
- **`@throws` and function imports land in the namespace block you are in.** In a file with several `namespace` blocks, the `use` line added by these completions no longer goes into another block, and in Blade templates it is no longer dropped.
- **A new import inside a braced `namespace { }` block is indented to match the block.** Imports added by completion, code actions and class moves no longer land flush left.
- **Removing two unused members at the end of a group import keeps the statement intact.** `use App\Models\{User, Post, Comment};` no longer loses its closing `};` when "Remove all unused imports" or `fix` drops the last two members.
- **Imports and `namespace` statements go ahead of code written on the `<?php` line.** In a file with no `namespace` whose code starts on the same line as the opening tag, or a `declare` after it, a new import or `namespace` statement is now written right after the tag or the `declare` instead of on the next line, below the code it was meant to cover.
- **"Import all missing classes" with the cursor at the start of a name.** The bulk import is now offered there too, wherever "Import class" is.

#### Rename, references, and move

- **Named arguments in attributes.** In `#[Foo(bar: 'hello')]`, the `bar:` label is now a reference to the property a promoted `$bar` constructor parameter declares, so find references, rename, go-to-definition and hover reach it from both sides. Reported by @procodix.
- **`move` on Windows.** The `move` command no longer refuses every file as being outside the project on Windows, and a namespace such as `Tests\Unit` is no longer mistaken for the directory of the same name. Reported by @moroswitie.
- **Static members reached through a differently cased class name are references.** Find References and rename on a static property, method, or constant now include `WIDGET::$count` and `{@see widget::$count}` when the class is declared `Widget`, as PHP's case-insensitive class names allow.
- **A property and a method of the same name are told apart.** Find References, rename, document highlight, and the reference count lens on a property like `$email` no longer pick up an `email()` method on the same class, and the method's no longer pick up the property.
- **Renaming one implementation of an interface method no longer breaks the interface.** Renaming `greet()` on a class that implements `Greeting` renamed only that class and its calls, leaving the interface and the other implementations behind. The editor now refuses the rename before asking for a new name, and points at `Greeting::greet()`, where renaming it updates every implementation and call. The same goes for a method an abstract parent or trait requires. Contributed by @Deadsquirrel93.
- **A class constant and a property of the same name are told apart.** Find References, rename, document highlight, and the reference count lens on `const path` no longer pick up a `$path` or `static $path` property on the same class, and the property's no longer pick up the constant. Contributed by @Deadsquirrel93.
- **Moving a class out of a braced global `namespace { }` block keeps the file valid.** The new namespace is written into the block's `namespace` keyword instead of a separate `namespace` statement above it.

#### Indexing and configuration

- **Tools installed with the Composer bin plugin.** In a project using `bamarni/composer-bin-plugin`, classes from the tools under `vendor-bin/` (PHPUnit's `TestCase`, say) resolve again without un-ignoring their vendor directories, and stay out of analysis like any other vendor code. PHPUnit's version is read from there too. Reported by @provokateurin.
- **`[indexing] exclude` covers Composer's class lists.** A class Composer's classmap or PSR-0 map names no longer resolves from a path you excluded, so excluding a path mid-session and restarting give the same result.
- **Each Composer project of a workspace sees only its own dependencies.** In a monorepo, or a workspace with Composer projects nested below its root, a class that only another project installed or declares is now reported as unknown and no longer completes, and when two projects install different versions of a package, each file resolves the version its own project installed.
- **Composer projects in subdirectories resolve their dependencies.** A Composer project with its own `vendor/` inside a workspace that has a root `composer.json` now has its installed packages indexed, including ones installed mid-session. `analyze` and `fix` find the Composer projects of a workspace without a root `composer.json` the same way the editor does, instead of treating it as plain PHP. Reported by @CodeWithKyrian.
- **Helper functions behind a `function_exists()` check.** A function declared inside `if (! function_exists(...))` in a file that Composer does not autoload directly, such as the Laravel helpers Roots' Acorn loads for Sage themes (`app()`, `config()`, `public_path()`), now resolves instead of being reported as unknown.
- **Classes in files that are not UTF-8.** A class, function or constant declared in a Latin-1 or Windows-1252 file now resolves, instead of showing up in workspace symbols but being reported as unknown wherever it is used.
- **Monorepo subprojects are indexed like standalone projects.** In a workspace without a root `composer.json`, each subproject's local path-repository modules now resolve, its vendor classes rank below project code in completion, and a `composer update` in it is picked up without a restart.
- **Warnings for files PHPantom could not read.** A `composer.json` with a syntax error, a `.phpantom.toml` edit that no longer parses, a broken phar, and a Laravel schema dump or migration that fails to load are now reported in the PHPantom output log instead of being silently skipped.
- **Non-ASCII variable names before `->can()`.** Such a variable no longer stops the file from being indexed.
- **A class declared in more than one file keeps what it inherits.** When a second declaration of a class (such as a stand-in defined behind `class_exists()`) was read first, members the real class inherits are no longer reported as unknown once its own file is indexed. Contributed by @Deadsquirrel93.

#### Command line and external tools

- **Errors in coc.nvim from external tool diagnostics.** Diagnostics from PHPStan, PHPCS and PHPMD no longer make clients that validate positions, such as coc.nvim, raise an error on every edit above the reported line. Contributed by @stubbedev. Reported by @asdfzdfj.
- **Builds without network access keep the PHP standard library.** A build that cannot download the PHP stubs now fails instead of producing a binary that reports every built-in function and class as unknown, which is what happened to the Homebrew package. Packagers can supply the stubs with `PHPANTOM_STUBS_DIR` (see [BUILDING.md](BUILDING.md#packaging-without-network-access)), and a binary built without stubs warns about it on startup. Reported by @Hector68.
- **phpcbf fixes against the `[phpcs]` standard.** With `standard` set in `.phpantom.toml`, formatting now applies the rules PHPCS reports instead of PHP_CodeSniffer's default standard. Reported by @kallookoo.
- **A `[phpcs]` standard now selects phpcbf too.** A project that sets `standard` without a ruleset file or `require-dev` entry gets its fixes from phpcbf instead of the built-in formatter. Reported by @gasaichandesu.

#### Performance and stability

- **`analyze` no longer stalls on large projects.** Analyzing a large framework codebase, such as `laravel/framework` itself, could sit idle for 10 to 30 seconds before reporting anything. It now takes about a second there. Contributed by @stubbedev.
- **`analyze` reports the same errors on every run of a Laravel project.** A file calling `user()` on a request or guard could occasionally lose a type error between two runs of the same code. Contributed by @stubbedev.
- **Classes inside a phar no longer go missing on a busy machine.** Classes shipped in a `.phar`, such as PHPStan's, could sometimes be reported as not found when the machine was under load.
- **No more busy core after indexing large legacy scripts.** Preparing find-references data in the background could keep one CPU core busy indefinitely on a long file full of methods without return types. Reported by @petrovo-as.
- **Find References no longer hangs on constructors or Laravel macros.** Finding the references of a `__construct` method could leave the server unresponsive until it was restarted, and so could finding or renaming a macro while a file that registers macros was being edited.
- **No more crash on generated files with long operator chains.** A file that joins thousands of values with `.`, `+`, `&&` or a similar operator, as generated code often does, no longer crashes the server while indexing, in plain PHP and framework projects alike, and is analyzed and edited without delay. Expanding the selection from one operand of such a chain now selects the whole chain. Reported by @gaetanpinot-vm.

### Internal

- **Tempest performance checks.** CI measures template editing, completion, navigation, and memory use against the Tempest playground. Contributed by @shuvroroy.
- **Pull request benchmarks no longer fail on a slow runner.** Each benchmark runner measures both the PR and its base, so the 30% regression check reflects the change rather than which machine ran it. Contributed by @shuvroroy. Reported by @phcorp.
- **Faster benchmark checks on pull requests.** Latency benchmarks now run split across four runners, and benchmark alerts on fork pull requests show up in the job summary instead of failing on a permission error. Contributed by @shuvroroy.
- **A Drupal playground.** `examples/drupal/` is a Drupal 11 site with one custom module and one theme, for trying PHPantom on Drupal code, with runtime checks of what its comments claim. Contributed by @giuseppe-esposito-87.

## [0.11.1] - 2026-10-07

### Added

- **Laravel translations are understood across locales.** JSON and PHP language files under `lang/` and `resources/lang/` share navigation, locale and replacement-key completion, and hover with links to each locale's value. Missing keys offer an insertion quick fix when their PHP group file already exists. Contributed by @shuvroroy.
- **Code that cannot be reached is dimmed.** Statements after a `return`, `throw`, `exit`, `continue`, `break`, or an `if` whose every branch leaves the block are greyed out the way an unused import is. Contributed by @petrovo-as.

### Changed

#### Performance and memory

- **Indexing Blade templates with no DocBlock is now much faster.** Templates without a DocBlock declaring their variables have those variables inferred from the controllers that render them, and that is now much faster. The work is also spread across every core. Reported by @yrpn.
- **Faster reference counts and hover in untyped code.** Code lenses, hover and diagnostics are faster in projects where untyped methods call other untyped methods.
- **Code that calls undefined functions is analyzed much faster.** Files full of calls to missing helpers or functions from uninstalled packages no longer take minutes to analyze. Reported by @eric-hansen.
- **Files with many diagnostics are reported much faster.** Large files that produce thousands of diagnostics no longer spend most of their time locating each one.
- **Long scripts are analyzed much faster and in far less memory.** A long file of top-level code, such as a legacy procedural script or a generated configuration file, no longer takes minutes and gigabytes of memory to analyze.
- **Untyped methods in large classes are inferred much faster.** Code that calls methods without a declared return type from a large class, such as a generated one, is no longer slowed down in proportion to the size of the file that declares them.

### Fixed

#### Type inference

- **An integer `range()` passed straight into a call is a list of integers.** `array_map(fn (int $i) => …, range(0, $n - 1))` no longer reports that the callback is passed `int|float`. Contributed by @phcorp.
- **`\extract()` and `\compact()` are recognised with a leading backslash.** Variables they define or read are no longer reported as undefined or unused.
- **A caller's imports no longer change the types of a function it calls.** Calling a global `function is_enrolled(context $context)` from a file that imports or declares its own `context` class no longer reports a valid `\context` argument as the wrong type, and passing the file's own `context` there is now reported. Contributed by @arcticfulmar.

#### Narrowing and control flow

- **A `match (true)` arm knows the arms above it did not match.** `match (true) { $name === null => 'none', default => strtoupper($name) }` no longer reports `$name` as possibly `null` in the `default` arm. Hover, completion, and the value of the `match` see the same narrowing, wherever `default` is written. Contributed by @phcorp.
- **Type checks narrow properties the way they narrow variables.** `if (\is_resource($this->stream)) { fclose($this->stream); }` on a `resource|null` property no longer reports "expects resource, got resource|null". Every type-check function now narrows a property, with or without a leading backslash. Contributed by @phcorp.
- **Type checks narrow in any letter case.** `Is_String($x)` and `IS_RESOURCE($this->stream)` now narrow exactly as `is_string()` and `is_resource()` do, since PHP function names are case-insensitive.
- **Comparing an array to an array literal narrows it.** After `if ($arr === [null]) { return; }`, an `array{?string}` is known to hold a `string`, so passing it where a `list{string}` is expected is no longer reported. Inside the `if`, the array is the literal's `array{null}`.
- **`match` arms narrow the way the equivalent `if` does.** An arm with several conditions sees what any one of them proves, not what all of them would together. An `&&` in a `match (true)` arm condition narrows the operands after it, and a `match` passed straight into a call narrows its arms the same as one assigned to a variable first.
- **A ternary or `match` to the right of `&&` or `||` knows what the left side proved.** `$x !== null && ($x->ready ? process($x) : null)` no longer reports `$x` as possibly `null` inside the ternary.
- **`in_array()` only narrows by what the list proves.** When `in_array($x, $list, true)` is false for a `list<string>` or `list<User>`, `$x` can still be a string or a `User`, since the list may not hold that one, and when it is true for a list of `mixed` values, `$x` keeps its classes. A literal list such as `[null, '']` narrows both ways, now also when it is stored in a variable first.

#### Closures and callables

- **Invoking a property's closure is no longer checked against a same-named method.** `($this->onClose)()` is checked against the closure the property holds, not against an `onClose()` method. Contributed by @phcorp.
- **Callbacks returning arrays keep their PHPDoc return type.** A parameter such as `(callable(string): string[])|null` now accepts an array-returning closure without a false type mismatch, including Symfony Console's autocompleter callback. Contributed by @shuvroroy. Reported by @shulard.
- **A closure created in a narrowed ternary, `&&`, `||` or `match` branch sees the narrowed variable.** `$c ? fn () => $this->take($c) : null` no longer reports `$c` as nullable inside the closure. Contributed by @phcorp. Reported by @mt-shihab26.
- **A closure capturing a variable by reference sees later reassignments.** Inside `function () use (&$c) { … }`, `$c` now also has the types the code after the closure assigns to it, so a `$c = null` that follows the closure is no longer missed.

#### Type checking

- **An unsealed array shape is held to the entries it lists.** A parameter or return type such as `array{foo: int, ...}` or `list{string, int, ...}` no longer accepts any non-empty array: an argument that leaves out `foo` or gives an entry the wrong type is reported, and so is an extra entry that does not fit the `...<K, V>` tail.
- **An unsealed array shape passed to a typed array is held to the entries it lists.** A value typed `array{foo: string, ...}` is no longer accepted where `array<string, int>` is expected: the entries it lists, and what its `...` tail holds, have to fit the parameter's key and value types.
- **A shape keyed by a class constant is no longer reported against a typed array.** A docblock type such as `array{Slots::FIRST: string}` passed where `array<int, string>` is expected no longer reports that its key is a string.

#### Laravel

- **Global Laravel translation paths are recognised.** Translations registered with `loadTranslationsFrom($path)` now support completion, navigation, hover, and key diagnostics, including when the namespace is explicitly `null`. Analysis also finds translation files when `--project-root` is a relative path. Contributed by @shuvroroy.
- **A container binding removed from a service provider stops resolving.** Deleting the last `$this->app->bind(...)` from your providers no longer leaves the old key resolving to its class until restart.
- **Config keys a package sets from its service provider are known.** `auth('sanctum')` is no longer reported as an unknown guard, and neither is any other key a package's provider sets with `config([...])` or `Config::set()` instead of shipping it in a config file.

#### Blade templates

- **Alpine and Vue `:attr` bindings in Blade.** A `:name="…"` attribute on a plain HTML tag is no longer parsed as PHP, so it stops producing syntax errors. Only `<x-…>` component tags evaluate bound attributes.
- **`analyze` reports the same Blade diagnostics on every run.** In Laravel projects, the diagnostics reported for Blade templates no longer vary between runs, and they now match what the editor shows.
- **Blade only recognizes the directives your Laravel version has.** A directive newer than the installed Laravel is plain text, the way Blade itself treats it. A `"@context"` key in a JSON-LD block no longer produces a cascade of syntax errors on Laravel versions before 11.
- **Blade `@break` and `@continue` keep their condition.** `@break($done)` and `@continue($skip)` in a loop now only leave the iteration when the condition holds, instead of being read as an unconditional jump.
- **A Blade template's first import no longer breaks the view.** When a template's first line opens a block, such as `@if` or a component tag, completing a class adds its `@use` above that line instead of inside the block, where the view would no longer compile. A template that opens with `@php` gets the import as a `use` statement inside that block.
- **Unused `@use` imports in Blade templates are dimmed.** A `@use` directive that nothing in the template uses is now shown as unused, the way an unused PHP import is, and `phpantom_lsp fix` removes it.
- **A `@use` group import wrapped over several lines no longer shifts a Blade template.** Hover, diagnostics and go-to-definition no longer land on the wrong line for the rest of a template that wraps a `@use('App\Models\{...}')` list over several lines.
- **Hovering a Blade component tag's name or a directive's keyword shows nothing unrelated.** On `<x-panel :author="$post->author">` or `@if($cond)`, hovering the tag name or `@if` no longer describes code the template never wrote or the expression after it.
- **Hovering a raw Blade echo's `{!!` or `!!}` describes the echo.** On `{!!$html!!}`, hovering either delimiter no longer shows the hover of `$html`, and go-to-definition on it no longer jumps to the variable. The hover now says the output is not escaped.
- **A raw Blade echo written inside literal braces is read as a raw echo.** In `{{!!$html!!}}`, the braces around the echo are plain text, so hovering one no longer shows `e()` or leads to its declaration, and the echo's own `{!!` and `!!}` are described and coloured as a raw echo's.

#### Code actions

- **Member actions appear when the selection starts in the indentation.** Getter/setter, property hooks, visibility and other actions on a property or method are now offered with the cursor at column 0, on a whole-line selection, or when the selection begins on the line above.

#### Imports

- **Import edits and unused-import hints respect each `namespace` block.** In a file with several `namespace` blocks, an import in one block no longer hides the "Import class" action in another, and an import only another block uses is now dimmed as unused. New imports from code actions, completion, PHPStan quick-fixes and class moves go into the block that needs them, and renaming or moving a class updates each block's own import.
- **Imports of non-ASCII class names no longer break a file.** An import such as `use App\Models\Øl;` no longer stops the file's diagnostics and code actions.
- **An import added to a `namespace` written on one line goes inside it.** A `use` from a code action, completion, or class move is no longer written after the closing `}` of `namespace B { class Foo {} }`, outside the block, where PHP refuses the file. A `namespace` whose `{` is on the next line no longer gets the `use` between its name and the brace.

#### Rename, references, and move

- **Moving a class is refused when other declarations share its `namespace`.** In the editor or with `phpantom_lsp move`, a class that sits beside other classes, functions, or constants under one `namespace` is no longer moved on its own, which put those in the new namespace while every reference to them kept the old one.
- **Moving a class into the global namespace is refused in a file with several `namespace` statements.** In the editor or with `phpantom_lsp move`, the move no longer deletes the class's `namespace` line, which left the class in another namespace or the file invalid.
- **Moving a class imports what its own `namespace` block used.** In a file with several `namespace` blocks, moving a class, in the editor or with `phpantom_lsp move`, now imports the names its block reached through the old namespace, and no longer imports names another block wrote.
- **Moving a class changes the right `namespace` block.** When several `namespace` blocks in one file each declare a class with the same short name, moving one of them, in the editor or with `phpantom_lsp move`, no longer rewrites another block's `namespace`.

#### Indexing and configuration

- **A function added by a watched file is found right away.** A function declared in a file created or changed on disk no longer keeps being reported as undefined while a diagnostic pass or hover is running.
- **laravel-ide-helper files are skipped.** `_ide_helper.php` and `_ide_helper_models.php` are no longer indexed, since PHPantom resolves facades and models natively and their stand-in classes only competed with the real ones. List them with a leading `!` in `[indexing] exclude` to index them anyway. Reported by @yrpn.
- **Files outside the project no longer break indexing.** A PHP file opened from elsewhere, or a file change in another folder of the editor's workspace, no longer stops the server when the configuration changes or drops the other file changes reported with it.

#### Command line and external tools

- **PHP_CodeSniffer only runs on projects that use it.** A `vendor/bin/phpcs` installed by some other package no longer produces coding-standard warnings. PHPCS diagnostics now need `squizlabs/php_codesniffer` in `require-dev`, a PHPCS ruleset file, or a `[phpcs] standard` in `.phpantom.toml`. Reported by @yrpn.

## [0.11.0] - 2026-10-05

### Added

#### Command line

- **`phpantom_lsp format`.** Formats every PHP file and Blade template in a project using the same formatter the editor runs on save: the project's Laravel Pint, php-cs-fixer, or PHP_CodeSniffer if it uses one, and the built-in formatter otherwise. `--check` lists unformatted files and exits non-zero without changing anything, so CI can enforce formatting. Paths can be named to limit the run, and `--format github` and `--format json` are supported.
- **`phpantom_lsp move`.** Moves a class or a whole namespace and updates declarations, imports, references, and PSR-4 paths across the project. Both sides can be class names or PSR-4 paths, and `--dry-run` checks a move without writing anything. Moves that would overwrite an existing class, or that target a Composer-installed class, are refused. Mentions the move cannot rewrite (in Blade templates, YAML, baselines, or path strings) are listed with file and line. Supports `table`, `json`, and `github` output. Contributed by @calebdw.
- **`analyze` accepts multiple paths.** `phpantom_lsp analyze app/ lib/Helper.php tests/` checks everything named, so a pre-commit hook or CI step can pass only the changed files.
- **`phpantom_lsp init` asks what to set.** On an interactive terminal, `init` (and `init --global`) asks about the most commonly changed settings and writes only the answers that differ from the defaults. `--yes` or piped input skips the questions.

#### Editing and navigation

- **Call hierarchy.** See which functions and methods call a given one, and what it calls in turn. Call sites are grouped by the function containing them, and callees resolve across files, including the constructor a `new` runs. Contributed by @sidux.
- **Reference CodeLens.** A clickable reference count above classes, functions, methods, properties, and constants opens the Find References list. It replaces the read-only count at the end of the line. Counts are computed in the background, update only what an edit could have changed, and keep their line while loading so the file does not jump around. Contributed by @sidux. Reported by @gjm.
- **Implementation CodeLens.** Interfaces, abstract classes, and their methods show a clickable implementation count. Contributed by @sidux.
- **Convert qualified names to imports.** A code action adds the matching `use`, `use function`, or `use const` and shortens every matching name in the file, adding an alias if the short name is already taken. A second action imports everything from a whole namespace at once. Contributed by @calebdw.
- **Navigate to PHP classes from YAML and XML.** Ctrl+Click a fully-qualified class name or `Class::member` in any YAML or XML file to open it. These also count in Find References and CodeLens. Contributed by @sidux.
- **PHPUnit data providers and dependencies are navigable.** Ctrl+Click the method named in `#[DataProvider]`, `#[DataProviderExternal]`, `#[Depends]`, `@dataProvider`, or `@depends` to jump to it. Renaming the method updates these references, and a name that matches no method is reported.

#### Diagnostics

- **PHPMD support.** Projects using PHP Mess Detector 3 see its findings in the editor on save, or across the project when workspace diagnostics are on. The project's PHPMD config and `vendor/bin/phpmd` are found automatically, and each finding links to the rule's documentation. Configure or disable it with `[phpmd]` in `.phpantom.toml`.
- **Nullable argument mismatches can be warnings.** With `[diagnostics] downgrade-nullable-argument-mismatch = true`, an argument that only fails its parameter type because it might be `null` is reported as a warning instead of an error. Off by default. Contributed by @iz-ahmad. Reported by @DarkGhostHunter.

#### Blade templates

- **Blade formatting.** Formatting a `.blade.php` file fixes its indentation, following directives, HTML and component tags, and attribute lists, without changing line contents. `<script>`, `<style>`, `<pre>`, `<textarea>`, `@php`, `@verbatim`, and `blade-formatter-disable` regions keep their layout, and templates where indentation is part of the output (Envoy, Markdown mail) are left alone. Projects that format Blade with Pint keep using Pint. Set `blade-php = true` under `[formatting]` to also format the PHP inside templates and normalise Blade spacing (`@if($a&&$b)` becomes `@if ($a && $b)`).
- **Document outline.** The outline, breadcrumbs, and go-to-symbol show a template's sections, stacks, and components, nested the way the template is, and jump to the right place in the template.
- **Folding ranges.** Blade block directives, component tags, and the PHP inside a template fold on the correct lines.
- **Custom directives.** Directives a project registers with `Blade::directive()` or `Blade::if()` are completed, and the PHP passed to them is type-checked like any built-in directive.
- **"Create missing view" quick fix.** A `view('name')` call naming a template that does not exist offers to create it where Laravel will look for it, including a package's own view directory.
- **Unbalanced component tags are reported.** An unclosed `<x-alert>`, a mismatched closing tag, or a stray closing tag is flagged, including `<livewire:…>` tags.
- **Named slots belong to the component.** `<x-slot:title>` now defines `$title` as a `ComponentSlot` inside the component's template rather than in the caller's.
- **Attribute completion for components without `@props`.** An anonymous component that reads variables like `$title` without declaring them now offers those variables as attributes. Templates with `@props()` keep their declared list, with any undeclared reads added after it.

#### Laravel

- **Model PHPDoc types resolve to real Eloquent classes.** `builder-of<Model>`, `collection-of<Model>`, `factory-of<Model>`, and `relation-of<Model, 'relation'>` resolve to the builder, collection, factory, or relation the model actually uses, including custom ones. Dotted paths such as `relation-of<User, 'posts.comments'>` follow relations, unions are supported, and anything unresolvable falls back to the framework's base class. Contributed by @calebdw.
- **Model operators work inside `Closure(…)` parameter types.** A parameter like `Closure(builder-of<static>): mixed` now types the closure's argument, so the closure body gets completion, hover, and navigation. Contributed by @calebdw.
- **`view-string` parameters.** A parameter typed `view-string` completes template names, and a literal that names no template is reported as an unknown view. Variables, concatenations, and unregistered package namespaces are not flagged. Contributed by @calebdw.
- **Storage disk names.** Disk names passed to `Storage::disk()`, `fake()`, `persistentFake()`, `forgetDisk()`, and `#[Storage]` complete from `config/filesystems.php`, with hover, go-to-definition, Find References, and typo diagnostics where Laravel requires a configured disk. Contributed by @shuvroroy.
- **More configured service names.** Names passed to framework facades, container attributes, and auth middleware get the same completion, hover, navigation, references, and diagnostics from their config files. `Log::stack()` channel arrays are understood too. Contributed by @shuvroroy.
- **UUID and ULID keys are strings.** Models using `HasUuids` or `HasUlids`, directly or through a parent or trait, type their primary key as `string`. Contributed by @shuvroroy.
- **Custom pivot accessors.** A relationship renamed with `->as('participation')` exposes `$participation` instead of `$pivot`, keeping the configured pivot model. Contributed by @shuvroroy.

#### Configuration and indexing

- **Exclude paths and add PHP extensions.** `[indexing] exclude` in `.phpantom.toml` takes gitignore-style patterns to skip during indexing and `analyze`, and `[indexing] extensions` adds file types to treat as PHP (e.g. `["module", "inc", "theme"]` for Drupal). Open files are always served. Contributed by @syntlyx.
- **Editor file settings reach the index.** The `[indexing]` lists can also come from the editor. VS Code and Cursor send `files.exclude` and `files.associations` automatically, and other editors can pass them as initialization options (see [Editor Setup](editor-setup.md)). Editor and project settings are combined, and changes from either apply mid-session without a restart. Reported by @syntlyx.
- **Symlinked directories are indexed.** Code linked into the project from elsewhere resolves like any other project code, and paths keep their symlinked spelling. Contributed by @liudashuang.

#### Tooling and platform

- **Semantic export library feature.** The optional `semantic-export` feature lets other tools pass in PHP documents and get back declarations, references, calls, and diagnostics without running an LSP. A separate `offline-stubs` feature prevents build-time stub downloads. Contributed by @aaaaaandrew.

### Changed

#### Behaviour

- **Extract interface is only offered to editors that can create files.** Editors that do not support creating files no longer see an action they cannot apply.
- **Updated the bundled mago toolchain to 1.47.5.** Contributed by @nguyentranchung.

#### Performance and memory

- **Find References and reference CodeLens are much faster.** Searches now run in parallel, skip files whose calls clearly target a different class (such as `$this->save()` or `Invoice::save()`), and only type-check the function bodies that contain the accesses being searched for. Results are kept and reused by later searches, including searches for other names. On a large Laravel app, opening 250 classes in turn went from 3.0 to 1.7 seconds of searching.
- **Repeated reference searches no longer re-read files.** Positions are stored with each result, so a second search for the same declaration takes milliseconds instead of seconds.
- **Editing a signature no longer throws away all reference results.** Only files that depended on the changed class or function are re-checked. Previously one edit made the next search start from scratch (about 120 CPU-seconds on a large Laravel app).
- **Reference searches reuse resolved classes.** Searches used to rebuild the same Laravel models over and over (one model 767 times in a single search). Opening a class with 26 members went from 1.2 to 0.4 seconds. Go-to-definition, hover, signature help, rename, and code actions now share the same cache.
- **Faster hover and completion in long functions.** Functions with many local variables and calls no longer slow down every request: hovering 315 expressions in one file went from 4.3 to 0.8 seconds.
- **Faster analysis of large files.** Looking up `/** @var */` annotations no longer scans back to the top of the file. Analysing php-parser's generated `Php7.php` went from 2.1 to 0.7 seconds.
- **Faster workspace symbol search.** Files are only read when they contain a match, instead of every file on every keystroke.
- **Faster edits.** Editing a file no longer scans the inheritance of the whole workspace.
- **Less copying of Laravel config data.** `config()` lookups and config, view, and translation key checks share data instead of copying it.
- **Faster interface member lookup.** Searching an interface chain for a member no longer visits each parent twice per level.

### Fixed

#### Type inference

- **Constants defined from other constants have a type.** A namespaced `const TWO = ONE * 2;`, and class constants that divide, concatenate, or spread other constants, now resolve. `self::ONE / self::THREE` is a `float` (or the exact integer when it divides evenly), and `[...parent::KEYS, 'c' => 'c']` is the full array shape.
- **Constants built from enum cases resolve.** `const DEFAULT = Suit::Hearts;` holds the enum, including on the enum itself or when typed `static`. `Suit::Hearts->value` and `->name` give the literal behind the case.
- **Expressions over known values resolve to the exact value.** `'1' . 'a'` is `'1a'`, `(int) '1'` is `1`, `"$id"` is `'42'` when `$id` holds `42`, and arithmetic, `%`, `~`, `<=>`, unary signs, and casts on literal operands fold to what PHP computes (including inexact float results). A numeric string counts as its number (`'1' + 1` is `2`), `PHP_INT_MIN` has its value, a comparison of two known numbers is `true` or `false`, and adding two untyped values gives `array|int|float` rather than `mixed`.
- **Magic constants resolve to their value.** `__LINE__`, `__NAMESPACE__`, `__FUNCTION__`, `__METHOD__`, and `__TRAIT__` give what PHP substitutes, naming `{closure}` inside a closure. Inside a property hook, `__FUNCTION__`/`__METHOD__` give the hook's name (`'$name::get'`) and `__PROPERTY__` the property's name.
- **PHP version constants follow the configured PHP version.** `PHP_MAJOR_VERSION` and `PHP_MINOR_VERSION` no longer show the stubs' values, and the patch-dependent constants are typed without claiming a value.
- **`$value::class` and `$value::CONST` resolve.** `$foo::class` is `class-string<Foo>`, and `$pen::LIMIT` reads the constant from the value's class.
- **`isset()` and `empty()` are booleans when used as a value.**
- **A variable assigned from a `void` call is `null`, not `void`.**
- **`??` on a never-assigned or always-`null` left side no longer widens to `mixed`.** `$x = $a ?? 1;` with `$a` never assigned is `1`.
- **Assignments used as values resolve everywhere.** `$x = ($y = 1)`, an assignment inside a `??` chain, a `match` arm, a ternary branch, a constructor argument, or as a call receiver (`($cache[$key] ??= $this->compute($key))->isValid()`) now gives both the target and the surrounding expression the assigned type. `??=` in a condition also leaves its target non-null in the branch.
- **`??=` leaves a value behind and makes its target non-null.** `$this->regexp ??= $this->generate();` no longer leaves the property nullable, and `$x = $cache[$key] ??= expensive();` gives `$x` a type.
- **A reference assignment used as a value reads as its target.** `($a =& $var) ?? 'hello'` leaves `$a` as `$var`'s type.
- **An assignment whose right side cannot be typed forgets the old type.** `$acc = $acc->merge($x)` no longer keeps the variable's previous `null`, which caused false "method call on null" reports in loops.
- **By-reference parameters read back correctly after a call.** The caller's variable now takes what the callee writes on every path, including paths that return early (`4|5` rather than `4`), with a declared nullable type kept only where some path does not write. This works for functions, methods, static calls, constructors, and `self::`/`static::`/`parent::`/`new self` calls. What the variable held before the call is no longer checked against the parameter type, and unpacking an array into a by-reference variadic keeps it an array.
- **Same-named functions in different namespaces no longer share by-reference results.** `A\fill($x)` could report what `B\fill()` writes.
- **Files with several `namespace` blocks resolve names per block.** Class names, `use` imports, `self`/`static`, `key-of<A::FOO>` operands, and by-reference results now resolve against the block they appear in rather than the first block or another block's imports. This fixes false type mismatches, wrong members and hover, missed "unknown class" reports, and empty Find References. A comment directly above a `namespace` no longer hides it.
- **Class names resolve the way PHP resolves them.** Inside `namespace App\Models`, `Event::class` names the sibling model rather than a loaded global `Event`. `new self(...)` in a namespaced `Error` or `Exception` builds that class, not the built-in. A namespaced `Exception extends \Exception` keeps its inherited members even in files that import it.
- **`new` of an unloadable class keeps its type,** and **`new parent(...)` resolves** to the class being extended.
- **A static call on an object resolves through its class.** `$foo::doStaticFoo()` and `$this->prop::doStaticFoo()` resolve like the matching `->` call, including on unions, intersections, and properties holding a `class-string`.
- **Calls on intersections keep every part.** A method both members of `A&B` declare returns the intersection of their return types, and a `@return static` call on `Scope&Invoker&Emitter` keeps all three.
- **Override return types are respected.** An override's narrower return type is no longer replaced by an interface's `: self` higher up, and a method declared `: never` stays `never` when it overrides an interface method.
- **`self` and `static` members resolve against the right class.** A property typed `static` resolves to the class it is read from, a member typed `?self` resolves against the class it is read off rather than the calling code's class, and `self::$items[$key]` is treated as an element of the static property.
- **`$this` in a trait.** A trait with `@phpstan-require-extends`/`-implements` sees the required class's properties, and `return $this` in a trait method is checked against what the classes using it have in common rather than the trait itself.
- **An untyped property assigned an array literal is an `array`.**
- **A nullsafe access on a nullable value can be `null`.** `$e?->getMessage()` on `?Exception` is `string|null`, as is every link after it in a chain. A check like `if (!$tier?->journey instanceof Journey) { return; }` proves `$tier` non-null afterwards.
- **Variable types follow control flow more accurately.** A `catch` sees what the `try` body assigned, `finally` sees every path through `try` and `catch`, a `catch` the `try` body provably cannot reach no longer leaks its assignments, a `switch` arm that exits no longer contributes, `continue` inside `switch` acts as `break`, and a `for` loop known to run is no longer joined with the pre-loop value.
- **Loops settle on the right types.** A read in nested loops sees the settled loop types, a `for` counter is `int` in the body (also in Blade `@for`), a `foreach` over a known-empty array no longer checks its body with a stale loop variable, and a loop inside a provably dead guard keeps its own assignments.
- **The seed-or-merge accumulator idiom keeps its type.** `$acc = null;` followed by a loop that seeds `$acc` once and merges into it afterwards no longer loses the type at the merge.
- **A `static $var;` local carries values from earlier calls.** It is typed from its initialiser plus every assignment in the body.
- **`extract()` defines the right variables.** Shape keys become variables with their value types (optional keys widen), unions of shapes write every key, the `EXTR_*` flags and prefixes are honoured, and an array of unknown keys makes the affected locals `mixed`.
- **Values that are genuinely open are `mixed`.** `mixed` beside a class in a union no longer absorbs the class at a later join, `int|float` no longer collapses to `float` or duplicates members across branches, and `(A&I)|A` simplifies to `A`.
- **A call whose argument can never be reached is `never`.**
- **A `@return mixed` body with disagreeing returns keeps `mixed`.** A body whose returns all agree still narrows the declaration.
- **Standard-library return types follow the arguments.** `var_export($v, true)`, `mb_internal_encoding()`, `version_compare()`, and `sscanf()` return only the form the call selects. `range(1, 10)` is a list of `int`, a seeded `array_reduce()` is never `null`, `pow()` only includes `object` for an operand that is one, and `ini_get()` on a core directive is not `false`. Reported by @ADmad.
- **String builtins handed literals return literals.** `strtolower()` and the other case-changing, trimming, and repeating functions compute their result per literal alternative. Values from platform constants like `PHP_OS` are left alone.
- **`get_class()` and `ReflectionClass::getInterfaceNames()` return class names.** `func_get_args()` is a `list<mixed>`, and `(bool) preg_match(…)` narrows the matches array.
- **`new ReflectionProperty(Foo::class, 'bar')` remembers what it reflects,** like `getProperty()` already did.
- **DOM stubs.** `DOMElement::$attributes` is never null (`hasAttributes()` proves it on `DOMNode`), and `DOMNamedNodeMap::item()` returns `DOMAttr|null`.
- **Casting a non-empty array to `object` keeps `stdClass`.** `(object) ['foo' => 1]` is `object{foo: int}&stdClass`.
- **Project files that redeclare PHP builtins no longer override them.** Signature-reference packages such as `phpstan/php-8-stubs` used to replace the built-in signatures and lose precision (for example `array_keys()` key types).
- **A class named `Scalar` or `Numeric` is a class.** Only the lowercase spellings are PHPDoc pseudo-types, so `PhpParser\Node\Scalar` resolves.
- **Two anonymous classes at the same position in different files no longer share one resolution.** Laravel migrations, which all open `new class extends Migration {` at the same offset, now each describe themselves.
- **Binding a template from `$map[']']` keeps its type.**

#### Closures and callables

- **First-class callables resolve.** `$test->$name(...)`, `Test::$name(...)`, and `$invokable(...)` return the right type, and `$closure(...)` has the wrapped closure's signature.
- **Calling a closure or callable held in a variable resolves.** `$c()`, `[$this, 'doFoo']()`, `($this->factory)()` on a `callable(): Scope` property, a closure returned by another closure (`$a()()`), and a closure declared `: static` all return the right type. `(fn () => $this)->call($obj)` binds `$this` to `$obj`.
- **A closure's return type comes from its body.** A narrower body wins over the declared hint (`Box<stdClass>` over `Box`, `class-string` over `string`), and an untyped `fn ($b) => $b` receives the element type the call hands it.
- **Closure parameters are inferred from context.** `usort`/`uasort`/`uksort` callbacks get the element (or key) type, a `@phpstan-type` alias for a `callable`/`Closure` types the closure passed to it (including aliases on traits and parents), `callable(static)` binds to the receiver's class, and a docblock above the statement a closure is assigned in (or inline between `=` and `function`) types its parameters.
- **Closure parameters are typed like function parameters.** A variadic is `array<int|string, T>` rather than a list, an untyped one is `array<int|string, mixed>`, and a `null` default accepts `null` however it is capitalised.
- **`$this` inside a `@param-closure-this` closure is the bound object for diagnostics too,** not only for completion.
- **Variables assigned inside arrow functions have a type,** and an arrow function passed to `Closure::call()` reads the bound `$this`.
- **Variables inside an immediately invoked closure resolve** for hover, completion, and the other position-based features.
- **By-reference captures behave like PHP.** A closure capturing itself by reference sees the closure, not `null`. `use (&$x)` on an undefined variable makes it `null` and is no longer reported as undefined. Reads inside and after the closure see every value the closure assigns, including assignments on early-return paths and inside closures passed to a constructor.
- **Closures in an immediately indexed array literal keep their parameter types.** `['isNull' => static fn (Type $t) => …][$name]`.
- **A self-referencing first-class callable no longer crashes the server.** `$callback = $callback(...)` (found in `league/csv`) used to recurse until the process aborted. Reported by @eric-hansen.

#### PHPDoc and attributes

- **Type aliases work outside the file that declares them.** Members typed with a `@phpstan-type`/`@psalm-type` alias resolve wherever the class is used, including imported, inherited, and trait-provided aliases, and hover shows the aliased type. Imported aliases built from other aliases expand fully (cycles stop at `mixed`), parameters typed with an alias narrow correctly, and iterating an aliased array keeps its key type. Reported by @Grldk.
- **Class names in `@phpstan-type` and `@phpstan-import-type` are references.** They are now highlighted, navigable, found by Find References, and updated by rename.
- **Inline `@var` annotations are read more completely.** `@phpstan-var` and `@psalm-var` are honoured (and win over `@var`), `@var` above an array-element assignment applies (`$GLOBALS['x']`), stacked docblocks all apply, `@var` above `global` only types the imported variable, an inline `@var` describes the variable after the assignment rather than its right-hand side, and short class names resolve from the current namespace first (so `list<Error>` means the local `Error`).
- **Vendor-prefixed tags win wherever they appear.** `@phpstan-method`/`@psalm-method` beat `@method`, and `@psalm-param`/`@phpstan-param` type the parameter inside the function body.
- **`@param-out` is read,** including conditional `@param-out` types.
- **`@param` handling in methods.** Unnamed `@param` tags match by position and their descriptions appear in hover. A union continued on the next line keeps its full type. A trait method inherits the `@param` of the interface method it implements.
- **Docblock types combine correctly with native types.** `@param array<int, string>` on `array|false` keeps the `false`, `@return never` is honoured, and a `@return` tag no longer adds a value the native return type rules out (such as `false` on a method declared `: DateTimeImmutable`).
- **`self` in a docblock names the class that wrote it.** This covers inherited `@var string|self` properties, `object{foo: self}`, and `list<self>`, and a parameter typed `self` hovers as the class name.
- **`@mixin` on a trait applies to the classes using it,** with `static` in its type arguments bound to the receiving class.
- **`key-of<…>` reads more.** `key-of<array<V>>` and `key-of<V[]>` are `int|string`, method `@return key-of<self::TABLE>` resolves at the call site, list constants contribute integer keys, numeric keys are `int`, and `key-of<A|B>` covers both.
- **Duplicate shape keys are one key.** `array{a?: string, b?: string, a?: string}` lists `a` once.
- **A PHPDoc type that does not parse is ignored** instead of being shown as the type.

#### Generics and templates

- **More templates bind from the call.** Templates now bind from omitted arguments with defaults, promoted `@var T` properties, array literals passed to a constructor, objects built inline in a chain (`(new Proxy(new Engine()))->`), templates reached through another template's bound, a `class-string` argument's `@extends`/`@implements`, an argument's own ancestors (`IntType` implementing `Type<int>`), and every argument that names a template (`new Pair(new Cat(), new Dog())` is `Pair<Cat|Dog>`). `new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir))` yields what it really yields.
- **Templates keep literals where they should.** `id('hello')` is `'hello'`, a bounded template on a native hint binds the literal passed, array literal elements all contribute (`1|2`), and an empty literal binds `never`. Objects built with `new` still generalise unless the bound is a scalar.
- **Bounded templates behave correctly.** Inside its function a bounded template stays `T` for hover and when passed on, while its bound still supplies members. An argument outside the bound falls back to the bound, and inherited bounds follow `@extends` arguments.
- **Template defaults apply.** `@template U = string` fills in arguments an `@extends` leaves out, unbound method templates use their default rather than their bound, a default can name another template (including a class template), and declared generic types spell out defaulted arguments (`Test<false, true>`).
- **A `null` default no longer makes a template parameter nullable.**
- **A method template with the same name as a class template binds from the call.** `$reflection->getAttributes(Ref::class)` is `ReflectionAttribute<Ref>`.
- **Callables and closures bind templates.** A callable held in a variable binds the templates its return type names, a closure's parameter is typed from the generic the call binds (including through fluent chains), and a call argument the text-based resolver cannot read (`array_keys($a + $b)`) still binds.
- **Templates from arrays.** `@param array<T, mixed>` handed `Foo[]` binds `int|string`, and empty arrays bind `never`.
- **Inheritance carries generics.** `parent::method()` in a subclass of `Foo<Dog>` returns `Dog`, a generic trait used by another generic trait receives its arguments, an override without a docblock keeps the parent's method templates, and `static` inside a generic collapses to the named class on a `Foo::` access.
- **A new object stored in a generic property takes the property's type arguments.**
- **Iterable generics.** A single type argument to `Iterator`, `Traversable`, `IteratorAggregate`, or `Generator` names the value, `foreach` over an object that names only a value gives `mixed` keys, `SplObjectStorage<Order, int>` no longer swaps keys and values, and `new ArrayIterator($items)` keeps `int|string` keys.
- **More conditional return types are decided.** Literal subjects, constant comparisons (`$flag is PREG_SPLIT_NO_EMPTY`), conditions inside generics, offsets of templates (`T[0] is string`), `$this` against the receiver's template arguments, `is non-empty-array`, overrides that rename parameters, and `is true`/`is false` on non-boolean arguments now pick the right branch. A condition on an undeclared name gives both branches, a `never` branch stays `never`, and an intersection branch (`T&MockInterface`) is no longer turned into a union.
- **Offset access types are evaluated.** `@return Bob[TKey]` on a type alias and `Data[value-of<T>]` through an enum case give the selected entry.
- **Assertions on generic types keep their arguments.** `@phpstan-assert-if-true Ok<TOk> $this` gives `Ok<int>`, and an assertion written against an interface's template narrows to the implementation's binding.
- **Template names are not mistaken for classes.** A return typed `T1` is checked against the template's bound rather than a class named `T1`, and hover and go-to-definition on `T` in `@param T` reach the template declaration.

#### Arrays

- **Array shapes survive spreads and writes.** Spreads follow PHP 8.1 rules (string keys overwrite, integer keys renumber), entries written beside a spread keep their own types (`array{admin: AdminUser, ...<int, User>}`, also spellable in PHPDoc), literal and known-variable keys build shapes, and loops writing a list of known keys give `array{a: true, b: true}` (optional when the write can be skipped). `Foo::class` keys name the entry, including in class constants (`const MAP = [Foo::class => 'x']`), and writing through a `class-string` key keeps `class-string` keys.
- **Writes keep the shape.** Writing to an integer key, a new offset, a nested offset, a union of shapes, a property's array offset, or through `ArrayAccess` now updates the right entry. Compound assignments (`+=`, `%=`) update the element, overwriting a key keeps its position, and literal values are kept outside loops (`$data['status'] = 'draft'`). Reads of an offset see writes made below it.
- **Appends outside a loop keep exact values.** `$a = []; $a[] = 'one';` is `array{'one'}`. `array_push()` and `array_unshift()` update the array like an append, and appending to `array<int, T>` no longer claims a list.
- **Lists stay lists.** Writing back through a `foreach` key keeps a list, `unset($list[$k])` makes it `array<int, …>`, a plain `array<int>` is no longer treated as a `list` or non-empty, and the key of a `foreach` over a list is `int<0, max>` (as are `array_keys()` and `array_search()` on a list).
- **Loops build arrays correctly.** A `foreach` that rewrites every element no longer keeps the pre-loop shape, a value written under a dynamic key keeps its literal type across iterations, tuples written in one loop and destructured in another keep their element types, a by-reference `foreach` updates the array it walks, and writing through a key of unknown type no longer produces strict `int|string` keys.
- **Joins and unions of arrays are cleaner.** Joined array types drop alternatives a sibling covers, and a union of shapes folds when one covers another (including positional against keyed spellings).
- **`array{…}|null` and `?array{…}` are the same nullable shape.** Branches writing either spelling now fold into one shape instead of listing each separately. Contributed by @sidux.
- **Offset reads see every alternative.** Reading an offset of a union of shapes answers with every alternative, a `count()` check on an entry no longer leaves it `never`, and `??=` on an offset stores the element whatever the key.
- **Array functions keep shapes and literals.** `array_keys()`, `array_key_first()`/`last()`, `array_shift()`/`pop()`, `array_filter()`, `array_merge()` (including the accumulate-in-a-loop idiom), `min()`/`max()`, `preg_replace()`, and `strlen()` of a literal all keep what the input says. `reset()`/`end()`/`next()`/`prev()` no longer change the array's type, and the key-reading builtins read keys from literals, nested elements, and `array_fill_keys()`.
- **Element functions include the empty-array result.** `reset()`, `end()`, `current()` include `false` and `array_pop()`, `array_shift()`, `array_first()`, `array_last()` include `null` unless the array is provably non-empty. `next()`, `prev()`, and `array_find()` always include it, `explode()` returns a `non-empty-list<string>`, and array functions see what a guard proved about their argument.
- **`array_map()` is more precise.** It keeps the input's shape and keys (no longer inventing `int` keys), maps a `void` callback to `null`, returns what a callable-typed, first-class, or parameterless callback returns, reads the shape the callback body actually builds, and types the callback parameter as one element of a union of shapes. Reported by @landure.
- **Sorting keeps the values.** `sort()`, `rsort()`, `usort()`, and `shuffle()` give a list of the same values, and key-preserving sorts leave the type alone.
- **Destructuring assigns every target correctly.** Nullable sources add `null`, unknown sources give `mixed`, unions of shapes contribute every alternative, and a skipped position (`[, $second]`) no longer shifts the later targets.
- **A constant array of `Foo::class` entries keeps the class names.** `private const FOOS = [Foo::class];` is `list{'Foo'}`, so iterating it and making static calls on the entries works.
- **`(array)` on a union casts each member.**
- **Key spellings follow PHP.** `'+15'` and `'015'` stay string keys, single-quoted escapes stay strings, and double-quoted escapes decode (`"\x38"` is `8`).
- **`isset()` on a shape read through a variable key keeps the element type.**

#### Narrowing and control flow

- **`instanceof` narrows more accurately.** On a union, it keeps the half a subclass could satisfy (`Model&HasName|HasName`), a failed check rules out subclasses of the checked class, a passing check keeps a subclass as itself, and a template-typed value becomes `A&T` inside the branch. It also narrows against an unloadable class, against a value holding a class name (`instanceof $stmtClass`), and with `self` in a trait meaning the using classes. A failed check against a `class-string` variable rules nothing out.
- **An `instanceof` guard rules out a template bounded by the checked class.** A `@template TFactory of Factory` alternative no longer survives `! $x instanceof Factory`, which caused false return-type mismatches (most visible on model traits). Contributed by @calebdw.
- **`$this instanceof Subclass` resolves the subclass's members,** even after other `$this` properties have been read.
- **Negated and combined conditions narrow correctly.** `if (!($a instanceof X || $a instanceof Y)) { return; }` leaves `X|Y`, an `instanceof` beside an unrelated `||` operand no longer narrows the branch, a disjunction narrows each leg on its own, an `&&` operand that pins a class outranks a later disjunction, and an assignment on the right of `&&`/`||` sees what the left proved.
- **`elseif` and fall-through conditions narrow.** An `elseif` condition narrows its own `&&` operands, and falling out of an `if`/`elseif` chain whose branches all exit knows every condition was false.
- **Guards on properties, calls, and array elements hold.** A `!== null` check on a getter returning an array, an `{@inheritDoc}` override, a second accessor on the same object, `&&` chains over elements and getter chains, array elements with variable or computed offsets (`$types[$i]`, `$statements[$count - 2]`), and repeated reads of a guarded getter all keep their narrowing. A ternary re-checking a call (`$p->getDocComment() !== false ? $p->getDocComment() : null`) narrows the arm.
- **A guard's proof is recovered where it is read.** Re-testing the same condition re-applies what its branch proved (including on calls and property paths), a boolean assigned from a condition (including `||` chains) narrows wherever it is tested, a variable filled inside a guarded branch stands for the guard, the failing side of an `instanceof` records what it ruled out, variables set together in one branch keep their correlated nullability, a copy of a property carries its null check back to the property, and closures see the narrowing of what they capture.
- **Comparisons narrow more values.** `===` against a variable already narrowed to one value narrows the other side, `$a === $b` removes `null` from the nullable side, strict comparisons against `0`, `0.0`, `''`, and `[]` narrow both branches, and `<`, `<=`, `>`, `>=` narrow unions of number literals. Loose `==` narrows `mixed` and strings (to `numeric-string`) under PHP 8 rules, and `get_class($x) === Foo::class` narrows properties, elements, and call results.
- **More conditions narrow.** `=== true`/`=== false` on a check, loose `in_array()` over literals, `isset()`/`array_key_exists()` narrowing the key, `is_a()` with class-string variables or `allow_string`, `ReflectionClass::isSubclassOf()`, `enum_exists()` (to `class-string<UnitEnum>`), `strlen()`/`mb_strlen()` comparisons (to `non-empty-string` or `''`), and type checks on array offsets. Global functions written with a leading backslash (`\get_class`, `\class_exists`) narrow like the unqualified spelling, and a guarded class name written with escaped backslashes matches. A failed strict `in_array($x, [null, ''], true)` drops those values.
- **Falsy branches hold the falsy values.** In the else of `if ($count)`, under `if (!$name)` or `empty($x)`, or after `$id == null`, an `int` is `0`, a `string` is `''|'0'`, an array is `array{}`, and objects and class-strings drop out. A `non-empty-string` is no longer always truthy, a `(bool)` cast narrows like its operand, and the skipped branch of a truthy test keeps exactly the members the test rules out.
- **`count()` narrows arrays.** `count()` sizes shapes with optional entries, rules out impossible sizes, pins lists to a length (also with `COUNT_NORMAL` and, for lists of scalars, `COUNT_RECURSIVE`), and `count($xs) > 0` or writing an element proves the array is non-empty, so a loop over it is known to run.
- **`isset()` narrows more.** A named offset rules out a `string`, `isset($arr[$key])` types the offset it guards (also on static properties), `isset($var)` proves the variable exists for the whole branch, and a seed-if-absent write (`if (!isset($t[$k])) { $t[$k] = 0; }`) is no longer undone by the guard.
- **`array_key_exists()` narrows.** It narrows an optional shape key, accepts a variable key, drops the key when it fails, and with an unknown key proves the array non-empty.
- **Union and tag narrowing.** Tagged unions of shapes narrow on their tag (also in `switch`), a `foreach` key over a shape is the shape's keys and comparing it narrows the matching value, an offset read through a variable holding one literal key reads just that entry, a `switch` arm sees which `case` it came in by, `is_callable()` keeps classes that may be invokable (and calling a union of callables gives the union of their results), `is_resource()` keeps `resource` in the else branch, and type checks on `iterable` split into array and `Traversable` halves.
- **A value every check has ruled out is `never`,** and its branch no longer widens the types after it. Code in a branch a `!== null` test rules out is no longer checked against `null`.
- **Narrowing ends where it should.** A ternary's or `match`'s narrowing ends with it, a branch narrowing to an intersection no longer erases the other path's type at the join, and a write the resolver cannot type drops a stale property narrowing.
- **Calls that change state forget what was proved.** Methods returning nothing or `$this`, `@impure`/`@phpstan-impure`/`@psalm-impure` methods, objects passed to them, `parent::__construct()`, `clearstatcache()`/`unlink()`, and stateful built-ins (`SplFileObject`, `DateTime` setters) invalidate earlier narrowing, including static properties. `@pure` and value-returning methods no longer invalidate. Closures run inline, called immediately, or called later through a variable apply the same invalidation to `$this` and their captures.
- **The arguments of a `?->` call see the receiver as not null,** and a guard like `if ($queue?->pop() === null) { return; }` no longer re-proves an impure call.
- **Assertions narrow more.** A class assertion drops `null` from a union of classes, `-if-true`/`-if-false` assertions narrow untyped parameters, assertions on variadics narrow every argument, `@phpstan-assert` can narrow `$this->prop`, assertion types resolve in the declaring file's namespace, and predicates apply through properties, intersections, `&&` chains, and interfaces.
- **Readonly properties remember the constructor.** What the constructor assigns or proves (including on early-return paths and nested readonly properties) holds in every other method when it is narrower than the declaration.
- **`is_a($name, Foo::class, true)` on a string stays a string,** and an array literal built from an `@var`-annotated variable respects the guard around it.
- **Loops prove what they check.** A `do`/`while` condition narrows the body after the first pass, a `while` condition that assigns narrows, a loop that does `break 2` on a bad entry proves every entry passed, and a ternary in a `foreach` header narrows its arms.

#### Diagnostics

- **Fewer false positives on loosely typed code.** Arithmetic on untyped values, `foreach` keys of undescribed arrays, keys collected from them, and values with lenient failure branches (`tempnam()`, `curl_init()`) only need one branch to fit, even past an `if`. Declared types are still enforced. `int<0, max>` passed to `float`, `class-string` to `non-empty-string`, `array-key` to `int` or `string`, and `$a & $b` on untyped closure parameters are accepted.
- **Unverifiable members name the cause.** A member read on a value PHP leaves open now reports `mixed`, and a value guards can refine, instead of "type could not be resolved". A missing method in a loop accumulator is reported once at the call instead of blaming the variable.
- **Nothing is reported in code that cannot run.** `if (false)` branches and the negated arm of a satisfied `method_exists()` are skipped, while the guard and imports in the branch still count. A dead branch in one file no longer hides diagnostics in another, and a `}` in a comment no longer cuts an existence guard short.
- **Arrays are checked without scalar coercion.** Keys and values of an array are checked strictly in every file, since PHP never converts them.
- **New checks on generics and shapes.** Closures passed to a `callable(…)` with incompatible parameters, wrong shape keys or values, string keys passed to a list, `[]` passed to a non-empty type, subclasses binding a template differently (`IntBox` for `Box<string>`), and arguments outside a template's bound are now reported. `array_filter()` callbacks work in every mode, and `chunk()` callbacks receive the model's custom collection.
- **`deprecated_usage` is more precise.** Imports, trait methods implementing a deprecated method, overrides delegating to the deprecated method, and usages inside deprecated code are no longer flagged. Overrides inherit `@deprecated`.
- **Undefined and unused variables.** A `use (&$total)` capture and an `isset($var)` guard no longer report the variable as undefined, and a variable in a scope that `require`s a file is not reported as unused.
- **Docblock and type checks.** A `@param Closure` above `?Closure` is no longer flagged, while a docblock admitting `null` on a non-nullable signature is. Constants inside `int-mask<…>` are no longer reported as missing classes, and `Composer\Autoload\ClassLoader` resolves.
- **Unused group imports are found.** Multi-line group imports are checked member by member (including aliases and sub-namespaces), and removing every member removes the whole statement instead of leaving `use App\Models\{`.
- **Saving a class refreshes diagnostics in grandchildren,** not only in direct children.

#### Laravel

- **Class-based casts resolve to their value.** `AsEnumCollection::of(Status::class)` is `Collection<array-key, Status>`, and the other built-in cast classes (`AsCollection`, `AsArrayObject`, `AsStringable`, `AsFluent`, `AsUri`, and the rest) resolve to what they return. Contributed by @calebdw.
- **Relationships without docblocks know their related model.** `posts(): HasMany { return $this->hasMany(Post::class); }` types `$user->posts` as a collection of `Post`.
- **A base model's Eloquent settings apply to its subclasses.** `$fillable`, `$casts`, `$hidden`, `$primaryKey`, `$connection`, and `CREATED_AT` are inherited from the nearest declaring class, and a child's `casts()` is merged over an inherited `$casts`.
- **Model columns and finders.** `SoftDeletes` models have `deleted_at` and `whereDeletedAt()`, every model has `whereId()`, a single-line `casts()` keeps its last entry, the base model's settings are no longer offered as columns, and migrations' index and constraint calls no longer create or retype columns.
- **Column names complete after a relationship.** `$user->posts()->where('` offers `Post` columns, and `with('` offers its relations.
- **`$pivot` is known without opening the relationship's file,** and `morphedByMany()` relationships take effect as soon as they are edited.
- **Custom collections only where Eloquent provides them.** A `@param Collection<int, Product>` no longer offers the model's custom collection methods, and `instanceof` updates the tracked type.
- **Scopes and accessors in Find References, lenses, and rename.** `scopeActive()` used as `active()` and accessors used as `->full_name` are found, counted, and renamed with their declaration. Invalid new names are refused. Hover on them shows their docblock, and go-to-definition on a scope named like a column finder lands on the scope.
- **Go-to-definition on a facade opens the forwarded method,** including methods reached through the target's `@mixin`.
- **A class name inside a namespace no longer falls back to a facade alias.** `Cache::forget()` without an import is no longer treated as the facade.
- **Container keys resolve reliably.** Requests arriving during startup wait for the binding tables instead of seeing them empty.
- **Routes.** Only calls on the router register route names, `Route::as()` prefixes like `Route::name()`, names written before the registration count, Find References works from `->name()`, and group names compose the way Laravel does.
- **Views.** Published package views in `resources/views/vendor/<ns>` take precedence, a `resources/views` directory created later is found, view roots follow unsaved edits to `config/view.php`, a variable passed twice keeps the last value, Find References on a view name includes `@include` and `@each`, and the fully qualified `View::share()` reaches templates.
- **Config.** Config groups replace the package's copy the way Laravel merges them, go-to-definition lands in the package file for unpublished keys, lists of classes hover correctly, an empty string types as `string`, completion and type resolution read the same files, and keys set at runtime (`Config::set()`, `config([...])`, `Storage::fake()`) count as declared. Package code is no longer checked against the application's config.
- **Translations.** Subdirectory groups complete, `lang/vendor/<package>` overrides apply, keys require the package namespace, hover quotes the configured locale, resolution no longer waits for the workspace index, and translation directories refresh when a provider changes them.
- **Escaped quotes in keys.** Config and translation keys declared or used with an escaped quote (`'it\'s'`) are known by the name PHP reads.
- **Package resource paths.** `dirname(__DIR__)` paths and `lang_path()` are followed in service provider loaders, and `spatie/laravel-package-tools` providers' translations, views, and config are known.
- **`.env` files.** `.env.<environment>` files count as declarations, and a variable declared twice hovers with its last value.
- **Deleted files stop contributing.** A deleted service provider's macros, gates, commands, morph aliases, storage drivers, bindings, and paths are removed, and so are runtime config keys from deleted files.
- **Completing a string key after a non-ASCII named argument no longer fails.**
- **PHPStan runs for projects using `calebdw/phpstan-laravel`.** Either Laravel extension (or a fork) now enables PHPStan diagnostics. Contributed by @calebdw.

#### Blade templates

- **Blade parsing follows the compiler.** An `@` inside a word is not a directive, `)` or `]` inside PHP comments no longer closes directive arguments, a directive ends a multi-line echo that contains it, quotes in `@verbatim` no longer leak into PHP, and a commented-out `@use` is not an import.
- **Escaped frontend interpolations are left alone.** `@{{ name }}` and `@{!! name !!}` are not parsed as PHP, including across lines. Contributed by @shuvroroy. Reported by @nguyentranchung.
- **Highlighting and hover agree with the compiler.** `@@if`, `@{{ … }}`, and `@verbatim`/`@php` content are no longer coloured as Blade, and echo-delimiter lookalikes no longer trigger hover or go-to-definition.
- **Unbalanced-directive and slot checks.** Two-argument `@push`, `@prepend`, and `@slot` are not unclosed blocks, `<x-slot:title>` is closed by `</x-slot>`, and `<x-slot name="footer">` shows as `x-slot:footer` in the outline.
- **Component attributes are typed from the right expression** even when `@class`, `@style`, or `@json` appear earlier.
- **Components in every PSR-4 directory are found,** and `$loop->parent` offers the outer loop's members.
- **`@lang` and `@choice` are translation keys.**
- **Class completion offers classes that need importing,** inserting `@use('…')`.
- **Template types stay current.** Variable types no longer go stale after saving a controller, Find References lands on the right line, and Laravel macros called from templates are found.
- **Internal Blade declarations stay hidden** from workspace symbols and completion.
- **Deleted templates are released from memory,** and section and stack pairing no longer rescans every template for each layout.

#### Editor features

- **Go-to-definition on a subclass name no longer jumps to its parent.** At its own declaration it answers with itself, so "Declaration or Usages" in PhpStorm and Zed can show usages. The `extends` clause still navigates to the parent. Reported by @EranNL.
- **Go-to-definition on a member declaration no longer jumps to the prototype.** Methods, constants, and enum cases answer with their own location, and Go to Implementation and the `implements`/`extends` clauses still reach the prototype. Contributed by @EranNL.
- **Methods implementing an interface keep their reference-count lens** alongside the prototype lens.
- **Go to Implementation finds trait methods.** Methods a class takes from a trait are listed, as are classes using a trait's abstract method. Contributed by @sidux.
- **Find References is more reliable.** It finds implementations inside dependencies, no longer mixes up cached results between files, and shows progress for constants.
- **The reference-count lens stays accurate** when files are closed or changed on disk, and new files are counted.
- **Hover works on an unfinished `$user->` or `Model::`.**
- **Array key completion works for type aliases** named on `@var` or `@param`, including chained aliases.
- **Code actions.** Import-class fixes are available with the cursor on the first character, "Extract variable/constant (all occurrences)" no longer produces overlapping edits or fails on multibyte names, and PHPDoc quick fixes work on files with Windows line endings.
- **Columns with emoji.** Go-to-definition on an `@method` tag and override completion land on the right column on lines with characters outside the Basic Multilingual Plane.
- **The document outline no longer goes blank** when a multibyte character in a comment precedes a symbol's name.

#### Rename and move

- **Variable renames respect scope.** Closures that do not capture the variable and functions in the same file are left alone, `global $name` links are followed, and invalid names (`1bad`, `$this`) are refused.
- **Renames and moves reach Blade templates,** including `@php` blocks, `@var` docblocks, directive arguments, and `@use`. Find References includes templates without opening them.
- **Imports are rewritten correctly.** Wrapped `use` statements, group imports (`use App\Models\{User, Post};`), and comma lists are updated, rewritten imports keep their indentation, and moving a class out of a group's prefix gives it its own `use`.
- **References keep their meaning after a namespace move.** Fully qualified and relative names are rewritten so they still resolve to the moved class, including `::class` strings in Laravel config.
- **Moves keep code working.** Files that reached the class by short name gain an import (aliased if needed), and the moved class gains imports for its former namespace siblings, functions, and constants.
- **Moving to and from the global namespace.** The `namespace` line is removed when moving to global, and a class leaving the global namespace is no longer reported as left behind.
- **Namespace renames put files in the right place.** Files follow the destination's PSR-4 mapping, merging into an existing namespace moves files one by one, `App\Internal` no longer claims `App\InternalTools`, and a namespace served by two PSR-4 roots is refused with both named.
- **Moves onto taken names are refused** with a reason instead of being half-applied.
- **Moving a class no longer writes the namespace above `declare(strict_types=1)`.**
- **Directory walks no longer loop on symlinks** when moving onto an existing directory or scanning PSR-0 packages.

#### Formatting and command line

- **phpcbf works on projects without a `phpcs.xml`.**
- **phpcbf exit codes 2 and 4 no longer fail formatting.** These report remaining or conflicting issues, not errors. Reported by @ADmad.
- **Pint uses the project's `pint.json`.** External formatters now run from the workspace root.
- **Pint no longer stalls on large files.**
- **An external formatter that prints nothing no longer empties the file.**
- **Whole-document formatting edits measure the last line correctly** when it contains multibyte text.
- **`phpantom_lsp fix` no longer silently skips files.** Blade templates crashed workers, which looked like a clean result. `fix` now also shares `analyze`'s stack size, parsing, and Laravel discovery.
- **`analyze` output is stable between runs,** sorting same-line diagnostics by column and code.

#### Performance and stability

- **Deeply chained and guarded code no longer stalls analysis.** Methods with many chained calls in branches, or property guards mixed with chained calls, used to take exponentially longer (some never finished). Long methods are no longer re-read for every question. Reported by @bob2021.
- **The editor stays responsive during slow requests.** PHPDoc generation, symbol pickers, selection ranges, quick-fix resolution, inlay hints, type hierarchy, and Laravel startup indexing no longer block other messages.
- **A slow editor response no longer crashes the server.** Diagnostic refresh, progress, and navigation requests now wait for late answers. Reported by @eric-hansen and @Fleeym.
- **A running Laravel app no longer slows the editor.** Changes under `storage/framework/views` and `bootstrap/cache` are ignored, and file changes that add or remove no class keep the type caches. Reported by @eric-hansen and @Fleeym.
- **Find References is faster on widely used names.** Positions are computed without rescanning files, and member searches share resolved receivers with the reference-count lens.
- **Reference lenses reuse the completed workspace index** instead of walking the filesystem for every declaration. Contributed by @sidux.
- **The reference-count worker no longer reruns workspace searches while you type.**
- **Renaming a local variable no longer re-indexes the project.** Contributed by @calebdw.
- **Requests parse the document once.** Hover, completion, go-to-definition, signature help, and inlay hints share one parse, and code lenses and inlay hints no longer slow down further down a file.
- **Closing a file and workspace symbol search no longer block editing.**
- **Laravel projects read the installed-package list once** per indexing pass and per edit.
- **Symlinked dependencies are treated as dependencies.** Completion ranking and removed functions after `composer update` are correct with symlinked paths. Contributed by @sidux.
- **`analyze` and the indexer skip `vendor/` however it is reached,** including through symlinks or aliased paths.
- **New `[indexing] extensions` are watched without a restart.**
- **`analyze` no longer intermittently misses members** due to a race between workers.
- **Crashes no longer degrade later analysis,** and Find References on `new self()` no longer risks a crash on a shrunken file.

## [0.10.0] - 2026-08-20

### Added

#### Whole-project analysis

- **Full workspace indexing.** PHPantom now parses every PHP file in the project in the background after startup, so Find References, Rename, Go to Implementation, and Type Hierarchy cover the whole project instead of only the files you have opened. Lighter modes remain available for projects that prefer a smaller footprint. Contributed by @sidux.
- **Workspace-wide diagnostics.** Set `workspace = true` under `[diagnostics]` in `.phpantom.toml` to see problems in every file, not just open ones. Results stream into the problems panel once startup and indexing finish, and configured external tools (PHPStan, PHPCS, Mago) run once over the whole project afterwards. Off by default.

#### Blade templates

- **Template variables come from a clear priority chain.** A template's variables are resolved from, in order: a `@bladestan-signature` docblock, `@props` and `@aware`, the component class (or Livewire's `$this`), `View::share()` and `View::composer()` registrations, the layout it extends, and finally the data passed at its render sites. Completion, hover, go-to-definition, and undefined-variable diagnostics all use the same set, alongside the variables Blade injects itself. Reported by @CicerBro.
- **Every way of rendering a template is recognised.** `view()`, `View::make()`, `Route::view()`, `Response::view()`, the view factory's render helpers, mailable views, and Blade's `@include` family, `@extends`, and `@each` all navigate, hover, complete, and pass their data to the template. This works however the view factory or mailable is obtained, and data passed as a typed array is read from its type. Contributed by @shuvroroy.
- **Render calls are checked against the template's contract.** When a template declares what it needs, a missing variable, a variable of the wrong type, or a key the template never reads is reported at the render call, matching what Bladestan reports in CI. Templates that declare nothing are not checked, so this is opt-in.
- **Blade components are first-class.** `<x-alert>`, `<x-forms.date-picker>`, and `<livewire:counter>` navigate to their class or template, complete after `<x-` or `<livewire:`, and complete attributes from the constructor, `mount()`, or `@props`. Wrong attribute types and missing required attributes are reported on the tag, and `$component` works inside the tag body.
- **Sections and stacks are linked.** Ctrl+Click, completion, and hover connect `@yield` with `@section` and `@stack` with `@push` across files. A `@section` or `@push` that no layout in its chain ever renders is reported.
- **Directive completion and block checks.** Typing `@` completes every known directive and inserts the matching `@end…` for block directives. A block closed by the wrong directive, or never closed, is reported in the template itself instead of as a parse error in a compiled cache file.

#### Laravel

- **Route, config, view, and translation keys are real symbols.** Strings passed to `route()`, `config()`, `view()`, `__()`, and related helpers complete, hover, navigate to their definition, and report typos such as `route('dashbaord')`. Keys registered by installed packages and service providers are included, as are container attributes and facade methods that take a config sub-key (`DB::connection()`, `Cache::store()`, `Log::channel()`). Contributed by @calebdw.
- **More places that name a Laravel key are recognised.** Route names in signed URLs, the `Redirect`, `URL`, and `Response` facades and helpers, `#[RedirectToRoute]`, and `Route::is()` / `routeIs()` patterns all get the same support. Notification mail views, `Lang::hasForLocale()`, and `Config::getMany()` are covered too.
- **Environment variables.** `env('APP_NAME')` and `Env::get()` complete from `.env` and `.env.example`, hover to show the value and file, and appear in Find References. Values of names that look like secrets (`STRIPE_SECRET`, `APP_KEY`) are not shown. Unknown names are never reported, since the real runtime environment is not on disk.
- **Route parameters complete from the route's URI.** The keys of `route('users.show', ['user' => $user])` complete from the route's `{parameters}`, including group prefixes and the URIs `Route::resource()` and `apiResource()` generate. Contributed by @shuvroroy.
- **Artisan commands.** Command names complete, navigate, hover with their arguments and options, and are checked, including aliases. Inside a command, `$this->argument()` and `$this->option()` complete and are typed from the command's own `$signature`, and `Artisan::call()` parameters complete the target command's keys. Contributed by @shuvroroy and @krist7599555. Reported by @CicerBro.
- **Config values are typed from your `config/` files.** `config('database.default')`, `Config::get()`, and repository `get()` calls resolve to the type the config file actually holds, including nested array shapes and `env()` fallbacks. Framework defaults fill in keys a published config leaves out. Contributed by @calebdw.
- **Path helpers link to files.** The argument of `base_path()`, `app_path()`, `config_path()`, `resource_path()`, and the other path helpers is a clickable link and completes one directory segment at a time. Contributed by @shuvroroy.
- **Authorization abilities and policies.** Abilities in `Gate::allows()`, `$user->can()`, `$this->authorize()`, `can:` middleware, and Blade's `@can` family complete, hover, navigate, and are checked against `Gate::define()` registrations and model policies. An ability that belongs to a different model's policy is reported as such. Contributed by @shuvroroy.
- **Container bindings and facades resolve to the bound class.** String keys bound in a service provider make `app('sentry')` and `resolve('sentry')` resolve to the bound class, with hover, navigation, and Find References on the key. Facades whose accessor names such a key, including hand-written facades with no `@method` docblock, now get their members from the class behind it. Contributed by @shuvroroy.
- **Eloquent models know their database columns.** Columns from schema dumps in `database/schema` and from migrations become typed model properties with nullability and defaults. Custom connections, table names, and `Blueprint::macro()` helpers are respected, and editing one migration does not re-read the rest. Configure with `[laravel.migrations]` in `.phpantom.toml`. Contributed by @calebdw. Reported by @DarkGhostHunter.
- **Model factories build the right thing.** `has{Relationship}()`, `for{Relationship}()`, and `trashed()` complete and chain on factories, and `count(3)`, `times(3)`, or `factory(3)` make `create()` and `make()` return the model's collection instead of a single model. Contributed by @shuvroroy. Reported by @DarkGhostHunter.
- **Request input and `validated()` are typed from validation rules.** Field names complete wherever request input is read, with the rule shown and a link to where it is declared. `validated()` returns an array shape typed from the rules (nullable, optional, nested `items.*`, files, and enums included). Contributed by @shuvroroy.
- **Higher-order collection proxies.** `$users->map->email` is typed like `$users->map(fn ($u) => $u->email)`, with completion and hover through the proxy and chaining afterwards. Contributed by @shuvroroy.
- **`$pivot` on many-to-many related models.** Models reached through `belongsToMany` or `morphToMany` expose a typed `$pivot`, using the relationship's pivot model or `->using()` class, and hover lists the `->withPivot()` columns. Contributed by @shuvroroy.
- **Morph map aliases.** Aliases registered with `Relation::morphMap()` or `enforceMorphMap()` hover to their model, navigate to both the registration and the model, and appear in Find References. Unknown aliases are only reported when the map is enforced.
- **`Storage::disk()` resolves to the real adapter.** Disks are typed from `config/filesystems.php` (and `Storage::extend()` for custom drivers), so adapter-only methods like `assertExists()` and `download()` are no longer reported missing.
- **Macros registered with `mixin()`.** `Str::mixin()`, `Collection::mixin()`, and Carbon's trait-based `mixin()` add their methods to the target class, with completion, hover, and type checking. Contributed by @shuvroroy and @calebdw.
- **Larastan's `model-property<Model>` is checked and completed.** String literals that name no property on the model are flagged, and the model's property names complete inside such arguments. Contributed by @calebdw.

#### Diagnostics

- **Access to `private` and `protected` members is reported.** Reading or calling a member you cannot reach from the current scope is now flagged, checked against the class that declares it. Classes with magic methods, trait members, and `@see` references are left alone. Contributed by @petrovo-as.
- **Illegal `readonly` writes and contradicting docblocks.** Writes to a `readonly` property from places PHP forbids (including `unset()`, `foreach` targets, and references), and `@param` or `@return` tags whose nullability contradicts the declaration, are now reported.
- **Four new declaration diagnostics.** Enum cases that do not match the enum's backing type, overrides that drop an inherited `static` return type, abstract trait methods nothing implements (with "Implement missing methods" stubbing them), and `match` arms that can never match. Contributed by @calebdw. Reported by @Disservin and @DarkGhostHunter.

#### Type inference

- **`preg_match()` gives `$matches` the right keys.** With a literal pattern, `$matches` becomes an array shape with the whole match, each group, and named groups, honouring `PREG_OFFSET_CAPTURE`, `PREG_UNMATCHED_AS_NULL`, and `preg_match_all()` modes. The shape also depends on whether the match succeeded in the current branch.
- **By-reference closure captures update the outer variable.** A closure capturing `use (&$var)` that is passed to an immediately invoked callable can update the outer variable's type, following PHPStan's defaults. Contributed by @calebdw. Reported by @Disservin.
- **`@psalm-this-out` and `@phpstan-self-out`.** A method call can now retype the object it was called on, as mutable generic containers describe.
- **`@phpstan-require-implements` in traits.** `$this` inside the trait sees the required interface's members, matching `@phpstan-require-extends`. Contributed by @calebdw.

#### Editing and navigation

- **Override completion.** Completion in a class body, or after `function`, `$`, or `const`, offers every parent, interface, and trait member the class can still override or implement, inserting the full declaration with `#[\Override]` where supported. Contributed by @calebdw. Reported by @DarkGhostHunter.
- **Reference and implementation counts.** Classes, members, and functions show how many times they are used, as an inlay hint and above the declaration, with implementation counts on interfaces and abstract classes. Following a count lists exactly what it counted. Contributed by @calebdw and @petrovo-as. Reported by @gjm.
- **PHPUnit coverage metadata navigates both ways.** Ctrl+Click a target in `#[CoversClass]`, `#[CoversMethod]`, `#[CoversFunction]`, their `Uses` variants, or `@covers` / `@uses` / `@coversDefaultClass` to open it, and rename keeps them in step. Covered classes show a lens naming the tests that cover them.
- **Two new code actions.** "Sort use statements" sorts imports like PhpStorm's Optimize Imports. "Convert to string interpolation" turns `'Hello ' . $name . '!'` into `"Hello {$name}!"` where that is safe.
- **Semantic token modes.** `[semantic_tokens] mode = "contextual" | "full" | "off"` in `.phpantom.toml`. The default `contextual` mode only adds highlighting the editor's grammar cannot provide, `full` keeps the previous behaviour, and `off` disables it. Contributed by @calebdw.
- **`@phpstan-ignore` identifiers are highlighted and completed.** Identifiers are highlighted in docblocks and `//` comments, and complete from the diagnostic codes already seen in the file. Contributed by @calebdw.

#### Tooling and platform

- **Global settings.** `phpantom_lsp init --global` creates a config in your platform's config directory (`~/.config/phpantom_lsp/.phpantom.toml` on Linux) that every project inherits. A project's own `.phpantom.toml` is merged over it key by key, and errors in the global file are reported against that file.
- **Config changes apply without a restart.** Editing the global config or a project's `.phpantom.toml` reloads settings within a couple of seconds. Previously only Laravel projects reloaded, and the global config never did.
- **Analyze verbosity flags.** `phpantom_lsp analyze` supports `--debug` (prints each file as it is analysed, so hangs are easy to pin down) and `-v`/`-vv`/`-vvv` for timings, worker details, and memory usage. Reported by @CicerBro.
- **PHPantom runs in the browser.** The type engine compiles to WebAssembly, giving web editors completion, hover, go-to-definition, highlighting, and rename without a server. Every release ships a prebuilt module. See [wasm.md](wasm.md) for the host interface. Contributed by @ondrejmirtes.

### Changed

#### Behaviour

- **One parser for all PHPDoc.** `@psalm-` and `@phpstan-` prefixed tags are treated as the same tag as their plain form everywhere, with the prefixed version taking precedence. Multi-line types, variance annotations, tags indented with extra spaces, and half-written docblocks are all handled more reliably, and prose after a type no longer leaks into it.
- **Property hover shows the effective type on a `var` line.** Like method hover, the resolved type is shown above the code, and the code itself shows only the native declaration. Contributed by @calebdw.
- **Live progress counts.** Indexing progress advances file by file with live counts (e.g. "Scanning vendor packages (3201/8544 files)"). Go to Implementation, Find References, and Type Hierarchy show the same live progress.
- **One slow file no longer stops workspace diagnostics.** Previously a single file the analyser could not finish froze the progress bar and left the rest of the project undiagnosed. Now the other files keep going, a file still running after two seconds is named in the progress message, and one that takes more than ten is skipped and logged so it can be reported. Opening the file still diagnoses it normally. Reported by @nguyentranchung.
- **External tool re-runs only refresh files that changed.** A project-wide PHPStan, PHPCS, or Mago run no longer re-sends diagnostics for every file, only for files whose results differ.
- **Updated the bundled mago toolchain to 1.46.0.** Contributed by @enwi.
- **Updated embedded phpstorm-stubs.** Adds PHP 8.6 coverage and corrects several signatures, including Redis, FFI, enchant, xmlreader, `openssl_x509_parse()`, and `htmlspecialchars()`.

#### Performance and memory

- **Saving no longer re-analyses every open tab.** Only open files that use something the save changed are re-checked, keeping completion and hover responsive after a save. Saving a Laravel config, translation, or route file still refreshes every open file.
- **Classes are pre-resolved after startup.** Once indexing finishes, every class is resolved across multiple workers, so the first completion, hover, or go-to-definition reads a warm cache. This also shortens the pause before diagnostics on large Laravel projects.
- **Lower memory use for types and class hierarchies.** Identical types are stored once and shared, and inherited members are shared with their source instead of copied. On large Laravel projects this roughly halves the memory held by resolved classes and also speeds up analysis.
- **Lower memory use in the reference index and member lookups.** The data behind Find References, method lookups, and member access positions is stored more compactly, removing many short-lived allocations.
- **Faster startup.** File discovery and indexing use all CPU cores and no longer get held up by one very large dependency. On a large Laravel project indexing is about a quarter faster and peak memory is about 25 MB lower. When two files declare the same class, the same one now wins on every run.
- **Faster class-name lookups.** Lookups are cached, making whole-project analysis 8-12% faster on large Laravel projects, with the same gain for hover, completion, and go-to-definition.
- **Faster vendor scanning.** Vendor files are read once instead of twice, and package origin for completion ranking is worked out during the same parallel scan.
- **Argument checks no longer slow down on large files.** On a 370 KB file with 2200 calls, the argument checks went from 13.7 seconds to 0.2, and the whole file from 16.7 seconds to 3.4.
- **Faster diagnostics on long method chains.** Files built from long fluent chains report diagnostics around a quarter faster, and the deprecated-usage check roughly halves.
- **Faster diagnostics in general.** Several checks reuse already-resolved class data instead of recomputing it (and now also see interface-declared members), and calls that resolve to no class are no longer resolved twice, roughly halving diagnostics time on files with many unresolved chains.
- **Faster narrowing, docblock, and Eloquent scope handling.** `assert()` and type-guard checks skip statements that cannot be assertions, `@method` and `@property` tags are parsed once per class, and Eloquent scopes are resolved once per model.
- **Faster workspace symbol search.** Matching no longer allocates a copy of every symbol name on each keystroke.
- **`analyze` and `fix` skip the reference index.** The CLI commands do not need it, so whole-project runs do less work.
- **The first reference search of a session is fast.** Files are pre-walked in the background after indexing, so the first Find References or reference CodeLens is as fast as later ones. On a large Laravel app, reference counts for 250 files went from 1.4 seconds to 0.14. The background pass uses a quarter of the CPU cores and stops after 30 seconds on very large projects.

### Removed

- **Bundled Zed extension.** PHPantom's support has merged into Zed's official PHP extension. See [Editor Setup](editor-setup.md) for the updated Zed configuration.
- **Linked editing.** Editors could mirror ordinary edits into a linked range and corrupt the line being edited. Use rename (explicit, cross-file, previewable, one undo step) or your editor's multi-cursor instead.

### Fixed

#### Narrowing and control flow

- **`instanceof` narrows to exactly what it proves.** A successful check keeps a generic's type arguments (`Collection<User>` stays `Collection<User>`), replaces a wider type such as `object|null` instead of adding the class beside it, and drops the array half of a union like `UploadedFile|array<UploadedFile>|null`. Ruling a class out of a class-and-scalar union such as `Decimal|float` now leaves the scalar instead of dropping the whole union, and the `if (!$x instanceof Foo) { throw … }` guard narrows the same way as `assert()`.
- **An `instanceof` check on an `object|string` value narrows it to the class.** `if ($server instanceof Server)` on a route parameter typed `object|string` used to give `object|string|Server`, so passing it on was reported as a type error. The check's result is now the whole answer, including in guards like `if (! $server instanceof Server || ! canManage($server))`. Reported by @nguyentranchung.
- **`instanceof` on a nested property keeps the declared class.** `$this->holder->service instanceof MockInterface` now gives both the declared class and the interface, as the one-level form already did.
- **A value proven to be two types at once is an intersection.** `$x instanceof Reader && $x instanceof Writer`, or `assertInstanceOf()` and `assert()` on a mock, now give `Reader&Writer` (or `MethodNode&MockObject`) instead of a union that satisfies neither. An existing intersection narrows within itself, and an `||` check still only proves one of its alternatives.
- **`is_a($x, Foo::class, true)` keeps the class-string case.** On an `object|string` value the check now narrows to `Foo|class-string<Foo>`, so a following `is_string()` check is no longer reported as always false.
- **`get_class($v) !== Foo::class` keeps subclasses.** A subclass's `get_class()` names the subclass, so it now survives the check instead of being ruled out with `Foo`.
- **`match ($value::class)` narrows its subject in each arm.** Each arm narrows the subject to the classes it names, so handlers typed for those classes no longer report a mismatch.
- **Negated `null` checks are read correctly.** `!($v != null)` no longer narrows to `null` (loose equality also matches `''`, `0`, and `[]`), and `!($v === null)` now proves the value is not null.
- **`filled()` and `blank()` narrow their argument.** `if (filled($search))` now removes `null` from a `?string`. Assertions written as unions (`!=null|''`) work, and equality-form assertion tags no longer narrow the opposite branch to a wrong type. Reported by @nguyentranchung.
- **Laravel's bail-out helpers narrow the code after them.** After `abort_if($user === null, 404)`, `abort_unless()`, `throw_if()`, or `throw_unless()`, the value is narrowed with every guard form an `if` understands. More generally, any function whose conditional return type has a `never` branch now narrows the argument that would select it, for variables, properties, and array elements.
- **Calling a `never` function or method ends the branch.** Guards like `if (!$x instanceof Foo) { abort(); }` narrow what follows when `abort()` returns `never`, for functions, static calls, and methods (declared, inherited, or from a trait), whatever the call is written on (`app()->abort(422)`, `$this->responder->abort(422)`, …). Assignments in such a branch are treated as dead code. Reported by @Bleksak.
- **Guards written with `if: … endif;` narrow.** The colon syntax now exits the same way the brace form does.
- **`&&` and `||` guards narrow the next operand wherever they are written.** Assignments, arguments, array entries, ternary conditions, `match` arms, and `do`/`while` and `for` conditions now narrow like an `if` condition does, so `$ok = is_string($v) && strlen($v) > 0` no longer reports anything.
- **A negated compound guard narrows by every part.** After `if (!is_string($payload) || $payload === '') { return; }` each operand's inverse applies, for any exit (`return`, `throw`, `continue`, `abort()`) and in the `else` branch. `is_resource()` is now a type guard, and `!== ''` / `!== []` give `non-empty-string` / `non-empty-array`.
- **Checks against `false` narrow both ways.** `if ($handle !== false)` rules `false` out inside the branch, `if ($value === false) { … } else { … }` and `!empty($value)` rule it out in the `else`, and `if ($x === false) { throw …; }` narrows what follows. A `T|false|null` value keeps its `null`.
- **A truthy check rules out every always-falsy value.** `if ($value)` and `!empty($value)` now remove `[]`, `''`, `'0'`, `0`, and `0.0` as well as `null` and `false`, so `$markets = $this->option('markets') ?? []` followed by `if ($markets)` leaves a string. `'0'` is also treated as falsy in `@phpstan-assert` checks.
- **A doubly negated guard narrows like the bare one.** `if (!(!$user))` now narrows, so Blade's `@unless (!$user)` does too.
- **A check written beside an assignment narrows the variable.** `while (($line = fgets($handle)) !== false)`, `while ($parent = $parent->getParent())`, `if (!$row = $query->first()) { throw … }`, and `} elseif ($token = $request->bearerToken()) {` all narrow the assigned variable in the body.
- **Read loops keep the narrowing their condition established.** In `while ($line !== false) { useString($line); $line = readLine(); }` the read at the top of the body is no longer judged against the reassigned type. `for` conditions now narrow the body and the code after the loop the same way `while` conditions do.
- **`for` loop details are tracked.** An `instanceof` in a `for` condition narrows the rest of the condition, and the update clause (`$node = $node->next`) now feeds its type into the next iteration and the code after the loop.
- **A loop over a non-empty array runs at least once.** After `if (!$qtys) { return 0; }`, a `foreach` over `$qtys` replaces the `$max = null;` sentinel, and variables first assigned inside the loop are defined after it. Arrays proven non-empty by guards, `non-empty-array` annotations, required shape keys, or literals all count.
- **Null-initialized variables reassigned in an untyped `foreach` are not stuck as `null`.** When the iterable has no known element type, the loop value is `mixed`, so later merges and `is_null` early returns work. Contributed by @calebdw. Reported by @Disservin.
- **Writes to a `foreach` value variable stay in their iteration.** The value and key variables are reset to the element type on every pass, so a write at the end of the body no longer leaks into the next iteration's guards.
- **`break` carries its state out of the loop.** Variables assigned before a `break` (including in `switch` arms and inner loops) now contribute to the type after the loop.
- **An assignment inside `try` survives a `catch` that rethrows.** A `catch` that throws or returns no longer puts back the type the variable had before the `try`.
- **Branch merges use what each branch ends with.** After an `if`, a variable's type is the union of what its branches end with. A guard that repairs a value (`if (!$value) { $value = 'fallback'; }`, `if (!is_array($s)) { $s = [$s]; }`) keeps the repaired type, a branch that only narrowed no longer leaks its narrower type, and a property assigned inside a guarded `if` keeps that type after the block.
- **Ternaries and `match` arms see what their condition proved.** Each arm of a ternary is resolved under its own side of the condition, wherever the ternary appears (assignments, arguments, returns, `throw`, `new Foo(…)`), for every kind of check, including the explicit `$x ? $x : ''` form and repeated properties like `$article->alt ? $article->alt : $article->title`. `match (true)` arms narrow their results the same way, and later arms know the earlier ones failed.
- **A guard inside an `echo` narrows.** Ternaries, `&&` chains, and `match (true)` in an echoed expression now narrow, which fixes Blade `{{ … }}` echoes as well as plain PHP.
- **Checks on a function or static call carry to the same call written again.** `if (currentUser()) { render(currentUser()); }`, `Session::current()`, and guards like `if (mb_strpos($slug, $m) !== false) { … mb_strpos($slug, $m) … }` now narrow the repeated call. Arguments are part of the match, and the proof ends when anything the call reads is written, at the end of the branch, or on the next loop iteration. Calls that return something different each time (`fgets()`, `array_shift()`, `time()`, `rand()`) are never remembered.
- **A check on a method call narrows the same call.** `if ($this->getHttpKernel() instanceof TerminableInterface) { $this->getHttpKernel()->terminate(...); }` and scalar checks like `$this->value() !== false` now narrow the repeated argument-less call, through `instanceof`, `assert()`, `is_a()`, and truthy or null tests, including where the call is passed as an argument. Completion, hover, and go-to-definition see it too. Reported by @real420og.
- **Remembered checks expire when their state may have changed.** A call on a receiver drops what was proven about other calls, properties, and elements read through it (unless the callee is `@pure`), and assigning a new object to `$a` ends earlier checks on `$a->value`. Properties checked before a method call on the same object keep their narrowing.
- **`?->` chains narrow their receivers.** Inside `if ($image?->file_id !== null)`, after `$period = $agreement?->latestPeriod(); if (!$period instanceof Period) { return; }`, and when a `?->` chain is compared with a non-null value, every receiver along the chain is known to be non-null.
- **Static properties remember writes and checks.** The lazy-initialisation idiom `if (self::$repo === null) { self::$repo = new Repo(); } return self::$repo;` now returns `Repo`, not `?Repo`.
- **Guard clauses on properties narrow them.** `if ($this->handle === false) { return; }`, `!$this->handle`, and `empty($this->handle)` now narrow the property for the rest of the method, at any depth. A check on an indexed entry like `$category->translations[0]` keeps the collection's element type instead of turning it into `mixed`.
- **Checks on a property can narrow a union of objects.** Testing a property that tells classes apart (`is_string($b->v)`, `$r->tag === 'ok'`) now narrows the object itself to the matching classes.
- **Checks on array elements narrow those elements.** `isset($m[0])`, `$m[0] !== null`, `!empty($row['name'])`, and `isset($state['files'][$path]['violations'])` with a variable index all narrow the element they name, without claiming anything about other keys.
- **`assert()` proves whatever the same condition proves in an `if`.** `assert($handle !== false)`, `assert(is_string($v))`, `&&` chains, checks on properties and array elements (`assert($items[0] instanceof Foo)`), and the fully-qualified `\assert()` all narrow now.
- **`assert($this instanceof …)` narrows `$this` in Pest closures.** A `@param-closure-this` binding is now a starting point that assertions can refine, so members of your real test base class resolve.
- **More assertion tags narrow.** `@phpstan-assert-if-true` tags about the receiver's own members (as on PHPStan's `Scope::isInTrait()`), `!null` assertions on parameters, and pseudo-types like `resource` and `null` (`assertIsResource()`, `assertNull()`) are now applied.
- **`iterable` is a type guard.** `is_iterable($x)` and `assertIsIterable()` keep arrays and `Traversable` objects and remove everything else.
- **A strict `in_array()` narrows the needle.** `if (!in_array($email, self::APPROVED, true)) { abort(403); }` now proves the value is one of the listed values, for lists, inline arrays, and constants. Constant lists of literals also keep their values.
- **Fully-qualified type guards narrow.** `\is_array($x)`, `\is_a()`, `\class_exists()`, `\property_exists()`, and `\method_exists()` now work like their unqualified spellings.
- **A type guard types a value that had no type.** `assert(is_string($version))` and `if (!is_string($v)) { return; }` now establish the type even when nothing else said what the value was.
- **A check stored in a variable still narrows.** `$isHtml = $raw instanceof HtmlString;` followed by `if ($isHtml)`, a ternary, or a guard clause now narrows `$raw`, until either variable is written.
- **Guards reach reads derived from the narrowed value.** Array reads (`$violationMessage['args']`), array functions (`array_slice($cached, …)`), and reads after assertions like `assertNotNull()` now use the guarded type instead of the declaration.
- **Comparing with an enum case rules out `null`.** `$land === Land::Be && $this->takes($land)` no longer reports `?Land`. Other class constants work the same way, based on the constant's own type.
- **Inline `@var` annotations no longer block narrowing.** An annotated assignment no longer skips narrowing for the rest of its statement, and the annotated type now flows normally, so later guards narrow it and reassignments replace it.

#### Type inference

- **Reflection-style accessors are typed at each call site.** A method with an untyped parameter that returns whatever its arguments name (`Sudo::fetchProperty($config, 'shell')`) now resolves to the named property's type, with completion and references.
- **Property reads through reflection are typed.** `(new ReflectionObject($config))->getProperty('shell')->getValue($config)` now resolves to the property's declared type when the name is a literal, and `new ReflectionObject($x)` keeps the class it reflects.
- **A class's own `offsetGet()` beats the `ArrayAccess` docblock.** `$pens[0]` on a class with `offsetGet(): Pen` now resolves to `Pen` instead of an unknown `TValue`.
- **Magic constants have types.** `__LINE__` is an `int` and `__FILE__`, `__DIR__`, `__CLASS__`, and the rest are strings, so `__LINE__ + 3` stays an `int`. `__CLASS__` keeps the class it names.
- **Constants keep their values.** Class constants with a scalar initializer resolve to that value (`'foo'`, `1`, `3.14`) wherever they are used, typed class constants (`private const int FLAGS = …`) keep their initializer, and constants built from other constants are folded through bitwise operators, so `json_encode($v, self::FLAGS)` knows about `JSON_THROW_ON_ERROR`. Flag masks stored in variables keep their value too. Reported by @nguyentranchung.
- **More constant references resolve.** `parent::SOME_CONSTANT` and members read off a constant (`self::TYPED->value` on an enum case) now resolve, and a variable holding a global constant (`$mode = PHP_ROUND_HALF_UP;`) is typed during diagnostics as it already was on hover.
- **Conditional return types pick the right branch.** Conditions are decided by the argument's resolved type and class hierarchy (so `Order::find(7)` is `Order|null` and a list of ids gives a collection), by named constants and literal values, and by a parameter's default when the argument is left out (as in `str_word_count()`). A default like `self::EXCEPTION_ON_INVALID_REFERENCE` resolves against the declaring class. Conditions that cannot be decided still report every branch.
- **Conditional return types recognize interpolated strings as strings.** `config("{$prefix}.host")` now takes the `string` branch. Contributed by @calebdw. Reported by @enwi.
- **A standalone `@var` cast above `return` is honoured.** `/** @var int */` written above `return giveString();` now casts the returned value, as PHPStan does.
- **`@return mixed` no longer hides a method's real return type.** Such a method now gets its return type from its body, as an undeclared method does.
- **An untyped property takes its type from its assignments.** `private $context;` assigned from a typed parameter or `new` in the constructor or setters now has that type.
- **Overrides inherit what they should.** An override without its own docblock uses the parent's `@param` types inside its body, its native return type limits the `@return` union it inherits, and a `parent` or `self` parameter type on an inherited method refers to the classes the declaration meant.
- **`@method` and `@property` tags follow PHP's rules.** A `@method` tag no longer replaces a method that really exists, a `@property` tag wins over an inherited property that is not accessible (such as Eloquent's protected `$connection`), and tags on implemented interfaces are always applied.
- **`@method` and `@property` tags on a parent's trait are inherited.** Subclasses now see them, with the trait's template parameters resolved. Contributed by @shuvroroy.
- **A `@method` tag's own template parameter is understood.** `@method TVal get<TVal of mixed>(TVal $default)` no longer reports `TVal` as an unknown class.
- **Docblock reading is more robust.** A tag written on the `/**` line itself is now read, a one-line function no longer picks up the previous function's `@param`, a `/* … */` comment between two annotated assignments no longer brings back the earlier annotation, and `/** @var \Closure(User $user): string $callback */` annotates `$callback` rather than `$user`.
- **A standalone `@var` block keeps its variable in scope.** A `/** @var Model $model */` that does not sit directly above an assignment (as at the top of a Blade template) now survives comments and blocks written after it.
- **A docblock can refine one member of a native union.** `/** @return false|string */` on a `bool|string` return now gives `false|string`.
- **Literal types are kept precisely.** Exact string, integer, and float values survive parentheses, signs, `match`, ternaries, and `??`, and are widened only where PHP requires. Contributed by @snowyukitty. Reported by @calebdw.
- **A ternary with a constant condition only uses the live branch.** `true ? 1 : 2` is `1`, not `1|2`.
- **`true` and `false` keep their own type.** `$time = false; … if ($time) { … }` now narrows to the non-false value, and `$found = false; … if ($found)` reports `true` inside the branch. Generated return types still use `bool`.
- **`?:` drops the value it replaces.** `$response->getContent() ?: ''` is now a `string`, not `string|false`.
- **Casts are typed everywhere.** `(int) $a` in a ternary branch, `(string) $value` as an argument, and `!` and `~` now resolve to their result type. Reported by @Bleksak.
- **Integer arithmetic stays integer.** Refined ints like `int<0,max>` (from `strlen()` or `count()`) add up to `int`, and `-$count` on an `int` stays an `int`.
- **Arrow functions keep their parameters in their type.** `fn (BrandView $view) => …` is now `Closure(BrandView): …`, so it satisfies a matching `Closure(…)` parameter.
- **Union types are cleaner.** Repeated alternatives are dropped, a class and its generic form are not listed twice, `true|false` becomes `bool`, and `(A|B)&C` keeps its parentheses in hover and messages. Two classes with the same short name in different namespaces are no longer collapsed into one.
- **An untypeable branch widens the result instead of vanishing.** `array_key_exists('k', $s) ? $s['k'] : 'exception'` on `array|string|null` no longer resolves to just `'exception'`, and reading an offset from a string gives `string`.
- **Writes through `__set` no longer change what `__get` returns.** `$bag->a = 9` on a class with a magic setter no longer makes the next read `9`.
- **Assignments through a by-reference closure capture are kept.** A closure with `use (&$var)` now widens the outer variable even when PHPantom cannot prove when it runs, as PHPStan does. Reported by @lly0414.
- **`$this` in nested `@param-closure-this` closures resolves to the innermost binding.** Nested route groups and macros resolve `$this`, `self::`, and `static::` correctly, including when the outer closure is stored in a variable or returned. The tag's class is now looked up in the file that declares it, not the calling file.
- **Static calls resolve as accurately as instance calls.** `Foo::bar()` now handles `@phpstan-type` aliases, inherited generic return types, and the `__callStatic()` fallback.
- **`$string::method()` is not reported as scalar access.** A static call on a `string` is valid PHP and is now left unchecked, and on a `class-string<T>` it resolves against `T` (`$job->class_name::dispatch()`).
- **Every feature resolves types as well as hover does.** Return types inferred from method bodies, Laravel auth guard models, and validation rule shapes were only used by hover, completion, and diagnostics. Go-to-definition, references, signature help, code actions, rename, and inlay hints now use them too.
- **PHP 8.4 property hook bodies are analysed.** Navigation, hover, and completion now work inside `get` and `set` hooks, including hooks on promoted constructor properties, with `$this` and `$value` typed. Reported by @aszenz.
- **Parent property hook calls are understood.** `parent::$label::get()` is no longer reported as two missing members, and an ordinary `Registry::$instance::get('service')` is no longer mistaken for a hook call.

#### Generics and templates

- **A missing generic argument uses the `@template` default.** `@template TAsync of bool = false` now applies when no argument is given, so `Http::get()` returns a `Response` (with `json()` and the rest) and `async()` still returns a `PromiseInterface`. Contributed by @shuvroroy. Reported by @nguyentranchung.
- **Changing a `@template` default takes effect immediately.** Editing `= false` to `= true` now updates dependent return types.
- **A generic class named without type arguments uses the template bounds.** `@var ItemCollection $items` followed by `$items->first()` now gives the declared bound (or `mixed`) instead of a nonexistent `TModel` class.
- **Short `@implements` argument lists bind the value parameter.** `@implements Bag<User>` now binds `User` to `TValue`, not `TKey`, when merging interface members.
- **Templates bind from every place they appear.** A template used by several parameters (`@param T[] $first, @param T[] $second`) is the union of all of them, a template in one alternative of a union `@param` (`Collection<TKey, TValue>|array<TKey, TValue>`, `iterable<…>|TWrapValue`) binds from the alternative the argument matches, and a property argument (`$this->items`) binds as well as a local does.
- **Templates keep the full type of an argument.** `passthrough(Carbon::create(2024))` now binds `?Carbon` rather than `Carbon`, the same as when the call is assigned to a variable first.
- **An argument is not checked against a template only it bound.** `assertSame(url('/login'), $x)` and `$this->travelTo(Carbon::create(2024))` no longer report circular mismatches.
- **Callback return types bind templates correctly.** Every template in a callback's declared return shape now binds (so `Collection::flatMap()` gives the right key and value types), and the body is used when the closure's annotation says less. Reported by @krist7599555.
- **A callback whose body is a call binds the template it returns.** `->keyBy(fn (Review $r) => $r->getRating())` now binds `int` as the key.
- **Closure parameters typed `array` take the element type from the call.** `array_map(static fn (array $case) => $case[0]->name, …)` now types `$case` from the array, including when the array is an inline call like `iterator_to_array(self::cases())`.
- **Named arguments bind to the right parameters.** Reordered or skipped named arguments no longer break template bindings or closure parameter types.
- **Static factory templates survive chaining.** `Wrapper::make(names())->push([1])` now reports the same as the two-line form.
- **Constant tables work with `key-of`, `value-of`, and lookups.** `@param key-of<ID_TABLE>` and `@return value-of<ID_TABLE>` hold plain functions to the table's keys and values, and `@return ID_TABLE[T]` resolves each call to its own entry, including when the argument is omitted and its default names the key. `Class::TABLE` and `self::TABLE` work too.
- **`key-of` and `value-of` keep a literal's precision.** `firstValue(['low' => 1, 'high' => 10])` is `1|10`, and a key not in a literal passed to a `key-of<T>` function is now reported.
- **Conditionals inside generic return types are resolved.** `$collection->groupBy('key')` no longer leaks a raw `$groupBy is array|string ? …` type into later calls.
- **A generic class is no longer rejected by a parameter of the same class.** `new Decimal('0.00')` now satisfies a `Decimal $amount` parameter.

#### Arrays and built-in functions

- **`array_filter()` narrows what survives.** A callback that tests values (`fn ($v) => $v !== null`, `'is_int'`, `instanceof`) narrows the element type, one that tests keys narrows the key type, and both narrow together with `ARRAY_FILTER_USE_BOTH`. This also works for `array<T>` and `T[]`. Reported by @lcroberts.
- **`array_filter()` without a callback removes falsy values.** An `array<string, string|null>` comes back without `null`. This also improves `if ($x)` and `$x ?:` on unions.
- **A filtered list is no longer a `list`.** `array_filter()` keeps keys, so its result is `array<int, T>`. `array_values()` still gives a list.
- **Array builtins answer in terms of the array they were given.** `array_keys()`, `array_values()`, `array_search()`, `array_key_first()`, `array_key_last()`, and `key()` use the array's real key and value types. `array_pop()`, `array_slice()`, `array_merge()`, `current()`, and the rest now keep scalar element types (a `list<string>` pops a `string`) and unwrap nested arrays by one level.
- **`array_key_first()`, `array_key_last()`, and `key()` drop `null` for non-empty arrays.**
- **`array_sum()` and `array_product()` over ints return `int`.**
- **`array_chunk()` returns chunks.** Each chunk is an array of the input's elements, not a single element.
- **`array_map()` handles string callbacks and keeps keys.** `array_map('intval', $ids)` uses `intval()`'s return type, and single-array calls keep the input's keys.
- **`max()` and `min()` return the type of the values compared.**
- **Fully-qualified builtins work like unqualified ones.** `\array_sum()`, `\array_pop()`, and the rest of the family now get the same precise return types.
- **Replace functions return the shape of their subject.** `preg_replace()`, `preg_replace_callback()`, `preg_filter()`, `str_replace()`, `str_ireplace()`, and `substr_replace()` return a string for a string subject and an array for an array subject, instead of `array|string`.
- **More builtins return what their arguments select.** `pathinfo($p, PATHINFO_FILENAME)`, `print_r($v, true)`, `hrtime(true)`, `microtime(true)`, `getenv('HOME')`, `mb_convert_encoding()` on a string, `abs()` on an `int`, and `SimpleXMLElement::asXML()` now return the single type they produce, including through constants and parameter defaults.
- **`json_encode()` with `JSON_THROW_ON_ERROR` is never `false`.** The flag is recognized on its own, combined with other flags, as a number, or held in a constant.
- **Builtins whose failure branch is rarely checked are not reported.** Functions like `tempnam()` that PHPStan exempts no longer trigger `string|false` errors. Hover still shows `string|false`, and functions where `false` is meaningful, like `strpos()`, are still checked.
- **Out-parameters are typed after the call.** A by-reference parameter that defaults to `null` (`preg_match()`'s `$matches`, `parse_str()`, `exec()`, and your own functions) is no longer nullable afterwards. A stored result (`$ok = preg_match($p, $s, $m); if ($ok)`) narrows the matches the same way testing the call directly does. Reported by @DarkGhostHunter.
- **Builtin arguments are read in more forms.** `$error ?? ''`, `$data['message']`, global constants like `PHP_VERSION`, concatenation, and `?:` now decide a builtin's return type like a variable does.
- **Stubs that were too strict or too loose are fixed.** `ctype_digit()` and the `ctype_*` family accept `mixed`, `define()` accepts any value, `ReflectionClass::newInstanceArgs()` no longer returns `null`, and the closure passed to `spl_autoload_register()` gets a `string` parameter.
- **Array literals record exactly what they hold.** `[$violation, $file, $line]` keeps each position's type for destructuring and indexing, literal values like `[1, 1.5, '123']` keep their values (so they satisfy `numeric`), and mixed literals like `['first', 'b' => 1]` keep their positional entries. Each entry is still checked against a `list<int>` or similar parameter.
- **Array literals with runtime keys are typed by keys and values.** `[$name => 1]` is `array<K, int>` instead of `array{mixed: 1}`, `[Event::class => $handler]` satisfies `array<class-string, …>`, and `null`, `true`, and `false` keys map to the keys PHP uses.
- **`(object) []` is a `stdClass`.**
- **Element writes update the array's type.** `$row[] = $pen` and `$row[$key] = 1` add to a tracked shape, `$grouped[$id][] = $row` builds `array<int, list<Row>>`, and writing into an `array<string, int>` keeps its key and value types instead of turning it into a one-key shape.
- **Array keys keep their type.** Non-literal `string` keys stay `string` (only literal numeric strings become ints), computed indices like `$mapping[$line + 1]` and `$result[max($a - 1 - $b, 0)]` are `int`, and `++$i` works as a key.
- **Arrays built across several branches read as one array.** `$rows = []` followed by writes in several `if`s is now a single `array<int, A|B|C>`, and an empty `[]` no longer trails along beside what is written into it.
- **Accumulators that start as `[]` stay integers.** `$totals[$k] = ($totals[$k] ?? 0) + $n` now gives `int`, and arrays filled by a loop or by-reference closure no longer carry the empty-array alternative.
- **Appending keeps `false`.** `$files[] = realpath($path)` stores `string|false`, not `string|bool`, so `assertNotFalse()` on an element works.
- **`unset()` on an array element updates the array.** `unset($config['driver'])` removes a shape key and the non-empty guarantee, so a later loop may not run.
- **Reading an optional shape key may give `null`.** `type?: string` now reads as `string|null`.
- **Array union keeps both sides' keys.** `$config += ['slot' => $default]` and `$defaults + $overrides` now keep their shape instead of becoming `array`.
- **`list<T>` and `array<int, T>` are the same type.** Array types written with different numbers of type arguments are now compared properly, and shapes satisfy `list` and `non-empty-array` according to their actual keys.
- **`foreach` keys are typed from the subject.** A `list` or `T[]` gives an `int` key, and a shape gives the key types it has.
- **Inline array function calls keep their element types.** `iterator_to_array($it)[0]->name` and nested `array_map()`/`array_filter()` calls now resolve the same as when assigned to a variable, and `array_keys($this->templates())` uses the method's return type.
- **Array literals missing required shape keys are reported.** `takesConfig(['host' => 'localhost'])` and `takesConfig([])` against `array{host: string, port: int}` now name the missing keys.

#### Name resolution

- **Names resolve against the current namespace like PHP does.** Unqualified and qualified class names (`B::x()`, `new View\Event()`) in a namespace now resolve to the same-namespace class before a global one, and imports of the first segment take precedence. This applies inside plain functions, file-scope closures, and top-level code as well as classes. Reported by @markkimsal and @Metrol.
- **Files with several `namespace` blocks are analysed correctly.** Code after the second `namespace` line is resolved against that namespace, calls to functions in another block of the same file have their return type, and classes in a global `namespace { }` block keep their global name (`PDO` is no longer `Pdo\PDO`).
- **Functions called through an imported namespace are found.** `use Core\Ip;` followed by `Ip\isIpAllowed()` is no longer reported as undefined. Contributed by @petrovo-as.
- **Namespaced constants are found however they are written.** `Config\GRADES`, `\App\Config\GRADES`, `use const` imports, and fully-qualified globals like `\PHP_EOL` now resolve.
- **Whole-namespace imports resolve to the right class.** `use App\Support;` with `Support\Pen` now always means `App\Support\Pen`, including in `::class` strings passed to other files.
- **A leading backslash in a `use` import is ignored.** `use \Foo\Bar;` resolves the same as `use Foo\Bar;`.
- **Built-in classes win over vendor polyfills.** Built-in classes like `RoundingMode` always resolve to PHP's own definition, so enum cases no longer become int constants. Results no longer vary between runs.

#### Type checking

- **Nullable values are checked consistently.** `?string` and `string|null` are now treated the same, so passing a `?string` to a `string` parameter is reported either way.
- **Union arguments must fit completely.** An argument typed `1|99` passed where `1|10` is expected, or `int|string` where `int` is expected, is now reported, and the message names the member that does not fit.
- **Passing a base type where a subclass is expected is reported.** Returning an `Animal` from a method declared to return `Cat` is now a type mismatch, unless the code proves the narrower type first.
- **Wrong generic type arguments are reported.** `Box<string>` where `Box<int>` is expected is now reported for arguments, returns, and properties.
- **Closures passed to `callable(...)` have their return type checked.** `static fn (int $v): int => $v` for a `callable(int): string` parameter is now reported. `array_filter()` callbacks no longer have to return `bool`.
- **Passing the result of a `void` call is reported.** `takesString(logRequest($request))` now says the expression returns no value.
- **A plain function's `@return` docblock is checked.** Returns that satisfy the native type but not the docblock (such as `array<string, int>`) are now reported, as they already were for methods.
- **Unsupported native type hints are reported.** `resource`, `integer`, `boolean`, `double`, `real`, `number`, `scalar`, and `list` in a native type hint are now reported as unknown classes. Docblocks can still use them.
- **Classes named like scalar aliases are classes.** `Integer`, `Boolean`, `Double`, `Resource`, and `Real` classes are no longer read as `int`, `bool`, `float`, or `resource`. Only the lowercase spelling is the alias.
- **More string refinements are understood.** `non-empty-literal-string`, `uppercase-string`, `non-empty-lowercase-string`, `non-empty-uppercase-string`, `trait-string`, and `enum-string` are recognized, string literals satisfy `lowercase-string`, `uppercase-string`, and `callable-string` when they should, and `non-falsy-string` (and `truthy-string`) is accepted where `non-empty-string` is expected.
- **`interface-string` requires an interface.** `SomeClass::class` is reported and `SomeInterface::class` accepted.
- **Escaped backslashes in class names are understood.** `'App\\Model'` matches `App\Model` for `class-string<T>`, `interface-string`, and `model-property<Model>`.
- **`object{prop: Type}` shapes accept matching objects.** Classes and `(object) [...]` literals are checked property by property instead of always being rejected.
- **Unknown PHPDoc pseudo-types are not enforced as classes.** Spellings like `pure-callable` or `literal-int` widen to the type they refine (or `mixed`) instead of being reported as missing classes, and `key-of<…>`/`value-of<…>` over a concrete array are evaluated.
- **`array-key` is treated as `int|string`.** It is now accepted wherever `int|string` is.
- **Out-of-order array literals are not lists.** `[1 => 'x', 0 => 'y']` passed where `list<string>` is expected is reported with a message about key order, and hover shows list parameters as written.
- **`Stringable` respects `strict_types`.** A `Stringable` object passed to a `string` parameter is reported under `declare(strict_types=1)`. `static` and `$this` types of a `Stringable` class (such as `SimpleXMLElement`) are accepted otherwise.
- **`int / int` and `int ** int` fit `int` positions.** Their `int|float` result is accepted where one branch fits, and a `float` reaching an `int` outside `strict_types` is accepted as PHP does.
- **`self`, `static`, and `parent` in parameter types resolve to real classes.** `canChangeTo(self $next)` no longer reports "expects self, got State", and `parent` parameters are now checked.
- **`class-string<static>` is checked correctly.** Sibling subclasses' `::class` constants are accepted, unrelated classes are reported, and `static` and `$this` now keep the class they are bound to, shown in hover as `static(App\Foo)`. Contributed by @calebdw. Reported by @enwi.
- **The `object` and `iterable` rules apply everywhere.** Completion filtering and hover know a class is an `object` and a `Traversable` is `iterable`, and a nullable value no longer satisfies an `object` or `iterable` parameter.
- **`?->` on a `null` subject is not reported.** Only a plain `->` on `null` is a crash.
- **`isset()` in a short-circuit marks the variable defined.** `isset($x) && $x == 1` (common in Blade `@if`) no longer reports `$x` as undefined.
- **By-reference method out-parameters define the variable.** Passing an undeclared variable to a by-ref method parameter no longer reports it as undefined. Contributed by @calebdw. Reported by @Disservin.
- **Diagnostics run inside property hooks.** Misspelled variables in `get`/`set` hooks are reported, closures in one-line hooks have their members checked, and extract/inline code actions use the hook's scope.
- **Deprecation warnings use each variable's own type.** Two methods with a same-named parameter of different types no longer share a deprecation result (such as `Request::get` reported on an HTTP client call).
- **Calls with the same text are resolved separately.** `self::make()` in two classes, or `$var->method()` with different `$var` types, no longer share argument-count or argument-type results.
- **Unquoted keys in interpolated strings are keys.** `"$data[code]"` no longer reports `unknown_class`, and `"${data}"` resolves as the variable. Contributed by @HelgeSverre.
- **`@see` tags with prose are not reported as missing symbols.** A `@see` target that resolves to nothing is now ignored, while PHPUnit's `@covers` and `@uses` are still checked. Contributed by @HelgeSverre.
- **`@phpstan-type` aliases on traits and enums work.** They are no longer reported as unknown classes. Contributed by @calebdw.

#### Laravel

- **Custom Eloquent builders keep their model.** `SiteCertificate::query()->whereKey($id)->firstOrFail()` now returns `SiteCertificate` when the model uses a custom builder, with or without generics and at any depth of builder inheritance. Reported by @nguyentranchung.
- **Custom builders are no longer cached half-built.** A builder could get stuck without its virtual members and mixin methods until the file was edited.
- **Query chains keep the model through `Query\Builder` methods.** Methods reached through `@mixin` (such as `lockForUpdate()`) keep `Builder<TModel>`, including on relations. Contributed by @calebdw. Reported by @enwi.
- **Eloquent inference works for aliased models.** `use App\Models\Channel as ChannelModel` now types `ChannelModel::whereName(...)->firstOrFail()` correctly. Contributed by @calebdw. Reported by @enwi.
- **Builder methods chained on a relation stay on the relation.** `$this->belongsTo(Author::class)->withTrashed()` returns a `BelongsTo`, so methods declared `: BelongsTo` are no longer reported. Reported by @HelgeSverre.
- **Queries return the model's own collection class.** `get()`, relation properties, and relation queries now return the collection set by `#[CollectedBy]`, `HasCollection`, or `newCollection()`.
- **Models always have a primary key.** `$model->id` resolves without a migration, honouring `$primaryKey` and `$keyType`.
- **Framework internals no longer appear as model properties.** Methods like `hasMany` and `belongsTo` are no longer offered as relationship properties. Reported by @DarkGhostHunter.
- **Factories use their declared `$model`.** A factory's `$model` property now decides the model for `make()`, `create()`, and the rest, through shared base factories too, and a nullable `count()` keeps the model-or-collection union. Contributed by @shuvroroy.
- **Factories keep their model through a shared base factory.** Naming conventions now apply to the concrete factory, not the base. Contributed by @shuvroroy.
- **Collection re-keying methods rebind keys correctly.** `keyBy()`, `groupBy()`, and `mapWithKeys()` work on collection subclasses that only use `@extends`, `mapWithKeys()` binds the array's key rather than the whole array, and `static fn` and unannotated callbacks bind the key from their body.
- **`auth()->user()` and `Auth::user()` return the configured model.** Completion, hover, navigation, and diagnostics see the concrete model. Reported by @entity.
- **`App::make()`, `makeWith()`, and `resolve()` return the requested class.** `App::make(CurrencyHelper::class)->format()` now resolves, including when chained directly.
- **Facade static calls keep concrete return types.** Calls through facades resolve via `getFacadeAccessor()` and `@mixin` targets before `__callStatic()`. Contributed by @calebdw. Reported by @enwi.
- **Dotted container keys are not truncated.** `app('demo.bakery')` no longer resolves to a class named `Demo`.
- **`$this`, `self::`, and `static::` in macro closures resolve to the macro target.** Diagnostics, hover, and go-to-definition now agree with completion, and Carbon's `self::this()` idiom works.
- **Macros registered through facades bind `$this` to the facade target.** `Request::macro()` and `Context::macro()` closures see the class behind the facade. Contributed by @calebdw. Reported by @devhammed.
- **Request accessors return what each call returns.** `header()`, `query()`, `cookie()`, `post()`, `input()`, and `file()` return the whole bag without a key, the item with one, and drop `null` when a non-null default is given. `file('photo')` uses validation rules to tell single uploads from lists, and named arguments (`file(key: 'photos')`) bind to the right parameter.
- **Translation helpers return what the key names.** `__()`, `trans()`, and `Lang::get()` return `string` for a single line, an array for a group, and `null` with no key, so `{{ __('messages.welcome') }}` is no longer reported.
- **`url()` with a path returns `string`.** Contributed by @shuvroroy.
- **`view('name')` returns the concrete `Illuminate\View\View`.** Components declaring `render(): View` no longer report a mismatch.
- **View names with `/` resolve.** `view('redirects/create')` and `@include('partials/modal')` work like the dotted spelling.
- **Custom view directories are recognized.** Views under paths registered in `config/view.php` resolve, complete, and navigate.
- **Routes under dynamic groups are not reported as unknown.** Groups named with a variable (`Route::name($panelId)`, `Route::name('filament.' . $panelId . '.')`, `Route::group(['as' => $dynamic], …)`, as Filament does) no longer flag the routes they register, while other route names are still checked. Reported by @nguyentranchung.
- **`Route::resource()` names with a slash are correct.** `Route::resource('photos/comments', …)` registers `comments.show`, not `photos.comments.show`. Contributed by @shuvroroy.
- **Laravel Folio page routes are recognized.** Named Folio pages complete, hover, navigate, and are no longer reported as unknown routes.
- **Service provider changes apply immediately.** Container bindings, view and translation paths, routes, config files, and component namespaces registered by a provider update when it is edited or added.
- **Non-Laravel projects are left alone.** A project's own `config()`, `route()`, `view()`, `__()`, or `trans()` no longer gets Laravel hover, navigation, or rename.
- **Virtual property hover and navigation prefer accessors.** Go-to-definition on accessor properties lands on the accessor, and legacy mutators appear in hover. Contributed by @calebdw.

#### Blade templates

- **Raw echoes work.** `{!! $html !!}` is now analysed as PHP, and each echo form only closes at its own terminator. Reported by @nguyentranchung.
- **An unterminated echo no longer breaks the rest of the template.** A `{{` or `{!!` without a closer only affects its own line.
- **Inline `@php(…)` no longer hides the rest of the template.** It ends at its closing parenthesis and updates the template's variables.
- **Blade comments are just text.** Quotes, `*/`, `@endphp`, and commented-out echoes inside `{{-- … --}}` no longer break the code after them, and an unterminated comment no longer swallows the file. Reported by @krist7599555.
- **Blade comments with quotes no longer corrupt the file.** Contributed by @krist7599555.
- **All of Laravel's Blade directives are understood.** `@can`, `@lang`, `@choice`, `@unset`, `@js`, `@vite`, `@dd`, `@pushIf`, `@pushOnce`, `@hasSection`, `@json`, `@dump`, and others are now analysed. `@class`, `@style`, `@checked`, `@selected`, `@disabled`, `@readonly`, `@required`, `@stack`, `@unless`, `@isset`, `@empty`, and `@switch`/`@case` with class constants no longer cause cascading errors, and `<?xml ?>` declarations are no longer read as PHP.
- **`@use`, `@inject`, and imports in templates work.** `use` statements in `@php` or `<?php` blocks and `@use(...)` import classes for the whole template, `@inject` defines its variable, and unused imports are reported.
- **Raw `<?php ?>` tags are passed through.** Strings like `'@context'` inside them are no longer read as directives.
- **Bound component attributes are analysed as PHP.** `:src="$image"` and `:$message` support hover, navigation, and completion, and their variables count as used.
- **`@extendsFirst` and `@componentFirst` are understood.** Every candidate layout or component is used.
- **`@var` annotations apply inside echoes.** A standalone `/** @var Collection<string, Loaf> $byName */` now types `{{ $byName->get(...) }}` with its generic arguments.
- **Go-to-definition on `{{` agrees with hover.** Both now point at the implicit `e()` call.
- **Completion edits land in the right place.** Completions that insert text (view names, string keys, `use` statements) no longer edit a spot several lines below the cursor.
- **`analyze` reports Blade diagnostics on the right line.** They were six lines too high.
- **Parameter-name inlay hints use the right viewport.** Hints in templates no longer go missing or appear for off-screen arguments.
- **Renaming a class no longer writes into templates that only receive it.** Rename and references ignore PHPantom's generated template header.
- **Formatting a `.blade.php` file does nothing.** It is no longer sent through a PHP formatter.

#### Navigation, references, and rename

- **Find References matches receivers by type.** Receivers reached through properties or calls are now typed, so `$context->getAll()` is no longer counted as a reference just because of its spelling. Deprecated methods reached through calls (`request()->get(...)`) are now reported.
- **Find References and Rename no longer match unrelated same-named methods.** Calls on untyped receivers are no longer matched, and references on an interface method include its implementations. Contributed by @sidux.
- **References match PHP's case rules.** Calls to `HELPER()` or `new WIDGET()` are found and renamed with `helper` and `Widget`, including through imports. Constants stay case-sensitive.
- **Constructor references include `new self()`, `new static()`, and `new parent()`.**
- **Global functions used from namespaced code are counted.** A `helper()` call inside `namespace App;` now counts as a reference to the global `helper()`.
- **Same-named symbols are no longer mixed up.** Renaming `App\A\VERSION` no longer renames `App\B\VERSION`, renaming a global constant no longer touches a class constant of the same name, and Find References on a constant respects `includeDeclaration: false`.
- **Constants declared with `define()` are navigable.** Rename, references, hover, and highlights include the name in `define('FOO', 1)`, `defined('FOO')`, and `constant('FOO')`.
- **`use function` and `use const` imports are part of their symbol.** They navigate, hover, appear in references, and keep their namespace and aliases when renamed. Global `const FOO = 1;` declarations can start a rename. Contributed by @petrovo-as.
- **Rename works from a fully-qualified call.** `\Support\shout()` can now start a rename.
- **Renaming a promoted constructor property updates `$this->prop` uses.**
- **Renaming a namespace keeps group `use` statements valid.**
- **Rename no longer edits stale positions.** If a file changed since its last parse, rename offers nothing rather than editing the wrong code.
- **Method chains no longer use another file's imports.** Find References and reference counts no longer mix up same-named classes imported in different files.
- **Docblock navigation is more reliable.** `{@see}` nested in other text or tags, multi-line `@method` and `@property` tags, and types mixing `*` with non-ASCII names now navigate correctly.
- **`{@see method()}` finds the class's own method.**
- **Go-to-definition on an override jumps to what it overrides.** This works for methods, properties, constants, and classes with a parent. Contributed by @calebdw.
- **Code lens navigation works in every editor.** Lenses adapt to what the editor supports instead of guessing by name. Contributed by @calebdw. Reported by @CicerBro.
- **Go-to-implementation is more reliable.** Results no longer depend on which files you viewed earlier, interfaces from dependencies (such as Symfony's `HttpKernelInterface`) are answered from their packages, abstract classes with a method body and classes inheriting a method are included. Built-in interfaces like `Countable` still search only your project. Reported by @real420og.
- **Go-to-implementation works when an interface and class share a short name.** Contributed by @calebdw. Reported by @josephkerkhof.
- **Searches during indexing show what they are waiting for.** Find References, Rename, and Go to Implementation show "Waiting for workspace index" in their progress.
- **Hover no longer depends on indexing timing.** Requests on a file that has not been parsed yet parse it immediately. Reported by @aszenz.
- **Hover is quiet on every declaration.** Global functions, top-level `const`, and promoted constructor parameters no longer repeat their own signature.

#### Completion, hover, and code actions

- **Comments and line breaks no longer break string completion.** Completion inside strings (Eloquent columns and relations, request keys, route, config, view, and translation keys, `model-property`, and route and Artisan parameters) now works when comments or line breaks sit between the call and the string, and knows when the cursor is outside a string. Escaped quotes in names are read correctly.
- **String completion no longer scans the whole file.** The search for the enclosing call is bounded.
- **Completion works after a multi-line closure argument.** `->map(function () { … })->` now offers members. Contributed by @calebdw. Reported by @KC3NZO.
- **Member names no longer suggest classes.** Typing after `function`, `const`, or `case` no longer offers class names. Contributed by @calebdw. Reported by @DarkGhostHunter.
- **`extends` is not offered for enums.**
- **Vendor functions and constants rank as vendor code in completion.**
- **Generated PHPDoc uses the file's imports.** Completions and code actions write `Collection<TKey, TValue>` instead of the fully-qualified name.
- **Override completion writes valid return types.** `@return $this` becomes `: static`, template types are not used as native hints, and overrides of trait methods restate the docblock types the signature cannot express. Reported by @DarkGhostHunter.
- **Generated return types understand any expression.** Calls, ternaries, `match`, property access, and multi-line arrays are resolved instead of becoming `mixed`.
- **"Extract function" leaves by-reference writes alone.** Selections that write to a by-reference variable are no longer extracted.
- **"Promote to constructor property" keeps attributes and docblock.** Attributes move to the parameter, and the property's docblock is removed with it.
- **"Make constructor final" puts `final` on the constructor.**
- **Semantic highlighting is more accurate.** Class constants use the constant color, attributes use the decorator color, and deprecated enum cases are marked. Contributed by @calebdw. Reported by @CicerBro.
- **`@property` tag names are colored as properties.**
- **Hover lists a one-sided `if` union in source order.**
- **Short chains after `new X(...)` are not broken across lines.** From mago 1.44.0.

#### External tools and configuration

- **PHPStan is detected more accurately.** It runs for Laravel projects with Larastan (or a fork), for any project with a `phpstan.neon`, `phpstan.neon.dist`, or `phpstan.dist.neon`, and for projects that require `phpstan/phpstan` directly. A `vendor/bin/phpstan` from a transitive dependency is ignored, and plain PHPStan is not run on a Laravel application without Larastan, whether from `vendor/bin` or `$PATH`. Reported by @eric-hansen.
- **PHPStan sees the file's real location.** Location-aware rules (such as Larastan's `env()` check) no longer fire while you edit.
- **Project-wide scans no longer overwrite newer results.** PHPStan, PHPCS, and Mago scans no longer restore diagnostics to closed files or replace newer per-file results.
- **phpcbf is used when the project has a PHPCS config.** A `phpcs.xml` (or variant) enables it even when PHP_CodeSniffer is a transitive dependency. Reported by @ADmad.
- **Mago formatting wins when configured.** A `[formatter]` table in `mago.toml` keeps formatting with Mago even when a `phpcs.xml` exists.
- **Mago checks run only when configured.** `mago lint` runs with a `[linter]` table and `mago analyze` with an `[analyzer]` table, only when `carthage-software/mago` is a direct dependency. On Laravel projects, `mago analyze` runs only with a Laravel extension configured. `[mago]` settings in `.phpantom.toml` override this. Reported by @nguyentranchung.
- **`.phpantom.toml` completion knows the Mago `lint` and `analyze` keys.**
- **The macOS global config path is documented correctly.** It is `~/.config/phpantom_lsp/.phpantom.toml`.
- **Drupal test base classes resolve.** `web/core/tests/` is now indexed. Contributed by @syntlyx.
- **`analyze` and `fix` resolve paths from the working directory.** A path that matches nothing is now an error.
- **Linux binaries run on any distribution.** They are statically linked, so they work on older glibc and musl systems, and use less memory. Reported by @zobo and @kczx3.

#### Editor integration and stability

- **Workspace diagnostics settings apply without a restart.** Turning `workspace` on starts a scan, and turning it off stops the scan and clears its results.
- **Workspace scans finish even when files stall.** Workers that time out are replaced, so the rest of the project is still checked.
- **Background requests to the editor time out.** Diagnostic refresh requests give up after ten seconds.
- **Diagnostics stay current.** Closing a file mid-computation no longer brings its problems back, results that finish out of order no longer overwrite newer ones, and reopened files no longer show diagnostics from before they were closed.
- **Inlay hints update after edits.** Contributed by @calebdw.
- **Parameter-name inlay hints are correct for partly visible calls.**
- **Editing during indexing shows current results.** Open files keep their edited state while the workspace indexes.
- **Workspaces opened through symlinks work.** `vendor/` is recognized under either path spelling, Blade templates match their view roots, and a new `vendor/` from `composer install` is picked up without a restart. Contributed by @shuvroroy.
- **`analyze` gives the same results every run.** Results no longer depend on worker timing or core count, and classes or functions declared in more than one file always resolve to the same declaration, even after the winning file changes.
- **Functions behind `__DIR__`-relative `require_once` chains are indexed.** Calls like `\Safe\base64_decode()` are found. Reported by @yankewei.
- **Phar archives without a line break after the stub are read.**
- **Crashes and hangs are fixed.** Very long fluent chains, long `??` chains and nested ternaries, deeply nested `array_map`/`array_filter` closures, Pest expectation chains through union types, `"\x8b"` byte escapes, and non-ASCII characters in edited files no longer crash, hang, or stop analysis. Reported by @enwi.
- **Variable resolution with `global` no longer hangs.** Reported by @aaaaaandrew.
- **Deeply nested class hierarchies resolve completely.** Only real dependency cycles fall back to partial results, and they do so consistently.
- **Lower memory use and faster analysis.** Assertion narrowing no longer leaks memory, stub indexes are shared instead of copied (roughly halving `analyze` time on large Laravel projects), and the deprecation check parses each file once.

## [0.9.0] - 2026-07-20

### Added

#### Diagnostics

- **Return type mismatches (`type_mismatch_return`).** `return` statements are checked against the declared return type, including values returned from `void` functions and bare `return;` in non-void functions. Generators are skipped. Contributed by @calebdw. Reported by @Disservin.
- **Property type mismatches (`type_mismatch_property`).** Plain `=` assignments to typed properties (`$this->prop = …`, `self::$prop = …`) are checked against the declared type. Untyped and `mixed` properties are not flagged. Contributed by @calebdw.
- **PSR-4 mismatches and rename-based moves.** A file whose namespace or class name does not match its PSR-4 path warns, with quick fixes. Renaming a class from its declaration lets you edit the full name to move it between namespaces, and renaming a namespace moves PSR-4 directories and updates references across the project. Contributed by @calebdw.
- **Case-sensitive autoloading.** A class reference whose casing differs from the declaration is flagged with a quick fix, catching code that works on macOS or Windows but fails on Linux.
- **Ignore rules in `.phpantom.toml`.** `[[diagnostics.ignore]]` silences matching diagnostics project-wide by file path (glob), message (regex), and/or diagnostic code, similar to PHPStan's `ignoreErrors`.

#### Type inference

- **Conditional return types keep intersections.** A `@return ($x is class-string<T> ? T&SomeInterface : SomeInterface)` resolves to the class intersected with the interface, so `mock(Foo::class)` and `$this->mock(Foo::class)` resolve to `Foo&MockInterface` without spurious mismatches.
- **`array_map` infers its output from the callback.** The result reflects what the callback returns, from its return type hint or its body, so `array_map(fn(Item $item): string => $item->id, $items)` is `list<string>`. Contributed by @calebdw. Reported by @jackwh.
- **`@template` on `@method` tags.** Virtual methods can declare their own template parameters (`@method TVal get<TVal of mixed>(TVal $default)`), inferred at call sites like real methods.
- **`#[ArrayShape]` attribute.** Functions annotated with `#[ArrayShape([...])]`, such as `parse_url`, `stat`, and `pathinfo`, give array key completion, hover types, and correct resolution.

#### Laravel

- **Macros are real methods.** Methods registered with `SomeClass::macro()` in your providers or installed packages complete, show their parameters and return type in hover and signature help, chain, and jump to their registration. Facade macros attach to the underlying class, and Find References and rename link registrations and calls.
- **Macro hover shows origin and inferred return types.** Hover labels macro methods as "macro" and, when the closure has no return type, shows the type inferred from its body marked "(inferred)". Regular methods with inferred return types get the same marker. Contributed by @calebdw.
- **Custom Eloquent builders.** Models using `#[UseEloquentBuilder]` forward the builder's methods as static methods, and `query()`, `newQuery()`, and `newModelQuery()` return the custom builder. Contributed by @MingJen.
- **Relation and column name completion.** Strings passed to `with()`, `load()`, `whereHas()`, and similar methods complete relationship names (with dot notation for nested relations), and `where()`, `orderBy()`, `select()`, `pluck()`, and similar complete column names.
- **The authenticated user resolves to your model.** `$request->user()`, `auth()->user()`, and `Auth::user()` resolve to the model configured in `config/auth.php`, including per-guard models like `auth('admin')->user()`. When the model could vary at runtime, the result is a union of the candidates. Reported by @AbyssWaIker.
- **Container string aliases and global facades.** `resolve('blade.compiler')` and `app('cache')` resolve to the class Laravel binds, and global aliases such as `\App` and `\DB` resolve to their facades. Both tables are read from the Laravel version you have installed, and your own classes still win over an alias of the same name.
- **`model-property<T>` is recognised.** Larastan's pseudo-type no longer triggers "unknown class" and is treated as a string. Reported by @calebdw.
- **Route controller actions.** Method-name strings inside `Route::controller(X::class)->group(…)` resolve to the controller's methods, with completion, go-to-definition, Find References, rename, hover, and diagnostics. Contributed by @calebdw.

#### Completion and hover

- **Completion ranked by where symbols come from.** Project code ranks first, then PHP core, then your direct Composer dependencies, then transitive ones. Contributed by @calebdw. Reported by @charjr.
- **Imported and same-namespace symbols rank first.** Symbols already imported or in the current namespace always appear above others. Contributed by @calebdw.
- **Static methods complete after `->`.** PHP allows calling static methods through an instance, so they are now offered. Static properties remain `::` only. Contributed by @calebdw. Reported by @z01cbrag.
- **Magic methods complete when implemented.** `__invoke`, `__toString`, and other magic methods a class declares are offered (below regular methods) and support go-to-definition. Reported by @Bleksak.
- **Package badges in hover.** Hover shows where a symbol comes from: 🟢 direct Composer dependency, 🟠 transitive dependency, 🟣 PHP core or extension. Project symbols show no badge. Contributed by @calebdw. Reported by @charjr.
- **Correct badges for external path-repository packages.** Symlinked path-repository packages outside the workspace show their package badge, while modules inside the workspace still show none. Contributed by @calebdw.
- **`@phpstan-sealed` tag.** Classes named in the tag count as used imports, and docblock completion offers the tag. Contributed by @calebdw. Reported by @haase-fabian.

#### Editing and navigation

- **Array-callable navigation.** Method names in `[Controller::class, 'method']` and `[$object, 'method']` support go-to-definition, Find References, and rename, which covers Laravel routes like `Route::get('/', [IndexPageController::class, 'indexPage'])`. Reported by @innerdev.
- **Array-callable method completion.** Typing inside the method-name string of an array callable completes the class's methods, including inherited and trait methods. (thanks @calebdw)
- **`compact()` strings are linked to variables.** Rename, Find References, and go-to-definition treat `compact('user')` as a use of `$user`. Contributed by @calebdw.
- **Rename updates conditional return types.** Renaming a parameter also renames it inside `@return ($param is true ? T : U)`. Contributed by @calebdw.
- **`@param-closure-this` in hover and navigation.** Hover, go-to-definition, and go-to-type-definition on `$this` inside such a closure use the overridden type, as completion already did. Contributed by @calebdw.

#### Code actions

- **Convert arrow function to closure.** Rewrites `fn($x) => $x * 2` as a closure, capturing outer variables with `use()`. Contributed by @calebdw. Reported by @innocenzi.
- **Convert to arrow function.** Rewrites a single-expression closure as an arrow function when that is safe (PHP 7.4+). Reported by @innocenzi.
- **Convert switch to match.** Rewrites a `switch` whose arms all return or assign to the same variable as a `match` expression (PHP 8.0+).
- **Extract interface.** Generates `{ClassName}Interface.php` from a class's public methods, keeps relevant `@template` tags, and adds `implements` to the class.

#### Tooling and platform

- **`analyze` and `fix` work without composer.json.** Projects that never adopted Composer (WordPress sites, legacy code) are analysed as plain PHP trees, with a note on stderr so a mistyped `--project-root` is not missed.
- **`update` command.** `phpantom_lsp update` downloads the latest release and replaces the binary. `--check` reports whether an update exists and `--no-confirm` suits CI. Contributed by @calebdw. Reported by @maximal.
- **Indexes stay fresh automatically.** Files created, deleted, or edited outside the editor (e.g. by `git checkout`) are picked up without a restart, and vendor packages are rescanned when `composer.json` or `composer.lock` changes.
- **Built-in formatter respects `mago.toml`.** The fallback formatter applies the `[formatter]` settings from a `mago.toml` at the workspace root. Contributed by @enwi.
- **Path-repository packages are part of the project.** Local Composer packages installed through path repositories (such as `internachi/modular` modules) have their PSR-4 mappings included. Packages living outside `vendor/` are analysed as your own code, the rest as dependencies. Contributed by @calebdw.

### Changed

- **Laravel analysis runs only in Laravel projects.** Projects that do not depend on Laravel or an Illuminate component skip all Laravel-specific work and index faster.
- **More responsive editing.** Parsing and diagnostics run in the background, so completion and hover no longer wait for a full-file parse while you type. Contributed by @MingJen.
- **Faster repeat completions.** Narrowing a completion by typing more characters returns instantly. Contributed by @MingJen.
- **No first-use delay on Eloquent completions.** Common builder types are prepared at startup. Contributed by @MingJen.
- **Faster code actions.** The lightbulb menu appears sooner because all refactorings share one parse of the file.
- **Lower memory use while indexing.** Files are read through the operating system's page cache instead of being copied into memory.

### Fixed

#### Type inference

- **Array keys written in only one branch are kept.** When `if`/`else` branches write different keys, the merged shape keeps all of them and marks one-sided keys optional (`array{a: int, b?: string}`).
- **Conditional `@return` types declared on interfaces are evaluated.** Calls like Spatie LaravelData's `Data::collect([...])` resolve to the narrowed branch instead of the broad union, removing false "incompatible with declared type" reports.
- **`new ReflectionClass($class)` instances.** With a `class-string<T>` argument, `newInstance()` and `newInstanceArgs()` resolve to `T`. Docblock types also refine native `object|string` hints now.
- **Return types inferred from a method body stay put.** Variables assigned from an un-annotated method (such as a query builder) keep their type across the whole method, removing intermittent "type could not be resolved" warnings.
- **`for` loop variables resolve in the condition and update clauses**, not only in the body.
- **Closure parameters keep their declared union type** when passed to a method on a union of differently typed collections.
- **Callable return templates bind from unannotated closures.** `$items->reduce(fn(Decimal $carry, $op) => $carry->add(…), new Decimal('0'))` resolves to `Decimal`.
- **Dynamic array keys.** `$prices[$key]` resolves to the union of the shape's value types, and maps written through dynamic keys in loops read back correctly, including nested key paths.
- **`\response()->json(...)` with a leading backslash** resolves like the unqualified call.
- **Conditional returns with generic `static<...>` branches** keep their type arguments, so `foreach ($items->chunk(500) as $batch)` gives `$batch` a type.
- **Conditional returns that select `mixed`** give the value `mixed` so it can be narrowed later (e.g. Laravel's `session($key)`), and out-of-order named arguments now pick the right branch.
- **Fluent chains through a trait's `return $this`** continue on the class using the trait, fixing chained test-assertion helpers.
- **`@phpstan-require-extends` in traits.** `$this` inside the trait sees the base class's members even when the trait is viewed on its own.
- **Parenthesized return types** such as `(Foo&object{pivot: Bar})|null` resolve instead of being dropped, fixing `$model->relation()->first()`.
- **Indexing a call result inline.** `$node->findChildrenOfType(Attr::class)[0]->getParent()` and `Status::cases()[0]->value` resolve.
- **`array_map` and `array_filter` type their callback parameter** from the array's element type, including when the array comes from a call.
- **Class-string unions through `foreach`.** Iterating `[A::class, B::class]` gives each element its class, so `app()->make($r)` resolves.
- **SPL iterators in `foreach`.** Iterators with a third inner-iterator generic argument and directly constructed ones like `new DirectoryIterator($dir)` give the loop variable the right type.
- **Inline `@var` before `foreach` refines a broad iterable.** The annotation now applies even if the variable was `mixed`, a bare `array`, or a method chain.
- **`$this` inside an anonymous class** resolves to the anonymous class, not the class containing it.
- **A namespaced class named like a built-in** (e.g. `App\Input\Iterator`) resolves to the project's class before the global one, as PHP does.
- **Conditional types nested inside generics** (as on `Collection::groupBy`/`keyBy`) are evaluated at the call site, and branches are chosen from the argument's resolved type.
- **Assigning an object to a property tracks its type**, so `stdClass` configuration graphs built field by field resolve. Later not-null assertions clear a previously assigned `null`.
- **Quoted namespaced class names** like `'App\\Models\\User'` resolve to the class.
- **Static calls** see return types from parents, interfaces, and framework corrections, as instance calls already did.
- **Positional array shapes.** `$pair[0]` on `array{Foo, Bar}` resolves to `Foo`, and multi-line shapes work too.
- **`Class::class` is a `class-string<Class>`** instead of a plain `string`.
- **Tuple elements with a class-string fallback** (`$row[2] ?? Fallback::class`) stay a `class-string`.
- **Mocks from test helpers keep the mocked class.** `$this->mock(Foo::class)`, `partialMock()`, and `spy()` resolve to `Foo` intersected with the Mockery contract.
- **Mockery `shouldHaveReceived()` / `shouldHaveBeenCalled()` chains** such as `->with(...)->once()` resolve.
- **Classes implementing `Iterator` directly** type their `foreach` values, fixing `SimpleXMLElement::children()`.
- **The `@` operator no longer blocks type resolution** (`$xml = @simplexml_load_string($content)`).
- **Assignments inside conditions are tracked**, including `if (!$item = find())` and `while (is_object($token = $iter->next()))`.
- **`iterator_to_array()` returns an array** with the iterator's key and value types. Contributed by @calebdw. Reported by @markkimsal.
- **Reassigning a variable from its own element** (`$value = $value[0]`) updates its type. Contributed by @calebdw. Reported by @alexchexes.
- **A class named after a pseudo-type**, such as PHP 8.4's `BcMath\Number`, resolves to the real class.
- **Generator closures bind templates.** `LazyCollection::make(function() { yield (string) $x; })` resolves to `LazyCollection<int, string>`. Contributed by @calebdw.
- **`foreach` keys through a generic `IteratorAggregate`** use the declared key type. Contributed by @calebdw.
- **`Generic<T>[]`, `array{…}[]`, and `(…)[]` types** parse as arrays. Contributed by @calebdw. Reported by @lly0414.
- **`+=` on arrays infers `array`** instead of `int|float`. Contributed by @calebdw. Reported by @ADmad.
- **`$str[0] = 'z'` keeps a string a string.** Contributed by @calebdw. Reported by @Disservin.
- **`mixed` array values.** Reading a key from `array<string, mixed>` gives `mixed` instead of nothing, removing false type mismatches and member warnings. Contributed by @calebdw. Reported by @Disservin.
- **Classes defined inside conditional blocks** (like Doctrine's per-version `ServiceEntityRepository`) keep their parent and generics. Contributed by @MrSrsen.
- **PDO fetch methods follow the fetch mode.** `fetch(PDO::FETCH_OBJ)` is an object and `fetch(PDO::FETCH_ASSOC)` an array. Conditional return types keyed on class constants are evaluated in general.
- **Chained and untyped access.** Null-safe chains like `$a->b?->c()` resolve, array access on unknown types gives `mixed`, `foreach` resolves through distant iterable interfaces, and nested shape narrowing targets the right key.
- **`self::` inside class attributes** resolves against the decorated class.
- **`@method` tags override inherited methods**, so repository `findOneBy()` returns the concrete entity.
- **`??=` keeps the resolved type.**
- **Generics with fewer arguments than parameters.** `@extends Collection<User>` binds `User` to the value parameter.
- **Nullable generic returns through inheritance.** A repository's `find()` returns `Entity|null` instead of `object|null`. Contributed by @MrSrsen.
- **Conditional `is null` return types** resolve consistently, and an explicit `null` argument picks the null branch.
- **`@mixin Foo|Bar`** exposes members from every class in the union. Reported by @nexxai.
- **`@mixin` of an Eloquent model** exposes the model's relationships, scopes, casts, and accessors.
- **`@mixin T` of a template parameter** resolves through its bound, using the most specific bound in the chain.
- **Method-level templates bound to array types** resolve inside the method's own body.
- **Generic inference through call arguments.** `first(self::getEmailConfigs())` binds the template, and closure parameters no longer borrow an outer variable's type.
- **Templated helpers with a `class-string` default** resolve when called with no arguments, so `app()` resolves like `app(Foo::class)`.
- **Callbacks passed to generic helpers.** `Cache::remember($key, $ttl, fn() => new Order())` resolves to `Order` (and likewise `rememberForever`, `sear`, `flexible`, `withoutOverlapping`).
- **`__benevolent<T>`** resolves to its inner type.
- **`ArrayAccess` indexing** resolves through the generic annotation or `offsetGet()`. A class's own template parameter used in its `@implements`/`@extends` also resolves correctly.
- **Self-referencing reassignment.** In `$items = implode(', ', array_map($fn, $items))`, the `$items` on the right uses its previous type. Reported by @Disservin.
- **PHPDoc tags indented with extra spaces** after the `*` are read like normal tags.
- **Leading-backslash types** like `\Redis` resolve to the global class even when a same-named class is imported.

#### Narrowing and control flow

- **Assertions on destructured variables.** `assertInstanceOf()` narrows variables destructured from an untyped array.
- **`assertInstanceOf` with a class held in a variable** narrows like the inline `Wanted::class`, including in loop-based data provider patterns.
- **Narrowing applies to array elements.** `assertInstanceOf()` and `is_a(..., true)` narrow `$arr['key']` and `$arr[0]`.
- **`array<T>|false` keeps its element type** after a `false` check.
- **A guard that reassigns one path** (`if (!$type instanceof Country) { $type = Country::ADMIN; }`) leaves the variable typed afterwards.
- **Member-existence guards.** `property_exists()`, `method_exists()`, and `isset($obj->name)` prove the member exists inside the guarded branch.
- **`assertTrue()` / `assertFalse()`** narrow like the equivalent `if`.
- **`assertIs*()` / `assertIsNot*()`** narrow like the matching `is_*()` checks.
- **`class_exists()` keeps `class-string<Foo>`**, so `new $var()` still resolves to `Foo`.
- **Each `if`/`elseif` branch narrows a property path independently.**
- **`instanceof` narrows inside arrow-function bodies** across `&&`.
- **Type guards trust the runtime check** when the static type was incomplete, removing "cannot access property on scalar" warnings.
- **`is_a($value, Class::class, true)` and `class_exists()`** narrow a string to `class-string`.
- **`is_numeric()` on a string** narrows to `numeric-string`.
- **A bare truthy check strips `null`.**
- **Compound conditions and non-variable subjects.** Narrowing carries across `&&` and `||`, applies to property paths, array elements, and inline assignments in conditions, and `@phpstan-assert` works on properties and indexed arguments.
- **`assertInstanceOf()` with an unknown variable class** keeps the subject's existing type minus `null`.
- **`$this` narrowed by `assert()`** works in top-level test closures (e.g. Pest) and for subclasses in regular methods.
- **Short-circuit conditions narrow later operands**, so `if (!$x instanceof Foo || !$x->method())` resolves `$x->method()`.
- **Assertion methods narrow however they are called**: via `$this->`, `self::`, `static::`, `parent::`, or a subclass. The `@phpstan-assert =Foo` form is parsed too.
- **Reassignments in an `if` branch** no longer leak into later `elseif` or `else` branches. Contributed by @calebdw. Reported by @alexchexes.
- **The alternate `if:`/`endif;` syntax narrows** like the brace syntax.
- **Ternary conditions narrow properties and method calls**, as in `$this->node instanceof Artifact ? $this->node->getCompilationUnit() : null`.

#### Argument type checks

- **`array-key` and `int|string` are interchangeable.**
- **`class-string<A|B>` satisfies `class-string<T>`.**
- **A project class sharing a global interface's short name** (e.g. `App\Input\Iterator`) no longer breaks checks against the global `\Iterator` or `\Traversable`.
- **Implicitly nullable parameters accept `null`**, both with a narrowing `@param` over a nullable native type and with a `= null` default.
- **Class names as string literals** satisfy `class-string<Bound>` when the class fits, as in `$this->expectException('RuntimeException')`.
- **Class constants passed to generic parameters** bind the constant's value type, fixing `assertSame(Command::INVALID, $exitCode)`.
- **Class names passed to `class-string<T>`** bind the named class, and bare `class-string` values are accepted.
- **Unions of class names passed to `class-string<T>`** bind each class and check each against the bound.
- **`::class` arguments bound to a bare template** no longer report a mismatch, fixing `Mockery::type(SomeClass::class)`.
- **Generic calls no longer borrow types from other call sites** with the same text.
- **Overloaded built-in functions** like `strtr()` are only flagged when no signature matches. Contributed by @calebdw. Reported by @alexchexes.
- **`@phpstan-type` / `@psalm-type` aliases** are expanded before checking, and imported aliases are not mistaken for classes. Contributed by @calebdw. Reported by @alexchexes.
- **`int<min,max>` ranges and refined ints** (`positive-int`, `non-negative-int`, and so on) are compatible with each other where they should be. Contributed by @calebdw. Reported by @alexchexes.
- **Intersections with extra members** satisfy narrower intersections, as with `Mockery::mock(Foo::class)` passed to `Foo&MockInterface`.
- **Resource handles that became objects** (`finfo_open`, `imap_open`, `pg_connect`, and others) return the object type for your PHP version. Reported by @alexchexes.
- **Integer literals satisfy integer ranges**, e.g. `usleep(10_000)` against `int<0, max>`. Contributed by @calebdw. Reported by @CicerBro.
- **Literal types.** `orderBy('id', 'desc')` matches `'asc'|'desc'`, and a provably wrong literal is flagged. Contributed by @calebdw. Reported by @CicerBro.
- **`declare(strict_types=1)` is honoured.** Coercions PHP disallows under strict types (such as int to string) are flagged. Contributed by @calebdw. Reported by @CicerBro.
- **Named arguments match parameters by name**, fixing conditional returns, missing-argument errors, and by-reference inference with out-of-order named arguments.
- **Argument-count false positives.** Extra arguments to a class without a constructor, `\mt_rand()` with a leading backslash, and immediately invoked returned callables (`makeHandler($a, $b)($request)`) are checked correctly, including their inlay hints. Contributed by @calebdw.
- **Integer literals and refined ints.** `1` satisfies `positive-int`, `0` does not, and `non-zero-int` and `callable-string` types are recognised.

#### Diagnostics

- **No PSR-4 warnings for inline test fixtures.** Test files that mix top-level calls like Pest's `it(...)` with inline classes are skipped. Contributed by @calebdw.
- **No duplicate native diagnostics in pull-mode editors.** Contributed by @calebdw.
- **`compact()` with an array argument** counts its variables as used, with rename and navigation support.
- **Variables used only as dynamic member names** (`$obj->{$name}()`) count as used.
- **Array literals that only look like callables** (`[Foo::class, 'label']` used as data) are no longer reported as missing methods.
- **`isset()` and `empty()` on unknown properties** are no longer flagged.
- **Results of methods returning `object` or `?object`** allow member access.
- **`@see Class#method` references** resolve the class instead of reporting the whole string as unknown.
- **Calls handled by `__call` / `__callStatic`** are no longer flagged, and their return type keeps the chain going.
- **By-reference closure captures** (`use (&$var)`) count as used.
- **`stream_bucket_make_writeable()` results** no longer warn on PHP versions before 8.4.
- **Diagnostics update after a function signature changes.** Other open files calling the function are refreshed on save, and a `didSave` handler helps editors like Neovim. Contributed by @calebdw. Reported by @Disservin.
- **Inherited members are not flagged right after opening a project.**
- **`@var` annotations no longer leak between functions.**
- **Unused-import dimming** lands on the right line when imports share a prefix.
- **`get_defined_vars()` counts as using every variable in scope.** Contributed by @calebdw.

#### Laravel

- **Date helpers respect `Date::use()`.** `now()`, `today()`, and `Date` facade calls resolve to the class your provider configures (e.g. `CarbonImmutable`), and changes apply during the session.
- **Values typed as a Laravel contract** use their concrete class, so macros and other `__call` methods are not reported missing. Reported by @AbyssWaIker.
- **Relations resolve regardless of casing**, as Laravel does (`$order->orderproducts` for `orderProducts()`).
- **Paginated results carry their model.** `foreach (User::paginate() as $user)` gives `$user` the model type.
- **`Storage::fake()` and `persistentFake()`** resolve to `FilesystemAdapter`, so test assertions complete.
- **`Conditionable::when()` callbacks** get the argument's type instead of `null`. Contributed by @calebdw.

#### Editing and navigation

- **Extract Variable is no longer offered on declarations.** Contributed by @calebdw.
- **Extract Method handles more selections.** Variables read before being assigned are passed in as well as returned, and early returns that use selection-local variables stay inside the new method.
- **"Go to Declaration or Usages" lists usages** when invoked on a declaration. Reported by @LordSimal.
- **Edited functions and constants update immediately** in completion, hover, and go-to-definition.
- **Reloaded files no longer leave ghost classes** in completion, implementations, or type hierarchy.
- **`@see self::member()`** navigates. Contributed by @calebdw. Reported by @CicerBro.
- **Multi-line grouped imports** no longer cause false unknown-class errors, and go-to-definition works on grouped names. Contributed by @calebdw. Reported by @Hector68 and @AminulBD.
- **Type Hierarchy works in more editors**, notably Zed. Contributed by @sidux.
- **More accurate go-to-definition and rename.** Qualified names in `@see` land correctly, and renaming a property selects the whole `$name`.
- **`@phpstan-require-extends` and `@phpstan-require-implements` navigation.** Names in these tags support go-to-definition and hover and count as used imports. Contributed by @calebdw. Reported by @haase-fabian.
- **Renaming variables in nested closures and arrow functions** updates every occurrence. Contributed by @calebdw.
- **Variables in dynamic property access** (`$message->{$attribute}`) count as used and are included in references and rename. Contributed by @calebdw.
- **Member rename stays on its own declaration**, leaving unrelated classes, sibling implementations, and unresolvable receivers alone. Contributed by @calebdw.
- **Find References on a constructor** lists `new` calls, attribute usages, and `parent::__construct()`-style calls, including for subclasses that inherit it. Contributed by @RemcoSmitsDev.
- **Correct columns on lines with multibyte characters** for signature help, navigation, named-argument completion, import removal, and the `@phpstan-ignore` quick fix.
- **Document outline ranges** cover the whole declaration, as editors expect.
- **Type Hierarchy** finds the class name when it is on a different line from `class`.
- **Edits on Windows (CRLF) files land correctly** for rename, import removal, and the PHPStan return-type quick fix.
- **Code lens clicks work in all editors**, including Zed, Neovim, and Emacs. Reported by @gjm.
- **Promote to constructor property** no longer deletes sibling properties declared on the same line.

#### Completion, hover, and highlighting

- **Symfony polyfills count as PHP core** for completion ranking and hover badges. Contributed by @calebdw.
- **Misspelled members are not coloured as valid code.** Semantic highlighting checks that a member exists, and existing members get deprecated and static styling. Reported by @calebdw.
- **Highlighting no longer goes stale while typing.**
- **`namespace` and `use` lines keep the editor's own colouring** in PHP files.
- **`throw new` and `catch` completion** offer only Throwable classes and rank, shorten, and style names like other class completion.
- **HTML lists in docblocks render on hover.** Contributed by @calebdw.
- **No duplicate parentheses** when you type `(` yourself after a method name instead of accepting the completion.

#### External tools

- **External diagnostics are no longer hidden** by a native diagnostic on the same line, and diagnostics on a line are ordered most severe first.
- **External formatters no longer break the connection.** php-cs-fixer and PHP_CodeSniffer could swallow editor input and drop the server. Timeouts now name the tool and can be raised with `[formatting] timeout`. Reported by @rtorralba.
- **PHPStan, PHPCS, and Mago run on open and save only**, without a debounce delay. Contributed by @calebdw. Reported by @stefanmaske.
- **`@phpstan-ignore` with a reason** clears the diagnostic immediately. Contributed by @calebdw.
- **Large external tool reports** no longer time out.

#### Indexing

- **Framework helpers loaded outside Composer autoload are indexed**, such as CakePHP's `__()`, `h()`, and `env()`. Contributed by @dereuromark.
- **Vendor symbols removed by `composer update`** disappear from completion and navigation.

#### Performance and stability

- **Deeply nested code no longer crashes** the analyser or editor (e.g. WordPress' bundled getID3 tables).
- **Large procedural files no longer stall.** The worst observed file went from over two minutes to under a second.
- **Self-referencing property assignments no longer crash** (`$this->items = array_unique(array_merge($this->items, $more))`).
- **Results are the same on every run.** Two timing issues could make types fail to resolve depending on which files were analysed together.
- **The editor stays responsive during fast typing.** Request bursts are processed concurrently, diagnostics compute in the background, and superseded requests are dropped instead of piling up.
- **Large files no longer peg the CPU while typing.** Semantic highlighting, the outline, and folding are now effectively instant on large files.
- **The first use of a global helper no longer stalls.** Helpers like Laravel's `app()` are parsed during indexing.
- **Editing a widely extended base class stays responsive.**
- **Completion latency stays flat during long typing bursts.**
- **The server no longer freezes** after a burst of cancelled requests.
- **No hang on cyclic class inheritance** written mid-refactor.
- **Returning to a backgrounded editor stays responsive.**
- **A rare internal parser error no longer breaks a file** for the rest of the session.
- **Malformed `@method` tags no longer crash requests.**
- **Analysis deadlock fixed** between lazy vendor parsing and file-change handling.
- **Memory no longer grows** as files are opened and closed over a long session.

## [0.8.0] - 2026-05-14

### Added

#### Blade templates

- **Blade template support.** Completion, hover, go-to-definition, diagnostics, semantic tokens, and inlay hints work inside `.blade.php` files. Contributed by @MingJen.
- **Blade highlighting.** Directives, echo delimiters, PHP keywords, casts, comments, and PHPDoc tags in Blade files are coloured.
- **View navigation from directives.** Go-to-definition on view names in `@include`, `@extends`, `@component`, `@each`, and the other include directives opens the template.

#### Diagnostics

- **Argument type mismatches.** Calls whose argument types are incompatible with the parameter types are flagged.
- **Invalid class kinds.** Using a class-like where it is guaranteed to fail at runtime is flagged: `new` on an abstract class, interface, trait, or enum, `extends` on a final class, `implements` with a non-interface, `catch` with a non-Throwable, and similar.
- **Unused variables.** Variables that are assigned but never read are dimmed. Names like `$_` or starting with `$_` are exempt.
- **Mago diagnostics.** Mago lint and analyze results appear in the editor with quick fixes. Configure under `[mago]` in `.phpantom.toml`. Reported by @Bleksak.
- **PHPCS diagnostics.** PHP_CodeSniffer violations appear in the editor. Configure under `[phpcs]` in `.phpantom.toml`.
- **Magic property diagnostics.** With `report-magic-properties` under `[diagnostics]`, classes with `__get` and declared virtual properties (such as `@property` tags or Eloquent columns) report unknown properties instead of allowing everything.
- **Inline suppression.** `// @phpantom-ignore code` on the same line or the line above suppresses a diagnostic. Separate several codes with commas, or leave the code off to suppress everything on that line.

#### Type inference

- **Broader type narrowing.** `instanceof`, type-guard functions, strict `in_array()`, `assert()`, `@phpstan-assert-if-true`/`-if-false`, and `&&`/`||` conditions narrow types in branches, guard clauses, `while` bodies, ternaries, and `match(true)` arms. Reported by @calebdw.
- **Return types inferred from method bodies.** Methods without a declared return type get one from their `return` statements.
- **Closure parameter inference.** Untyped closure parameters are inferred from the callable signature they are passed to, including through `static`-returning chains and generics.
- **Generics.** `@mixin T` resolves through the template bound, `new $var()` with `class-string<T>` gives `T`, and SPL collection classes carry template parameters.
- **Untyped properties are inferred from the constructor.** Contributed by @lucasacoutinho.
- **Binary operator types.** Hover and resolution show results for arithmetic operators (`int + float` is `float`, `int / int` is `int|float`), and compound assignments update the variable.
- **Nested array shapes from key assignments.** `$b['a']['b'] = 'x'` produces `array{a: array{b: string}}`, so incrementally built arrays get key completion. Reported by @Bleksak.
- **Loop type propagation.** Variables assigned late in a loop body are visible from the start of later iterations.
- **`global` variables** resolve to their top-level type.
- **`array_reduce`, `array_sum`, and `array_product`** return the expected types.

#### Laravel

- **View, route, and translation key navigation.** Go to Definition works for `view('...')`, `route('...')`, `__('...')`, `trans(...)`, and `Lang::get(...)`. Contributed by @MingJen.
- **Config and env key navigation.** Go to Definition and Find All References work for `config('app.name')` and `env('APP_KEY')`. Contributed by @MingJen.

#### Editing and navigation

- **Namespace renaming.** Renaming a namespace segment updates declarations, imports, and references across the workspace and moves the PSR-4 directory. Reported by @Bleksak.
- **Linked editing ranges.** All occurrences of a variable in its scope can be edited together.
- **Find References and rename for PHPDoc virtual members.** `@property`, `@property-read`, `@property-write`, and `@method` declarations are included alongside their usages, including on nullable and union types. Contributed by @AbyssWaIker.
- **Closure inlay hints.** Closures passed to callable parameters show their inferred parameter and return types.

#### Code actions

- **Replace FQCN with import.** Adds a `use` statement and shortens every occurrence of the name in the file. A second action does this for every fully-qualified name at once, skipping conflicts. Reported by @erikgaal.
- **Import all missing classes.** Imports every unresolved class in the file at once, leaving ambiguous names for you to choose.
- **Context-aware import candidates.** Import suggestions only offer interfaces after `implements`, traits after `use`, and so on.
- **Convert to instance variable.** Promotes a local variable to a class property and rewrites its uses to `$this->prop` (or `self::$prop` in static methods).

#### Tooling and platform

- **Laravel Pint formatting.** Projects with `laravel/pint` in `require-dev` format with Pint automatically. Set `pint = "path"` or `pint = ""` under `[formatting]` to override or disable.
- **Machine-readable CLI output.** `analyze` and `fix` accept `--format table|github|json`, and table output adds GitHub annotations when `GITHUB_ACTIONS` is set.

### Changed

#### Behaviour

- **First-class callables use the shared return type logic.** `$fn = $obj->method(...)` is more accurate for chained calls and generics.
- **Diagnostics arrive sooner.** Editors with pull diagnostics get results on first open without a delay, and external tool updates no longer re-run native diagnostics. Reported by @eric-hansen.
- **Mixins and virtual accessors are always fully resolved**, so they no longer go missing after edits.
- **Consistent diagnostic codes.** All codes use `snake_case` noun phrases such as `unknown_variable`, `type_mismatch_argument`, `argument_count_mismatch`, `deprecated_usage`, and `missing_implementation`. Editor filters on the old codes need updating.
- **Updated embedded phpstorm-stubs.**

#### Performance and memory

- **Faster and fresher Find References.** Searches skip more unnecessary work, still follow aliased imports, and pick up newly added files. Contributed by @MingJen.
- **Incremental text sync.** The editor sends only changed ranges instead of the whole file on every keystroke.
- **More responsive requests.** Hover, go-to-definition, signature help, code actions, rename, and other requests run on background threads, so slow ones no longer block others.
- **Faster analysis** on large projects.
- **Less duplicate parsing.** Threads needing the same vendor file wait for one parse instead of each parsing it.
- **Faster recovery after edits.** Classes affected by an edit are re-resolved eagerly in dependency order.
- **Lower memory use.** Vendor and stub files keep less data after parsing, go-to-implementation uses a dedicated index, and variable type tracking uses less memory.
- **Faster variable completion and go-to-definition.** Both use precomputed data instead of re-parsing. Variable completion also keeps `foreach` variables after the loop, includes `@var` names, and drops `unset()` variables.

### Fixed

#### Completion

- **`throw new` and `catch` completion include vendor classes** whose Throwable ancestry was not yet known.
- **No phantom function suggestions** from `use function` lines being mistaken for declarations.
- **No duplicate `use function`** when the import already exists.
- **Function import conflicts.** If a different function with the same short name is imported, completion inserts the fully-qualified name.
- **Standalone `/** @var Type $var */` docblocks** give the variable member completion and go-to-definition.
- **Completion in loops and branches.** Shape keys added in `if` blocks, variables assigned later in loops, and variables on the right of a reassignment resolve.
- **`class-string<T>` parameters** resolve to the bound class for member access.

#### Type inference

- **Mixin members update after edits** without restarting the server.
- **`@removed` constants** (e.g. `MCRYPT_ENCRYPT`) are hidden when your PHP version is newer.
- **`@var` docblocks with extra tags** like `@psalm-suppress` keep the right type.
- **`foreach` `@var` annotations** for both key and value are honoured.
- **`foreach` over a bare `array`** gives `mixed` instead of nothing.
- **`break` in `else`** contributes to the type after the loop.
- **The pre-loop value of a loop target** no longer survives after looping over a non-empty literal array.
- **`foreach` over `::class` literal arrays** supports `$className::CONST` and `$className::method()`.
- **Hover on the left side of a reassignment** shows the new type. Reported by @Bleksak.
- **Magic `__get` and `__call`** return their declared types, and `__get` with `key-of<T>` infers the property's type.
- **`SoapClient`** accepts any method call.
- **Literal `true`/`false`** stay precise in template inference.
- **`@psalm-method` overrides `@method`.**
- **Prefixed tag priority.** `@phpstan-param` beats `@psalm-param`, which beats `@param`, as in PHPStan and Psalm.
- **`self`/`static` handling.** `static` survives through first-class callables, `@var self|null` properties show the owning class, and trait methods returning `self` resolve to the declaring class.
- **Interface return types are inherited** by overriding methods without a return type, with templates substituted.
- **Conditional return types with scalar arguments** (`$param is string`) resolve.
- **SPL iterators.** Decorators like `CachingIterator` and `LimitIterator` keep the wrapped iterator's generics, and `new ArrayIterator($typedArray)` infers its types.
- **`range()`** returns `list<string>` or `list<int|float>`.
- **`(object)` casts** give an object shape matching the operand.
- **`$obj[$key] = $val` on `ArrayAccess`** keeps the object's type.
- **`$variable::method()` on a union of class-strings** resolves through every class.
- **Array shape keys with special characters** are quoted and escaped in type display.
- **Chained calls with complex arguments.** `redirect($string . $var)->with(...)` resolves to `RedirectResponse`.
- **Mixins.** Static calls resolve through `@mixin`, `@method` and `@property` tags on mixin classes carry over, and `$this` returns resolve to the consuming class.
- **`@method` tags.** Colon return syntax, parenthesised returns, and a lone `static` parse correctly, and templates in `@method` returns are substituted through `@extends` and `@implements`.
- **Immediately invoked first-class callables** (`Foo::method(...)()`) resolve to the method's return type.
- **`@return numeric`** resolves correctly.
- **Array access on bare `array` and `mixed`** gives `mixed`.
- **Promoted properties** honour inline `/** @var */` inside the constructor.
- **Backed enums.** `->value` resolves to the backing type, and `@implements` generics on enums work.
- **Inherited class constants** resolve through several levels via `self::` or a child class.
- **Type display.** `T[]` shows as `array<T>`, `mixed[]` as `array`, aliases are normalised, and `parent` returns show the real class.
- **Chain assignments** like `$a = $b = new Foo()` type every variable.
- **Destructuring** with `[...]`, `list()`, keys, nesting, and in `foreach` resolves.
- **Short class names** in `@var`, `@param`, and `new` are fully qualified before use.
- **`$this` no longer resolves inside static methods.**
- **Hover reflects docblock edits** in other files immediately.
- **`foreach` element types** resolve through nested generic access, static properties, type aliases, and by-reference bindings. Reported by @HeySora.
- **Variables stay visible after a closure argument** in a chained call.
- **`@param` annotations no longer leak** across sibling methods or closures.
- **Inherited parameter types** carry over to child methods.
- **Union-typed method calls** keep resolving on their second occurrence.
- **Fluent `static`/`self` chains** work in namespaced classes.
- **Type narrowing.** `is_*()` guards narrow multi-member unions, `instanceof` narrows `mixed` and `object`, `=== null` and `== null` narrow, `assert()` narrowing persists, `isset()`/`empty()` strip `null`, properties and shape keys narrow, OR'd `instanceof` gives a union, the loop condition's inverse applies after the loop, and branch merges keep nullability. Reported by @calebdw.

#### Generics and templates

- **`@template-implements` on stub interfaces** passes substituted return types to child methods.
- **Generic `@var` annotations** substitute class templates into method return types.
- **Several arguments bound to one template** produce a union.
- **Nested templates** are inferred when a template has a generic bound.
- **`@template K as key-of<TData>`** resolves to the matching array shape value type.
- **`@psalm-if-this-is`** infers method templates from the receiver's type.
- **`self::class` and `static::class`** passed to `class-string<T>` resolve to the enclosing class.
- **Constructor and chained generics.** Inherited constructors infer generics through `@extends` chains, class templates survive chained calls, templates fall back to their bound, unions of generic types resolve per branch, `key-of<T>` and `value-of<T>` evaluate, and array literal keys and values are inferred separately.
- **`(new Box(new Product()))->get()`** keeps the constructor's inferred generics.
- **Closure inlay hints** substitute templates from sibling arguments.

#### Name resolution

- **Files with several namespaces.** Class names, variables, function return types, and static calls resolve against the namespace block they appear in.
- **Short names in type hints** prefer the owning type's namespace.
- **Unqualified class names** in namespaced code fall back to the global class when no namespaced one exists.
- **Imported classes are not shadowed** by global stubs, fixing Laravel facade static calls.
- **Same-named classes in other namespaces** no longer hide inherited members or count as the same class. Reported by @mtorromeo.
- **Transitive interface inheritance** is recognised in subtype checks.
- **Conditional return types** check interface implementations and resolve names through the defining file's imports.

#### Diagnostics

- **Fewer unused-variable false positives** for `compact()`, by-reference out-parameters like `preg_match()`'s `$matches`, and `global` variables.
- **Fewer type-mismatch false positives** for bare `array` arguments, properties narrowed with `instanceof`, type alias parameters, and shadowed imports.
- **Functions inside `if (!function_exists(...))`** no longer produce unresolved-member errors.
- **`parent::__construct()` with `@extends` generics** no longer reports false type errors.
- **Vendor functions and constants are indexed at startup**, removing false unknown-function errors. Reported by @devnix.
- **`\Closure` satisfies `callable`.**
- **Fewer undefined-variable false positives** for by-reference parameters, nested array assignments, and names starting with `$this`. Reported by @Bleksak and @HeySora.
- **`catch` types match across namespaces.**
- **Nested `match(true)`** no longer produces wrong diagnostics.
- **Lowercase built-in class names** count as objects.
- **No false "class not found"** for global classes loaded through Composer `files` autoloading.
- **Generic class methods** have templates substituted before argument checks.
- **No false errors on startup** for files opened while indexing. Reported by @eric-hansen, @ligas-pratama-yoga and @pnx.
- **Duplicate or stale pull diagnostics** no longer appear.
- **Non-deterministic results** on generics-heavy projects are gone.

#### Editing and navigation

- **Renaming a class keeps `self`, `static`, and `parent`.** Reported by @calebdw.
- **Renaming a variable follows closure `use` captures and arrow functions.** Reported by @calebdw.
- **Eloquent `$dates` properties and `where{Property}()` methods** support go-to-definition.
- **Type hierarchy registration** respects the editor's capabilities.
- **Auto-import formatting.** A blank line is added before the first import, and removing unused imports works in braced namespaces.
- **Implement methods** no longer writes generic docblock syntax as a native return type. Reported by @pnx.
- **Laravel scopes.** Public methods with `#[Scope]` are no longer treated as scopes.
- **Go-to-definition keeps working on a file after it is opened and closed.** Reported by @math625f.

#### Indexing

- **Composer `files` autoload packages** have their classes discovered.
- **Class name collisions** prefer the file matching PSR-4.

#### Performance and stability

- **No deadlock** when navigating to an unparsed vendor class.
- **No freezes under heavy editor activity.** Server-to-client requests can no longer deadlock, and the process exits cleanly if its main loop stops. Reported by @Emilvooo.
- **No hangs on deeply nested loops** or on `$arr['key'] = f($arr['key'])` patterns.
- **No stack overflows** on large files.
- **Hover scales linearly** on files with many method calls.
- **`analyze` and `fix` run at the same speed** however they are invoked.

## [0.7.0] - 2026-04-08

### Added

#### Type inference

- **`@psalm-return`, `@psalm-param`, and `@psalm-var`.** Psalm-prefixed tags are recognised alongside their PHPStan equivalents everywhere types are read. Reported by @Bleksak.
- **Type-guard narrowing.** `is_array()`, `is_string()`, `is_int()`, `is_float()`, `is_bool()`, `is_object()`, `is_numeric()`, and `is_callable()` narrow unions in branches and after guard clauses, keeping generic element types.
- **Array value tracking.** Arrays built with variable keys in loops keep their element types through `foreach`, bracket access, and `??`, and `foreach` over generic arrays keeps shape and scalar element types.
- **Inherited docblock types.** A child method without its own `@return` or `@param` docblock inherits the parent's richer types and descriptions.
- **Templates inferred from closures in both directions.** Templates in callable signatures are inferred from a closure's return type and its parameter types.
- **Element types from property generics.** `$this->cache[$key]->` resolves the element type of generic array and collection properties, including through chains.
- **`@phpstan-assert-if-true $this`.** Methods that assert on `$this` narrow the receiver in the matching branch. Contributed by @syntlyx.
- **Standalone `@var` for untyped closure parameters.** A `@var` block above the usage types the parameter.
- **Method-level templates inside the method body.** `@template T of Builder` with `@param T $query` gives `$query` the bound's members inside the method.
- **By-reference parameter types for methods and constructors.** Passing a variable to a typed `&$param` gives it that type afterwards, now for method, static, and constructor calls too.

#### Completion and hover

- **Keyword completion.** PHP keywords are suggested by context, such as `return` only inside functions and `break` only inside loops. Contributed by @ryangjchandler.
- **Attribute completion.** Inside `#[…]` only attribute classes valid for the target are offered.
- **`new self`, `new static`, and `new parent`.** Constructor snippets and signature help work for these. Contributed by @RemcoSmitsDev.
- **Hover on parameters at their definition.** Shows the resolved type, using the `@param` type when it is richer. Contributed by @RemcoSmitsDev.
- **Namespace completion from the file path.** Typing `namespace ` in a new file suggests the namespace from its location and PSR-4 mappings, with the most specific one preselected.

#### Code actions

- **Refactoring actions.** Extract function, method, variable, and constant, inline variable, promote constructor parameter, generate constructor, getters/setters, and property hooks (PHP 8.4+). The lightbulb menu appears instantly because edits are only computed when you pick an action. Reported by @calebdw.
- **PHPStan quick fixes.** Automatic fixes for many PHPStan errors, including mismatched `@return`/`@param`/`@var` tags, unsafe `new static()`, `#[Override]`, `#[\ReturnTypeWillChange]`, void return mismatches, unreachable statements, always-true `assert()` calls, visibility of overrides, and ternaries that can become `??` or `?->`. Each fix clears its diagnostic immediately.

#### Diagnostics

- **Undefined variables.** Reading a variable with no prior definition in the same scope is flagged, catching use-before-assign bugs. Assignments in branches, by-reference parameters (built-in and your own), superglobals, `isset()`/`empty()`, `compact()`, `extract()`, variable variables, and `@var` annotations are all accounted for. Top-level code is skipped.

#### Laravel

- **Eloquent model improvements.** Timestamps are typed as `Carbon` (respecting `$timestamps = false` and custom columns), `$dates` and `$appends` produce typed properties, `where{Column}()` methods are available on the model and builder, `whereHas` closures get the related model's builder (with dot notation), and `when()`/`unless()` chains keep their type.

#### Tooling and platform

- **`fix` command.** `phpantom_lsp fix` applies automated fixes across a project. Choose rules with `--rule` or run all preferred fixers, and use `--dry-run` to preview. The first rule, `unused_import`, removes unused `use` statements (contributed by @calebdw).
- **Drupal support.** Drupal projects are detected and their extra PHP file types (`.module`, `.install`, `.theme`, `.profile`, `.inc`, `.engine`) are indexed. Contributed by @syntlyx.
- **`--stdio` flag.** Accepted and ignored, for clients that pass it by default. Contributed by @markkimsal.
- **`--tcp` flag.** `phpantom_lsp --tcp 9257` listens on a TCP port (or a full address like `127.0.0.1:9257`) instead of stdin/stdout, serving one connection.
- **Zed extension setup instructions.** Contributed by @daronspence.
- **SETUP.md improvements.** Contributed by @mattsches.

### Changed

- **Fewer false-positive diagnostics.** Completion, hover, and diagnostics now agree on every variable's type.
- **`@phpstan-ignore` is never the preferred quick fix**, so keyboard shortcuts no longer apply it by accident.
- **Generate PHPDoc infers `@return` from the body**, e.g. `@return list<string>` instead of `@return array<mixed>`.
- **Faster startup.** Stubs load much faster.
- **More accurate generics** for unions, intersections, array shapes, and deeply nested arguments.
- **`null` is case-insensitive** (`NULL`, `Null`) everywhere, as in PHP.
- **Go-to-definition on a declaration returns its own location**, so editors can fall back to Find References. Contributed by @lucasacoutinho.

### Fixed

#### Type inference

- **Case-insensitive `self`, `static`, and `parent`**, including `parent::method(...)` in chained callables.
- **Intersection types** display as intersections in hover, extracted parameters, and generated docblocks instead of unions.
- **Return types carry class information** so hover, narrowing, and completion need no second pass.
- **Generic parameters are kept** on catch variables, by-reference and closure parameters, and constructor calls.
- **Type guards keep the remaining class** when narrowing unions like `Foobar|string|int`.
- **`$this->prop` as an argument** keeps its generic, nullable, or union type.
- **`@phpstan-assert` and `@psalm-assert` with generics** parse the full type.
- **`parent::method()` as an argument** resolves its return type.
- **Conditional return types show the resolved class in hover**, e.g. Symfony's `SerializerInterface::deserialize()`. Reported by @Bleksak.
- **Null narrowing from `!== null`, `!is_null()`, and truthy checks**, in chains, ternaries, and `return` statements.
- **Assignments in `if`/`while` conditions** type the variable in the body.
- **Loop-body assignments** are visible throughout the loop.
- **`@var` annotations no longer leak** across classes and methods.
- **An inline `@var` cast** does not affect the right side of the same assignment.
- **`foreach` over unions containing arrays** (`User|array<User>`) yields the element type. Reported by @Bleksak.
- **`@param` overrides a native type hint** when it is more specific. Contributed by @calebdw.
- **Reassignments in `try`/`catch`/`finally`** are tracked.
- **`instanceof` with an unloadable class** treats the variable as unknown instead of keeping the old type.
- **`object` and `stdClass`** allow any property, and `is_object()` narrows `mixed` to `object`.
- **Docblock refinement** no longer treats a class like `PointOfInterest` as an `int` refinement.
- **Static calls on `class-string<Foo>`** resolve, including `static`.
- **`self`, `static`, and `$this` in return types from other files** resolve without needing an import.
- **`in_array` guard clauses** no longer wipe out the variable's type.
- **Chains through `__call`** keep their type when `__call` returns `$this`, `static`, or `self`.
- **Generic types in hover** for closure parameters, chained `static` returns, and assignments.
- **Callable parameters keep the receiver's generics**, so `fn(Builder $q)` in a `Builder<Product>` chain sees the model's scopes.
- **Nullable `static` returns** resolve to the calling subclass across files.
- **`foreach` over a variadic parameter** gives the element type.
- **Anonymous class variables** resolve through inherited members.
- **`parent::method()` assignments** get the parent's return type.
- **Closure parameters inside `switch` cases and `if` conditions** are inferred.
- **No stack overflow** when a `foreach` value shadows the iterated receiver (`foreach ($category->getBranch() as $category)`).
- **PHPStan `*` wildcards and variance annotations** in generic arguments parse correctly.
- **Interleaved array and property access** like `$results[$i]->activities[$id]->extras` resolves. Reported by @Bleksak.
- **`\assert()` with a leading backslash** narrows. Reported by @Bleksak.
- **Array shapes built in branches inside loops** are kept through `foreach`.
- **Self-referential reassignments in nested loops** no longer cause false "type could not be resolved" errors.

#### Generics and templates

- **Nested generics in template binding** (`Wrapper<Collection<T>, V>`) work.
- **`Collection<User>`** binds to the value parameter.
- **`@return TValue|null`** keeps `|null` after substitution.
- **`@mixin T`** pulls in the concrete type's methods.
- **`@property` and `@method`** keep nullable types.
- **Function-level templates with `array`, `iterable`, and `list` wrappers** substitute at call sites.
- **Closure parameters for `array_any` and `array_all`** are inferred from the array.
- **`$this->items` as a templated argument** resolves for binding.
- **Generic arguments flow through transitive `@extends` chains.**
- **Templates as the base of a generic** (`T<int>` with `T` = `Collection<string>`) produce `Collection<int>`.

#### Laravel

- **Eloquent builder and collection types** with generics or nullability resolve for scopes, custom collections, and relationships.
- **Scope methods returning a bare `Builder`** keep the model in the chain.
- **Scope methods on relationship results** appear in completion.
- **`DB::select()`** returns `array<int, stdClass>` and `DB::selectOne()` returns `?stdClass`.
- **Redis connection methods** resolve through the phpredis stubs.

#### Diagnostics

- **Static property access** (`self::$prop`) is not reported as an undefined variable. Contributed by @lucasacoutinho.
- **Files without a namespace** get correct "class not found" diagnostics and import actions. Reported by @calebdw.
- **Broken chains report only the first missing link.**
- **Vendor files open in the editor** get diagnostics. Reported by @frederikbosch.
- **PHPStan diagnostics are not hidden** by unrelated native ones on the same line.
- **Aliased namespace imports used in attributes** (`#[Assert\Uuid]`) are not reported as unused. Reported by @kv-codec.
- **Deprecated classes in `implements`** are shown with strikethrough.
- **Callable types inside unions** are parenthesised correctly in hover and completion, e.g. `(Closure(int): string)|Foo`.

#### Editing and navigation

- **Completion no longer triggers on `<?php`.**
- **Update docblock** compares types structurally and no longer proposes needless changes.
- **No crash generating docblocks** on lines with multibyte characters. Reported by @frederikbosch.
- **`@throws` on methods** resolves imported short names.
- **Find References for global classes** no longer includes same-named namespaced classes.
- **`@see` tags in loose docblocks** support go-to-definition. Reported by @calebdw.
- **Attributes** on properties, constants, parameters, and enum cases support hover and go-to-definition.
- **Functions imported with `use function`** resolve. Reported by @psqq.
- **Generate getter** uses `isFoo()` for `?bool` properties.
- **Removing unused imports** no longer leaves blank lines behind. Reported by @calebdw.

## [0.6.0] - 2026-03-26

### Added

#### Diagnostics

- **PHPStan diagnostics.** PHPStan errors appear inline as you edit, using `vendor/bin/phpstan` or `$PATH`, without blocking native diagnostics. Configure with `[phpstan]` in `.phpantom.toml` (`command`, `memory-limit`, `timeout`). Code actions add or remove inline `@phpstan-ignore` comments.
- **Syntax errors** appear instantly as you type.
- **Missing implementations.** Concrete classes that do not implement all required interface or abstract methods are flagged, with the "Implement missing methods" quick fix alongside.
- **Argument count.** Calls with too few arguments are flagged. Too many arguments is off by default (PHP ignores extras) and can be enabled with `extra-arguments = true` under `[diagnostics]`.

#### Completion and hover

- **Semantic tokens.** Type-aware highlighting gives classes, interfaces, enums, traits, methods, properties, parameters, variables, functions, constants, and template parameters distinct colours, with modifiers for declarations, static, readonly, deprecated, and abstract.
- **Inlay hints.** Parameter names and by-reference markers appear at call sites, except where the argument already makes the parameter obvious.
- **PHPDoc generation.** Typing `/**` above a declaration generates a docblock, adding tags only where they add information beyond the native types, including `@extends`/`@implements` and `@throws` with auto-import.
- **Completion documentation.** The completion popup shows the full signature, description, deprecation notice, and parameter details.
- **Method commit character.** Typing `(` on a highlighted method completion accepts it and starts the argument list.
- **PHPDoc `@var` completion.** Inline `@var` above an assignment sorts first and pre-fills the inferred type, and `@template` parameters enrich `@param`, `@return`, and `@var` suggestions.

#### Editing and navigation

- **Document symbols.** The outline and breadcrumbs show classes, members, and functions with nesting, icons, visibility, and deprecation.
- **Workspace symbols.** "Go to Symbol in Workspace" searches all indexed files, including vendor classes.
- **Type hierarchy.** Browse a class's supertypes and subtypes across files.
- **Code lens.** Methods that override or implement a parent method show a clickable link to the original.
- **File rename on class rename.** Renaming a class in a PSR-4 file also renames the file, when the file holds a single class and the editor supports it. Reported by @calebdw.
- **Folding ranges** for class and function bodies, closures, arrays, argument lists, control flow, doc comments, and comment groups.
- **Selection ranges.** Smart expand selection follows the code structure.
- **Document links.** `require`/`include` paths are Ctrl+Clickable, including `__DIR__` and `dirname()` forms.
- **`@see` and `@link`.** `@see` references support go-to-definition, hover shows `@link` and `@see` URLs, and deprecation messages include `@see` targets. Reported by @calebdw.
- **Progress indicators** for Go to Implementation and Find References.

#### Code actions

- **Update docblock.** Brings an out-of-date docblock in line with the signature: adds, removes, and reorders `@param` tags, fixes contradicted types, and drops redundant `@return void`, keeping refinements and other tags.
- **Change visibility** of a method, property, constant, or promoted parameter.
- **`@throws` fixes.** Add missing or remove unnecessary `@throws` tags from PHPStan diagnostics, with imports and cleanup handled. The diagnostic clears immediately.

#### Type inference

- **`??` refinement.** If the left side can never be null, the result is just its type. Otherwise `null` is removed from the left side and combined with the right.
- **`@mixin Foo<T>` generics** are substituted into the mixin's members, including through inheritance.

#### Tooling and platform

- **Formatting.** Built-in PER-CS 2.0 formatting works out of the box. Projects with php-cs-fixer or PHP_CodeSniffer in `require-dev` use those instead (both can run in sequence). Configure under `[formatting]` in `.phpantom.toml`.
- **`analyze` command.** `phpantom_lsp analyze` reports PHPantom's diagnostics for a whole Composer project in a PHPStan-like table, optionally limited to a path. Supports `--severity` and `--no-colour`.
- **Classes in `.phar` archives** (such as `phpstan.phar`) are indexed, with no PHP runtime needed. Only uncompressed phars are supported. Reported by @calebdw.
- **PSR-0 autoloading** is supported.
- **Global config.** A `.phpantom.toml` in your config directory (typically `~/.config/phpantom_lsp/.phpantom.toml`) provides defaults that project configs override. Contributed by @calebdw.
- **Config schema.** A bundled JSON schema enables completion and validation of `.phpantom.toml` in supporting editors. Contributed by @calebdw.

### Changed

#### Completion and hover

- **More accurate hover.** Hover uses the same type resolution as completion, so all narrowing applies and only the type visible in the current branch is shown.
- **Cleaner completion labels.** Methods show parameter names and their return type (e.g. `setName($name): User`), properties and constants show their type, and the class detail line moved to the documentation panel.
- **Member completion is grouped by kind**: constants, then properties, then methods.
- **Better class name ranking.** Exact matches come first, then prefix matches, then substring matches, with imported and same-namespace classes first within each group.
- **Smarter `use` completion.** Same-namespace and already-imported classes are left out.
- **Deprecation uses the modern `tags` field.** Rendering is unchanged.
- **Import Class orders candidates** by the namespaces you already import.

#### Behaviour

- **Pull diagnostics.** Editors that support LSP 3.17 pull diagnostics only request them for visible files. Other editors keep the push model.
- **Version-aware stub types.** Built-in signatures match your project's PHP version, removing false positives from outdated types.
- **Leading backslashes no longer break cross-file resolution.**
- **Embedded stubs track upstream master**, picking up fixes and new PHP versions sooner, as PHPStan does.

### Fixed

#### Performance and stability

- **Faster `analyze`.** Single files are up to 5.8× faster and full projects of ~2 500 files up to 10× faster.
- **Faster unknown-member diagnostics** on large files, up to 7×.

#### Editing and navigation

- **Correct positions** in files containing emoji or other supplementary Unicode characters.
- **Parameter rename and references** cover the body and the `@param` tag, from either side. Document highlight is fixed too. Reported by @calebdw.
- **Class rename updates imports**, keeping aliases and adding one if the new name collides. Reported by @calebdw.
- **Trait alias go-to-definition** jumps to the trait method. Reported by @calebdw.
- **Find References no longer lists each match twice** on Windows. Reported by @eranif.
- **Enum cases can be renamed.** Reported by @calebdw.

#### Diagnostics

- **`$this`, `self::`, `static::`, and `parent::` inside traits** no longer report missing members.
- **Same-named variables in different methods** are resolved independently.
- **Namespaced constants** like `\PHPStan\PHP_VERSION_ID` are not reported as unknown classes.
- **Diagnostics on the same line are no longer merged.** When PHPantom and PHPStan report the same issue, the more precise one is kept.
- **More accurate checks.** Enums are checked for missing interface methods, scalar access through method chains is detected, and by-reference `@param` tags no longer report unknown classes.
- **Removed PHP functions and classes** (e.g. `mysql_tablename`, `each`) are hidden when your PHP version is newer.

#### Completion and hover

- **Hover on union members** shows every branch that declares the member, deduplicated when they share a declaring class.
- **Hover on inherited members** shows the declaring class.
- **No double parentheses** when completing a call that already has `()` after the cursor.
- **No double `$`** when completing a variable, in code or in a docblock. Reported by @Bleksak.
- **Namespace alias completion** (`OA\Re` with `use OpenApi\Attributes as OA`) suggests classes.
- **Catch completion** includes Throwable interfaces and abstract exceptions.
- **Traits are excluded** from type-hint and PHPDoc type completion.

#### Type inference

- **Constants.** Variables assigned from untyped constants get the type of the constant's value.
- **Reassigned parameters** use their new type afterwards.
- **Variables reassigned inside `foreach`** are visible after the loop.
- **Variable-to-variable assignments** (`$found = $pen`) carry the type.
- **Self-referencing assignments.** In `$request = new Foo(arg: $request->uuid)`, the inner `$request` uses its original type.
- **Variables inside anonymous classes** resolve.
- **Closure and arrow function scope** follows PHP's rules for variable completion.
- **Function return types from other files** resolve imported short names, as do parameter and `@throws` types.
- **Docblock types only override native types** when they are a compatible refinement.
- **PHPStan pseudo-types** like `non-positive-int`, `lowercase-string`, and `callable-object` are recognised. Reported by @Bleksak.
- **`?ClassName` and `Collection<Item>`** resolve everywhere.
- **Generics through transitive interfaces** are substituted at every level.
- **Templates inside array and object shapes** are substituted through `@extends`.
- **Narrowing distinguishes same-named classes** from different namespaces.
- **Guard clauses** no longer affect later `instanceof` checks on the same variable.
- **`instanceof self`, `static`, and `parent`** narrow in all contexts.
- **Narrowing inside `return` statements** works for `&&` chains and ternaries.
- **Inline array access on method returns** like `$c->items()[0]->getLabel()` resolves.
- **Array shape access.** `$data['name']` and chained `$result['items'][0]` give the right types.
- **Members of ternary and `??` expressions** like `($a ?: $b)->property` resolve.
- **Null-safe method calls** resolve their return type, including across files.
- **`(clone $var)->`** has the same type as `$var`.
- **`self::Active->value`** and similar chains resolve.
- **Inherited methods through deep stub chains** are found.
- **Interface constants through several parent interfaces** are found.
- **No crash on `$numbers['price'] = $numbers['price']->add(...)`.**

#### Laravel

- **`morphedByMany` relationships** produce virtual and `_count` properties.
- **Native property types** are considered when merging virtual properties, so they are not overridden by less specific ones.

## [0.5.0] - 2026-03-12

### Added

#### Diagnostics and code actions

- **Diagnostics.** Unknown classes, members, and functions are flagged. An opt-in unresolved member access diagnostic is available via `.phpantom.toml`.
- **Deprecation support.** `@deprecated` tags and `#[Deprecated]` attributes show in hover, completion (strikethrough), and diagnostics. A quick fix rewrites deprecated calls when a `replacement` template is available.
- **Implement missing methods.** Generates stubs for missing interface or abstract methods.

#### Editing and navigation

- **Find References.** Find every usage of a class, method, property, constant, function, or variable. Variables are scoped to their function or closure, and members to the class hierarchy. Reported by @dotdash.
- **Rename.** Rename variables, classes, methods, properties, functions, and constants across the workspace.
- **Document highlighting.** Highlights all occurrences of the symbol under the cursor, distinguishing reads and writes for variables.
- **Reverse go-to-implementation.** Jump from a concrete method to the interface or abstract declaration, and back.
- **Go to Type Definition.** Jump from a variable, property, or call to the class of its type. Union types give several locations.
- **Docblock navigation.** Go-to-definition and hover work on class names inside callable types and array/object shapes.
- **Go-to-definition from parameters and properties** jumps to the type hint's class.

#### Type inference

- **`@implements` generics.** `@implements Interface<ConcreteType>` substitutes types into the interface's members, and `foreach` over generic iterables resolves keys and values.
- **Interface template inheritance.** Implementing classes inherit templates, conditional return types, and assertions from their interfaces.
- **Function-level `@template` in generic return types** resolves from call arguments.
- **`@phpstan-assert` with `class-string<T>`** narrows to the passed class.
- **Property narrowing.** `if ($this->prop instanceof Foo)` narrows the property in branches and after guard clauses.
- **`&&` narrowing.** The right side of `&&` sees the left side's narrowing.
- **Compound negated guards.** `if (!$x instanceof A && !$x instanceof B) { return; }` narrows `$x` to `A|B`.
- **Closure scope isolation.** Outer variables are only offered inside a closure if captured with `use()`.
- **Pipe operator (PHP 8.5).** `$input |> trim(...) |> createDate(...)` resolves through the chain.
- **Array type inference.** Shape keys, element access, spreads, and push-style assignments resolve.
- **`new $classStringVar` and `$classStringVar::method()`** resolve.
- **Invoked closures** like `(fn(): Foo => ...)()` resolve to their return type.
- **PHP version-aware stubs.** The target PHP version is read from `composer.json` and built-in signatures are filtered to match.
- **`@param-closure-this`.** `$this` inside a closure uses the declared type. Reported by @calebdw.
- **By-reference parameter types.** A variable passed to a typed `&$var` parameter takes that type.
- **`iterator_to_array()`** resolves the element type from the iterator's generics.
- **Enum case properties.** `$case->name` and `$case->value` resolve.
- **Inline `@var` on promoted constructor properties** overrides the native type.

#### Tooling and platform

- **Project configuration.** `.phpantom.toml` sets the PHP version, diagnostic toggles, and indexing strategy. Run `phpantom --init` to create one.
- **Works without an optimised classmap.** PHPantom scans autoload directories itself when `composer dump-autoload -o` has not been run, and supports non-Composer projects by scanning all PHP files.
- **Monorepo support.** Subdirectories that are separate Composer projects are each handled fully.
- **Non-Composer functions and constants** support completion, go-to-definition, and resolution across files.
- **Indexing progress** is shown in the editor, per subproject in monorepos.
- **`--version` and `--help` flags.** Contributed by @calebdw.

### Changed

- **Resolution engine rewritten on the AST** for more accurate types and navigation.
- **Hover redesigned.** Short names with a `namespace` line, real default values, `@link` URLs, constructor signatures on `new`, template details, enum cases, trait members, origin indicators, and deprecation explanations.
- **Richer signature help.** Compact parameters with native types, per-parameter `@param` descriptions, defaults, and attribute support.
- **Faster resolution and lower memory usage.**
- **Parallel workspace indexing** across all CPU cores, respecting `.gitignore`.
- **Diagnostics in two phases.** Cheap diagnostics (unused imports, deprecation) appear immediately, and expensive ones follow.
- **Classmaps and scanning combined.** Stale Composer classmaps are supplemented by scanning automatically.
- **Automatic stub fetching.** The build downloads phpstorm-stubs when missing, so Composer is no longer needed to build PHPantom. Contributed by @calebdw.
- **Feature comparison table corrected.** Phactor capabilities updated in the README. Contributed by @dantleech.

### Fixed

#### Type inference

- **Cross-file inheritance from global-scope classes imported via `use`.**
- **Inherited `@method` and `@property` tags across files.**
- **Variable types resolve through ternary, elvis, null-coalesce, and match assignments.**
- **`@phpstan-type` aliases in foreach, `list()`, and key types.**
- **`__invoke()` return type resolution.** Works with chaining, foreach, and parenthesized invocations.
- **Enum `from()` and `tryFrom()` chaining.**
- **`static`/`self`/`$this` in method return types used as iterable expressions.**
- **Mixed `->` then `::` accessor chains.**
- **Inline `(new Foo)->method()` chaining.**
- **`?->` null-safe chain resolution.**
- **Array function resolution for `array_pop`, `array_filter`, `array_values`, `end`, `array_map`.**
- **Inline `@var` annotations no longer leak across scopes.**
- **Literal string conditional return types.**
- **Class constant and enum case assignment resolution.**

#### Narrowing and control flow

- **`instanceof` narrowing no longer widens specific types.**
- **Elseif chain narrowing and sequential assert narrowing.**
- **Double-negated `instanceof` narrowing.**

#### Diagnostics

- **Diagnostics refresh across open files when a class signature changes.**
- **False-positive unknown-class warnings on PHPStan type syntax.**
- **Inline array-element function calls resolve correctly in diagnostics.** `end($obj->items)->method()` no longer produces a false diagnostic.

#### Editing and navigation

- **Go-to-implementation no longer produces false positives across namespaces.**
- **Go-to-definition on trait `as` alias and `insteadof` declarations.** Reported by @calebdw.

#### Performance and stability

- **Self-referential array key assignments no longer crash.**

## [0.4.0] - 2026-03-01

### Added

- **Signature help.** Parameter hints in function/method calls with active parameter highlighting.
- **Hover.** Type, signature, and docblock in a Markdown popup for all symbol kinds.
- **Closure and callable inference.** Untyped closure parameters inferred from the callable signature. First-class callable syntax resolves return types.
- **Laravel Eloquent.** Relationships, scopes, Builder forwarding, factories, custom collections, casts, accessors, mutators, `$attributes`, and `$visible`.
- **Type narrowing.** `in_array()` with strict mode, early return guards, `instanceof` in ternaries and with interfaces.
- **Anonymous class support.** `$this->` resolves inside anonymous classes with full inheritance support.
- **Context-aware completions.** `extends`, `implements`, `use` inside class body, union member sorting, namespace segments, string literal suppression.
- **Additional resolution.** Multi-line chains, nested array keys, generator yield types, conditional return types with template substitution, switch/unset variable tracking.
- **Transitive interface go-to-implementation.**

### Fixed

- Visibility filtering, scope isolation, static call chains, `static` return type, trait resolution, mixin fluent chains, go-to-definition accuracy, import handling, UTF-8 boundaries, and parenthesized RHS expressions.

## [0.3.0] - 2026-02-21

### Added

- **Go-to-implementation.** Interface/abstract class to all concrete implementations.
- **Method-level `@template`.** Infers `T` from the call-site argument.
- **`@phpstan-type` / `@psalm-type` aliases** and `@phpstan-import-type`.
- **Array function type preservation.** `array_filter`, `array_map`, `array_pop`, `current`, etc.
- **Early return narrowing.** Guard clauses narrow types for subsequent code.
- **Callable variable invocation.** `$fn()->` resolves return types.
- **Additional resolution.** Spread operators, trait `insteadof`/`as`, chained assignments, destructuring, foreach on function returns, type hint completion, try-catch suggestions.

### Fixed

- PHPDoc type parsing and internal stability fixes.

## [0.2.0] - 2026-02-18

### Added

- **Generics.** Class-level `@template` with `@extends` substitution. Method-level `class-string<T>`. Generic trait substitution.
- **Array shapes and object shapes.** Key completion from literals, incremental assignments, destructuring, element access.
- **Foreach type resolution.** Generic iterables, array shapes, `Collection<User>`, `Generator<int, Item>`, `IteratorAggregate`.
- **Expression type inference.** Ternary, null-coalescing, and match expressions.
- **Additional completions.** Named arguments, variable name suggestions, standalone functions, `define()` constants, PHPDoc tags, deprecated members, promoted property types, property chaining, `require_once` discovery, go-to type definition.

### Fixed

- `@mixin` context for return types, global class imports, namespace resolution, and aliased class go-to-definition.

## [0.1.0] - 2026-02-16

Initial release.

### Added

- **Completion.** Methods, properties, and constants via `->`, `?->`, and `::` with visibility filtering.
- **Type resolution.** Inheritance merging, `self`/`static`/`parent`, union types, nullsafe chains.
- **PHPDoc support.** `@return`, `@property`, `@method`, `@mixin`, conditional return types, inline `@var`.
- **Type narrowing.** `instanceof`, `is_a()`, `@phpstan-assert`.
- **Enum support.** Case completion and `UnitEnum`/`BackedEnum` interface members.
- **Go-to-definition.** Classes, methods, properties, constants, functions, `new` expressions, variables.
- **Class name completion with auto-import.**
- **PSR-4 lazy loading and Composer classmap support.**
- **Embedded phpstorm-stubs.**
- **Zed editor extension.**

[Unreleased]: https://github.com/PHPantom-dev/phpantom_lsp/compare/1.1.0...HEAD
[1.1.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/1.0.0...1.1.0
[1.0.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.11.1...1.0.0
[0.11.1]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.11.0...0.11.1
[0.11.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.10.0...0.11.0
[0.10.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.9.0...0.10.0
[0.9.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.8.0...0.9.0
[0.8.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.7.0...0.8.0
[0.7.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.6.0...0.7.0
[0.6.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.5.0...0.6.0
[0.5.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.4.0...0.5.0
[0.4.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.3.0...0.4.0
[0.3.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.2.0...0.3.0
[0.2.0]: https://github.com/PHPantom-dev/phpantom_lsp/compare/0.1.0...0.2.0
[0.1.0]: https://github.com/PHPantom-dev/phpantom_lsp/commits/0.1.0

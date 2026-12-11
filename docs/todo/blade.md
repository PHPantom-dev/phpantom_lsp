# PHPantom — Blade

Known gaps and planned features in PHPantom's Laravel Blade template
support. For Eloquent model support see `laravel.md`. For the shipped
preprocessor pipeline and module layout see `ARCHITECTURE.md`.

The strategy, implemented in `src/blade/`: preprocess `.blade.php`
files (recognised by URI suffix, or by a `did_open` `languageId` of
`"blade"`) into valid virtual PHP, feed the virtual PHP through the
existing pipeline (parser, resolver, completion, definition), and map
response positions back to the original Blade file through a source
map. Every item below builds on that pipeline.

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier, with a dependent item placed after its
dependency.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## Out of scope (and why)

| Item | Reason |
|------|--------|
| Editor-side Blade language registration | The tree-sitter grammar, `.blade.php` file association, and `languageId: "blade"` wiring belong to editor extensions, not the server. Zed's official PHP extension (which absorbed PHPantom's plain-PHP wiring; this repo no longer bundles `zed-extension/`) will not grow Blade support — that registration belongs to a third-party Blade extension instead, which already exists (`zed-laravel-blade`, MIT, unaffiliated) and lists PHPantom as one of several selectable language servers alongside Intelephense, PhpTools, and Phpactor. On VS Code, Blade extensions already set `languageId` to `"blade"`, so PHPantom's integration needs to register for both `"php"` and `"blade"`. Neovim's `lspconfig` can be configured to send `.blade.php` files with the correct `languageId`. |
| Rendering or booting to resolve templates | Consistent with `laravel.md`: we never run PHP or boot a Laravel application. |

---

## Philosophy

- **No application booting.** Consistent with `laravel.md`. We
  never run PHP or boot a Laravel application.
- **Signatures over call-site scanning.** A template's variable types
  come from its declared contract: the Bladestan-compatible chain in
  `src/blade/signature.rs` — `@bladestan-signature` docblock, first
  docblock before template code, `@props`/`@aware`, Blade's own
  component scope, the backing component class, and the layouts the
  template `@extends`. The template declares what it expects; call
  sites are then *validated* against that contract
  (`src/blade/contract.rs` and `src/diagnostics/blade_call_site.rs`),
  exactly as a function signature works. Inferring types *from* call
  sites inverts the contract and produces "true for one caller" types,
  so it is not the foundation — the shipped call-site inference
  fallback for unannotated projects is layered strictly below every
  declared source. Projects running Bladestan (a PHPStan extension for
  Blade template analysis) get the full contract model in both the
  editor and CI from the same annotations.
- **Discovery is just directory walks.** Walking the configured view
  roots and the directories the component namespaces live in
  (`src/blade/discovery.rs`) is the full extent of external Blade file
  discovery. Paths are converted to view names and component names via
  string transforms. A namespace no PSR-4 mapping of the project's own
  `composer.json` covers (a vendor package that registered a component
  namespace) is read off the class index instead, since there is no
  directory to walk for it.
- **PSR-4 says where a namespace lives, not what a component is
  called.** A mapping resolves `App\View\Components` to the directory
  to walk, and once we know an FQN (e.g. `App\View\Components\Alert`)
  the existing `find_or_load_class` pipeline reads its source. The
  names themselves always come from the file paths.
- **Graceful degradation.** Unknown directives become comments. Failed
  component resolution produces comments. The user always gets partial
  completions rather than a broken file. The preprocessor must never
  produce invalid PHP.

---

## BL27. `@bladestan-component`

**Impact: Medium · Complexity: Medium**

A view that a class component renders under a name no convention leads to
(`Notice::render()` returning `view('notices.banner')`) declares the class
in its signature with `@bladestan-component \App\View\Components\Notice`.
Bladestan gives the view that component's scope: the class's public
properties and zero-argument methods, `$slot`, `$attributes` and
`$componentName`, or the Livewire scope for a Livewire class. PHPantom
does not read the tag, so every one of those reads is an undefined
variable. A tag naming a class that is neither kind of component is an
error. `tests/fixtures/bladestan/` marks the cases this covers with
`// SKIP: @bladestan-component is not read`.

## BL30. Mailable `Content` renders

**Impact: Low-Medium · Complexity: Low**

`new Content('emails.welcome', with: [...])` and
`new Content(view: '...', with: [...])` render a view the way `view()`
does, so the call site should be checked against the view's signature.
PHPantom reads `Mailable::markdown()` but not `Content`. Bladestan's
`view-call-site-mailable-content.php` is ported with the missing variable
marked `// SKIP`.

## BL28. A `$this` declared in a signature

**Impact: Low-Medium · Complexity: Low-Medium**

A Livewire view outside `livewire.*` can declare its component with
`@var \App\Livewire\Panel $this` in its signature. Bladestan then gives
the view the whole Livewire scope (`$this`, `$_instance`, `$__livewire`
and the public properties), and a `$this` naming any other class changes
nothing. PHPantom types none of it: `$this` has no type, and the
properties are undefined variables.

## BL29. A Livewire component registered under an alias

**Impact: Low-Medium · Complexity: Low-Medium**

`Livewire::component('cart.preview', AliasedWidget::class)` is read for
the `<livewire:cart.preview>` tag, but the view `livewire.cart.preview`
does not get `AliasedWidget`'s scope: `$this` is untyped and the public
properties are undefined variables. A view found by the class-namespace
convention gets its scope already.

## BL31. A signature type that does not parse

**Impact: Low · Complexity: Low**

A `@var` in a `@bladestan-signature` whose type does not parse (a type
copied out of a dump, such as
`LengthAwarePaginator<int, TModel (class \App\Foo, argument)>`) is read
as whatever part of it parses, without a word. Bladestan reports it, at
the call site, and goes on checking the rest of the signature.

## BL32. A child that widens its layout's type

**Impact: Low · Complexity: Low**

A child that declares `string|int $title` under a layout declaring
`string $title` is reported (`incompatible_blade_signature`), but its
merged contract keeps the child's `string|int`, so call sites may pass an
`int` the layout cannot take and the child's body reads `string|int`.
Bladestan keeps the layout's narrower type, which is what the template
can actually be rendered with.

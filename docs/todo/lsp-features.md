# PHPantom — LSP Features

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## F7. Evaluatable expression support (DAP integration)

**Impact: Low-Medium · Complexity: Low**

Tell debuggers (Xdebug via DAP) which expression sits under the cursor
during a debug session. Given a cursor position, the handler returns
the expression text and range that the debugger should evaluate in the
running PHP process.

LSP has no standard request for this. Phpactor uses a custom
`textDocument/xevaluatableExpression` (advertised as
`experimental.xevaluatableExpressionProvider`), which only its own
client calls. The choice is between a custom method that our VS Code
extension consumes, or the standard 3.17 `textDocument/inlineValue`
request (`InlineValueParams` and `inline_value_provider` are available). Decide that
before implementing.

### Supported expression kinds

- **Variables**: `$var` — return the variable name and its span.
- **Property access**: `$obj->prop`, `$this->prop` — return the full
  member access expression.
- **Array access**: `$arr[0]`, `$arr['key']` — return the full
  subscript expression including brackets.
- **Static property access**: `Foo::$bar` — return the full expression.
- **Parameters**: function/method parameters at declaration sites.

### Why this is cheap

The symbol map already identifies all of these constructs with precise
byte ranges. The handler is a thin layer: look up the `SymbolSpan` at
the cursor position, check that it's a variable, member access, or
subscript expression, and return the source text and range. No type
resolution needed.

### What this enables

When a user is debugging PHP with Xdebug and hovers over `$user->name`
in their editor, the editor asks the LSP "what expression is here?"
and forwards it to the debug adapter for evaluation. Without this
handler, the editor falls back to selecting the word under the cursor,
which gives `name` instead of `$user->name` — useless for the
debugger.

---

## F11. Windows code signing

| Field      | Value                    |
| ---------- | ------------------------ |
| **Impact** | Medium                   |
| **Complexity** | Medium               |

macOS release binaries are signed and notarized
(`.github/workflows/release.yml`), but the Windows packaging step signs
nothing, so SmartScreen flags the binary the VS Code extension
downloads. Add an Authenticode certificate (or Azure Trusted Signing)
and `signtool` to the release workflow.

---

## F12. IntelliJ / PHPStorm plugin

| Field      | Value                    |
| ---------- | ------------------------ |
| **Impact** | High                     |
| **Complexity** | Medium-High          |

Create an IntelliJ plugin that depends on
[LSP4IJ](https://plugins.jetbrains.com/plugin/23257-lsp4ij) and
bundles PHPantom. Publish it to the JetBrains Marketplace. Works in
all IntelliJ-based IDEs (PHPStorm, IntelliJ IDEA, WebStorm, etc.).

### Approach

Fork [clojure-lsp-intellij](https://github.com/clojure-lsp/clojure-lsp-intellij)
(MIT-licensed). It is a Kotlin/Gradle plugin that registers a
language server via lsp4ij's `com.redhat.devtools.lsp4ij.server`
extension point. Strip the Clojure-specific parts and replace them
with PHPantom:

- Register PHPantom as the language server in `plugin.xml`.
- Map the `PHP` language and file type via
  `com.redhat.devtools.lsp4ij.languageMapping`.
- Bundle or auto-download the PHPantom binary.
- Add a settings page for the binary path and any PHPantom-specific
  options.

### Scope

1. **`plugin.xml` registration.** Server definition, language
   mapping, file type mapping (`.php`, `.phtml`, `.inc`).
2. **Binary management.** Auto-download from GitHub Releases on
   first run, with a manual path override in settings.
3. **Settings UI.** Binary path, PHP version override, diagnostic
   toggles.
4. **JetBrains Marketplace listing.** Icon, description, plugin
   compatibility range (2024.2+, matching lsp4ij's requirement).
5. **CI.** GitHub Actions workflow using `gradlew buildPlugin` and
   `gradlew publishPlugin`.

### Why not use the built-in IntelliJ LSP API

IntelliJ's native LSP support (since 2023.2) is only available in
Ultimate editions and is still limited in capability. LSP4IJ is free,
works in all editions (including Community), and supports a broader
set of LSP features. Using lsp4ij also means the plugin works in
IntelliJ IDEA (for PHP projects opened there) and other JetBrains
IDEs, not just PHPStorm.

---

## F14. Helix upstream PR

| Field      | Value                    |
| ---------- | ------------------------ |
| **Impact** | Low-Medium               |
| **Complexity** | Low                  |

Submit a PR to the [Helix editor](https://github.com/helix-editor/helix)
adding `phpantom_lsp` as a language server option in the default
`languages.toml`.

### Change

Add a `phpantom` server definition and include it in the `php`
language entry (alongside `intelephense`):

```toml
[language-server.phpantom]
command = "phpantom_lsp"

# In the [[language]] entry for php, add "phpantom" to language-servers.
```

### Prerequisites

- Helix maintainers can point users at `brew install phpantom-lsp`
  (the formula is in homebrew-core).
- Helix maintainers may want a brief README section documenting the
  server and its feature set.

---

## F16. On-type `}` brace de-indent

**Impact: Low · Complexity: Low**

Extend the existing on-type formatting handler (currently triggered on
`\n` for docblock generation) to also trigger on `}`, automatically
de-indenting the closing brace to match its opening `{`.

### Behaviour

When the user types `}`:

1. From the `}` position, scan backward through the document text to
   find the matching `{` (tracking brace depth, skipping strings and
   comments).
2. Read the indentation of the line containing the matching `{`.
3. If the `}` line has more indentation than the `{` line, return a
   `TextEdit` that replaces the leading whitespace on the `}` line
   with the `{` line's indentation.

This is a pure text-based operation — no AST needed. Register `}` as
an additional `on_type_formatting_trigger_character` alongside the
existing `\n`.

---

## F22. Merge a namespace onto one that shares a class name

**Impact: Low-Medium · Complexity: Medium-High**

Renaming `App\Internal` to an `App\Support` that already exists now
merges: the files move into the existing directory one at a time
instead of the source directory being renamed on top of the
destination. Where the two namespaces declare the same class name
(`App\Internal\Helper` and `App\Support\Helper` both exist), the whole
rename is refused with a message naming the clash, because the merge
has no well-defined answer for that name — see
`namespace_merge_conflict` in `src/rename/namespace/layout.rs`.

Refusing is the safe answer, not the desirable one: a user merging
twenty files should not be blocked by one clash. What is missing is a
partial merge that moves everything except the clashing names and
leaves those behind *intact*. "Intact" is the hard part and the reason
this is deferred rather than done:

- The clashing class's file must keep its own `namespace` declaration,
  so that file's namespace-declaration edit has to be suppressed while
  its siblings' are kept. Today the namespace rename rewrites by
  string prefix over raw text with no per-class granularity.
- Every reference to the clashing FQN (`use App\Internal\Helper;`,
  `\App\Internal\Helper`, and unqualified `Helper` inside the old
  namespace) must be left pointing at the old name. Rewriting them is
  what makes a naive partial merge worse than a refusal: the reference
  silently resolves to the *other* class.
- A file holding both a clashing class and a non-clashing one cannot
  half-move, so it has to be reported as a clash too.
- The classes that do move out of the old namespace stop being
  namespace-siblings of the ones left behind, so the files left behind
  need `use` imports added for them — the same rule
  `build_class_move_edit` already applies for a single class move.

The refusal message should then list only the names that could not
move, and the response should still carry the edits for everything
that could.

**Where to look:** `src/rename/namespace/mod.rs`
(`build_namespace_prefix_rename_edit`), `src/rename/namespace/layout.rs`
(`namespace_merge_conflict`, `collect_merge_move_ops`),
`src/rename/class/mod.rs` (the import-adding rule to mirror).

---

## F23. Rename a class through its XML entity-escaped occurrences

**Impact: Low · Complexity: Medium**

Rename rewrites a class, controller action, or namespace in YAML and XML
files in the spelling each occurrence uses, doubled YAML backslashes
included (`collect_framework_name_edits` in `src/framework.rs`). An XML
attribute can also spell the separator as a character reference,
`App&#92;Handler&#92;Run`, and neither the resource scanner nor the
framework index decodes those, so such an occurrence is not found by
Find References and is left behind by a rename.

The scanners would need to decode `&#92;`/`&#x5C;` while tokenising,
record where each decoded character came from, and re-encode the
replacement the same way when the rename writes it back.

**Where to look:** `src/resource_navigation.rs` (`scan_symbols`,
`normalize_fqn`), `src/framework.rs` (`scan_class_like_tokens`,
`rewrite_framework_fqn_literal`).

---

## F24. Doctrine lenses miss attribute mappings and generic repositories

**Impact: Medium · Complexity: Medium**

```php
#[ORM\Entity(repositoryClass: AccountStore::class)]
class Account {}

/** @extends ServiceEntityRepository<Account> */
class AccountStore extends ServiceEntityRepository {}
```

The CodeLens that links a Doctrine entity and its repository finds the
pair through a YAML/XML mapping or the naming convention
(`App\Entity\User` and `App\Repository\UserRepository`). The modern
form above is not read in either direction. Doctrine ORM 3 dropped YAML
mappings, so `#[ORM\Entity(repositoryClass: ...)]` is how most projects
name a repository, and the repository's own
`@extends ServiceEntityRepository<Account>` (or the class it passes to
`parent::__construct()`) names its entity. A pair that breaks the naming
convention gets no lens.

The parser already records the attribute's repository, fully qualified,
in `ClassInfo::doctrine_repository`, which is what types
`getRepository()`. The entity-to-repository direction can read it, and
the repository-to-entity direction the first generic argument of its
`ServiceEntityRepository`/`EntityRepository` ancestor in
`extends_generics`.

**Where to look:** `src/framework.rs`
(`doctrine_repository_fqns_for_entity`,
`doctrine_entity_fqns_for_repository`), `src/parser/classes/class_likes.rs`
(`extract_class`), `src/parser/attributes.rs`.

---

## F25. Names a PHP configurator spells as strings

**Impact: Medium · Complexity: Medium**

```php
return static function (ContainerConfigurator $container): void {
    $container->services()->load('App\\Service\\', '../src/Service/');
};

return static function (RoutingConfigurator $routes): void {
    $routes->add('legacy', '/legacy')
        ->controller('App\\Controller\\DemoController::legacy');
};
```

The same names in `services.yaml` and `routes.yaml` take part in rename and
navigation: a namespace-prefix key follows a namespace rename, a
`resource:` path follows its directory, and a `Class::method` controller
string navigates and renames with the method. Written in a PHP
configurator they are plain strings. `load()`'s namespace prefix and
resource path, and a controller given as one `Class::method` string, need
reading from the AST where the receiver is confirmed as a configurator
(`TypedReceiverSite`), the way the container's service IDs are, and
feeding to the framework index the YAML occurrences are kept in. Sidux's
#398 did this by scanning the PHP text.

**Where to look:** `src/framework.rs` (`FrameworkReference`,
`collect_framework_name_edits`), `src/symfony/extraction/mod.rs`,
`src/symbol_map/typed_receiver.rs`.

---

## F27. Symfony route parameters

**Impact: Medium · Complexity: Medium**

Blocks full Symfony support: the README keeps Symfony marked as partial until this lands.

```php
#[Route('/post/{slug}', name: 'blog_post')]
public function show(string $slug): Response { … }

$this->generateUrl('blog_post', ['slug' => $post->getSlug()]);
```

```twig
{{ path('blog_post', {slug: post.slug}) }}
```

Route names complete and navigate, but the parameters a route's path
declares do not: the `slug` key above neither completes from `{slug}` nor
navigates to it. Laravel completes the keys of `route('name', [...])` from
the URI it keeps with each route name (`completion/laravel_route_params.rs`).
A parameter only means something under its route, so it does not fit a
`StringKey` span on its own: a key spelled as one global name would merge
every route's `id`. Yii's routes already keep their path beside their name
in the symbol map's `RouteSite` side table, and complete the keys of
`generate()` from it. Symfony's declarations need to fill the same table
(the attribute's path, the YAML `path:`, the XML `path` attribute, the
configurator's second argument, and the class-level prefix in front of a
method's path), and the parameter array of each `generateUrl()`,
`redirectToRoute()`, `generate()`, `path()`, and `url()` call read against
it.

**Where to look:** `src/symfony/extraction/mod.rs`
(`emit_symfony_route_spans`), `src/symfony/routes.rs`, and the Yii side
of the same design: `src/yii/extraction/routes.rs`, `src/yii/routes.rs`,
`src/yii/completion/route_params.rs`.

---

## F30. Symfony translations outside YAML, XLIFF, and the `trans` filter

**Impact: Low-Medium · Complexity: Medium**

Catalogues are read when they are YAML or XLIFF files under a
`translations/` directory, and keys are read from a translator's `trans()`,
`TranslatableMessage`, `t()`, and Twig's `trans` filter. These are missed:

- PHP catalogues (`translations/messages.en.php` returning an array). They
  are PHP, so they have to be read from the AST during symbol-map
  extraction, which does not know the file's path today. The array walk
  can share `array_file/mod.rs` (`for_each_entry`,
  `dotted_key`) with Laravel's `trans_keys.rs`.
- JSON, CSV, INI, and the other formats Symfony loads, and catalogue
  directories configured under `framework.translator.paths`.
- The catalogues installed bundles ship, so their keys neither complete
  nor navigate.
- Twig's `{% trans %}…{% endtrans %}` block and its `from 'domain'`
  clause.
- Keys in other domains by convention: validation constraint messages
  (`validators`) and form labels under a form's `translation_domain`.

An undeclared key is only reported in a domain whose every catalogue the
translator loads is read, and that no installed package ships, so each
catalogue read here lets more domains be judged. Where the translator loads
from is read from `framework.translator` in the YAML under
`config/packages/`; a configuration in PHP or XML that names the translator
leaves every domain unjudged.

**Where to look:** `src/symfony/translations.rs`,
`src/symfony/extraction/mod.rs` (`push_translatable_spans`).

---

## F31. Symfony Twig templates outside `templates/`

**Impact: Low-Medium · Complexity: Medium**

A template is known by its path under the project's `templates/`
directory, and a bundle override under `templates/bundles/AcmeBundle/` by
its `@Acme/` name as well. These are missed:

- the directories `config/packages/twig.yaml` adds or moves the default
  one to (`default_path:`, and `paths:` with or without a namespace);
- a project's own bundle's templates (`src/Resources/views/`, or a
  bundle's `templates/`);
- the templates installed bundles ship, both under their `@Twig`-style
  namespace and the ones registered without one, such as the form themes
  `twig-bridge` provides (`bootstrap_5_layout.html.twig`), so their names
  neither complete nor navigate.

A name under a namespace is never reported as unknown, but one in an
extra directory `paths:` adds without a namespace is, so reading
`twig.yaml` matters most.

**Where to look:** `src/twig/roots.rs` (`TwigRoots::discover`,
`TwigRoots::template_names`).

---

## F59. Send Twig, YAML, and XML documents to the server from Zed

**Impact: Medium · Complexity: Low**

The Zed extension sends the server nothing but PHP and Blade, so
everything PHPantom reads inside a Twig template or a YAML or XML file
(template names, route names, translation keys, service IDs, parameters,
configuration keys) never reaches a Zed user. Those files are still
indexed from disk, so the PHP side of each name works, but completion,
go-to-definition, references, and rename started from the file itself do
not. The server already answers only those requests in such a file, and
the VS Code extension sends them.

Joining those languages has to add to what the user already has, never
replace it: the file keeps its language, and the Twig, YAML, and XML
extensions keep serving it. Taking a file over (mapping `.html` to Twig
with Zed's `file_types`, say) trades the HTML, CSS, and JS support it had
for the one syntax PHPantom answers, and is not an option.

Open a pull request to `zed-extensions/php` that adds `Twig`, `YAML`,
and `XML` to `languages` under `[language_servers.phpantom]` in
`extension.toml`, with `language_ids` (`twig`, `yaml`, `xml`). Those
languages come from other extensions, so first confirm that Zed starts
the server for a language another extension defines, and check that
Zed does not offer PHPantom as the formatter of those files: the server
advertises formatting statically and answers nothing there, which Zed
may still treat as a formatter that applies. A YAML file in a project
without PHP should not start a server either.

**Where to look:** the Zed PHP extension's `extension.toml`; the VS Code
extension's `src/client.ts` for which requests a resource document is
registered for.

---

## F58. Configured Twig roots and namespaces

**Impact: Low-Medium · Complexity: Medium**

Twig roots are discovered from the names templates reference
(`src/twig/roots.rs`), which cannot find everything:

- **Namespaced names.** `{% include '@admin/menu.html' %}` names a root
  through a namespace the loader registers at runtime
  (`$loader->addPath($dir, 'admin')`), and the namespace says nothing
  about which directory it maps to.
- **Roots no template references into.** A directory whose templates
  are only ever rendered from PHP, and never extended or included by
  another template, is not discovered, so its names neither navigate nor
  count as known.

Where the loader's arguments are literals (`new FilesystemLoader(__DIR__
. '/views')`, `addPath('templates/admin', 'admin')`), read them
statically first. For the rest, add a `[twig]` section to
`.phpantom.toml`: `paths` (highest precedence first) and `namespaces`
(`admin = "templates/admin"`), merged with the discovered roots.

TwigStan's ported fixtures register `@EndToEnd` this way
(`tests/twigstan/twig-loader.php`), so every template they name through it
is unlinked from what loads it and unchecked.

**Where to look:** `src/config.rs`, `src/twig/roots.rs`
(`TwigRoots::discover`), `src/twig/mod.rs` (`TwigState`).

---

## F34. Template names a PHP wrapper builds

**Impact: Medium · Complexity: Medium-High**

```php
public function render(string $template = 'index', array $data = []): string
{
    return $this->twig->render($template . '.html', $data);
}

app(RenderService::class)->render('product', $data);
```

Applications and frameworks rarely call Twig with a literal: they pass a
short name to a wrapper that adds the extension (or a theme directory)
and renders it. The literal at the call site names a template, but
nothing says so. The wrapper's parameter needs marking as a template
name, together with how the wrapper completes it (the suffix it appends,
the directory it prepends). That could be a docblock type in the spirit
of Laravel's `view-string`, or a `.phpantom.toml` entry for wrappers a
project does not own (OpenCart's `Loader::view()`).

A name built around a variable at the render itself is the same gap
from the other side. The official Symfony demo renders
`'blog/index.'.$_format.'.twig'`, with `$_format` limited to `html` and
`xml` by the route, so `blog/index.html.twig` and `blog/index.xml.twig`
get no render context: their `paginator` and `tagName` read as "not
passed by any render", and the PhpStorm Symfony plugin misses them too.
The literal parts already narrow it to the templates that fit
`blog/index.*.twig`; the route's `_format` requirement narrows it to the
exact two. TwigStan's ported `RenderPoints` fixtures render
`self::class . '.html.twig'`, a name built from the class's own name, so
the template it names gets no context from that render either.

**Where to look:** `src/symbol_map/extraction/receiver_sites.rs`
(`receiver_method`), how `view-string` parameters are read for
Laravel views. TwigStan's context collectors (the ones that find
`render()` calls and `#[Template]` returns) show which call shapes it
recognises as rendering a template.

---

## F90. Types of Twig expressions

**Impact: Low-Medium · Complexity: Medium-High**

```twig
{{ user.lastPurchaseAt.format('Y-m-d') }}
{{ names|join(', ') }}
{% set theme = dark ? 'dark' : 'light' %}
```

A template variable hovers with its type, but nothing else in a template
has one: an attribute hovers with the member it reads, a filter or
function with its PHP signature, and a subscript (`titles[0]`), a literal,
a test (`form is rootform`), or a whole expression with nothing. A
variable set to anything but a literal or an attribute chain (the ternary
above) has no type either. Type an expression the way PHP types the
code Twig compiles it to: an attribute by the property or method
`getAttribute()` reaches, a filter or function by the return type of the
callable behind it, with the template's arguments in place of its
parameters. Hovering any part of an expression could then show the type
up to that point.

TwigStan's ported fixtures (`tests/fixtures/twigstan/`) assert the types
of filters, functions, attributes, and subscripts throughout; their SKIPs
say "an expression other than a variable has no type to hover".

The parameters of an arrow function passed to a filter are not typed
either: in `users|filter(u => u.active)`, `u` should be the element type
of `users`, and the same goes for `|map`, `|reduce`, `|sort` and `|find`
(and the key, when the arrow takes two parameters). TwigStan gives these
filters generic signatures in its `stubs/Twig/CoreExtension.stub`
(commit c0b3aed). Its fixture for them, `tests/EndToEnd/LevelMax/arrow.twig`,
asserts no types, so nothing ported carries this gap.

**Where to look:** `src/twig/types.rs`, `src/twig/variables.rs`, and
TwigStan's `src/Twig/` (how it compiles an expression to the PHP it types).

---

## F91. Twig variable types that follow the template

**Impact: Low-Medium · Complexity: Medium**

```twig
{% set name = 'Ruud' %}         {# string, where TwigStan says 'Ruud' #}
{% if name is defined and name is not null %}
    {{ name }}                  {# still string|null #}
{% endif %}
```

A variable a template sets is typed by its value, wherever it is read.
The template's order and branches do not count:

- a literal is typed by its general type (`string`, `bool`, `int`), not
  the literal;
- a test in an `if` (`is defined`, `is null`, `is not empty`) does not
  narrow the variable inside it;
- a `set` further down the template types the variable before it runs,
  and one inside a block types it after the block too, where it does not
  exist;
- a block rendered from several places (`{{ block('main') }}`) is not
  typed by the sets before each of them;
- a `types` tag declares its variables on the lines above it as well.

TwigStan's ported fixtures cover each of these.

**Where to look:** `src/twig/variables.rs` (`Definition::visible_at`,
`resolve_twig_variable`), `src/twig/types.rs`.

---

## F92. Symfony's own context in templates

**Impact: Low-Medium · Complexity: Medium**

```php
return $this->render('register.html.twig', ['form' => $form]);
```

Symfony hands a template some values other than as they were passed or
declared, and PHPantom does not follow it:

- a form passed to `AbstractController::render()` reaches the template
  as its `FormView` (`createView()`), so `form` is typed as the
  `FormInterface` the controller holds;
- a form theme's blocks (`{% form_theme form _self %}`) are rendered with
  the form view's variables (`id`, `disabled`, `row_attr`, `expanded`),
  which they do not receive;
- `app.user` is typed by `AppVariable::getUser()` rather than by the user
  class of the firewall the rendering route is behind (and as never null
  behind `#[IsGranted]`), and `app.request` as possibly null even when
  only a route renders the template.

**Where to look:** `src/symbol_map/extraction/twig_context.rs`,
`src/twig/types.rs`, and TwigStan's context collectors and its
`AppUser` tests.

---

## F93. Report the errors TwigStan finds in templates

**Impact: Low-Medium · Complexity: Medium-High**

```twig
{{ user.doesNotExist }}      {# not reported #}
{{ titles[3] }}              {# titles has two entries, not reported #}
{{ nmae }}                   {# not passed by any render, not reported #}
```

A Twig template is judged only for the template, route, translation,
filter, and function names it holds. TwigStan reports these as well:

- a variable no render passes and nothing sets, or one that might not
  exist;
- an attribute the value does not have, or may not have (on a nullable
  value), and an offset an array shape does not have;
- the arguments of a method an attribute calls, and of a filter or
  function, checked against their parameters;
- a template Twig cannot compile (an unclosed tag, a block or macro
  argument defined twice, a function missing a required argument);
- a template name that leaves the loader's directories (`../outside.twig`).

Most need F90's expression types. TwigStan also reports a `dump()` call,
a deprecated filter or a macro defined twice, printing a value Twig
cannot print, and a condition that is always false. These are
checker-level and better left to TwigStan itself unless someone asks for
them.

**Where to look:** `src/diagnostics/collect.rs`
(`collect_template_diagnostics`), `src/twig/variables.rs`.

---

## F62. Check Symfony logout route names

**Impact: Low · Complexity: Low-Medium**

```php
$this->generateUrl('_logout_mian');   // typo of _logout_main, not reported
```

Importing `security.route_loader.logout` leaves every name with the
`_logout_` prefix open (`symfony/route_world.rs`), so a misspelled
firewall passes. Symfony defines `_logout_<firewall>` for each firewall
whose `security.yaml` entry configures `logout`. When the security
configuration is readable, declare exactly those names, so they
navigate to the firewall's `logout` setting and anything else with the
prefix is reported.

---

## F63. Check container parameters outside `app.*`

**Impact: Low-Medium · Complexity: Medium**

```yaml
parameters:
    mailer.from: 'noreply@example.com'
```

```php
$this->getParameter('mailer.form');   // typo, not reported
```

Unknown-parameter diagnostics judge only the `app.*` family. A name
outside it goes unchecked even when the project defines its whole
family (`mailer.*` above) or every bundle extension that could set it
has been read. Judge a family once every source that could add to it
is readable. A computed `setParameter()` name already declares the
family its literal start names as a pattern (`mailer.*`) that leaves it
open; an extension whose `load()` cannot be read has to do the same.

---

## F64. Report unknown parameters in YAML and XML configuration

**Impact: Low-Medium · Complexity: Low-Medium**

```yaml
services:
    App\Mailer:
        arguments: ['%mailer.form%']   # not reported
```

A `%param%` placeholder in `config/` names a container parameter just
as `getParameter()` does, and it navigates, but configuration files
are never diagnosed (`diagnostics/collect.rs` skips resource files other
than Twig templates). Run the same unknown-parameter check over the
placeholders in the YAML and XML files the container reads.

---

## F65. Check interpolated and listed Twig names

**Impact: Low · Complexity: Medium**

```twig
{{ path("shop_#{kind}") }}
{% include "cards/#{type}.html.twig" %}
{% include ['cards/featured.html.twig', 'cards/default.html.twig'] %}
```

An interpolated route or template name is skipped entirely
(`symfony/routes.rs`, `twig/templates.rs`), and every element of a
template list is treated as optional. Match an interpolated name as a
pattern (literal prefix and suffix) and report it when no declared
route or template fits, and report a list only when none of its
templates exist, since Twig renders the first one that does.

---

## F66. Report Twig template diagnostics from `analyze`

**Impact: Low-Medium · Complexity: Low-Medium**

The editor reports unknown routes, templates and translation keys in
`.twig` files (`collect_template_diagnostics`, called from
`diagnostics/delivery.rs`), but `phpantom_lsp analyze` only diagnoses
PHP files, so a CI run never sees a broken name in a template. Collect
template diagnostics for every Twig template in the project during
`analyze`, with the same vendor exclusion as PHP files.

---

## F38. Twig components

**Impact: Low-Medium · Complexity: Medium-High**

```twig
<twig:Alert type="success" message="Saved" />
{{ component('Alert', {type: 'success'}) }}
```

With `symfony/ux-twig-component`, a `<twig:Name>` tag or `component()`
call names a component class (`#[AsTwigComponent]`) and its template,
and its attributes name the class's public properties. None of it
completes or navigates. It is the counterpart of Blade's `<x-…>`
components, so check what `blade/component_tags/` and `blade/discovery.rs`
can share before writing a second implementation.

A component's template has no context either: its class's public
properties and `#[ExposeInTemplate]` members, `this`, and `attributes` are
"not passed by any render", which TwigStan's ported `TwigComponents`
fixtures check.

**Where to look:** `src/blade/component_tags/`, `src/blade/discovery.rs`,
`src/twig/templates.rs`.

---

## F39. Report unknown Symfony configuration keys

**Impact: Medium · Complexity: Medium-High**

```yaml
# config/packages/acme_demo.yaml
acme_demo:
    mailer:
        dns: smtp://localhost # a typo of dsn
```

A key the project's own `TreeBuilder` schema declares completes and
navigates, but one it does not declare is not reported. Judging needs the
schema's open nodes, which the walk does not record today: a
`variableNode()` and a prototyped node take any key, `ignoreExtraKeys()`
lets an array node take any, `canBeEnabled()` and `canBeDisabled()` add an
`enabled` key no string names, and `fixXmlConfig()` lets the YAML spell a
key in its plural. A key is only worth judging under a root a project
schema declares, and only once its parent is a closed array node the schema
fully describes. Diagnostics are not run on YAML files yet either: only a
Twig template's names are judged outside PHP (see
`Backend::collect_template_diagnostics`).

**Where to look:** `src/symfony/config_tree.rs` (`tree_builder_keys`),
`src/diagnostics/laravel_string_keys.rs` (`CheckedStringKind::of`).

---

## F40. Symfony configuration schemas the `TreeBuilder` walk misses

**Impact: Low-Medium · Complexity: Medium**

Keys are declared by a chain of node builders in a
`getConfigTreeBuilder()`, and read from YAML under `config/packages/`.
These are missed:

- the keys under a prototyped node (a map of named entries), whose path
  holds a name the configuration chooses;
- a bundle's schema in `AbstractBundle::configure(DefinitionConfigurator
  $definition)`, whose root is the bundle's extension alias;
- nodes a helper method builds and `append()` adds, and node definitions
  held in a variable between statements;
- installed bundles' schemas (`framework`, `doctrine`, `twig`), so their
  keys neither complete nor navigate;
- configuration written in PHP (`config/packages/*.php`) or XML.

**Where to look:** `src/symfony/config_tree.rs`, and PHPStan's Symfony
extension (`Type/Symfony/Config/`), which tracks the same parent each
builder's `end()` returns.

---

## F41. Symfony forms and validation beyond a form type's own data class

**Impact: Low-Medium · Complexity: Medium**

A form field navigates to the property of the `data_class` its form type's
`configureOptions()` sets, and a validation mapping's `properties:` to the
class's properties. These are missed:

- a `data_class` a parent form type sets, or one passed to `createForm()`
  in its options;
- a field the property accessor reaches through a getter, an isser, or a
  hasser rather than a property, which navigates nowhere;
- the fields of a child builder, `$builder->get('address')->add('street')`,
  which belong to the child's data class;
- a validation mapping's `getters:`, which name the `get`, `is`, or `has`
  method they read by its property-like name;
- in YAML, the constraints another constraint's options hold (`All`,
  `Sequentially`, `AtLeastOneOf`), and constraints under a `namespaces:`
  alias.

**Where to look:** `src/symfony/forms.rs`, `src/symfony/validation.rs`.

---

## F42. Symfony console arguments and options

**Impact: Medium · Complexity: Medium**

```php
protected function configure(): void
{
    $this->addArgument('name', InputArgument::REQUIRED)
        ->addOption('dry-run', null, InputOption::VALUE_NONE);
}

protected function execute(InputInterface $input, OutputInterface $output): int
{
    $input->getArgument('nmae');   // a typo, not reported
    $input->getOption('dry-run');  // mixed, should be bool
}
```

A command declares its arguments and options in `configure()`, or as the
`#[Argument]` and `#[Option]` parameters of an invokable command's
`__invoke()`. The names `getArgument()`, `getOption()`, `hasArgument()`,
and `hasOption()` take neither complete nor navigate, an undefined one is
not reported, and the value is `mixed` where the declaration settles it:
`bool` for `VALUE_NONE`, an array for `IS_ARRAY`, and nullable unless the
argument is required or the option has a default. PHPStan's Symfony
extension does all of this from a booted console application; the command's
own source carries it. It also checks a default value against its mode.

This is Laravel's Artisan signature support over again (`CommandOwnParam`
spans), so share the span kinds and the completion with it rather than
building a second set.

The extension's fixtures are `tests/phpstan_symfony/data/Example*Command.php`
for the types and the `tests/fixtures/phpstan_symfony/` fixtures on
`rules/Symfony/ExampleCommand.php` for the checks.

**Where to look:** `src/symbol_map/` (`CommandOwnParam`),
`src/virtual_members/laravel/` (the Artisan signature parsing), and
PHPStan's Symfony extension (`Rules/Symfony/Undefined*Rule`,
`Rules/Symfony/Invalid*DefaultValueRule`,
`Type/Symfony/InputInterface*Extension`).

---

## F45. Symfony events named by their class or a constant

**Impact: Medium · Complexity: Medium**

```php
$dispatcher->dispatch(new OrderPlaced($order));   // which listeners?
$dispatcher->dispatch($event, KernelEvents::REQUEST);

#[AsEventListener]
public function onOrderPlaced(OrderPlaced $event): void {}

public static function getSubscribedEvents(): array
{
    return [OrderPlaced::class => 'onOrderPlaced'];
}
```

An event name written as a string navigates between its dispatchers and
its listeners, and so does a subscription keyed by a constant that holds
one (`KernelEvents::REQUEST`). Many events are named another way: an
event dispatched without a name is named by its class, an
`#[AsEventListener]` without an `event:` subscribes to the class its
method's first parameter is typed with, and a subscriber's map may be
keyed by `OrderPlaced::class`. None of these, nor a `dispatch()` that
names its event by a constant, link a dispatch to its listeners.
Symfony's own language server shows a CodeLens over an event class
listing its listeners, and one over a listener listing its events, the
way the Messenger lenses link a message and its handlers.

Only the event names a project's own subscribers and listeners declare
complete: the framework's events (`kernel.request`, `console.command`,
`security.interactive_login`) are declared by the installed bundles'
subscribers, which are not read.

**Where to look:** `src/symfony/extraction/mod.rs`
(`emit_symfony_listener_spans`), `src/symfony/messenger.rs` (the handler
side table to mirror), and `references/symfony-language-tools`
(`docs/features/events.rst`).

---

## F77. Symfony listener methods chosen by convention

**Impact: Low-Medium · Complexity: Low-Medium**

When no listener method is written, Symfony tries `on` followed by the
camel-cased event name and then `__invoke()`. Track the method Symfony
chooses so its registration counts as a use. Report a missing listener
method, including an explicit method on a YAML or XML tag.

---

## F78. Symfony named arguments and bindings in XML service files

**Impact: Low · Complexity: Low-Medium**

In YAML, a named argument (`$inner:` under `arguments:`) and a default
binding (`$queryBus:` under `_defaults: bind:`) lead to the constructor
or factory parameter they fill, and Find References on that parameter
lists them. The XML spellings, `<argument key="$inner">` and
`<bind key="$queryBus">` under `<defaults>`, do neither. A binding there
reaches every service the file configures, including the classes a
`<prototype namespace="…" resource="…">` loads.

**Where to look:** `src/symfony/service_calls.rs` (`xml_call_sites`) and
`src/symfony/service_arguments.rs` (the targets the YAML scan builds).

---

## F47. Symfony Messenger transports

**Impact: Low-Medium · Complexity: Medium**

```yaml
framework:
    messenger:
        failure_transport: failed
        transports:
            async: '%env(MESSENGER_TRANSPORT_DSN)%'
            failed: 'doctrine://default?queue_name=failed'
        routing:
            App\Message\SendWelcomeEmail: async
```

A bus name navigates, completes, and is reported when nothing declares
it. A transport name does none of this, in `routing`, `failure_transport`,
a transport's own `failure_transport`, `#[AsMessageHandler(fromTransport:
…)]`, and `#[AsMessage(transport: …)]`. A transport, like a bus, is only
ever declared by the application's Messenger configuration, so an unknown
one can be reported the same way.

Two smaller gaps sit beside it. A bus declared in a PHP configuration file
(`$framework->messenger()->bus('command.bus')`) is not read, so a project
that configures Messenger in PHP gets no bus names at all. And a handler
whose `handles:` names a message its method's parameter cannot accept is
not reported.

**Where to look:** `src/symfony/messenger.rs`, and
`references/symfony-language-tools` (`docs/features/messenger.rst`).

---

## F49. Symfony security names

**Impact: Low-Medium · Complexity: Medium**

The firewalls and user providers `security.yaml` declares, the provider a
firewall names, and the roles `#[IsGranted]`, `denyAccessUnlessGranted()`,
`isGranted()`, and Twig's `is_granted()` check neither complete nor
navigate. Firewalls and providers are declared only by the application's
security configuration, so an unknown one can be reported. Roles cannot
be: an application can grant any role from code. They can still complete
and navigate from the `role_hierarchy` and `access_control` that name
them.

**Where to look:** `src/symfony/`, and `references/symfony-language-tools`
(`docs/features/security.rst`).

---

## F51. Class names in Twig's `constant()` and `enum()`

**Impact: Low · Complexity: Low-Medium**

```twig
{% if user.status == constant('App\\Entity\\User::ACTIVE') %}
{% for case in enum_cases('App\\Enum\\Status') %}
```

The class, constant, and enum case Twig's `constant()`, `enum()`, and
`enum_cases()` name as strings neither complete nor navigate. They are
ordinary class and member references once read, the same spans the
resource maps record for a `Class::member` in YAML.

**Where to look:** `src/twig/templates.rs`, `src/resource_navigation.rs`
(`scan_symbols`), and `references/symfony-language-tools`
(`docs/features/twig-constants-enums.rst`).

---

## F52. Asset paths in Twig

**Impact: Low · Complexity: Low-Medium**

The path a Twig `asset('images/logo.png')` names, and the entrypoint an
`importmap('app')` names, neither complete nor navigate to the file under
`public/` (or the AssetMapper's `assets/`), and a missing file is not
reported. Laravel's `asset()` has the same gap (see `laravel.md`), so the
two should share the path completion.

**Where to look:** `src/twig/templates.rs`, and
`references/symfony-language-tools` (`docs/features/assets.rst`).

---

## F53. Stimulus controllers in Twig

**Impact: Low · Complexity: Medium**

A Twig template names a Stimulus controller in `data-controller`, its
actions in `data-action`, and its targets in `data-*-target`, or through
`stimulus_controller()`, `stimulus_action()`, and `stimulus_target()`. The
controller is a JavaScript file under `assets/controllers/`
(`hello_controller.js` for `hello`). None of these navigate or complete.
It is the one Symfony integration whose declarations are not PHP, YAML,
or XML, so it needs a scan of the controller files' class members.

**Where to look:** `references/symfony-language-tools`
(`docs/features/stimulus.rst`).

---

## F55. Symfony ExpressionLanguage strings

**Impact: Low · Complexity: Medium-High**

```php
#[IsGranted(new Expression('is_granted("ROLE_ADMIN") or user.isOwner(subject)'))]
#[Route('/admin', condition: "request.headers.get('X-Admin') == '1'")]
```

An ExpressionLanguage string is a small language of its own, with
variables Symfony binds per site: `user`, `subject`, `token`, and
`request` in a security expression, `context` and `request` in a route
condition, the service container's functions in `@=` service
arguments. The member chains in it (`user.isOwner(subject)`) neither
navigate nor get checked.

The built-in sites bind fixed variables, so they can work without
configuration: parse the expression, give each variable its class, and
hand the member chains to the shared type engine. A per-project rule
language for custom attributes was proposed and declined, since it does
nothing for a project until someone writes its rules.

**Where to look:** `src/symfony/extraction/mod.rs`, and Symfony's
`ExpressionLanguage` component (`Lexer`, `Parser`) for the grammar.

---

## F56. Live components

**Impact: Low-Medium · Complexity: Medium-High**

```php
#[AsLiveComponent]
final class SearchBox
{
    use DefaultActionTrait;

    #[LiveProp(writable: true)]
    public string $query = '';

    #[LiveAction]
    public function clear(): void { … }
}
```

```twig
<input data-model="query">
<button data-action="live#action" data-live-action-param="clear">Clear</button>
```

With `symfony/ux-live-component`, a component's template names its class's
`#[LiveProp]` properties in `data-model` (and `data-model="on(change)|query"`),
and its `#[LiveAction]` methods in `data-live-action-param`. None of these
complete, navigate, or show up in the property's or method's references and
renames, and a name the class does not declare is not reported. Only a
writable prop can be bound by `data-model`, and only a `#[LiveAction]`
method can be called, so completion should offer just those. The template
also sees the component's public properties and methods as `this.…` and
bare variables, typed by the class. Builds on F38's
link between a component class and its template.

**Where to look:** `src/twig/templates.rs`, `src/blade/component_tags/`
(the Livewire `wire:model` handling is the closest counterpart).

---

## F57. "Add translation" quick fix for an undeclared Symfony key

**Impact: Medium · Complexity: Medium**

```php
$translator->trans('checkout.confirm'); // not in any catalogue
```

Laravel offers to add a missing translation to each locale's language file
(`insert_translation_key.rs`). Symfony keys get no such fix. For an
`invalid_symfony_translation` diagnostic, offer one action per catalogue of the key's
domain (`messages.en.yaml`, `messages.da.xlf`, …) that inserts the key with
an empty or source-text value: nested under its dotted parents in YAML,
or flat when the file already spells its keys flat, and as a new
`<trans-unit>` (XLIFF 1.2) or `<unit>` (XLIFF 2) with a fresh id in XLIFF.
When the domain has no catalogue yet, offer to create
`translations/<domain>.<default_locale>.yaml`.

**Where to look:** `src/code_actions/insert_translation_key.rs`,
`src/symfony/translations.rs` (`catalogue_spans`, `scan_yaml`,
`scan_xliff`).

---

## F70. A label at a call of a closure value binds nothing

**Impact: Low · Complexity: Medium**

```php
$render = function (string $field): string { return $field; };
$render(field: 'x');
```

A named-argument label navigates, highlights, and renames with the parameter
it fills by resolving the call's callee to the parameter's declaration token.
A call through a closure literal, a variable holding one, or a
`callable`-typed parameter resolves to a type, not to a declaration, so its
labels have no go-to-definition, no references, and no rename. For a variable
assigned the closure, the closure's own parameters have tokens in the file,
so binding through the callable's type to that parameter is what is missing.
The forward walker already carries a closure's parameter types this way.

**Where to look:** `src/type_engine/call_resolution/named_arguments.rs`
(`resolve_named_argument`), `src/type_engine/call_resolution/callable_target.rs`
(`callable_type_as_target`).

---

## F71. Hover on a parameter at its declaration

**Impact: Low · Complexity: Low**

Hovering a function's or method's own parameter where it is declared shows
nothing, though the engine has its type there.  A named-argument label is
covered (it hovers the property the parameter promotes, or the parameter
itself), but only from what the declaration carries, so `#[\NoDiscard]`'s
reason and a template type substituted at the call are still missing on both
spellings.

**Where to look:** `src/hover/mod.rs` (`hover_from_symbol`, which has no
parameter arm, and `parameter_hover_body`, which spells the label's hover
from the declared parameter), `src/hover/variable.rs`.

---

## F72. A baseline for `analyze`

**Impact: Medium-High · Complexity: Low-Medium**

A project with existing findings can't turn `phpantom_lsp analyze` on in
CI: it exits `1` until every finding is fixed or silenced one by one in
`[[diagnostics.ignore]]`. PHPStan, Psalm and Tusk PHP all solve this with
a baseline file, written once, after which a run reports only findings
the file doesn't list.

Add `--generate-baseline[=FILE]` and `--baseline FILE`, plus a
`[diagnostics] baseline` key in `.phpantom.toml` so the editor can hide
baselined findings too. Key each entry by the file's path relative to the
project root, the diagnostic code and the message, never by line, so it
survives code moving around it, and store a count per key the way
PHPStan does: without it, a third copy of a message a file already has
twice slips through. Sort the file so a regenerated baseline diffs
cleanly. At the end of a run, say how many baselined findings were not
found, so a stale baseline gets noticed and regenerated.

**Where to look:** `src/analyse/stages.rs` (where the exit code is
decided), `src/analyse/output.rs`, `src/diagnostics/ignore_rules.rs` (the
existing config-driven suppression, which the baseline filter should run
beside).

---

## F73. An MCP server for agents without LSP support

**Impact: Low-Medium · Complexity: Medium**

Claude Code already gets PHPantom's index through the
`PHPantom-dev/phpantom_claude` plugin, which runs the language server
and puts the `analyze`, `fix` and `move` commands on its path. Agents that
cannot host a language server (Codex CLI, Gemini CLI, and others that
speak MCP) get none of it and fall back to grep.

Add `phpantom_lsp mcp`, serving MCP over stdio from the same `Backend`
the language server builds, with tools for what an agent asks most:
find a symbol by name, its definition and signature, its references,
the type of an expression at a position, and the diagnostics for a file
or the project. Add project-level questions no LSP request covers, which
help Claude Code users too: the routes, a model's columns and relations,
the config keys, and the views. Keep the tools to facts the index
already holds, with no database or application boot. Tusk PHP's
`internal/mcpserver/` and `docs/ai-agents.md` show one tool set; leave
out its live-database tools.

---

## F74. Hover does not show a declaration's attributes

**Impact: Low · Complexity: Low**

Hovering a method or function shows its signature and docblock but none of
its attributes, so `#[\NoDiscard]` and the project's own attributes
(`#[Marker] public function go()`) are invisible there. `#[\Override]` and
`#[\Deprecated]` already surface as the "overrides" and "deprecated"
lines, so they need nothing more.

Show the attribute list above the declaration in the hover's code block,
spelled as written, for classes, functions, methods, properties, constants
and enum cases. The cases are in `tests/fixtures/tusk/php_8_0/` and
`tests/fixtures/tusk/php_8_5/`, marked `// ignore:`.

**Where to look:** `src/hover/member.rs`, `src/hover/function.rs`; the
parser would have to keep the attribute text on `MethodInfo`,
`FunctionInfo` and the rest.

---

## F76. PHP 8.6 parameter doc comments are not read

**Impact: Low · Complexity: Low-Medium**

PHP 8.6 lets a parameter carry its own doc comment:

```php
function handle(
    /** The request ID. */
    string $id,
    /** @var Logger */
    $log,
): void {}
```

Hovering `$id` should show the description, and an `@var` there should type
an untyped parameter. Today both are ignored.

**Where to look:** the parameter parser in `src/parser/`, and
`src/hover/variable.rs`. The cases are in `tests/fixtures/tusk/php_8_6/`,
marked `// ignore:`.

## F80. A harness that backs the README's comparison table

**Impact: Medium · Complexity: Medium-High**

The README compares PHPantom with other PHP language servers on
features (the ✅/🚧/❌ table) and on performance (time to ready, RAM, CPU
time, disk cache). Both halves are measured by hand today, so they can't
be re-run when a competitor ships a release, and a reader has no way to
check them. Build a harness that drives any stdio language server
through the same editor-shaped session and produces both halves of the
table from a run.

**Questions come from the example projects.** `examples/php/` and the
framework playgrounds already mark what each feature should do at each
"Try:" site. Turn those into cases: a caret (an anchor string plus an
offset, so edits above it don't move it), the request (hover,
definition, completion, references, signature help, rename, code
actions, diagnostics, inlay hints, …), and a loose expectation (expected
names in a completion list, a target file and declaration line, a
substring of the hover, a diagnostic on a line). A feature row in the
README is then the share of its cases a server passes, and the row's
symbol follows from a threshold, so the table is generated rather than
written. A case a server doesn't advertise is "not available", not a
failure.

**Performance comes from the same sessions.** Time to ready measured as
the first correct answer to a cross-file question (servers signal "done
indexing" differently or not at all), RSS of the server and its children
sampled over the run, total CPU time, request latency after readiness,
and disk cache size. A cold-cache run and a run on the server's own
cache from an earlier session give the "(from cache)" figure.

**Prior art to take from, not to replicate:**

- Tusk PHP's `bench/lspbench` (MIT, Go) already does most of the
  mechanics: servers declared in a `servers.json` (command, cache paths
  to reset, ready signals, init options), anchor-based carets, a cold
  cache per run, a warm page cache, one server at a time, an
  editor-shaped client, `n/a` for unadvertised capabilities, and a
  `report.md` that records machine and versions. Reuse its design or
  its code rather than starting over.
- `php-typing-conformance` measures type-system conformance (spellings
  and enforcement) across analysers and language servers. This harness
  is not that: it measures editor features and footprint on realistic
  projects, to back the README.
- Phoxite's `tests/differential.rs` compares definition and hover with
  Intelephense at seeded random positions after normalising types. That
  is a useful second mode for real projects without hand-written cases.

**Fairness.** Publish the cases with the report, state that the suite is
ours, run paid servers on their free tier and score paid features as
"not available", and keep the large real-world workspace (the README's
5.1K-file Laravel project) private but re-runnable, with the public
playgrounds as the reproducible part.

## F81. Latency budgets that fail CI

**Impact: Medium · Complexity: Medium**

The Criterion benchmarks compare a pull request with its base, which
catches a regression in one PR but not a slow drift across many, and
they time library calls rather than an editor session. Add a test (run
on `--release`, ignored by default, enabled in one CI job) that opens a
large real file through the LSP entry points, types a statement so the
parse and caches are stale, and then times: hover and completion right
after the keystroke, diagnostics from `didChange` to publish, cold index
to ready, and a restart. Each measure has a fixed budget; the test fails
when the median is over it, with headroom for shared CI machines
(Phoxite's `tests/budgets.rs` allows 3×). Run it on a pinned public
corpus (laravel/framework or the playgrounds) so the numbers are
comparable across runs, and print a table that can update a README or
docs section.

## F82. Class names in callable strings

**Impact: Medium · Complexity: Medium**

```php
call_user_func(['App\Mail\Mailer', 'deliver'], $to);
call_user_func('App\Mail\Mailer::deliver', $to);
```

The method half of a callable string is a reference to the method: find
references, rename, go to definition and hover all reach it. The class
half is not a reference to the class, so find references on `Mailer`
leaves these strings out, a class rename (or a class move) leaves them
naming a class that no longer exists, and Ctrl+Click on the class part
goes nowhere.

The class half needs a span of its own, read the way the method span
already is (`try_emit_array_callable_span` and
`try_emit_string_callable_span` in
`src/symbol_map/extraction/expressions/string_names.rs`):

- PHP reads a class name in a string as fully qualified, whatever
  namespace the string is written in, so the span names the class
  exactly rather than going through the file's imports.
- A two-string array is as often data as a callable, so the span must
  yield to any span a framework reads into the same strings, as the held
  back method span does (`merge_string_callable_spans`). It must not
  report an unknown class either, unless the string is known to be
  called, as for the method.
- Rename writes the new name back in the spelling the string uses: a
  leading backslash or not, and doubled backslashes where the literal
  escapes them (`"App\\Mail\\Mailer::deliver"`). The YAML and XML
  rename already does this (`rewrite_framework_fqn_literal` in
  `src/framework.rs`), and so does the PHP rename of a Drupal callback
  that names a namespaced function (`unescaped_name` in
  `src/rename/validate.rs`).

Other runtime class-name strings (`class_exists('App\Foo')`,
`is_a($value, 'App\Foo')`, `is_subclass_of()`) have the same gap and
could share the span, but they are not callables and need their own
decision about which call arguments count.

---

## F83. Workspace symbols match substrings only

**Impact: Low · Complexity: Low**

`bkrepo` doesn't find `BookRepository`, nor `PoCo` `PostController`.
Match the query as a subsequence, with capitals and `_`/`\` starting
words, and rank whole-word and prefix matches first. Found by Phoxite's
`workspace_symbols_rank_fuzzy_matches`.

---

## F84. Twig tags, tests and macros

**Impact: Medium · Complexity: Medium**

Twig variables, filters and functions complete and hover. The rest of
the language does not:

- `{% |` offers no tags, `{% if x is |` no tests, and hovering a tag
  (`extends`) or a test (`defined`) shows nothing.
- `loop` is not offered inside a `for`.
- Macros (`{% macro button %}`, `{% from 'forms.html.twig' import input
  as field %}`, `_self.button()`) don't complete where an expression
  starts, and `forms.label()`, `field()` and `_self.button()` have no
  definition or hover.
- A template has no document symbols (blocks, macros).
- Blocks and macros cannot be renamed across the templates that extend
  or import them.
- A tag left open (`{% if a %}` with no `{% endif %}`) or a broken tag
  is not reported.

Found by Phoxite's `twig/tests.rs`.

---

## F85. Symfony configuration the container index does not read

**Impact: Medium · Complexity: Medium**

- Symfony 7.4's array-returning PHP configuration
  (`return ['services' => ['app.x' => ['class' => …]]];`) is not read,
  so its services are unknown. F25 covers only the configurator closures.
- `parent: app.slugger` in YAML is neither a reference to the parent
  service nor a definition target.
- An untyped `$team` with `#[ORM\ManyToOne(targetEntity: Team::class)]`
  stays untyped, and `Collection $users` with
  `#[ORM\OneToMany(targetEntity: User::class)]` is not
  `Collection<int, User>`.

Found by Phoxite's `navigate/tests/symfony.rs`.

---

## F86. Format Twig templates

**Impact: Medium · Complexity: Medium**

Formatting a Twig template does nothing, while a Blade template gets
the built-in reindenter. Add the same for Twig: indentation from the
nesting of HTML elements and Twig blocks (`if`/`else`/`endif`, `for`,
`block`, `embed`, `apply`, an extension's tag when its `end…` tag is
there), and the spacing inside tags that Twig's coding standards ask
for (`{{x}}` to `{{ x }}`, no spaces around a filter's `|`). Nothing is
rewrapped or joined; `<pre>`, `<textarea>`, `{% verbatim %}`, comments
and tags written over several lines keep their lines, and `<script>`
and `<style>` bodies move as a unit, as in the Blade formatter. A
project that formats Twig with its own tool (`twig-cs-fixer` in
`composer.json`, `vendor/bin/twig-cs-fixer`) gets that tool instead,
the way PHP files get Pint or php-cs-fixer.

Phoxite's `crates/phoxite/src/twig/format.rs` is the reference for the
rules, and mago's `mago-twig-syntax` crate (which Phoxite uses) could
replace hand-written tag scanning here and in `src/twig/`.

The mago version PHPantom pins (1.64.0) also ships `mago-twig-formatter`
("formats Twig tags and expressions while preserving template text"),
which is not a dependency yet. It could take the spacing inside tags off
our hands, leaving only the indentation to write, or replace a
hand-written reindenter outright if its output fits.

**Where to look:** `src/formatting/blade/` (the reindenter to share or
mirror), `src/formatting/mod.rs` (strategy resolution),
`src/formatting/external.rs`.

---

## F87. Rename a Twig template

**Impact: Medium · Complexity: Medium**

A template name lists its references across PHP (`render()`,
`#[Template]`) and other templates (`extends`, `include`, `embed`,
`use`), and an unknown one gets a quick fix that changes it, but the
name cannot be renamed. Rename on a template name should change it at
every reference and move the file to match, the way a class rename
moves its PSR-4 file.

Only a name the project's own template roots hold is renamed: a
bundle's `@Namespace/...` template or one under `vendor/` cannot be
moved from the project, and a name some reference builds at runtime
(F34, F65) is refused with a message rather than left stale.

**Where to look:** `src/twig/templates.rs`, `src/twig/roots.rs`,
`src/rename/prepare.rs` (`handle_framework_rename`), and
`src/rename/class/layout.rs` for the file move.

---

## F88. String callables are not navigated, renamed or completed

**Impact: Medium · Complexity: Medium**

A function or static method named in a string where a callable is
expected is code, but only the array form `[$obj, 'method']` is read:

```php
call_user_func('App\format_price', 3);
array_map('\App\format_price', $prices);
usort($rows, 'App\Sorter::compare');
add_action('init', 'my_boot');
register_rest_route('x', '/y', ['permission_callback' => 'my_boot']);
```

None of these go to the function, show in its references, follow a
rename, or complete (`usort($rows, 'by_|')`, `'App\Sorter::cr|'`). Read
a string as a callable where the parameter is typed `callable` (or
`callable-string`), and in the known framework keys (`'callback'`,
`'permission_callback'`, hook callbacks). `[new Sorter(), 'c|']` should
complete too; the array form only accepts a variable or `X::class`
receiver today. DR36 covers Drupal's `'Class::method'` array form.
Found by Phoxite's `navigate/tests/rename.rs`, `wordpress.rs` and
`complete/tests.rs`.

---

## F89. Function names in strings

**Impact: Low-Medium · Complexity: Low-Medium**

```php
if (!\function_exists('Psy\\info')) {
    function info(): array { … }
}
array_map('my_helper', $rows);
```

A string that names a function is not a reference to it: find references
on `info()` leaves the `function_exists()` guard out, a rename leaves the
string naming a function that no longer exists, and Ctrl+Click on the
string goes nowhere. `'Class::method'` strings already carry a span for
the method (`src/symbol_map/extraction/expressions/string_names.rs`); a
plain function name needs one too, for a string passed where PHP reads a
function name: `function_exists()`, `is_callable()`, `call_user_func()`
and `call_user_func_array()`, and a `callable` parameter of a built-in
(`array_map()`, `usort()`, `set_error_handler()`). PHP reads the name as
fully qualified, so the span names the function exactly, and rename
writes the new name back in the string's own spelling, as F82 describes
for class names. `tests/fixtures/references/function_name_in_string_literal.fixture`
is ignored for this.

---

## F94. Hover prints a long constant initializer in full

**Impact: Low-Medium · Complexity: Low**

Hovering a class constant shows its declaration with the whole
initializer, however long. Symfony's `MimeTypes::MAP` puts about 70 KB
into one tooltip, which editors render slowly or cut off at an
arbitrary point. `constant_declaration()` (`src/hover/formatting.rs`)
appends `ConstantInfo::value` as it is stored.

Tusk PHP (commit 0a3b48c, `internal/hover/value_preview.go`) shows at
most 160 bytes, cut at a token boundary read with the lexer (after the
last comma when there is one), then `…` and the brackets still open at
the cut, so a long array reads as `['a' => 1, 'b' => 2, …]`. Brackets
inside strings and heredocs don't count. Do the same at hover time
only: the stored value stays whole, since `key-of` and `value-of` read
it.

---

## F95. Twig macro arguments are not typed from the calls that pass them

**Impact: Low-Medium · Complexity: Medium**

```twig
{% macro minutes(seconds) %}{{ (seconds / 60)|round }} min{% endmacro %}
{{ _self.minutes(duration) }}   {# duration is int #}
```

Inside a macro body, `seconds` has no type, so it neither hovers nor
completes members. F84 covers navigating macros; this is their
parameters. TwigStan (commit b0e8c7c) types each parameter with the
union of the arguments every call passes it, or its default when a call
leaves it out, named arguments included.

A template variable is already typed by joining what every render or
include passes it (`src/twig/types.rs`, through `join_call_site_types()`
in `src/blade/call_site_inference.rs`). Macro calls (`_self.x()`,
`alias.x()`, imported `field()`) can feed the same join, matched to the
macro's parameters by position or name.

The ported `tests/fixtures/twigstan/macros_errors.fixture` (from
upstream's `tests/EndToEnd/Macros/`) asserts no argument types. The spec
is upstream's `tests/EndToEnd/LevelMax/macro.twig` and `macros.twig`,
which are not ported; they assert by reporting no `mixed` at level max,
so a port needs explicit type assertions.

---

## F96. Twig hash and named arguments do not complete from the PHP parameter's array shape

**Impact: Medium · Complexity: Medium**

```php
/** @param array{size?: 'sm'|'md'|'lg', icon?: IconOptions} $options */
public function button(array $options): string
```

```twig
{{ button({ size: '|' }) }}
```

In a template, the keys of a hash argument do not complete, nor do the
literal string values inside the quotes (`sm`, `md`, `lg` above), nor the
named arguments of a filter or function. PHPantom resolves a Twig
callable to its PHP method for definition and hover
(`src/twig/callables.rs`) but completes nothing inside its arguments.

Symfony's language server (`docs/features/twig-callables.rst`, commits
3d8f1a5f, a98502a7, 46dcce80) completes all three. The shape is read
from `@param`, `@phpstan-param` or `@psalm-param`, directly or through a
type alias (imported ones too), and a nested hash completes its own
shape. In a `css()` hash from `symfony/ux-css` each token shows its
value from `CssReference::TOKENS` as the detail (`1rem` for `md` under
`p`).

A fix needs a cursor-in-hash context in `src/twig/` (which argument, and
which key path within nested hashes) mapped to the callable's parameter,
whose resolved type then feeds the array-shape key completion PHP
already has. Upstream's `tests/Feature/Twig/TwigCallableShapeCompletionTest.php`
is the spec; it needs a hand port.

---

## F97. Inlay hints show no type after a variable's assignment

**Impact: Medium · Complexity: Low-Medium**

```php
$c = Circle::make();   // no hint; could show `: Circle`
$d = $c->copy();
```

Inlay hints cover parameter names and the types of untyped closures,
the only two kinds `InlayHintsConfig` (`src/config/inlay_hints.rs`)
has. Nothing shows what a variable was inferred to be where it is
assigned, which is the most common use of type hints in other editors.

Add a kind to `[inlay-hints]` (say `variable-types`, probably off by
default since it is noisy) that places the forward walker's type for the
variable after the assigned name, the same type hover shows, with
`static` and `self` written as the class name. Skip assignments whose
type is obvious from the right-hand side (`new Foo()`, a literal), as
parameter-name hints skip obvious arguments. Emission goes beside the
closure hints in `src/inlay_hints.rs`. The example above, with `make()`
returning `static` and `copy()` returning `self`, is a test case another
PHP language server has for this hint, worth porting as a fixture.

---

## F98. Stub a new PHP file from its PSR-4 path

**Impact: Medium · Complexity: Low-Medium**

A PHP file renamed or moved in the editor's file tree now moves its
class or namespace (`workspace/willRenameFiles`), but a file created
there still starts empty. Answer `workspace/willCreateFiles` (or
`didCreateFiles` followed by `workspace/applyEdit`) with `<?php`, the
`namespace` PSR-4 gives the new path, and a class named after the file.

Which of the two requests to answer has to be settled against real
editors first. `willCreateFiles` is sent before the file exists, so its
edit targets a file that is not there yet, and how a client applies
that (or whether it creates the file twice) varies. The `didCreate`
path edits a file that exists but has to confirm it is still empty, so
a file created by a copy or a generator is left alone.

**Where to look:** `src/rename/file_operations.rs` (the
`willRenameFiles` handler and its PSR-4 path helpers),
`crate::composer::resolve_namespace_from_path`.

---

## F99. Find References on a declaration in `vendor/` finds nothing

**Impact: Medium · Complexity: Medium**

Find References searches the project's own files only
(`user_file_symbol_maps_matching` in `src/references/mod.rs` drops every
file under a vendor directory). That is right when the request starts in
the project, but a developer reading a package's code, a Sylius or Magento
module opened from `vendor/`, gets no answer for a symbol the package
declares and uses. In Magento and Sylius projects nearly all the code is
under `vendor/`, and Tusk PHP's benchmark has five such cases that
PHPantom fails (a Sylius command class, an attribute constant and an
API context key; a Magento method's subclass calls and an enum).

When the declaration is in a package, search that package's files too,
the way go-to-implementation already does for a target in a package
(`scan_vendor_target` in `src/definition/implementation.rs`). Vendor
files are not kept parsed, so the candidates have to be filtered first:
Tusk PHP reads each vendor file's words into a small filter and parses
only the files that contain the name.

A class only `di.xml` wires, such as a Magento plugin, is referenced
from the module's `etc/di.xml` in `vendor/` too, so the package's XML
has to be searched along with its PHP (Tusk PHP's `refs.plugin-di-xml`).

---

## F100. Translation keys from a bundle's catalogues

**Impact: Medium · Complexity: Medium**

```php
$translator->trans('sylius.installer.settings.timezone_help');
// vendor/sylius/sylius/src/Sylius/Bundle/CoreBundle/Resources/translations/messages.en.yml
```

Keys complete, navigate and hover only from catalogues in the workspace's
own files (`catalogue_spans` in `src/symfony/translations.rs`). For
installed packages `shipped_domains` records which domains they ship, so
that their keys are not reported as unknown, but the keys themselves are
not read, so a bundle's messages have no completion or go-to-definition.

Read the catalogues of installed bundles (`Resources/translations/` and
`translations/` beside the bundle class) once after indexing, with the
project's own entry winning over a bundle's. Sylius alone installs 2,614
catalogue files; Tusk PHP keeps only one locale (English when present) of
a domain shipped in many, which takes Sylius to 82 files (6727dda,
`internal/framework/symfony/bundle_catalog_test.go`).

---

## F101. A bundle's own Twig templates under its namespace

**Impact: Medium · Complexity: Low-Medium**

```php
return $this->render('@SyliusAdmin/dashboard/index.html.twig');
// vendor/sylius/sylius/src/Sylius/Bundle/AdminBundle/templates/dashboard/index.html.twig
```

`@Name/…` names resolve only through the app's `templates/bundles/NameBundle/`
overrides (`TwigRoots::template_names` in `src/twig/roots.rs`). A bundle's
own templates (`templates/` beside the bundle's class, or the older
`Resources/views/`) are not a root, so a name naming one has no
go-to-definition or completion. Register each installed bundle's template
directory as a root under its namespace (the bundle class name without
`Bundle`), behind the app's override.

---

## F102. Sylius resource services

**Impact: Low-Medium · Complexity: Medium**

```php
$promotion = $this->container->get('sylius.repository.promotion')->find($id);   // Promotion
```

Sylius' ResourceBundle registers `sylius.repository.<name>`, `.factory`,
`.manager` and `.controller` for each resource at compile time, from the
`sylius_resource` configuration of the app and of the enabled bundles, so
no service file declares them. Read the resources (the bundles'
`DependencyInjection/Configuration.php` defaults, their
`Resources/config` YAML, and the app's `config/packages`) and register
the ids, the repository and factory carrying the model as a type
argument so `find()` and `createNew()` are typed. Tusk PHP does this in
`internal/framework/symfony/sylius_resources.go` (86be0eb). Sylius only,
but its whole controller layer goes through these ids.

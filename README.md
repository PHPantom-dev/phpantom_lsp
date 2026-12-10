# PHPantom

<p align="center">
  <img src="docs/assets/spookaphant.svg" alt="Spookaphant" width="316" height="230" />
  <br>
  <a href="https://github.com/PHPantom-dev/phpantom_lsp/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/PHPantom-dev/phpantom_lsp/ci.yml?logo=github&label=CI" alt="CI"></a>
  <a href="https://codecov.io/gh/PHPantom-dev/phpantom_lsp"><img src="https://codecov.io/gh/PHPantom-dev/phpantom_lsp/graph/badge.svg?token=UH5RFA3AR9" alt="codecov"></a>
  <a href="https://crates.io/crates/phpantom_lsp"><img src="https://img.shields.io/crates/v/phpantom_lsp?logo=rust" alt="crates"></a>
</p>

A fast, lightweight PHP language server written in Rust. Ready in seconds, keeps memory use modest even on large codebases, and stays responsive throughout. Indexing happens in the background, so you're never left waiting on it.

Check out the **[documentation](https://phpantom-dev.github.io/phpantom_lsp/)** to get started.

## Features

PHPantom focuses on deep type intelligence. Here's how it compares:

|                                          | PHPantom | Intelephense | PHP Tools  | Phpactor    | PHPStorm    |
| ---------------------------------------- | -------- | ------------ | ---------- | ----------- | ----------- |
| Core LSP features<sup>1</sup>            | ✅       | ✅           | ✅         | ✅          | ✅          |
| Advanced navigation<sup>2</sup>          | ✅       | 🚧🔒         | 🚧         | 🚧          | ✅          |
| Editor extras<sup>3</sup>                | ✅       | 🚧🔒         | 🚧         | 🚧          | ✅          |
| **Diagnostics**                          |          |              |            |             |             |
| Built-in diagnostics<sup>4</sup>         | ✅       | 🚧🔒         | ✅         | 🚧          | ✅          |
| External analyzer integration<sup>5</sup> | ✅       | ❌           | ❌         | 🚧          | 🚧          |
| **Type Intelligence**                    |          |              |            |             |             |
| Generics / `@template`                   | ✅       | 🚧           | ✅         | 🚧          | 🚧          |
| Array / object shapes                    | ✅       | ✅           | ✅         | 🚧          | 🚧          |
| Advanced PHPDoc types<sup>6</sup>        | ✅       | 🚧🔒         | 🚧         | 🚧          | 🚧          |
| Closure parameter inference              | ✅       | 🚧           | 🚧         | 🚧          | 🚧          |
| **Frameworks**                           |          |              |            |             |             |
| Laravel & Blade                          | ✅       | ❌           | 🚧         | ❌          | 🚧🧩          |
| Symfony & Twig                           | ✅       | ❌           | ❌         | 🚧          | 🧩         |
| WordPress                                | ✅       | 🚧           | 🚧         | ❌          | ✅          |
| Drupal                                   | ✅       | ❌           | ❌         | ❌          | ✅🧩          |
| Yii 3                                    | ✅       | ❌           | ❌         | ❌          | 🚧🧩🔒        |
| Tempest                                  | ✅       | ❌           | ❌         | ❌          | 🧩          |
| Magento 2                                | ✅       | ❌           | ❌         | ❌          | 🧩          |
| PHPUnit, Pest & Codeception              | ✅       | ❌           | 🚧         | 🚧          | ✅          |
| Other frameworks                         | ❌       | 🚧           | 🚧         | 🚧          | 🧩        |
| **Refactoring**                          |          |              |            |             |             |
| Rename                                   | ✅       | ✅🔒         | ✅       | ✅          | ✅          |
| Extract & generate<sup>8</sup>           | ✅       | ❌           | 🚧🔒       | 🚧          | ✅          |
| Simplify & modernize<sup>9</sup>         | ✅       | ❌           | ✅🔒       | ❌          | ✅          |
| **Performance**                          |          |              |            |             |             |
| Time to ready (from cache)               | 2 s      | 11 s (1 s)   | 10 s       | 1 min 34 s (4 s) | 1 min 7 s (5 s)        |
| RAM                                      | 578 MB   | 766 MB       | 594 MB     | 467 MB      | 2 GB        |
| CPU time                                 | 17 s     | 16 s         | 36 s       | 5 min 33 s  | 17 min 55 s |
| Disk cache                               | -        | 51 MB        | -          | 2.3 GB      | 379 MB      |

<p>
<sub>
🚧 = partial support. ❌ = not available. 🧩 = via plugin. 🔒 = paid tier.<br>
<sup>1</sup> Completion, hover, signature help, go-to-definition, find references, diagnostics, document symbols, workspace symbols.<br>
<sup>2</sup> Call hierarchy, type hierarchy, go-to implementation / type-definition, code lens.<br>
<sup>3</sup> Semantic tokens, inlay hints, auto-import, smart select, folding ranges, formatting, document links.<br>
<sup>4</sup> Undefined and unused variables, type errors, unknown symbols and members, argument counts.<br>
<sup>5</sup> PHPStan, PHPCS, PHPMD, and Mago run in-server, and their reports come with quick fixes rather than as relayed errors.<br>
<sup>6</sup> Conditional return types, type aliases, pseudo-types, `@mixin`.<br>
<sup>8</sup> Extract and inline, generate constructors and accessors, implement interfaces.<br>
<sup>9</sup> Rewrites to modern syntax, such as `match`, arrow functions, and simpler null checks.<br>
Performance measured on a production Laravel codebase: 5.1K PHP files (389k lines) and 1.3K Blade templates (88k lines), with 27k vendor files (1.7M lines). Time to ready is the approximate wall-clock time from launch until full type intelligence is available on a cold start (first index). RAM is the steady resident memory once indexing has finished.<br>
Independent, re-runnable type-inference conformance results across twelve PHP engines: <a href="https://zonuexe.github.io/php-typing-conformance/">php-typing-conformance</a> (Qodana covers the PHPStorm engine, phpy the PHP Tools engine).
</sub>
</p>

> [!TIP]
> **Want to verify?** Open [`examples/php/`](examples/php/) in your editor and trigger completion at the marked locations in `completion.php`. It exercises every type intelligence feature in the table, including edge cases where tools diverge. Each framework has a standalone project of its own, with a README listing what to try: [`examples/laravel/`](examples/laravel/), [`examples/symfony/`](examples/symfony/), [`examples/wordpress/`](examples/wordpress/), [`examples/yii/`](examples/yii/), [`examples/tempest/`](examples/tempest/), and [`examples/magento/`](examples/magento/).

## Context-Aware Intelligence

- **Smart PHPDoc completion.** `@throws` detects uncaught exceptions in the method body, `@param` pre-fills from the signature, and tags are filtered to context and never suggested twice.
- **Array shape inference.** Literal arrays offer key completion with no annotation. Nested shapes, spreads, and array functions like `array_map` preserve element types.
- **Closure parameter inference.** `$users->map(fn($u) => $u->name)` infers `$u` as `User` from the collection's generic context.
- **Conditional return types.** PHPStan-style conditional `@return` types resolve to the concrete branch at each call site.
- **Type aliases and shapes.** `@phpstan-type`, `@phpstan-import-type`, and `object{...}` shapes all resolve through to completions.
- **The full modern language.** PHP 8.4 and 8.5 features resolve end-to-end: property hooks, asymmetric visibility, and the pipe operator behave like any other code.
- **Laravel.** Eloquent relationships, scopes, accessors, casts, and Builder chains resolve end-to-end. Macros behave like real methods. Container strings like `app('cache')` resolve to the bound class, `auth()->user()` resolves to your configured model, authorization strings resolve to the gate definition or policy method that declares them, and query string completion on both relation and column names. Blade templates get completion, hover, go-to-definition, and diagnostics through virtual PHP preprocessing, and Livewire components and Folio pages are understood alongside them. No ide-helper or database access required.
- **Symfony.** The names Symfony takes as strings complete, navigate, and list their references across PHP, YAML, XML, and Twig, and the ones nothing declares are reported. Form fields and validation mappings resolve to the properties they name. Doctrine entities and repositories link to each other, and renames reach the mapping files. Everything is read from the project's files, without booting the application.
- **Twig.** Template names complete, navigate, and are checked in any project that uses Twig, Symfony or not. Blocks navigate between the templates that override them, filters and functions lead to the PHP that runs them, with its signature on hover, and variables lead to the renders and templates that pass them and hold what those pass, so `post.` completes and navigates the entity's attributes. The template directories are found from the templates themselves, with no configuration.
- **WordPress.** Core's functions and classes come from `php-stubs/wordpress-stubs` once Composer installs it, and their return types follow the arguments. Hook names, core's included, complete and navigate between the places that fire a hook and the ones that listen to it, and the project's own rename. `@global` tags type the globals a function imports.
- **Yii 3.** Route names, route arguments, and view names complete, navigate, and are checked, and a route's handler renames with the method it names. Everything is read from the application's configuration without booting it.
- **Tempest.** View templates get completion, hover, go-to-definition, and diagnostics through virtual PHP, the same way Blade templates do. The data a view is rendered with is typed from the calls and View objects that render it, and component attributes and slots get the scope Tempest renders them in. Component tags and their attributes complete and navigate, and the paths passed to `view()` complete and lead to their templates.
- **Magento 2.** Templates are checked as PHP, with `$block` typed by the blocks the layouts render them with and the data those layouts give it. The classes Magento generates are known without a `generated/` folder, `di.xml` preferences, virtual types, and plugins are followed, and the names Magento takes as strings (events, templates, configuration and URL paths, block names and layout handles, module names, ACL resources, admin menu items, database tables and columns, UI components, static files, email templates, and integration test data fixtures) complete and navigate to the XML or the files that declare them, and `getBlock()` returns the block class the layouts give the name. Everything is read from the modules' files, without a database or a compiled application.
- **Testing.** PHPUnit's assertions narrow types, in Pest tests too. Test metadata (data providers, dependencies, coverage, and the hooks a Codeception Cest runs) navigates and renames, and a method it names that does not exist is reported. A class links to its tests and each test back to the class it tests, a class without a test gets one created in the right place, and mocks keep the mocked class, with the methods an expectation names completing, navigating, and renaming like calls. Inside a Pest test, `$this` is the test case your `Pest.php` binds, and a Codeception actor has the actions `codecept build` generates for it.
- **Everything else you'd expect.** Generics, type narrowing, named arguments, destructuring, first-class callables, anonymous classes, `@deprecated` detection, and namespace segment drilling.

## Project Awareness

PHPantom understands Composer projects out of the box, but works without setup on non-Composer projects too:

- **Frameworks need no setup.** Laravel, Symfony, WordPress, Drupal, Yii, Tempest, Magento, PHPUnit, Pest, and Codeception are recognised from the project itself, and their code is read from where the project already has it. There is nothing to enable, download, or point at.
- **Autoloader-accurate results.** Completions and go-to-definition only surface classes that Composer's autoloader can actually load, avoiding false positives from internal, inaccessible, or duplicate vendor classes. You see exactly what your application can use.
- **PSR-4 correctness.** Quick fixes for when the namespace or class name does not match their PSR-4 path.
- **PSR-4 autoloading.** Resolves classes across files on demand.
- **Classmap and file autoloading.** `autoload_classmap.php` and `autoload_files.php`.
- **Embedded PHP stubs** from [phpstorm-stubs](https://github.com/JetBrains/phpstorm-stubs) bundled in the binary, no runtime downloads needed.
- **Drupal project support.** Detects Drupal projects, with or without a `composer.json`, resolves the web root, and indexes Drupal-specific directories and PHP extensions (`.module`, `.install`, `.theme`, etc.) with `.gitignore` bypassed so that Composer-managed core and contrib code is always available.
- **`require` and `include` discovery.** Functions from required and included files are available for completion.
- **Go-to-implementation.** Jump from an interface or abstract class to all concrete implementations. Scans open files, classmap, PSR-4 directories, and embedded stubs.
- **Go-to-declaration.** Jump from a method call or a method to the interface or abstract method it implements.
- **Workspace-wide diagnostics.** After startup, diagnostics run in the background across every file in the project, not just the ones you have open, so problems are already visible when you navigate to a file. Configured external tools (PHPStan, PHPCS, PHPMD, Mago) run project-wide too, once the background pass finishes. Both are deferred until after startup so they never slow down time to ready.

## Acknowledgements

PHPantom stands on the shoulders of:

- **[Mago](https://github.com/carthage-software/mago):** the PHP parser that powers all of PHPantom's AST analysis.
- **[PHPStan](https://phpstan.org/) and [Psalm](https://psalm.dev/):** for their pioneering work in PHP static analysis and shaping the type ecosystem. PHPantom builds on PHPStan-informed type experience, with full support for `@phpstan-*` annotations.
- **[JetBrains phpstorm-stubs](https://github.com/JetBrains/phpstorm-stubs):** type information for the entire PHP standard library, embedded directly into the binary.
- **[Viktor Szépe (@szepeviktor)](https://github.com/szepeviktor):** for [wordpress-stubs](https://github.com/php-stubs/wordpress-stubs), which supplies PHPantom's knowledge of WordPress core, and [phpstan-wordpress](https://github.com/szepeviktor/phpstan-wordpress), whose return-type rules and test fixtures shaped PHPantom's WordPress support.
- **[Phpactor](https://github.com/phpactor/phpactor):** the PHP language server whose comprehensive test suite and benchmark fixtures informed PHPantom's own test coverage. Many of PHPantom's type inference fixtures were adapted from Phpactor's reflection tests.

## License

MIT. See [LICENSE](LICENSE).

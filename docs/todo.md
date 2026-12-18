# PHPantom — Roadmap

This document tracks planned work for PHPantom. Each item links to a
domain document with full context. Items are grouped into time-boxed
sprints (roughly 1-2 weeks each) and feature sets: one per framework,
and one per area of the language server for everything else.

**Guiding priorities:** Completion accuracy → Type intelligence →
Cross-file navigation → Diagnostics → Code actions → Performance.

Items inside each sprint and feature set are ordered by priority (top =
do first): low-complexity items (easiest to assign, least
implementation risk) before heavy lifts, dependencies before their
dependents, and within the same complexity tier by impact descending.

**Complexity measures how hard the task is to implement correctly,
not how long it takes** (time estimates are consistently wrong; skill
required is not). Use it to decide who to assign: a **Low**-complexity
item (e.g. adding a hundred repetitive docblock tags) is safe for a
low-skill contributor even if it's tedious; a **High**-complexity item
(e.g. a 50-line change to the forward walker) needs an experienced
contributor even though it's short.

| Label          | Scale                                                                                                                                                                                                                                                                                                    |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Impact**     | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                                                                                                                                                                                                             |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

# Scheduled Sprints

## Sprint 9 — Startup performance

| #    | Item                                                                                                                                                                                       | Impact      | Complexity  |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------- | ----------- |
|      | Clear [refactoring gate](todo/refactor.md)                                                                                                                                                 | —           | —           |
| D53  | [`docblock_missing_null` skips a tag that refines a nullable hint](todo/diagnostics.md#d53-docblock_missing_null-skips-a-tag-that-refines-a-nullable-hint)                                 | Low         | Low         |
| T97  | [`@phpstan-assert` on a property hook](todo/type-inference.md#t97-phpstan-assert-on-a-property-hook)                                                                                       | Low         | Medium      |
| T107 | [Built-in results that can change between calls are remembered](todo/type-inference.md#t107-built-in-results-that-can-change-between-calls-are-remembered)                                 | Low-Medium  | Low         |
| T113 | [Built-ins and operators are typed narrower than what PHP returns](todo/type-inference.md#t113-built-ins-and-operators-are-typed-narrower-than-what-php-returns)                           | Low-Medium  | Low         |
| T109 | [A narrowing removes a type the value can still have](todo/type-inference.md#t109-a-narrowing-removes-a-type-the-value-can-still-have)                                                     | Medium      | Low-Medium  |
| T111 | [Inherited and merged docblocks give the wrong type](todo/type-inference.md#t111-inherited-and-merged-docblocks-give-the-wrong-type)                                                       | Low-Medium  | Low-Medium  |
| T106 | [Writes PHPantom does not see leave a narrowed value in place](todo/type-inference.md#t106-writes-phpantom-does-not-see-leave-a-narrowed-value-in-place)                                   | Medium      | Medium      |
| T110 | [Conditional return types take the wrong branch](todo/type-inference.md#t110-conditional-return-types-take-the-wrong-branch)                                                               | Low-Medium  | Medium      |
| T112 | [A template's name leaks into a result](todo/type-inference.md#t112-a-templates-name-leaks-into-a-result)                                                                                  | Low-Medium  | Medium      |
| T108 | [A loop or jump leaves a variable narrower than what reaches the code after it](todo/type-inference.md#t108-a-loop-or-jump-leaves-a-variable-narrower-than-what-reaches-the-code-after-it) | Medium      | Medium-High |
| C15  | [Functions the file already calls rank first](todo/completion.md#c15-functions-the-file-already-calls-rank-first)                                                                          | Low-Medium  | Low         |
| MG10 | [Magento core's docblocks that are too loose](todo/magento.md#mg10-magento-cores-docblocks-that-are-too-loose)                                                                             | Medium-High | Low         |
| F101 | [A bundle's own Twig templates under its namespace](todo/lsp-features.md#f101-a-bundles-own-twig-templates-under-its-namespace)                                                            | Medium      | Low-Medium  |
| F99  | [Find References on a declaration in `vendor/` finds nothing](todo/lsp-features.md#f99-find-references-on-a-declaration-in-vendor-finds-nothing)                                           | Medium      | Medium      |
| F100 | [Translation keys from a bundle's catalogues](todo/lsp-features.md#f100-translation-keys-from-a-bundles-catalogues)                                                                        | Medium      | Medium      |
| WP18 | [WooCommerce template variables from the calls that render them](todo/wordpress.md#wp18-woocommerce-template-variables-from-the-calls-that-render-them)                                    | Medium      | Medium      |
| BL33 | [A Filament page's `$view` property does not make it the view's backing class](todo/blade.md#bl33-a-filament-pages-view-property-does-not-make-it-the-views-backing-class)                 | Medium      | Medium      |
| F88  | [String callables are not navigated, renamed or completed](todo/lsp-features.md#f88-string-callables-are-not-navigated-renamed-or-completed)                                               | Medium      | Medium      |
| WP17 | [Constants defined through a wrapper method](todo/wordpress.md#wp17-constants-defined-through-a-wrapper-method)                                                                            | Low-Medium  | Medium      |
| F102 | [Sylius resource services](todo/lsp-features.md#f102-sylius-resource-services)                                                                                                             | Low-Medium  | Medium      |
|      | **Release 1.2.0**                                                                                                                                                                          |             |             |

## Sprint 10 — Refactorings

| #    | Item                                                                                                                                                                                                 | Impact     | Complexity  |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------- |
|      | Clear [refactoring gate](todo/refactor.md)                                                                                                                                                           | —          | —           |
| D55  | [Implicitly nullable parameters are not reported](todo/diagnostics.md#d55-implicitly-nullable-parameters-are-not-reported)                                                                           | Medium     | Low         |
| F98  | [Stub a new PHP file from its PSR-4 path](todo/lsp-features.md#f98-stub-a-new-php-file-from-its-psr-4-path)                                                                                          | Medium     | Low-Medium  |
| F82  | [Class names in callable strings](todo/lsp-features.md#f82-class-names-in-callable-strings)                                                                                                          | Medium     | Medium      |
| T99  | [`instanceof` a subclass drops the generic parent's type arguments](todo/type-inference.md#t99-instanceof-a-subclass-drops-the-generic-parents-type-arguments)                                       | Medium     | Low-Medium  |
| D56  | [A default value of the wrong type is not reported](todo/diagnostics.md#d56-a-default-value-of-the-wrong-type-is-not-reported)                                                                       | Medium     | Medium      |
| D58  | [A member access on a nullable receiver is not reported](todo/diagnostics.md#d58-a-member-access-on-a-nullable-receiver-is-not-reported)                                                             | Medium     | Medium      |
| D60  | [`#[\Override]` is not checked on constants and enum cases](todo/diagnostics.md#d60-override-is-not-checked-on-constants-and-enum-cases)                                                             | Low-Medium | Low         |
| D57  | [A value written to an `ArrayAccess` object by key is not checked](todo/diagnostics.md#d57-a-value-written-to-an-arrayaccess-object-by-key-is-not-checked)                                           | Low-Medium | Low-Medium  |
| D61  | [A constant value that contradicts its `@var` is not reported](todo/diagnostics.md#d61-a-constant-value-that-contradicts-its-var-is-not-reported)                                                    | Low-Medium | Low-Medium  |
| D62  | [An inline `@var` that the assigned value contradicts is not reported](todo/diagnostics.md#d62-an-inline-var-that-the-assigned-value-contradicts-is-not-reported)                                    | Low-Medium | Low-Medium  |
| T75  | [A function that calls itself returns nothing from its body](todo/type-inference.md#t75-a-function-that-calls-itself-returns-nothing-from-its-body)                                                  | Low-Medium | Medium      |
| T74  | [An untyped property is only typed from some of what is assigned to it](todo/type-inference.md#t74-an-untyped-property-is-only-typed-from-some-of-what-is-assigned-to-it)                            | Medium     | Medium-High |
| D63  | [A type check that can never pass is not reported](todo/diagnostics.md#d63-a-type-check-that-can-never-pass-is-not-reported)                                                                         | Low-Medium | Medium-High |
| D59  | [A `@var` property type that differs from the parent's is not reported](todo/diagnostics.md#d59-a-var-property-type-that-differs-from-the-parents-is-not-reported)                                   | Low        | Low-Medium  |
| T119 | [Built-ins declare looser return types than PHP's](todo/type-inference.md#t119-built-ins-declare-looser-return-types-than-phps)                                                                      | Low-Medium | Low         |
| T118 | [Literal values the evaluator does not fold](todo/type-inference.md#t118-literal-values-the-evaluator-does-not-fold)                                                                                 | Low        | Low         |
| T127 | [Docblock types and tags that are not read](todo/type-inference.md#t127-docblock-types-and-tags-that-are-not-read)                                                                                   | Low        | Low         |
| T128 | [Unions are not simplified](todo/type-inference.md#t128-unions-are-not-simplified)                                                                                                                   | Low        | Low         |
| T130 | [Facts PHPantom forgets though nothing can have changed them](todo/type-inference.md#t130-facts-phpantom-forgets-though-nothing-can-have-changed-them)                                               | Low        | Low         |
| T115 | [Array functions lose a literal array's keys and shape](todo/type-inference.md#t115-array-functions-lose-a-literal-arrays-keys-and-shape)                                                            | Low-Medium | Low-Medium  |
| T116 | [Array writes, spreads and operators lose a shape's keys](todo/type-inference.md#t116-array-writes-spreads-and-operators-lose-a-shapes-keys)                                                         | Low-Medium | Low-Medium  |
| T122 | [`isset()`, `array_key_exists()` and `in_array()` narrow arrays only in part](todo/type-inference.md#t122-isset-array_key_exists-and-in_array-narrow-arrays-only-in-part)                            | Low-Medium | Low-Medium  |
| T126 | [`static`, `$this` and `@phpstan-self-out` lose their type arguments or their marker](todo/type-inference.md#t126-static-this-and-phpstan-self-out-lose-their-type-arguments-or-their-marker)        | Low        | Low-Medium  |
| T129 | [Closures, first-class callables and partial application lose their signature](todo/type-inference.md#t129-closures-first-class-callables-and-partial-application-lose-their-signature)              | Low        | Low-Medium  |
| T120 | [A check inside a larger expression does not narrow](todo/type-inference.md#t120-a-check-inside-a-larger-expression-does-not-narrow)                                                                 | Medium     | Medium      |
| T121 | [Comparisons and type checks that do not narrow](todo/type-inference.md#t121-comparisons-and-type-checks-that-do-not-narrow)                                                                         | Medium     | Medium      |
| T124 | [Templates are bound from callables only in part](todo/type-inference.md#t124-templates-are-bound-from-callables-only-in-part)                                                                       | Low-Medium | Medium      |
| T125 | [Template arguments are bound loosely or lost](todo/type-inference.md#t125-template-arguments-are-bound-loosely-or-lost)                                                                             | Low-Medium | Medium      |
| T117 | [Unsealed array shapes are only partly modelled](todo/type-inference.md#t117-unsealed-array-shapes-are-only-partly-modelled)                                                                         | Low        | Medium      |
| T114 | [Joining two branches merges shapes with different keys into one with optional keys](todo/type-inference.md#t114-joining-two-branches-merges-shapes-with-different-keys-into-one-with-optional-keys) | Medium     | Medium-High |
| T123 | [A guard over two variables is not remembered](todo/type-inference.md#t123-a-guard-over-two-variables-is-not-remembered)                                                                             | Low-Medium | Medium-High |

# Feature Sets

A feature set is the work toward one goal: making PHPantom fully usable
for a framework, or improving one area of the language server. Feature
sets are not time-boxed and not ordered against each other or the
sprints; one is taken up when its users ask for it, and items move from
a set into a sprint when they are scheduled. A framework's set opens
with a demo project and a baseline from real code, so the support is
tested against what its users write rather than built on spec.

An item may appear in more than one sprint or feature set when several
depend on it (F59 serves Symfony and Drupal). When it
ships, remove every row that names it.

## Symfony & Twig

| #   | Item                                                                                                                                                                                               | Impact     | Complexity  |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------- |
| F59 | [Send Twig, YAML, and XML documents to the server from Zed](todo/lsp-features.md#f59-send-twig-yaml-and-xml-documents-to-the-server-from-zed) (Zed PR)                                             | Medium     | Low         |
| F27 | [Symfony route parameters](todo/lsp-features.md#f27-symfony-route-parameters) (blocks full Symfony support)                                                                                        | Medium     | Medium      |
| F57 | ["Add translation" quick fix for an undeclared Symfony key](todo/lsp-features.md#f57-add-translation-quick-fix-for-an-undeclared-symfony-key)                                                      | Medium     | Medium      |
| F58 | [Configured Twig roots and namespaces](todo/lsp-features.md#f58-configured-twig-roots-and-namespaces)                                                                                              | Low-Medium | Medium      |
| F31 | [Symfony Twig templates outside `templates/`](todo/lsp-features.md#f31-symfony-twig-templates-outside-templates)                                                                                   | Low-Medium | Medium      |
| F66 | [Report Twig template diagnostics from `analyze`](todo/lsp-features.md#f66-report-twig-template-diagnostics-from-analyze)                                                                          | Low-Medium | Low-Medium  |
| F64 | [Report unknown parameters in YAML and XML configuration](todo/lsp-features.md#f64-report-unknown-parameters-in-yaml-and-xml-configuration)                                                        | Low-Medium | Low-Medium  |
| F63 | [Check container parameters outside `app.*`](todo/lsp-features.md#f63-check-container-parameters-outside-app)                                                                                      | Low-Medium | Medium      |
| F62 | [Check Symfony logout route names](todo/lsp-features.md#f62-check-symfony-logout-route-names)                                                                                                      | Low        | Low-Medium  |
| F65 | [Check interpolated and listed Twig names](todo/lsp-features.md#f65-check-interpolated-and-listed-twig-names)                                                                                      | Low        | Medium      |
| F30 | [Symfony translations outside YAML, XLIFF, and the `trans` filter](todo/lsp-features.md#f30-symfony-translations-outside-yaml-xliff-and-the-trans-filter)                                          | Low-Medium | Medium      |
| T71 | [A service `#[AsDecorator]` registers does not take over the ID](todo/type-inference.md#t71-a-service-asdecorator-registers-does-not-take-over-the-id)                                             | Low-Medium | Low         |
| T54 | [Messenger handlers a service tag registers](todo/type-inference.md#t54-messenger-handlers-a-service-tag-registers)                                                                                | Low-Medium | Medium      |
| F90 | [Types of Twig expressions](todo/lsp-features.md#f90-types-of-twig-expressions)                                                                                                                    | Low-Medium | Medium-High |
| F91 | [Twig variable types that follow the template](todo/lsp-features.md#f91-twig-variable-types-that-follow-the-template)                                                                              | Low-Medium | Medium      |
| F95 | [Twig macro arguments are not typed from the calls that pass them](todo/lsp-features.md#f95-twig-macro-arguments-are-not-typed-from-the-calls-that-pass-them)                                      | Low-Medium | Medium      |
| F92 | [Symfony's own context in templates](todo/lsp-features.md#f92-symfonys-own-context-in-templates)                                                                                                   | Low-Medium | Medium      |
| F93 | [Report the errors TwigStan finds in templates](todo/lsp-features.md#f93-report-the-errors-twigstan-finds-in-templates)                                                                            | Low-Medium | Medium-High |
| T55 | [Symfony array parameters are typed as plain `array`](todo/type-inference.md#t55-symfony-array-parameters-are-typed-as-plain-array)                                                                | Low        | Medium      |
| F34 | [Template names a PHP wrapper builds](todo/lsp-features.md#f34-template-names-a-php-wrapper-builds)                                                                                                | Medium     | Medium-High |
| F38 | [Twig components](todo/lsp-features.md#f38-twig-components)                                                                                                                                        | Low-Medium | Medium-High |
| F56 | [Live components](todo/lsp-features.md#f56-live-components) (depends on F38)                                                                                                                       | Low-Medium | Medium-High |
| T68 | [A DQL field is typed by its property, not its column's type](todo/type-inference.md#t68-a-dql-field-is-typed-by-its-property-not-its-columns-type)                                                | Low        | Medium      |
| T69 | [`IDENTITY()` in a DQL `SELECT` is `mixed`](todo/type-inference.md#t69-identity-in-a-dql-select-is-mixed)                                                                                          | Low        | Low-Medium  |
| T65 | [The expression builder's fragments are not literal strings](todo/type-inference.md#t65-the-expression-builders-fragments-are-not-literal-strings)                                                 | Low        | Low-Medium  |
| F24 | [Doctrine lenses miss attribute mappings and generic repositories](todo/lsp-features.md#f24-doctrine-lenses-miss-attribute-mappings-and-generic-repositories)                                      | Medium     | Medium      |
| F25 | [Names a PHP configurator spells as strings](todo/lsp-features.md#f25-names-a-php-configurator-spells-as-strings)                                                                                  | Medium     | Medium      |
| F45 | [Symfony events named by their class or a constant](todo/lsp-features.md#f45-symfony-events-named-by-their-class-or-a-constant)                                                                    | Medium     | Medium      |
| F42 | [Symfony console arguments and options](todo/lsp-features.md#f42-symfony-console-arguments-and-options)                                                                                            | Medium     | Medium      |
| F39 | [Report unknown Symfony configuration keys](todo/lsp-features.md#f39-report-unknown-symfony-configuration-keys)                                                                                    | Medium     | Medium-High |
| F77 | [Symfony listener methods chosen by convention](todo/lsp-features.md#f77-symfony-listener-methods-chosen-by-convention)                                                                            | Low-Medium | Low-Medium  |
| T52 | [Symfony return types an argument decides](todo/type-inference.md#t52-symfony-return-types-an-argument-decides)                                                                                    | Low-Medium | Medium      |
| D30 | [Getting a private Symfony service from the container is not reported](todo/diagnostics.md#d30-getting-a-private-symfony-service-from-the-container-is-not-reported)                               | Low-Medium | Medium      |
| F40 | [Symfony configuration schemas the `TreeBuilder` walk misses](todo/lsp-features.md#f40-symfony-configuration-schemas-the-treebuilder-walk-misses)                                                  | Low-Medium | Medium      |
| F41 | [Symfony forms and validation beyond a form type's own data class](todo/lsp-features.md#f41-symfony-forms-and-validation-beyond-a-form-types-own-data-class)                                       | Low-Medium | Medium      |
| F47 | [Symfony Messenger transports](todo/lsp-features.md#f47-symfony-messenger-transports)                                                                                                              | Low-Medium | Medium      |
| F49 | [Symfony security names](todo/lsp-features.md#f49-symfony-security-names)                                                                                                                          | Low-Medium | Medium      |
| D31 | [Doctrine mappings that disagree with the entity are not reported](todo/diagnostics.md#d31-doctrine-mappings-that-disagree-with-the-entity-are-not-reported)                                       | Low-Medium | Medium-High |
| F78 | [Symfony named arguments and bindings in XML service files](todo/lsp-features.md#f78-symfony-named-arguments-and-bindings-in-xml-service-files)                                                    | Low        | Low-Medium  |
| D40 | [A Doctrine entity mapped in XML or YAML is not checked for uninitialized properties](todo/diagnostics.md#d40-a-doctrine-entity-mapped-in-xml-or-yaml-is-not-checked-for-uninitialized-properties) | Low        | Medium      |
| T56 | [A DBAL result's row count ignores the connection's driver](todo/type-inference.md#t56-a-dbal-results-row-count-ignores-the-connections-driver)                                                    | Low        | Low         |
| F51 | [Class names in Twig's `constant()` and `enum()`](todo/lsp-features.md#f51-class-names-in-twigs-constant-and-enum)                                                                                 | Low        | Low-Medium  |
| F52 | [Asset paths in Twig](todo/lsp-features.md#f52-asset-paths-in-twig)                                                                                                                                | Low        | Low-Medium  |
| T82 | [An untyped Doctrine entity property is not typed from its mapping](todo/type-inference.md#t82-an-untyped-doctrine-entity-property-is-not-typed-from-its-mapping)                                  | Medium     | Low-Medium  |
| T83 | [`#[AsAlias]` does not register its alias](todo/type-inference.md#t83-asalias-does-not-register-its-alias)                                                                                         | Low-Medium | Low         |
| T53 | [Doctrine collections narrowed by `isEmpty()`](todo/type-inference.md#t53-doctrine-collections-narrowed-by-isempty)                                                                                | Low        | Medium      |
| F23 | [Rename a class through its XML entity-escaped occurrences](todo/lsp-features.md#f23-rename-a-class-through-its-xml-entity-escaped-occurrences)                                                    | Low        | Medium      |
| F53 | [Stimulus controllers in Twig](todo/lsp-features.md#f53-stimulus-controllers-in-twig)                                                                                                              | Low        | Medium      |
| F55 | [Symfony ExpressionLanguage strings](todo/lsp-features.md#f55-symfony-expressionlanguage-strings)                                                                                                  | Low        | Medium-High |
| F85 | [Symfony configuration the container index does not read](todo/lsp-features.md#f85-symfony-configuration-the-container-index-does-not-read)                                                        | Medium     | Medium      |
| F84 | [Twig tags, tests and macros](todo/lsp-features.md#f84-twig-tags-tests-and-macros)                                                                                                                 | Medium     | Medium      |
| F96 | [Twig hash and named arguments do not complete from the PHP parameter's array shape](todo/lsp-features.md#f96-twig-hash-and-named-arguments-do-not-complete-from-the-php-parameters-array-shape)   | Medium     | Medium      |
| F86 | [Format Twig templates](todo/lsp-features.md#f86-format-twig-templates)                                                                                                                            | Medium     | Medium      |
| F87 | [Rename a Twig template](todo/lsp-features.md#f87-rename-a-twig-template)                                                                                                                          | Medium     | Medium      |

## WordPress

| #    | Item                                                                                                                                                   | Impact      | Complexity  |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------- | ----------- |
| WP9  | [The argument types the WordPress stubs declare](todo/wordpress.md#wp9-the-argument-types-the-wordpress-stubs-declare)                                 | Medium      | Low-Medium  |
| WP3  | [WordPress core for a plugin or theme opened on its own](todo/wordpress.md#wp3-wordpress-core-for-a-plugin-or-theme-opened-on-its-own)                 | Medium-High | Medium      |
| WP6  | [Template parts](todo/wordpress.md#wp6-template-parts)                                                                                                 | Medium      | Medium      |
| WP5  | [Hook callback parameter and return types](todo/wordpress.md#wp5-hook-callback-parameter-and-return-types)                                             | Medium-High | Medium-High |
| WP8  | [Sage view composers](todo/wordpress.md#wp8-sage-view-composers)                                                                                       | Medium      | Medium      |
| WP10 | [Hook docblocks that do not match the call](todo/wordpress.md#wp10-hook-docblocks-that-do-not-match-the-call) (depends on WP5)                         | Low-Medium  | Medium      |
| WP12 | [Constants `wp-config.php` defines keep the value of one install](todo/wordpress.md#wp12-constants-wp-configphp-defines-keep-the-value-of-one-install) | Low         | Low-Medium  |
| WP11 | [`assertWPError()` and `assertNotWPError()` narrow](todo/wordpress.md#wp11-assertwperror-and-assertnotwperror-narrow)                                  | Low         | Low         |
| WP14 | [`wp_parse_args()` of an object](todo/wordpress.md#wp14-wp_parse_args-of-an-object)                                                                    | Low         | Medium      |
| WP16 | [Globals and the names WordPress registers](todo/wordpress.md#wp16-globals-and-the-names-wordpress-registers)                                          | Medium      | Medium      |

## Drupal

| #    | Item                                                                                                                                                              | Impact     | Complexity  |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------- |
| F59  | [Send Twig, YAML, and XML documents to the server from Zed](todo/lsp-features.md#f59-send-twig-yaml-and-xml-documents-to-the-server-from-zed) (Zed PR)            | Medium     | Low         |
| DR12 | [Translation placeholders](todo/drupal.md#dr12-translation-placeholders)                                                                                          | Low-Medium | Low-Medium  |
| DR38 | [Hooks, services and config the Drupal index reads only in part](todo/drupal.md#dr38-hooks-services-and-config-the-drupal-index-reads-only-in-part)               | Medium     | Medium      |
| DR13 | [Module names and `*.info.yml`](todo/drupal.md#dr13-module-names-and-infoyml)                                                                                     | Low-Medium | Low-Medium  |
| DR14 | [Port PHPStan's Drupal extension tests](todo/drupal.md#dr14-port-phpstans-drupal-extension-tests)                                                                 | Medium     | Medium      |
| DR18 | [Warn on unknown entity type IDs](todo/drupal.md#dr18-warn-on-unknown-entity-type-ids)                                                                            | Medium     | Low-Medium  |
| DR19 | [Warn on unknown hook names](todo/drupal.md#dr19-warn-on-unknown-hook-names)                                                                                      | Low-Medium | Medium      |
| DR20 | [Complete route names built in code](todo/drupal.md#dr20-complete-route-names-built-in-code)                                                                      | Low-Medium | Medium      |
| DR22 | [Complete permissions built in code](todo/drupal.md#dr22-complete-permissions-built-in-code)                                                                      | Low-Medium | Medium      |
| DR23 | [Warn on unknown permission names](todo/drupal.md#dr23-warn-on-unknown-permission-names)                                                                          | Medium     | Low-Medium  |
| DR24 | [Warn on unknown theme hook names](todo/drupal.md#dr24-warn-on-unknown-theme-hook-names)                                                                          | Low-Medium | Medium-High |
| DR28 | [Plugin types a manager builds at run time](todo/drupal.md#dr28-plugin-types-a-manager-builds-at-run-time)                                                        | Medium     | Medium      |
| DR27 | [Plugin IDs in YAML](todo/drupal.md#dr27-plugin-ids-in-yaml)                                                                                                      | Low-Medium | Medium      |
| DR29 | [Fields added by hooks](todo/drupal.md#dr29-fields-added-by-hooks)                                                                                                | Medium     | Medium-High |
| DR30 | [Warn on unknown field names](todo/drupal.md#dr30-warn-on-unknown-field-names) (depends on DR29)                                                                  | Medium     | Low-Medium  |
| DR31 | [Field names in entity queries and `loadByProperties()`](todo/drupal.md#dr31-field-names-in-entity-queries-and-loadbyproperties)                                  | Low-Medium | Medium      |
| DR32 | [`'::method'` callbacks in a form alter hook](todo/drupal.md#dr32-method-callbacks-in-a-form-alter-hook)                                                          | Low-Medium | Low-Medium  |
| DR33 | [Render callbacks that are not trusted](todo/drupal.md#dr33-render-callbacks-that-are-not-trusted)                                                                | Low-Medium | Low         |
| DR34 | [Callback parameter checks](todo/drupal.md#dr34-callback-parameter-checks)                                                                                        | Low        | Low-Medium  |
| DR35 | [Invokable classes and services as callbacks](todo/drupal.md#dr35-invokable-classes-and-services-as-callbacks)                                                    | Low        | Low-Medium  |
| DR37 | [Listener methods in subscriber maps](todo/drupal.md#dr37-listener-methods-in-subscriber-maps)                                                                    | Low-Medium | Low-Medium  |
| E10  | [Move the phpstorm-stubs and third-party patches to override stubs](todo/external-stubs.md#e10-move-the-phpstorm-stubs-and-third-party-patches-to-override-stubs) | Low        | Medium      |

## Yii

| #   | Item                                                                                      | Impact | Complexity |
| --- | ----------------------------------------------------------------------------------------- | ------ | ---------- |
| Y9  | [Views a template renders by name](todo/yii.md#y9-views-a-template-renders-by-name)       | Medium | Medium     |
| Y10 | [The renderer's configured view path](todo/yii.md#y10-the-renderers-configured-view-path) | Medium | Medium     |

## Magento

| #    | Item                                                                                                                                        | Impact     | Complexity  |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------- |
| MG11 | [Port PHPStan's Magento extension tests](todo/magento.md#mg11-port-phpstans-magento-extension-tests)                                        | Medium     | Medium      |
| MG23 | [Models, resource models, and collections linked by `_init()`](todo/magento.md#mg23-models-resource-models-and-collections-linked-by-_init) | Medium     | Medium      |
| MG25 | [Event data typed from the dispatch sites](todo/magento.md#mg25-event-data-typed-from-the-dispatch-sites)                                   | Medium     | Medium      |
| MG26 | [Events a model's event prefix fires](todo/magento.md#mg26-events-a-models-event-prefix-fires)                                              | Medium     | Medium      |
| MG24 | [Factories an area's `di.xml` gives another class](todo/magento.md#mg24-factories-an-areas-dixml-gives-another-class)                       | Medium     | Medium-High |
| MG28 | [Layout classes Magento refuses](todo/magento.md#mg28-layout-classes-magento-refuses)                                                       | Low-Medium | Low         |
| MG32 | [Admin menu items in PHP, and a parent that is not there](todo/magento.md#mg32-admin-menu-items-in-php-and-a-parent-that-is-not-there)      | Low-Medium | Low-Medium  |
| MG29 | [Translated phrases](todo/magento.md#mg29-translated-phrases)                                                                               | Low-Medium | Medium      |
| MG30 | [Configuration files in a folder Magento never reads](todo/magento.md#mg30-configuration-files-in-a-folder-magento-never-reads)             | Low        | Low         |
| MG31 | [A theme's parent](todo/magento.md#mg31-a-themes-parent)                                                                                    | Low        | Low         |

## PHPUnit & Pest

| #    | Item                                                                                                                                                 | Impact     | Complexity |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ---------- |
| TS5  | [Assertion libraries](todo/testing.md#ts5-assertion-libraries)                                                                                       | Low-Medium | Low        |
| TS10 | [Benchmark for test code](todo/testing.md#ts10-benchmark-for-test-code)                                                                              | Low-Medium | Low        |
| TS9  | [PHPUnit and Pest demo project](todo/testing.md#ts9-phpunit-and-pest-demo-project)                                                                   | Medium     | Low-Medium |
| TS11 | [Mock unions in property docblocks](todo/testing.md#ts11-mock-unions-in-property-docblocks)                                                          | Medium     | Low-Medium |
| TS12 | [PHPUnit assertions that do not narrow](todo/testing.md#ts12-phpunit-assertions-that-do-not-narrow)                                                  | Medium     | Low-Medium |
| TS13 | [Data sets checked against the test's parameters](todo/testing.md#ts13-data-sets-checked-against-the-tests-parameters)                               | Medium     | Medium     |
| TS14 | [The mocks PHPUnit's intersection factories return](todo/testing.md#ts14-the-mocks-phpunits-intersection-factories-return)                           | Low-Medium | Low        |
| TS15 | [The checks PHPStan's PHPUnit rules make that PHPantom does not](todo/testing.md#ts15-the-checks-phpstans-phpunit-rules-make-that-phpantom-does-not) | Low        | Low-Medium |

## Laravel & Blade

| #    | Item                                                                                                                                                                                                                       | Impact     | Complexity |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ---------- |
| L1   | [Facade completion](todo/laravel.md#l1-facade-completion-upstream-method-generator-improvement) (upstream `facade-documenter` PRs)                                                                                         | High       | High       |
| E9   | [Measure what `ide.json` and `.phpstorm.meta.php` would add over the type engine](todo/external-stubs.md#e9-measure-what-idejson-and-phpstormmetaphp-would-add-over-the-type-engine)                                       | Medium     | Low-Medium |
| L77  | [Real-time facades](todo/laravel.md#l77-real-time-facades)                                                                                                                                                                 | Medium     | Medium     |
| L96  | [Validation rules declared outside `rules()` and `validate()`](todo/laravel.md#l96-validation-rules-declared-outside-rules-and-validate)                                                                                   | Medium     | Low-Medium |
| L92  | [A cast that only casts writes changes the type reads get](todo/laravel.md#l92-a-cast-that-only-casts-writes-changes-the-type-reads-get)                                                                                   | Low-Medium | Low        |
| BL27 | [`@bladestan-component`](todo/blade.md#bl27-bladestan-component)                                                                                                                                                           | Medium     | Medium     |
| L31  | [String-key rename, highlight, and semantic tokens](todo/laravel.md#l31-string-key-rename-highlight-and-semantic-tokens)                                                                                                   | Low-Medium | Medium     |
| L67  | [Laravel refactoring intentions](todo/laravel.md#l67-laravel-refactoring-intentions)                                                                                                                                       | Low-Medium | Medium     |
| BL30 | [Mailable `Content` renders](todo/blade.md#bl30-mailable-content-renders)                                                                                                                                                  | Low-Medium | Low        |
| L91  | [Migration column helpers and spellings the reader misses](todo/laravel.md#l91-migration-column-helpers-and-spellings-the-reader-misses)                                                                                   | Low-Medium | Low        |
| BL28 | [A `$this` declared in a signature](todo/blade.md#bl28-a-this-declared-in-a-signature)                                                                                                                                     | Low-Medium | Low-Medium |
| BL29 | [A Livewire component registered under an alias](todo/blade.md#bl29-a-livewire-component-registered-under-an-alias)                                                                                                        | Low-Medium | Low-Medium |
| L8   | [`withSum`/`withAvg`/`withMin`/`withMax` aggregate properties](todo/laravel.md#l8-withsum-withavg-withmin-withmax-aggregate-properties)                                                                                    | Low-Medium | High       |
| L45  | [`*_count` properties are offered on every relationship](todo/laravel.md#l45-_count-properties-are-offered-on-every-relationship)                                                                                          | Low-Medium | High       |
| BL31 | [A signature type that does not parse](todo/blade.md#bl31-a-signature-type-that-does-not-parse)                                                                                                                            | Low        | Low        |
| BL32 | [A child that widens its layout's type](todo/blade.md#bl32-a-child-that-widens-its-layouts-type)                                                                                                                           | Low        | Low        |
| L78  | [A config key that names a whole file](todo/laravel.md#l78-a-config-key-that-names-a-whole-file)                                                                                                                           | Low        | Low-Medium |
| L93  | [`assertViewIs()` and a test's `$this->view()` are not view-name sites](todo/laravel.md#l93-assertviewis-and-a-tests-this-view-are-not-view-name-sites)                                                                    | Low        | Low        |
| BL35 | [A component tag written in a PHP string is not a reference to the component](todo/blade.md#bl35-a-component-tag-written-in-a-php-string-is-not-a-reference-to-the-component)                                              | Low        | Low        |
| BL36 | [Livewire's reserved tag parameters are passed to `mount()`](todo/blade.md#bl36-livewires-reserved-tag-parameters-are-passed-to-mount)                                                                                     | Low        | Low        |
| L60  | [Read relation callback overrides and fallbacks from the declared signature](todo/laravel.md#l60-read-relation-callback-overrides-and-fallbacks-from-the-declared-signature)                                               | Low        | Low-Medium |
| L10  | [`RedirectResponse::withX()` dynamic methods](todo/laravel.md#l10-redirectresponsewithx-dynamic-methods)                                                                                                                   | Low        | Medium     |
| L39  | [Unused view and translation key detection](todo/laravel.md#l39-unused-view-and-translation-key-detection)                                                                                                                 | Low        | Medium     |
| L73  | [Route registrations and route strings the route index misses](todo/laravel.md#l73-route-registrations-and-route-strings-the-route-index-misses)                                                                           | Medium     | Medium     |
| L75  | [Eloquent columns and attributes the model reading misses](todo/laravel.md#l75-eloquent-columns-and-attributes-the-model-reading-misses)                                                                                   | Medium     | Medium     |
| L70  | [Artisan command options and arguments in calls](todo/laravel.md#l70-artisan-command-options-and-arguments-in-calls)                                                                                                       | Medium     | Medium     |
| L72  | [Livewire component names outside the tag form](todo/laravel.md#l72-livewire-component-names-outside-the-tag-form)                                                                                                         | Low-Medium | Medium     |
| L71  | [Config, translation and Vite reads the string context misses](todo/laravel.md#l71-config-translation-and-vite-reads-the-string-context-misses)                                                                            | Low-Medium | Low-Medium |
| L76  | [Validation and auth names the string context misses](todo/laravel.md#l76-validation-and-auth-names-the-string-context-misses)                                                                                             | Low-Medium | Low-Medium |
| L79  | [Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read](todo/laravel.md#l79-larastans-model-property-builder-of-collection-of-and-relation-of-types-are-not-read)                | Low-Medium | Medium     |
| L80  | [A model's custom collection and builder where the framework returns the base class](todo/laravel.md#l80-a-models-custom-collection-and-builder-where-the-framework-returns-the-base-class)                                | Medium     | Medium     |
| L81  | [Macros PHPantom types wrongly or not at all](todo/laravel.md#l81-macros-phpantom-types-wrongly-or-not-at-all)                                                                                                             | Medium     | Medium     |
| L82  | [`toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes](todo/laravel.md#l82-toarray-attributestoarray-and-only-are-not-typed-from-the-models-attributes)                               | Low-Medium | Medium     |
| L83  | [Console command arguments and options are not read from the signature](todo/laravel.md#l83-console-command-arguments-and-options-are-not-read-from-the-signature)                                                         | Medium     | Medium     |
| L84  | [Guards and the authenticated user are not read from `config/auth.php`](todo/laravel.md#l84-guards-and-the-authenticated-user-are-not-read-from-configauthphp)                                                             | Medium     | Medium     |
| L85  | [Laravel return types an argument decides](todo/laravel.md#l85-laravel-return-types-an-argument-decides)                                                                                                                   | Medium     | Medium     |
| L86  | [Config values the file computes](todo/laravel.md#l86-config-values-the-file-computes)                                                                                                                                     | Low        | Low-Medium |
| L87  | [Eloquent builder and relation types](todo/laravel.md#l87-eloquent-builder-and-relation-types)                                                                                                                             | Medium     | Medium     |
| L88  | [Collection types](todo/laravel.md#l88-collection-types)                                                                                                                                                                   | Medium     | Medium     |
| L89  | [Relation names the relation check misses](todo/laravel.md#l89-relation-names-the-relation-check-misses)                                                                                                                   | Low-Medium | Low-Medium |
| L90  | [`dispatch()` arguments are not checked against the job's or event's constructor](todo/laravel.md#l90-dispatch-arguments-are-not-checked-against-the-jobs-or-events-constructor)                                           | Medium     | Low-Medium |
| L94  | [Module directories are not read for config, providers and Livewire namespaces](todo/laravel.md#l94-module-directories-are-not-read-for-config-providers-and-livewire-namespaces)                                          | Low-Medium | Medium     |
| L95  | [String action forms the route index does not yet read](todo/laravel.md#l95-string-action-forms-the-route-index-does-not-yet-read)                                                                                         | Low        | Low-Medium |
| BL34 | [`wire:show`, `wire:text`, `wire:target`, dotted `wire:model` paths and functional Volt state are not read](todo/blade.md#bl34-wireshow-wiretext-wiretarget-dotted-wiremodel-paths-and-functional-volt-state-are-not-read) | Low-Medium | Medium     |

## laravel-ide-helper

| #   | Item                                                                                                                                                                       | Impact      | Complexity  |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | ----------- |
| IH2 | [The `@mixin` that `--write-mixin` adds names a class PHPantom does not read](todo/ide-helper.md#ih2-the-mixin-that-write-mixin-adds-names-a-class-phpantom-does-not-read) | Medium-High | Medium      |
| IH3 | [Upstream: changes to propose to laravel-ide-helper](todo/ide-helper.md#ih3-upstream-changes-to-propose-to-laravel-ide-helper)                                             | Medium      | Low         |
| IH4 | [A generated `@property` tag outlives the column it describes](todo/ide-helper.md#ih4-a-generated-property-tag-outlives-the-column-it-describes)                           | Medium      | Medium      |
| IH5 | [Remove the generated tags PHPantom already derives](todo/ide-helper.md#ih5-remove-the-generated-tags-phpantom-already-derives)                                            | Medium      | Medium-High |
| IH6 | [ide-helper patched the framework's `Model` class](todo/ide-helper.md#ih6-ide-helper-patched-the-frameworks-model-class)                                                   | Low         | Low         |

## Legacy Code

Code written before Composer and namespaces were the norm: its own autoloader,
bundled libraries, `class_alias()` compatibility names, globals and `stdClass`.
Moodle is the baseline. Support for it must not cost projects that do not need it.

| #   | Item | Impact | Complexity |
| --- | ---- | ------ | ---------- |

## Type Inference

| #    | Item                                                                                                                                                                                                                                 | Impact     | Complexity  |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------- | ----------- |
| T92  | [A closure in a ternary, `match` or `??` argument gets no parameter types from the callee](todo/type-inference.md#t92-a-closure-in-a-ternary-match-or-argument-gets-no-parameter-types-from-the-callee)                              | Medium     | Low         |
| E8   | [The embedded stubs lack PHP 8.6 additions](todo/external-stubs.md#e8-the-embedded-stubs-lack-php-86-additions)                                                                                                                      | Low-Medium | Low         |
| T41  | [A reading of the callee's body overrides a declared `@param-out`](todo/type-inference.md#t41-a-reading-of-the-callees-body-overrides-a-declared-param-out)                                                                          | Low-Medium | Low         |
| C14  | [Built-in return types decided by an argument](todo/completion.md#c14-built-in-return-types-decided-by-an-argument)                                                                                                                  | Low-Medium | Low         |
| T58  | [`new<T>` is not supported](todo/type-inference.md#t58-newt-is-not-supported)                                                                                                                                                        | Low-Medium | Low-Medium  |
| T62  | [A sealed hierarchy is not narrowed by ruling out its other members](todo/type-inference.md#t62-a-sealed-hierarchy-is-not-narrowed-by-ruling-out-its-other-members)                                                                  | Medium     | Medium      |
| T49  | [A closure passed to a constructor gets no parameter types from it](todo/type-inference.md#t49-a-closure-passed-to-a-constructor-gets-no-parameter-types-from-it)                                                                    | Medium     | Medium      |
| T59  | [`T[K]` on a class template is not resolved](todo/type-inference.md#t59-tk-on-a-class-template-is-not-resolved)                                                                                                                      | Medium     | Medium      |
| C13  | [`filter_var_array()` and `filter_input_array()` are untyped, `filter_var()` only partly](todo/completion.md#c13-filter_var_array-and-filter_input_array-are-untyped-filter_var-only-partly)                                         | Medium     | Medium      |
| T74  | [An untyped property is only typed from some of what is assigned to it](todo/type-inference.md#t74-an-untyped-property-is-only-typed-from-some-of-what-is-assigned-to-it)                                                            | Medium     | Medium-High |
| T75  | [A function that calls itself returns nothing from its body](todo/type-inference.md#t75-a-function-that-calls-itself-returns-nothing-from-its-body)                                                                                  | Low-Medium | Medium      |
| T72  | [Diagnostic changes on real projects are only caught by hand](todo/type-inference.md#t72-diagnostic-changes-on-real-projects-are-only-caught-by-hand)                                                                                | Medium     | Medium      |
| D23  | [A rebound closure's scope is added to the lexical one rather than replacing it](todo/diagnostics.md#d23-a-rebound-closures-scope-is-added-to-the-lexical-one-rather-than-replacing-it)                                              | Low-Medium | Medium      |
| T43  | [`self::TypeAlias` inside `@extends`'s generic argument is not resolved](todo/type-inference.md#t43-selftypealias-inside-extendss-generic-argument-is-not-resolved)                                                                  | Low        | Medium      |
| T78  | [A `callable-array` gives its entries no type](todo/type-inference.md#t78-a-callable-array-gives-its-entries-no-type)                                                                                                                | Low        | Low-Medium  |
| T79  | [A closure's by-reference `use` writes apply where it is created](todo/type-inference.md#t79-a-closures-by-reference-use-writes-apply-where-it-is-created)                                                                           | Low-Medium | Medium      |
| T80  | [`template-type<T, Class, 'Name'>` is not supported](todo/type-inference.md#t80-template-typet-class-name-is-not-supported)                                                                                                          | Low        | Low-Medium  |
| T81  | [`@psalm-yield` is not read](todo/type-inference.md#t81-psalm-yield-is-not-read)                                                                                                                                                     | Low        | Low         |
| T77  | [Templates in an object-shape parameter are not bound from the argument's properties](todo/type-inference.md#t77-templates-in-an-object-shape-parameter-are-not-bound-from-the-arguments-properties)                                 | Low        | Medium      |
| T85  | [A template's default is not applied when a generic type omits it](todo/type-inference.md#t85-a-templates-default-is-not-applied-when-a-generic-type-omits-it)                                                                       | Low-Medium | Low         |
| T98  | [A pipe into a type check does not narrow](todo/type-inference.md#t98-a-pipe-into-a-type-check-does-not-narrow)                                                                                                                      | Low        | Low         |
| T90  | [Recursive `@phpstan-type` aliases](todo/type-inference.md#t90-recursive-phpstan-type-aliases)                                                                                                                                       | Medium     | Low-Medium  |
| T99  | [`instanceof` a subclass drops the generic parent's type arguments](todo/type-inference.md#t99-instanceof-a-subclass-drops-the-generic-parents-type-arguments)                                                                       | Medium     | Low-Medium  |
| T86  | [A method template bound through `class-string<T>` resolves to its bound](todo/type-inference.md#t86-a-method-template-bound-through-class-stringt-resolves-to-its-bound)                                                            | Low        | Medium      |
| T87  | [`value()` and `transform()` are not typed through a closure or a union argument](todo/type-inference.md#t87-value-and-transform-are-not-typed-through-a-closure-or-a-union-argument)                                                | Low        | Low-Medium  |
| T93  | [A constant's `@var` naming `static` is not used](todo/type-inference.md#t93-a-constants-var-naming-static-is-not-used)                                                                                                              | Low        | Low-Medium  |
| T89  | [`@phpstan-type` and `@phpstan-import-type` above a function or method](todo/type-inference.md#t89-phpstan-type-and-phpstan-import-type-above-a-function-or-method)                                                                  | Low-Medium | Medium      |
| T94  | [A template is not inferred from what the rest of a union parameter leaves, nor pinned by invariance](todo/type-inference.md#t94-a-template-is-not-inferred-from-what-the-rest-of-a-union-parameter-leaves-nor-pinned-by-invariance) | Low-Medium | Medium      |
| T95  | [A variable assigned from a ternary does not narrow when its condition is checked later](todo/type-inference.md#t95-a-variable-assigned-from-a-ternary-does-not-narrow-when-its-condition-is-checked-later)                          | Low-Medium | Medium      |
| T100 | [Overloaded signatures from `@psalm-overload` and repeated `@method` tags](todo/type-inference.md#t100-overloaded-signatures-from-psalm-overload-and-repeated-method-tags)                                                           | Low-Medium | Medium      |
| T101 | [A function whose body is a single type check does not narrow its argument](todo/type-inference.md#t101-a-function-whose-body-is-a-single-type-check-does-not-narrow-its-argument)                                                   | Low-Medium | Medium      |
| T104 | [A check on a property or array element does not prove its container exists](todo/type-inference.md#t104-a-check-on-a-property-or-array-element-does-not-prove-its-container-exists)                                                 | Medium     | Medium      |
| T105 | [Class-name checks narrow only some subjects and spellings](todo/type-inference.md#t105-class-name-checks-narrow-only-some-subjects-and-spellings)                                                                                   | Low-Medium | Medium      |
| T131 | [`@psalm-external-mutation-free` is not read](todo/type-inference.md#t131-psalm-external-mutation-free-is-not-read)                                                                                                                  | Low        | Low-Medium  |
| T34  | [`static::CONST` over-narrows to the declaring class's value](todo/type-inference.md#t34-staticconst-over-narrows-to-the-declaring-classs-value)                                                                                     | Medium     | Medium-High |
| T91  | [A closure held in a variable and bound later does not get that `$this`](todo/type-inference.md#t91-a-closure-held-in-a-variable-and-bound-later-does-not-get-that-this)                                                             | Medium     | Medium-High |
| T96  | [`class-string-map` and templates declared by array keys](todo/type-inference.md#t96-class-string-map-and-templates-declared-by-array-keys)                                                                                          | Low-Medium | Medium-High |
| T29  | [Definite vs possible variable existence tracking](todo/type-inference.md#t29-definite-vs-possible-variable-existence-tracking)                                                                                                      | Medium     | High        |
| T46  | [Template arguments are not inferred from how the object is used later](todo/type-inference.md#t46-template-arguments-are-not-inferred-from-how-the-object-is-used-later)                                                            | Medium     | High        |
| T47  | [A closure assigned to a variable gets no parameter types from where it is used](todo/type-inference.md#t47-a-closure-assigned-to-a-variable-gets-no-parameter-types-from-where-it-is-used)                                          | Medium     | High        |
| T76  | [Templates are not bound through callables other than closures](todo/type-inference.md#t76-templates-are-not-bound-through-callables-other-than-closures)                                                                            | Medium     | High        |
| C1   | Array functions needing new code paths                                                                                                                                                                                               | Medium     | High        |

## Diagnostics

| #   | Item                                                                                                                                                                     | Impact      | Complexity  |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------- | ----------- |
| F72 | [A baseline for `analyze`](todo/lsp-features.md#f72-a-baseline-for-analyze)                                                                                              | Medium-High | Low-Medium  |
| D29 | [`namespace` and `declare` bodies break the reachability flow](todo/diagnostics.md#d29-namespace-and-declare-bodies-break-the-reachability-flow)                         | Low         | Low-Medium  |
| D16 | [`unreachable_match_arm` ignores literal subject types](todo/diagnostics.md#d16-unreachable_match_arm-ignores-literal-subject-types)                                     | Low-Medium  | Medium      |
| D20 | [`Foo::$bar` and `Foo::bar` are the same span](todo/diagnostics.md#d20-foobar-and-foobar-are-the-same-span)                                                              | Low         | Medium      |
| D22 | [Member provenance is recomputed instead of recorded](todo/diagnostics.md#d22-member-provenance-is-recomputed-instead-of-recorded)                                       | Medium      | Medium-High |
| D50 | [`unused-parameters` skips methods a subclass can override](todo/diagnostics.md#d50-unused-parameters-skips-methods-a-subclass-can-override)                             | Low         | Medium-High |
| D52 | [`incompatible_override` only checks a `static` return type](todo/diagnostics.md#d52-incompatible_override-only-checks-a-static-return-type)                             | Medium      | Medium-High |
| D64 | [A by-reference argument is not treated as a write to the property](todo/diagnostics.md#d64-a-by-reference-argument-is-not-treated-as-a-write-to-the-property)           | Low         | Medium      |
| D45 | [A promoted parameter's own `@deprecated` does not deprecate the property](todo/diagnostics.md#d45-a-promoted-parameters-own-deprecated-does-not-deprecate-the-property) | Low         | Low         |

## Code Generation & Refactoring

| #   | Item                                                                                                                                                                        | Impact      | Complexity  |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | ----------- |
| A16 | [Snippet placeholder for extracted method name](todo/actions.md#a16-snippet-placeholder-for-extracted-method-name) (lets the user type over the generated name immediately) | Medium      | Medium      |
| A43 | [Update docblock generics](todo/actions.md#a43-update-docblock-generics)                                                                                                    | Medium      | Medium      |
| H13 | Declare missing property (native unknown-member diagnostic and PHPStan `property.notFound`)                                                                                 | Medium      | Medium      |
| H15 | Template bound from tip — add `@template T of X`                                                                                                                            | Medium      | Medium      |
| F98 | [Stub a new PHP file from its PSR-4 path](todo/lsp-features.md#f98-stub-a-new-php-file-from-its-psr-4-path)                                                                 | Medium      | Low-Medium  |
| A40 | [Generate method from call](todo/actions.md#a40-generate-method-from-call)                                                                                                  | High        | Medium-High |
| A41 | [Create class from non-existing name](todo/actions.md#a41-create-class-from-non-existing-name)                                                                              | High        | Medium-High |
| FX7 | [`add_return_type` — generate `@return` docblocks from function bodies](todo/fix-cli.md#fx7-add_return_type-generate-return-docblocks-from-function-bodies)                 | Medium-High | Medium-High |
| H16 | `match.unhandled` — add missing match arms                                                                                                                                  | Medium      | Medium-High |
| F82 | [Class names in callable strings](todo/lsp-features.md#f82-class-names-in-callable-strings)                                                                                 | Medium      | Medium      |
| F89 | [Function names in strings](todo/lsp-features.md#f89-function-names-in-strings)                                                                                             | Low-Medium  | Low-Medium  |
| F22 | [Merge a namespace onto one that shares a class name](todo/lsp-features.md#f22-merge-a-namespace-onto-one-that-shares-a-class-name)                                         | Low-Medium  | Medium-High |

## Cleanup & Modernize

| #   | Item                                                                                                                                                   | Impact     | Complexity  |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------- | ----------- |
| FX3 | [`phpstan.return.unusedType` — remove unused type from return union](todo/fix-cli.md#fx3-phpstanreturnunusedtype-remove-unused-type-from-return-union) | Medium     | Low         |
| H19 | `property.unused` / `method.unused` — remove unused member                                                                                             | Low        | Low         |
| H23 | `instanceof.alwaysTrue` — remove redundant instanceof check                                                                                            | Low        | Low         |
| H24 | `catch.neverThrown` — remove unnecessary catch clause                                                                                                  | Low        | Low         |
| D5  | [External tool diagnostic suppression actions](todo/diagnostics.md#d5-external-tool-diagnostic-suppression-actions)                                    | Low        | Low         |
| A25 | [`strpos` → `str_contains`](todo/actions.md#a25-strpos-str_contains-php-80) (PHP 8.0+)                                                                 | Medium     | Medium      |
| H4  | `assign.byRefForeachExpr` — unset by-reference foreach variable                                                                                        | Medium     | Medium      |
| FX2 | [`unused_variable` — remove unused variables](todo/fix-cli.md#fx2-unused_variable-remove-unused-variables)                                             | Medium     | Medium      |
| A29 | [Simplify boolean return](todo/actions.md#a29-simplify-boolean-return) (`if (cond) return true; return false;` → `return cond;`)                       | Low-Medium | Medium      |
| A45 | [Simplify with `?:`](todo/actions.md#a45-simplify-with-elvis-operator) (replace `$x ? $x : $y` with `$x ?: $y`)                                        | Low-Medium | Medium      |
| A46 | [Convert nested calls to the pipe operator](todo/actions.md#a46-convert-nested-calls-to-the-pipe-operator-php-85) (PHP 8.5+)                           | Low-Medium | Medium      |
| D28 | ["Remove unreachable code" is wired to PHPStan only](todo/diagnostics.md#d28-remove-unreachable-code-is-wired-to-phpstan-only)                         | Low-Medium | Medium      |
| A47 | [Convert a getter or setter method into a property hook](todo/actions.md#a47-convert-a-getter-or-setter-method-into-a-property-hook-php-84) (PHP 8.4+) | Low        | Medium      |
| A31 | [Remove always-else](todo/actions.md#a31-remove-always-else-extract-guard-clause) (extract guard clause)                                               | Low-Medium | Medium-High |
| A37 | [Simplify with `?->`](todo/actions.md#a37-simplify-with-nullsafe-operator) (replace null-checked chains with the nullsafe operator)                    | Low-Medium | Medium-High |
| A38 | [Convert if/elseif chain to `match`](todo/actions.md#a38-convert-ifelseif-chain-to-match)                                                              | Low-Medium | Medium-High |

## Editing Experience

| #   | Item                                                                                                                                                                         | Impact     | Complexity  |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------- |
| F7  | [Evaluatable expression support (DAP integration)](todo/lsp-features.md#f7-evaluatable-expression-support-dap-integration)                                                   | Low-Medium | Low         |
| F94 | [Hover prints a long constant initializer in full](todo/lsp-features.md#f94-hover-prints-a-long-constant-initializer-in-full)                                                | Low-Medium | Low         |
| F16 | [On-type `}` brace de-indent](todo/lsp-features.md#f16-on-type-brace-de-indent)                                                                                              | Low        | Low         |
| S2  | [Closure / arrow function parameter signature help](todo/signature-help.md#s2-closure-arrow-function-parameter-signature-help)                                               | Medium     | Medium      |
| N1  | Template engine (type-aware snippets)                                                                                                                                        | Medium     | Medium      |
| C8  | [Filesystem proximity as an affinity tiebreaker](todo/completion.md#c8-filesystem-proximity-as-an-affinity-tiebreaker)                                                       | Low-Medium | Medium      |
| C3  | Go-to-definition for array shape keys via bracket access                                                                                                                     | Low-Medium | Medium      |
| C10 | [Deprecation markers on class-name completions from all sources](todo/completion.md#c10-deprecation-markers-on-class-name-completions-from-all-sources)                      | Low        | Medium      |
| C12 | [The implicit `$value` of a `set` hook is not offered by variable completion](todo/completion.md#c12-the-implicit-value-of-a-set-hook-is-not-offered-by-variable-completion) | Low        | Medium      |
| F83 | [Workspace symbols match substrings only](todo/lsp-features.md#f83-workspace-symbols-match-substrings-only)                                                                  | Low        | Low         |
| S6  | [An argument past the last parameter keeps the last one active](todo/signature-help.md#s6-an-argument-past-the-last-parameter-keeps-the-last-one-active)                     | Low        | Low         |
| F70 | [A label at a call of a closure value binds nothing](todo/lsp-features.md#f70-a-label-at-a-call-of-a-closure-value-binds-nothing)                                            | Low        | Medium      |
| F71 | [Hover on a parameter at its declaration](todo/lsp-features.md#f71-hover-on-a-parameter-at-its-declaration)                                                                  | Low        | Low         |
| F74 | [Hover does not show a declaration's attributes](todo/lsp-features.md#f74-hover-does-not-show-a-declarations-attributes)                                                     | Low        | Low         |
| F97 | [Inlay hints show no type after a variable's assignment](todo/lsp-features.md#f97-inlay-hints-show-no-type-after-a-variables-assignment)                                     | Medium     | Low-Medium  |
| F76 | [PHP 8.6 parameter doc comments are not read](todo/lsp-features.md#f76-php-86-parameter-doc-comments-are-not-read)                                                           | Low        | Low-Medium  |
| S4  | Named argument awareness in active parameter                                                                                                                                 | Low        | Medium      |
| S5  | Language construct signature help and hover                                                                                                                                  | Low        | Medium      |
| X7  | [Recency tracking](todo/indexing.md#x7-recency-tracking)                                                                                                                     | Medium     | Medium-High |
| C11 | [Smarter member ordering after `->` / `::`](todo/completion.md#c11-smarter-member-ordering-after-)                                                                           | Medium     | High        |
| N2  | N-gram prediction from PHP corpus                                                                                                                                            | Medium     | Very High   |
| N3  | Fine-tuned GGUF sidecar model                                                                                                                                                | Medium     | Very High   |

## Editors & Distribution

| #   | Item                                                                                                                                                   | Impact     | Complexity  |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------- | ----------- |
| F59 | [Send Twig, YAML, and XML documents to the server from Zed](todo/lsp-features.md#f59-send-twig-yaml-and-xml-documents-to-the-server-from-zed) (Zed PR) | Medium     | Low         |
| F14 | [Helix upstream PR](todo/lsp-features.md#f14-helix-upstream-pr)                                                                                        | Low-Medium | Low         |
| F81 | [Latency budgets that fail CI](todo/lsp-features.md#f81-latency-budgets-that-fail-ci)                                                                  | Medium     | Medium      |
| F11 | [Windows code signing](todo/lsp-features.md#f11-windows-code-signing)                                                                                  | Medium     | Medium      |
| F80 | [A harness that backs the README's comparison table](todo/lsp-features.md#f80-a-harness-that-backs-the-readmes-comparison-table)                       | Medium     | Medium-High |
| F73 | [An MCP server for agents without LSP support](todo/lsp-features.md#f73-an-mcp-server-for-agents-without-lsp-support)                                  | Low-Medium | Medium      |
| F12 | [IntelliJ / PHPStorm plugin](todo/lsp-features.md#f12-intellij-phpstorm-plugin)                                                                        | High       | Medium-High |

## Indexing & Configuration

| #   | Item                                                                                                                                                                                                      | Impact     | Complexity  |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------- |
| X14 | [Forward Zed's `file_scan_exclusions` and `file_types`](todo/indexing.md#x14-forward-zeds-file_scan_exclusions-and-file_types) (waiting on [zed#66121](https://github.com/zed-industries/zed/pull/66121)) | Low        | Low         |
| X24 | [Send the PHP version and include paths from OpenIDEA](todo/indexing.md#x24-send-the-php-version-and-include-paths-from-openidea)                                                                         | Low-Medium | Low         |
| X18 | [Watch `[indexing] include` and stub paths outside the workspace](todo/indexing.md#x18-watch-indexing-include-and-stub-paths-outside-the-workspace)                                                       | Low-Medium | Medium      |
| X29 | [Read an included vendor path as project code everywhere](todo/indexing.md#x29-read-an-included-vendor-path-as-project-code-everywhere)                                                                   | Low-Medium | Medium      |
| X13 | [Decide how workspace-wide edits treat excluded files](todo/indexing.md#x13-decide-how-workspace-wide-edits-treat-excluded-files)                                                                         | Low-Medium | Medium      |
| X22 | [Read YAML files with a parser](todo/indexing.md#x22-read-yaml-files-with-a-parser)                                                                                                                       | Low-Medium | Medium-High |
| X2  | Parallel file processing — remaining work                                                                                                                                                                 | Low-Medium | Medium-High |
| X12 | [Say when an exclude hid the class a diagnostic names](todo/indexing.md#x12-say-when-an-exclude-hid-the-class-a-diagnostic-names)                                                                         | Low-Medium | Medium-High |
